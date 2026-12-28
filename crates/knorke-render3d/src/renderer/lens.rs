//! The lens: [`Exposure`], [`Focus`] and [`Film`] of `look.rs`. With any the scene draws into a picture of
//! the renderer's own (so with [`Options3d::reflections`], which keep it for the next frame); after the transparent draws `scene3d_meter.frag` measures how bright it is
//! into one pixel that keeps what it held before, and `scene3d_lens.frag` draws it blurred and
//! exposed into the target, or into the picture of the look pass.
//!
//! [`Exposure`]: crate::Exposure
//! [`Focus`]: crate::Focus
//! [`Film`]: crate::Film
use super::*;

use crate::look::{LensUniform, lens_uniform};

#[derive(Debug)]
pub(super) struct LensMaps<'d> {
    picture: Texture<'d>,
    /// One pixel: the logarithm of the brightness the eye has got used to.
    meter: Texture<'d>,
}

impl LensMaps<'_> {
    pub(super) fn picture(&self) -> TextureRef<'_> {
        self.picture.texture_ref()
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("picture before the lens", &self.picture);
        held.texture("exposure", &self.meter);
    }
}

impl<'d> Renderer3d<'d> {
    /// The lens of a frame of `w` x `h`: its uniform (`None` = off), maps and pipelines. After
    /// the look pass has set the scene's format, which the lens takes over as its own target's.
    pub(super) fn prepare_lens(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        self.lens = None;
        if !o.lens() {
            return Ok(());
        }
        let format = std::mem::replace(&mut self.scene_format, PICTURE_FORMAT);
        let size = |m: &LensMaps<'_>| (m.picture.desc().width, m.picture.desc().height);
        if self.lens_maps.as_ref().map(size) != Some((w, h)) {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            let texture =
                |w, h| Texture::new(self.gpu, TextureDesc::new(w, h, PICTURE_FORMAT, usage));
            // the old picture goes before the new one comes
            self.lens_maps = None;
            self.metered = None;
            self.lens_maps = Some(LensMaps {
                picture: texture(w, h)?,
                meter: texture(1, 1)?,
            });
        }
        let since = self.metered.map(|t| (frame.time - t) as f32);
        // no picture before, or one from later: nothing to get used to
        let since = since.filter(|t| *t >= 0.0);
        self.meter_fresh = since.is_none();
        self.metered = o.exposure.map(|_| frame.time);
        let near = self.view[4][3];
        let film = o.film.map(|f| (f, frame.time));
        let (exposure, focus) = (o.exposure.as_ref(), o.focus.as_ref());
        let uniform = lens_uniform(exposure, focus, near, (w, h), since, film);
        self.lens = Some(uniform);
        self.pipelines
            .get(&mut self.shaders, METER, PICTURE_FORMAT)?;
        self.pipelines.get(&mut self.shaders, LENS, format)?;
        Ok(())
    }

    /// Records both passes; the finished picture goes into `target`.
    pub(super) fn record_lens(
        &self,
        cmd: &mut CommandBuffer<'d>,
        target: TextureRef<'_>,
        uniform: &LensUniform,
    ) -> Result<(), Diagnostic> {
        let maps = self
            .lens_maps
            .as_ref()
            .ok_or_else(|| not_prepared("the lens"))?;
        let meter = maps.meter.texture_ref();
        let read = [
            self.nearest(maps.picture()),
            self.depth_read()?,
            self.nearest(meter),
        ];
        let uniforms: [&[u8]; 1] = [bytemuck::cast_slice(&uniform[..])];
        let fragment = |samplers| StageBindings {
            samplers,
            uniforms: &uniforms,
            ..Default::default()
        };
        // the meter only where the exposure asks
        if uniform[2][3] != 0.0 {
            let load = if self.meter_fresh {
                Load::Clear([0.0; 4])
            } else {
                Load::Load
            };
            self.cover(cmd, METER, meter, load, fragment(&read[..1]))?;
        }
        self.cover(cmd, LENS, target, Load::DontCare, fragment(&read))
    }
}
