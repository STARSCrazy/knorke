//! The lens: [`Exposure`], [`Focus`] and [`Film`] of `look.rs`, a pass of the chain in `after.rs`.
//! After the transparent draws `scene3d_meter.frag` measures how bright the picture is into one
//! pixel that keeps what it held before, `scene3d_near.frag` spreads what is before the thing in
//! focus in a map of half the size, and `scene3d_lens.frag` draws the picture blurred and exposed.
//!
//! [`Exposure`]: crate::Exposure
//! [`Focus`]: crate::Focus
//! [`Film`]: crate::Film
use super::*;

use crate::look::lens_uniform;

impl<'d> Renderer3d<'d> {
    /// The lens of a frame of `w` x `h`: its uniform, the meter and its pipeline.
    pub(super) fn prepare_lens(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        // one pixel: the logarithm of the brightness the eye has got used to
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        cover::fit(&mut self.meter, self.gpu, (1, 1), PICTURE_FORMAT, read)?;
        let since = self.metered.map(|t| (frame.time - t) as f32);
        // no picture before, or one from later: nothing to get used to
        let since = since.filter(|t| *t >= 0.0);
        self.meter_fresh = since.is_none();
        self.metered = o.exposure.map(|_| frame.time);
        let near = self.view[4][3];
        let film = o.film.map(|f| (f, frame.time));
        let (exposure, focus) = (o.exposure.as_ref(), o.focus.as_ref());
        self.lens = lens_uniform(exposure, focus, near, (w, h), since, film);
        self.pipelines
            .get(&mut self.shaders, METER, PICTURE_FORMAT)?;
        if self.spreads_near() {
            let half = (w.div_ceil(2), h.div_ceil(2));
            cover::fit(&mut self.near_map, self.gpu, half, PICTURE_FORMAT, read)?;
            self.pipelines
                .get(&mut self.shaders, NEAR, PICTURE_FORMAT)?;
        }
        if let Some(flare) = &o.flare {
            self.prepare_flare(flare, w, h)?;
            self.lens[4][0] = 1.0;
        }
        Ok(())
    }

    fn spreads_near(&self) -> bool {
        self.lens[0][2] > 0.0 && self.lens[0][3] > 0.0
    }

    /// Records the passes: `picture` through the lens into `into`.
    pub(super) fn record_lens(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        into: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let meter = map_ref(&self.meter, "the meter")?;
        // without a near side any texture does, and without a flare
        let near = if self.spreads_near() {
            map_ref(&self.near_map, "the near map")?
        } else {
            meter
        };
        let flare = if self.lens[4][0] != 0.0 {
            self.record_flare(cmd, picture)?
        } else {
            meter
        };
        let read = [
            self.linear(picture),
            self.depth_read()?,
            self.nearest(meter),
            self.linear(near),
            self.linear(flare),
        ];
        let uniforms: [&[u8]; 1] = [bytemuck::cast_slice(&self.lens[..])];
        let fragment = |samplers| StageBindings {
            samplers,
            uniforms: &uniforms,
            ..Default::default()
        };
        // the meter only where the exposure asks
        if self.lens[2][3] != 0.0 {
            let load = if self.meter_fresh {
                Load::Clear([0.0; 4])
            } else {
                Load::Load
            };
            self.cover(cmd, METER, meter, load, fragment(&read[..1]))?;
        }
        if self.spreads_near() {
            self.cover(cmd, NEAR, near, Load::DontCare, fragment(&read[..2]))?;
        }
        self.cover(cmd, LENS, into, Load::DontCare, fragment(&read))
    }
}
