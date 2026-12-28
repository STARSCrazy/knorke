//! Pictures in textures ([`Renderer3d::draw_into_texture`]): `scene3d_picture.comp` makes the
//! texels of a picture and of the texture's levels in storage of its own, and `record` copies them
//! over the texture's in the pool, again after each upload of it.
use super::*;
use crate::pool::HEIGHT;
use knorke_gpu::{Compute64, ComputeInput, Filter, Storage};

/// `Levels` of scene3d_picture.comp.hlsl: first texel, width, height; more than any halved size
/// has.
type Levels = [[u32; 4]; 32];

#[derive(Debug, Default)]
pub(super) struct Pictures<'d> {
    kernel: Option<Compute64<'d>>,
    list: Vec<Picture<'d>>,
}

#[derive(Debug)]
struct Picture<'d> {
    texture: usize,
    levels: Levels,
    texels: Storage<'d>,
    /// Not in the pool yet.
    new: bool,
}

/// The same of a photo `width` texels a side.
fn photo_levels(width: usize) -> (Levels, u32) {
    let mut levels = Levels::default();
    let mut texels = 0;
    for (k, level) in (0..=width.ilog2()).zip(&mut levels) {
        let side = width as u32 >> k;
        *level = [texels, side, side, 0];
        texels += side * side;
    }
    (levels, texels)
}

/// The sizes of texture `id` and its levels in the pool, their texels back to back.
fn levels(pool: &TexelPool, id: usize) -> Option<(Levels, u32)> {
    let mut levels = Levels::default();
    let mut texels = 0;
    pool.infos().get(id).filter(|_| id < pool.textures())?;
    for (level, info) in levels.iter_mut().zip(pool.chain(id)) {
        *level = [texels, info[1], info[2] & HEIGHT, 0];
        texels += level[1] * level[2];
    }
    Some((levels, texels))
}

impl Pictures<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        let all = self.list.iter();
        all.for_each(|p| held.storage("picture in a texture", &p.texels));
    }

    /// Drops the pictures whose texture has got another size.
    pub(super) fn retain(&mut self, pool: &TexelPool) {
        self.list
            .retain(|p| levels(pool, p.texture).is_some_and(|(l, _)| l == p.levels));
    }

    /// Copies what is new, or `all`, over the texels of its texture in `into`.
    pub(super) fn copy(
        &mut self,
        copy: &mut knorke_gpu::CopyPass<'_>,
        pool: &TexelPool,
        into: BufferRef<'_>,
        all: bool,
    ) -> Result<(), Diagnostic> {
        for p in self.list.iter_mut().filter(|p| p.new || all) {
            // the pool holds the texture whole from the next prepare on
            if levels(pool, p.texture).is_none_or(|(l, _)| l != p.levels) {
                continue;
            }
            for (level, info) in p.levels.iter().zip(pool.chain(p.texture)) {
                let bytes = 4 * level[1] * level[2];
                copy.copy_buffer(p.texels.buffer(), 4 * level[0], into, 4 * info[0], bytes)?;
            }
            p.new = false;
        }
        Ok(())
    }
}

impl<'d> Renderer3d<'d> {
    /// Puts `source`, a picture in linear colour that can be sampled, into texture `id` of the
    /// scene of the last [`prepare`](Self::prepare): from the next [`record`](Self::record) on
    /// everything that shows the texture shows it, as a screen, a mirror or the view through a
    /// gate. The texture keeps its size and levels; each texel is the mean of what it covers,
    /// opaque, and no brighter than white.
    ///
    /// It stays until the next picture, whatever becomes of the scene's own texels, which the
    /// CPU renderer goes on to show; a texture that gets another size shows its own again. With
    /// all levels there is room for 4 million texels. A [photo](knorke_scene3d::Texture::as_photo)
    /// is an ordinary smooth texture from the first picture on, which it shows after the next `prepare`.
    pub fn draw_into_texture(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        id: i32,
        source: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let texture = id as usize; // a negative one is past the end
        let photo = self.photos.as_ref().and_then(|p| p.width(texture));
        let (levels, texels) = match photo {
            Some(width) => {
                self.pool.keep_whole(texture);
                photo_levels(width)
            }
            None => levels(&self.pool, texture).ok_or_else(|| not_prepared("the texture"))?,
        };
        let pictures = &mut self.pictures;
        if pictures.kernel.is_none() {
            pictures.kernel = Some(Compute64::new(&self.shaders, "scene3d_picture.comp")?);
        }
        let kernel = (pictures.kernel.as_ref()).ok_or_else(|| not_prepared("the picture"))?;
        let sampler = self.samplers.sampler(Filter::Linear);
        let run = |cmd: &mut CommandBuffer<'d>, into: &Storage<'d>| {
            kernel.run(
                cmd,
                ComputeInput::Sampled(source, sampler),
                into.buffer(),
                bytemuck::cast_slice(&levels),
                texels.div_ceil(64),
            )
        };
        if let Some(p) = pictures.list.iter_mut().find(|p| p.texture == texture) {
            run(cmd, &p.texels)?;
            p.new = true;
            return Ok(());
        }
        let bytes = texels.saturating_mul(4).next_multiple_of(16);
        let storage = Storage::computed(self.gpu, bytes)?;
        run(cmd, &storage)?;
        // only now: `copy` takes every one in the list for a picture
        pictures.list.push(Picture {
            texture,
            levels,
            texels: storage,
            new: true,
        });
        Ok(())
    }
}
