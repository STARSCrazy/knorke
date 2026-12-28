//! Photos (`Texture::as_photo`) as hardware textures (Unreal: Anisotropic): arrays of layers with all their levels, one
//! array per kind and size, read by `scene3d_photo.hlsli`.
//!
//! The pool keeps the levels up to [`TAIL`] of each. That is what everything reads that knows no hardware textures, and
//! what a surface shows until its photo is up. The table of textures says where in the arrays a photo lies.
//!
//! If not all fit into the host's budget (Unreal: Texture Streaming), a photo lies in the smallest array that is as
//! fine as the picture needs it (`need.rs`), coarser ones first. A layer goes from the photo that misses it least to
//! one that needs it more. The arrays themselves are made with the scene and stay.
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
    /// Bytes on the GPU the photos may take, beside their levels up to 256 texels that lie with the other textures.
    /// Within them each is as fine as the picture needs it, by its size and distance on meshes and crowds; what only
    /// grids or sprites show, or nothing at the moment, takes what those leave.
    pub budget: u64,
    /// Bytes a frame brings to the GPU at most. Until a photo is there it shows its level of 256 texels.
    pub upload: u32,
}

impl Default for Photos {
    fn default() -> Self {
        Self {
            anisotropy: 8.0,
            compressed: true,
            budget: 512 << 20,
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

#[derive(Clone, Copy, Debug)]
struct One {
    id: usize,
    width: usize,
    changed: Revision,
    kind: usize,
    /// Of the array that is as fine as it is.
    class: usize,
    /// Per array its layer, once it is there.
    layers: [Option<u32>; CLASSES],
    /// Texels a side the picture needs.
    need: f32,
    /// How much it counts against others.
    rank: f32,
}

impl One {
    /// The array it is read from.
    fn shown(&self) -> Option<usize> {
        (0..CLASSES).rev().find(|k| self.layers[*k].is_some())
    }

    /// The array the picture needs it in; `None` = the pool will do.
    fn goal(&self) -> Option<usize> {
        let fine = |k: &usize| side(*k) as f32 >= self.need;
        (self.need > TAIL as f32).then(|| (0..self.class).find(fine).unwrap_or(self.class))
    }

    /// How much it misses its layer in array `class` once that is gone.
    fn misses(&self, class: usize) -> f32 {
        let mut rest = *self;
        rest.layers[class] = None;
        let rest = rest.shown();
        let spare = rest > Some(class) || rest >= self.goal();
        if spare { 0.0 } else { self.rank }
    }

    /// What the table of textures says of it (`IsPhoto` in scene3d_photo.hlsli).
    fn place(&self) -> u32 {
        let layer = self.shown().and_then(|k| Some((k as u32, self.layers[k]?)));
        layer.map_or(0, |(class, layer)| {
            1 << 14 | (self.kind as u32) << 12 | class << 10 | layer
        })
    }
}

/// A photo on its way: the next row of the next level of the next plane ([`PLANES`]).
#[derive(Clone, Copy, Debug)]
struct Load {
    photo: usize,
    class: usize,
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
    /// There is room for every one as fine as it is.
    all: bool,
    runs: need::Runs,
    /// By texture id what `runs` says.
    needs: Vec<f32>,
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

/// How many layers each array gets for `photos` of its kind and size, `bytes` a layer, and whether that is one for
/// each. If not, a photo may lie in every array up to its size: the coarsest gets what it wants, and each finer one an
/// equal share of what the ones before it left.
fn plan(
    photos: &[[u32; CLASSES]; KINDS],
    bytes: &[[u64; CLASSES]; KINDS],
    budget: u64,
) -> ([[u32; CLASSES]; KINDS], bool) {
    let cost = |layers: &[[u32; CLASSES]; KINDS], class: usize| -> u64 {
        let kinds = layers.iter().zip(bytes);
        kinds.map(|(l, b)| u64::from(l[class]) * b[class]).sum()
    };
    if (0..CLASSES).map(|k| cost(photos, k)).sum::<u64>() <= budget {
        return (photos.map(|k| k.map(|n| n.min(MAX_LAYERS))), true);
    }
    let want = photos.map(|k| std::array::from_fn(|c| k[c..].iter().sum::<u32>().min(MAX_LAYERS)));
    let last = (0..CLASSES)
        .rev()
        .find(|c| cost(&want, *c) > 0)
        .unwrap_or(0);
    let mut layers = [[0; CLASSES]; KINDS];
    let mut left = budget;
    // what the finest leave goes to the others in a second round
    for (class, share) in (0..=last)
        .map(|c| (c, if c == 0 { 1 } else { last - c + 1 }))
        .chain((0..=last).map(|c| (c, 1)))
    {
        let room = left / share as u64;
        let missing: [[u32; CLASSES]; KINDS] =
            std::array::from_fn(|k| std::array::from_fn(|c| want[k][c] - layers[k][c]));
        let all = cost(&missing, class).max(1);
        for kind in 0..KINDS {
            let part = u64::from(missing[kind][class]) * room.min(all) / all;
            layers[kind][class] += part as u32;
            left -= part * bytes[kind][class];
        }
    }
    (layers, false)
}

/// Takes a layer for the photo that needs a finer copy most, if one is free or missed less: the coarsest copy first,
/// then the one it needs, or the finest there is room for. With `all` there is room for the one it needs.
fn next(
    arrays: &mut [[Array<'_>; CLASSES]; KINDS],
    list: &mut [One],
    all: bool,
    pool: &mut TexelPool,
) -> Option<Load> {
    // per array the layer that is missed least; a free one not at all
    let spare = arrays.each_ref().map(|kind| {
        let mut class = 0..;
        kind.each_ref().map(|array| {
            let class = class.next()?;
            let missed = |l: &Option<usize>| l.map_or(-1.0, |p| list[p].misses(class));
            let layers = array.layers.iter().map(missed).enumerate();
            layers.min_by(|a, b| a.1.total_cmp(&b.1))
        })
    });
    let wants = list.iter().enumerate().filter_map(|(photo, one)| {
        let (goal, shown) = (one.goal()?, one.shown());
        let finest = if shown.is_none() && !all { 0 } else { goal };
        // a little more than the other, or they would take turns
        let gets = |k: &usize| {
            let room = spare[one.kind][*k];
            Some(*k) > shown && room.is_some_and(|(_, missed)| 1.25 * missed < one.rank)
        };
        let class = (0..=finest).rev().find(gets)?;
        let urgent = one.rank * shown.map_or(1e6, |k| 1.0 / side(k) as f32);
        Some((urgent, photo, class))
    });
    let (_, photo, class) = wants.max_by(|a, b| a.0.total_cmp(&b.0))?;
    let kind = list[photo].kind;
    let (layer, _) = spare[kind][class]?;
    if let Some(old) = arrays[kind][class].layers[layer].replace(photo) {
        list[old].layers[class] = None;
        pool.place(list[old].id, list[old].place());
    }
    Some(Load {
        photo,
        class,
        layer: layer as u32,
        plane: 0,
        level: 0,
        row: 0,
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
            all: true,
            runs: need::Runs::default(),
            needs: Vec::new(),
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
            let layer = r.at[0] / PLANES[r.kind];
            let lost = |o: &&mut One| (o.kind, o.layers[r.class]) == (r.kind, Some(layer));
            let lost = old.iter_mut().filter(lost);
            lost.for_each(|o| o.layers[r.class] = None);
        }
        let mut counts = [[0; CLASSES]; KINDS];
        self.needs.clear();
        self.needs.resize(store.len(), 0.0);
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
                layers: [None; CLASSES],
                need: t.width as f32,
                rank: 1.0,
            };
            counts[one.kind][one.class] += 1;
            let key = |o: &One| (o.id, o.width, o.changed, o.kind);
            if let Some(o) = old.iter().find(|o| key(o) == key(&one)) {
                (one.layers, one.need, one.rank) = (o.layers, o.need, o.rank);
            }
            self.list.push(one);
        }
        let bytes = std::array::from_fn(|kind| {
            std::array::from_fn(|class| desc(kind, class, 1, self.compressed).bytes())
        });
        let (layers, all) = plan(&counts, &bytes, self.options.budget);
        self.all = all;
        if all {
            for one in &mut self.list {
                one.need = one.width as f32;
            }
        }
        for (kind, layers) in layers.iter().enumerate() {
            for (class, &count) in layers.iter().enumerate() {
                let array = &mut self.arrays[kind][class];
                if array.layers.len() != count as usize {
                    // the old one goes before the new one comes
                    *array = empty(self.gpu, kind)?;
                    if count > 0 {
                        array.texture =
                            Texture::new(self.gpu, desc(kind, class, count, self.compressed))?;
                        array.layers.resize(count as usize, None);
                    }
                    let gone = self.list.iter_mut().filter(|o| o.kind == kind);
                    gone.for_each(|o| o.layers[class] = None);
                }
                array.layers.fill(None);
            }
        }
        for (k, one) in self.list.iter().enumerate() {
            for (class, layer) in one.layers.iter().enumerate() {
                if let Some(layer) = layer {
                    self.arrays[one.kind][class].layers[*layer as usize] = Some(k);
                }
            }
            pool.place(one.id, one.place());
        }
        Ok(())
    }

    /// Finds out what the picture needs, if not all fit.
    fn ask(&mut self, frame: &Frame3d<'_>, crowds: &HandleMap<Crowd, GpuCrowd<'_>>) {
        if self.all {
            return;
        }
        self.runs.needs(frame, crowds, &mut self.needs);
        let o = &frame.options;
        for one in &mut self.list {
            let need = self.needs[one.id];
            (one.need, one.rank) = if need > 0.0 && o.texture_lod {
                let need = need * (-o.lod_bias).exp2();
                (need, need)
            } else {
                (one.width as f32, need.max(1.0))
            };
        }
    }

    /// Stages as much as a frame may bring up; true if photos have got a place in the table of `pool`.
    fn stage(&mut self, store: &Textures, pool: &mut TexelPool) -> Result<bool, Diagnostic> {
        if !self.rows.is_empty() {
            // prepared and never recorded: they still wait in the staging buffer
            return Ok(false);
        }
        let (arrays, list, all) = (&mut self.arrays, &mut self.list, self.all);
        // a new one may have taken the layer of another
        let mut placed = self.load.is_none();
        self.load = self.load.or_else(|| next(arrays, list, all, pool));
        if self.load.is_none() {
            return Ok(false);
        }
        // at least four rows of the widest
        let room = self.options.upload.max(1 << 16) as usize;
        self.staging.reserve(room as u64)?;
        let mut mapped = self.staging.map()?;
        let bytes = &mut mapped.bytes()[..room];
        let mut used = 0;
        while let Some(load) = &mut self.load {
            let (One { id, kind, .. }, class) = (list[load.photo], load.class);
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
                list[load.photo].layers[class] = Some(load.layer);
                pool.place(id, list[load.photo].place());
                placed = true;
                self.load = next(arrays, list, all, pool);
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

    /// Photos that show less than the picture needs.
    fn waiting(&self) -> u32 {
        self.list.iter().filter(|o| o.shown() < o.goal()).count() as u32
    }

    /// Bytes staged by the last prepare.
    fn staged(&self) -> u32 {
        let size = |r: &Rows| {
            let format = FORMATS[r.kind][usize::from(self.compressed)];
            let part = TextureDesc::new(
                r.region.width,
                r.region.height,
                format,
                SDL_GPU_TEXTUREUSAGE_SAMPLER,
            );
            part.bytes() as u32
        };
        self.rows.iter().map(size).sum()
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
        let arrays = |o: &Photos| (o.compressed, o.budget);
        if (self.photos.as_ref())
            .is_some_and(|p| options.is_none_or(|o| arrays(&o) != arrays(&p.options)))
        {
            self.photos = None;
        }
        match options {
            None => (),
            Some(options) => {
                if self.photos.is_none() {
                    self.photos = Some(Box::new(PhotoMaps::new(self.gpu, options)?));
                    placed = true;
                }
                let photos = self.photos.as_mut().expect("just made");
                if photos.options.anisotropy != options.anisotropy {
                    photos.samplers = samplers(self.gpu, options.anisotropy)?;
                }
                photos.options = options;
                if placed {
                    photos.refresh(store, &mut self.pool)?;
                }
                if !self.probing {
                    photos.ask(frame, &self.crowds);
                }
                placed |= photos.stage(store, &mut self.pool)?;
                self.stats.photos_waiting = photos.waiting();
                self.stats.photo_bytes = photos.staged();
            }
        }
        if placed {
            self.infos.write(bytemuck::cast_slice(self.pool.infos()))?;
            self.infos_pending = true;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_shared_from_coarse_to_fine() {
        // blocks of colour and normals: 512 -> 1, 1024 -> 4, ... units
        let bytes = [[1, 4, 16, 64]; KINDS];
        let spent = |layers: &[[u32; CLASSES]; KINDS]| -> u64 {
            let each = layers.iter().flat_map(|k| k.iter().zip([1, 4, 16, 64]));
            each.map(|(n, b)| u64::from(*n) * b).sum()
        };
        let photos = [[2, 10, 4, 0], [0, 10, 0, 0], [0; 4]];
        assert_eq!(plan(&photos, &bytes, 146), (photos, true));
        for budget in 0..146 {
            let (layers, all) = plan(&photos, &bytes, budget);
            assert!(!all && spent(&layers) <= budget, "{budget}: {layers:?}");
            // enough for each photo to be there at all
            assert!(budget < 26 || layers[0][0] + layers[1][0] == 26);
        }
        let (layers, _) = plan(&photos, &bytes, 100);
        assert_eq!(layers, [[16, 6, 2, 0], [10, 4, 0, 0], [0; 4]]);
    }

    #[test]
    fn a_layer_is_missed_by_who_needs_it() {
        let one = |layers: [Option<u32>; CLASSES], need: f32| One {
            id: 0,
            width: 2048,
            changed: Revision::default(),
            kind: 0,
            class: 2,
            layers,
            need,
            rank: need,
        };
        let goal = |need| one([None; CLASSES], need).goal();
        assert_eq!(
            [200.0, 300.0, 512.0, 600.0, 9000.0].map(goal),
            [None, Some(0), Some(0), Some(1), Some(2)]
        );
        let both = [Some(3), Some(5), None, None];
        assert_eq!(one(both, 900.0).misses(1), 900.0);
        assert_eq!(one(both, 900.0).misses(0), 0.0, "the finer one is shown");
        assert_eq!(one(both, 400.0).misses(1), 0.0, "the coarser one will do");
        assert_eq!(one([None, Some(5), None, None], 400.0).misses(1), 400.0);
        assert_eq!(one(both, 900.0).place(), 1 << 14 | 1 << 10 | 5);
    }
}
