//! Photos (`Texture::as_photo`) as hardware textures (Unreal: Anisotropic): arrays of layers with all their levels, one
//! array per kind and size, read by `scene3d_photo.hlsli`.
//!
//! The pool keeps the levels up to [`TAIL`] of each. That is what everything reads that knows no hardware textures, and
//! what a surface shows until its photo is up. The table of textures says where in the arrays a photo lies.
use super::*;
use crate::pool::{TAIL, photo_levels};
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_BC5_RG_UNORM, SDL_GPU_TEXTUREFORMAT_BC7_RGBA_UNORM_SRGB,
    SDL_GPU_TEXTUREFORMAT_R8G8_UNORM, SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB,
};
use knorke_gpu::{Sampler, SamplerBinding, TextureRegion};
use knorke_scene3d::{Photo, Textures};

/// How the GPU renderer keeps photos ([`Texture::as_photo`](knorke_scene3d::Texture::as_photo)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Photos {
    /// How many times longer than wide the ground under one pixel may be before the texture blurs, 1 to 16: 1 =
    /// blurred along the view on ground seen at a flat angle, 8 = sharp but for the last bit before the horizon.
    pub anisotropy: f32,
    /// Compressed to a quarter of four bytes a texel, numbers to half, on devices that read that (BC5 and BC7, as
    /// every one of a desktop). Without it texels are exact.
    pub compressed: bool,
    /// Bytes a frame brings to the GPU at most. Until a photo is there it shows its level of 256 texels.
    pub upload: u32,
}

impl Default for Photos {
    fn default() -> Self {
        Self {
            anisotropy: 8.0,
            compressed: true,
            upload: 16 << 20,
        }
    }
}

const KINDS: usize = 3;
/// Arrays of 512, 1024, 2048 and 4096 texels a side.
const CLASSES: usize = 4;
const _: () = assert!(TAIL * 2 == side(0));
/// Photos in an array: as many as the place in the table has bits for, and in pairs as D3D12 has layers.
const MAX_LAYERS: u32 = 1024;
/// D3D12 wants copies to start at such bytes; SDL would copy the others once more.
const ALIGN: usize = 512;

const fn side(class: usize) -> usize {
    512 << class
}

/// Levels of a layer: down to 4 texels, the block of compressed formats.
const fn levels(class: usize) -> u32 {
    side(class).ilog2() - 1
}

/// Per kind its format, as texels and in blocks.
const FORMATS: [[SDL_GPUTextureFormat; 2]; KINDS] = [
    [
        SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB,
        SDL_GPU_TEXTUREFORMAT_BC7_RGBA_UNORM_SRGB,
    ],
    [
        SDL_GPU_TEXTUREFORMAT_R8G8_UNORM,
        SDL_GPU_TEXTUREFORMAT_BC5_RG_UNORM,
    ],
    [
        SDL_GPU_TEXTUREFORMAT_R8G8_UNORM,
        SDL_GPU_TEXTUREFORMAT_BC5_RG_UNORM,
    ],
];

/// Per kind how many layers of an array a photo takes: numbers one for red and green and one for blue and alpha.
const PLANES: [u32; KINDS] = [1, 1, 2];

fn desc(kind: usize, class: usize, layers: u32, compressed: bool) -> TextureDesc {
    let side = side(class) as u32;
    let format = FORMATS[kind][usize::from(compressed)];
    TextureDesc::new(side, side, format, SDL_GPU_TEXTUREUSAGE_SAMPLER)
        .array(PLANES[kind] * layers, levels(class))
}

/// The array of one kind and size, and which photo lies in each layer (of numbers: pair of layers).
#[derive(Debug)]
struct Array<'d> {
    texture: Texture<'d>,
    layers: Vec<Option<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct One {
    id: usize,
    width: usize,
    changed: Revision,
    kind: usize,
    class: usize,
    /// Its layer, once it is there.
    layer: Option<u32>,
}

/// A photo on its way: the next row of the next level of the next plane ([`PLANES`]).
#[derive(Clone, Copy, Debug)]
struct Load {
    photo: usize,
    layer: u32,
    plane: u32,
    level: u32,
    row: usize,
}

/// Rows of one level in the staging buffer.
#[derive(Clone, Copy, Debug)]
struct Rows {
    kind: usize,
    class: usize,
    at: [u32; 2],
    offset: u32,
    region: TextureRegion,
}

#[derive(Debug)]
pub(super) struct PhotoMaps<'d> {
    gpu: Gpu<'d>,
    options: Photos,
    /// What the option wants and the device can.
    compressed: bool,
    /// Beyond the edge of a photo it starts again, or the edge goes on.
    samplers: [Sampler<'d>; 2],
    arrays: [[Array<'d>; CLASSES]; KINDS],
    list: Vec<One>,
    load: Option<Load>,
    staging: UploadBuffer<'d>,
    /// Staged by the last prepare and not yet copied.
    rows: Vec<Rows>,
}

/// An array no photo lies in: the programs bind every one.
fn empty(gpu: Gpu<'_>, kind: usize) -> Result<Array<'_>, Diagnostic> {
    let desc = TextureDesc::new(4, 4, FORMATS[kind][0], SDL_GPU_TEXTUREUSAGE_SAMPLER);
    Ok(Array {
        texture: Texture::new(gpu, desc.array(1, 1))?,
        layers: Vec::new(),
    })
}

/// `f` of every kind and class.
fn each<T>(
    mut f: impl FnMut(usize, usize) -> Result<T, Diagnostic>,
) -> Result<[[T; CLASSES]; KINDS], Diagnostic> {
    let mut all = Vec::with_capacity(KINDS);
    for kind in 0..KINDS {
        let mut row = Vec::with_capacity(CLASSES);
        for class in 0..CLASSES {
            row.push(f(kind, class)?);
        }
        all.push(row.try_into().ok().expect("one per class"));
    }
    Ok(all.try_into().ok().expect("one per kind"))
}

fn samplers(gpu: Gpu<'_>, anisotropy: f32) -> Result<[Sampler<'_>; 2], Diagnostic> {
    let of = |repeat| Sampler::trilinear(gpu, repeat, anisotropy);
    Ok([of(true)?, of(false)?])
}

/// What the table of textures says of a photo in `layer` (`IsPhoto` in scene3d_photo.hlsli).
fn place(kind: usize, class: usize, layer: u32) -> u32 {
    1 << 14 | (kind as u32) << 12 | (class as u32) << 10 | layer
}

/// The next photo to bring up, if there is one and a layer for it.
fn next(arrays: &mut [[Array<'_>; CLASSES]; KINDS], list: &[One]) -> Option<Load> {
    let mut waiting = list.iter().enumerate().filter(|(_, o)| o.layer.is_none());
    waiting.find_map(|(photo, one)| {
        let layers = &mut arrays[one.kind][one.class].layers;
        let layer = layers.iter().position(Option::is_none)?;
        layers[layer] = Some(photo);
        Some(Load {
            photo,
            layer: layer as u32,
            plane: 0,
            level: 0,
            row: 0,
        })
    })
}

/// The opaque draws, those of one program after each other, else as they come. SDL 3.4 on D3D12 writes all samplers
/// anew after each change of the program, has 2048 for a command buffer, and writes past their end if those of one draw
/// lie across it.
pub(super) fn by_program(draws: &[Draw]) -> impl Iterator<Item = &Draw> {
    let group = |d: &Draw| match *d {
        Draw::Backdrop { .. } => 0,
        Draw::Grid { .. } => 1 + GRID,
        Draw::Sprites { .. } => 1 + QUADS,
        Draw::Mesh {
            cull,
            smooth,
            layered,
            ..
        } => 1 + mesh_program(layered, smooth, cull),
        Draw::Crowd(program, _) => 1 + program % COUNT,
        _ => 1 + COUNT,
    };
    // the groups by what they are, from the lowest that has a draw to the next
    let after = move |last: Option<usize>| {
        let left = draws.iter().map(group);
        left.filter(|g| last.is_none_or(|l| *g > l)).min()
    };
    let groups = std::iter::successors(after(None), move |g| after(Some(*g)));
    groups.flat_map(move |g| draws.iter().filter(move |d| group(d) == g))
}

impl<'d> PhotoMaps<'d> {
    fn new(gpu: Gpu<'d>, options: Photos) -> Result<Self, Diagnostic> {
        Ok(Self {
            gpu,
            options,
            compressed: options.compressed
                && (0..KINDS).all(|kind| desc(kind, 0, 1, true).is_supported(gpu)),
            samplers: samplers(gpu, options.anisotropy)?,
            arrays: each(|kind, _| empty(gpu, kind))?,
            list: Vec::new(),
            load: None,
            staging: UploadBuffer::new(gpu, SDL_GPUBufferUsageFlags(0), 1 << 16, "photos"),
            rows: Vec::new(),
        })
    }

    /// Takes over the photos of `store` after the pool was built from it. What is there already stays, unless its
    /// array needs another size.
    fn refresh(&mut self, store: &Textures, pool: &mut TexelPool) -> Result<(), Diagnostic> {
        let mut old = std::mem::take(&mut self.list);
        self.load = None;
        for r in self.rows.drain(..) {
            // staged and never recorded
            let lost = (r.kind, r.class, Some(r.at[0] / PLANES[r.kind]));
            let lost = |o: &&mut One| (o.kind, o.class, o.layer) == lost;
            old.iter_mut().filter(lost).for_each(|o| o.layer = None);
        }
        let mut counts = [[0; CLASSES]; KINDS];
        for (id, t) in store.as_slice().iter().enumerate() {
            let Some(kind) = t
                .photo
                .filter(|_| t.is_photo() && !pool.is_whole(id) && !store.is_anim(id))
            else {
                continue;
            };
            let class = (t.width / side(0)).ilog2() as usize;
            let mut one = One {
                id,
                width: t.width,
                changed: store.changed()[id],
                kind: kind as usize,
                class: class.min(CLASSES - 1),
                layer: None,
            };
            counts[one.kind][one.class] += 1;
            let same = |o: &&One| One { layer: None, ..**o } == one;
            one.layer = old.iter().find(same).and_then(|o| o.layer);
            self.list.push(one);
        }
        for (kind, counts) in counts.iter().enumerate() {
            for (class, &count) in counts.iter().enumerate() {
                let count = u32::min(count, MAX_LAYERS);
                let array = &mut self.arrays[kind][class];
                if array.layers.len() != count as usize {
                    // the old one goes before the new one comes
                    *array = empty(self.gpu, kind)?;
                    if count > 0 {
                        array.texture =
                            Texture::new(self.gpu, desc(kind, class, count, self.compressed))?;
                        array.layers.resize(count as usize, None);
                    }
                    let gone = |o: &&mut One| (o.kind, o.class) == (kind, class);
                    self.list
                        .iter_mut()
                        .filter(gone)
                        .for_each(|o| o.layer = None);
                }
                array.layers.fill(None);
            }
        }
        for (k, one) in self.list.iter().enumerate() {
            if let Some(layer) = one.layer {
                self.arrays[one.kind][one.class].layers[layer as usize] = Some(k);
                pool.place(one.id, place(one.kind, one.class, layer));
            }
        }
        Ok(())
    }

    /// Stages as much as a frame may bring up; true if photos have got a place in the table of `pool`.
    fn stage(&mut self, store: &Textures, pool: &mut TexelPool) -> Result<bool, Diagnostic> {
        if !self.rows.is_empty() {
            // prepared and never recorded: they still wait in the staging buffer
            return Ok(false);
        }
        let (arrays, list) = (&mut self.arrays, &mut self.list);
        self.load = self.load.or_else(|| next(arrays, list));
        if self.load.is_none() {
            return Ok(false);
        }
        // at least four rows of the widest
        let room = self.options.upload.max(1 << 16) as usize;
        self.staging.reserve(room as u64)?;
        let mut mapped = self.staging.map()?;
        let bytes = &mut mapped.bytes()[..room];
        let (mut used, mut placed) = (0, false);
        while let Some(load) = &mut self.load {
            let One {
                id, kind, class, ..
            } = list[load.photo];
            let whole = &store.as_slice()[id];
            let level = photo_levels(whole, side(class) >> load.level).next();
            let level = level.unwrap_or(whole);
            let width = level.width;
            // bytes of four rows, one of blocks
            let row = match (self.compressed, kind == Photo::Color as usize) {
                (true, _) => 4 * width,
                (false, true) => 16 * width,
                (false, false) => 8 * width,
            };
            let rows = ((room - used) / row).min((width - load.row) / 4);
            if rows == 0 {
                break;
            }
            let out = &mut bytes[used..][..rows * row];
            if self.compressed {
                let first = (load.plane as usize * width + load.row) / 4 * (width / 4);
                let blocks = &level.blocks[first..][..rows * width / 4];
                out.copy_from_slice(blocks.as_flattened());
            } else {
                let texels = &level.texels[load.row * width..][..4 * rows * width];
                if kind == Photo::Color as usize {
                    out.copy_from_slice(texels.as_flattened());
                } else {
                    let first = 2 * load.plane as usize;
                    let two = out.as_chunks_mut::<2>().0.iter_mut();
                    two.zip(texels)
                        .for_each(|(o, t)| *o = [t[first], t[first + 1]]);
                }
            }
            let rows = 4 * rows;
            self.rows.push(Rows {
                kind,
                class,
                at: [PLANES[kind] * load.layer + load.plane, load.level],
                offset: used as u32,
                region: TextureRegion {
                    x: 0,
                    y: load.row as u32,
                    width: width as u32,
                    height: rows as u32,
                },
            });
            used = (used + out.len()).next_multiple_of(ALIGN).min(room);
            load.row += rows;
            if load.row == width {
                load.row = 0;
                load.level += 1;
            }
            if load.level == levels(class) {
                load.level = 0;
                load.plane += 1;
            }
            if load.plane == PLANES[kind] {
                list[load.photo].layer = Some(load.layer);
                pool.place(id, place(kind, class, load.layer));
                placed = true;
                self.load = next(arrays, list);
            }
        }
        Ok(placed)
    }

    /// Records what the last prepare staged.
    pub(super) fn upload(&mut self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        for r in self.rows.drain(..) {
            let into = self.arrays[r.kind][r.class].texture.texture_ref();
            copy.upload_to_level_region(&self.staging, r.offset, into, r.at, r.region, false)?;
        }
        Ok(())
    }

    /// The arrays as the programs bind them; the sampler of the second clamps.
    pub(super) fn bindings(&self) -> [SamplerBinding<'_>; KINDS * CLASSES] {
        std::array::from_fn(|k| {
            let array = &self.arrays[k / CLASSES][k % CLASSES];
            let sampler = self.samplers[usize::from(k == 1)].sampler_ref();
            SamplerBinding::new(array.texture.texture_ref(), sampler)
        })
    }

    /// Whether there are any.
    pub(super) fn any(&self) -> bool {
        !self.list.is_empty()
    }

    /// The texels a side of texture `id`, if it lies in the arrays or will.
    pub(super) fn width(&self, id: usize) -> Option<usize> {
        self.list.iter().find(|o| o.id == id).map(|o| o.width)
    }

    /// Photos that are not there yet.
    fn waiting(&self) -> u32 {
        self.list.iter().filter(|o| o.layer.is_none()).count() as u32
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        for array in self.arrays.iter().flatten() {
            held.texture("photos", &array.texture);
        }
        held.upload(&self.staging);
    }
}

impl<'d> Renderer3d<'d> {
    /// Brings the pool up to the frame's textures, and the photos into their arrays. After it the frame reads photos
    /// from there if [`photos`](Self::photos) is something.
    pub(super) fn prepare_textures(&mut self, frame: &Frame3d<'_>) -> Result<(), Diagnostic> {
        let store = &frame.scene.textures;
        let options = frame.options.photos;
        if self.pool.leave_photos(options.is_some()) {
            // it never shrinks by itself
            self.texels = Buffer::new(self.gpu, "texel pool");
        }
        let anew = self.pool.refresh(store);
        if anew {
            self.texels
                .write(bytemuck::cast_slice(self.pool.texels()))?;
            self.pool_pending = true;
            self.pictures.retain(&self.pool);
        }
        let mut placed = anew;
        match options {
            None => self.photos = None,
            Some(options) => {
                if self.photos.is_none() {
                    self.photos = Some(Box::new(PhotoMaps::new(self.gpu, options)?));
                }
                let photos = self.photos.as_mut().expect("just made");
                if photos.options.anisotropy != options.anisotropy {
                    photos.samplers = samplers(self.gpu, options.anisotropy)?;
                }
                photos.options = options;
                if anew {
                    photos.refresh(store, &mut self.pool)?;
                }
                placed |= photos.stage(store, &mut self.pool)?;
                self.stats.photos_waiting = photos.waiting();
            }
        }
        if placed {
            self.infos.write(bytemuck::cast_slice(self.pool.infos()))?;
            self.infos_pending = true;
        }
        Ok(())
    }
}
