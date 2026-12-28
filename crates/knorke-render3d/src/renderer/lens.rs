//! The lens: [`Exposure`], [`Focus`] and [`Film`] of `look.rs`, a pass of the chain in `after.rs`.
//! After the transparent draws `scene3d_meter.frag` measures how bright the picture is into one
//! pixel that keeps what it held before, `scene3d_near.frag` spreads what is before the thing in
//! focus in a map of half the size, and `scene3d_lens.frag` draws the picture blurred and exposed, through a colour
//! table ([`Lut`]) if there is one.
//!
//! [`Exposure`]: crate::Exposure
//! [`Focus`]: crate::Focus
//! [`Film`]: crate::Film
use super::*;

use crate::Lut;
use crate::look::lens_uniform;

impl<'d> Renderer3d<'d> {
    /// Draws from the next `prepare` on every picture through `lut`, at the end of the lens and so
    /// before palette and outlines; `None` = as it is. The pictures of the probe and of
    /// `Options3d::inspect` do not take it.
    pub fn set_lut(&mut self, lut: Option<&Lut>) -> Result<(), Diagnostic> {
        let Some(lut) = lut else {
            self.lut = None;
            return Ok(());
        };
        let gpu = self.gpu;
        let buffer = self
            .lut
            .get_or_insert_with(|| Buffer::new(gpu, "colour table"));
        self.lut_pending = true;
        buffer.write(bytemuck::cast_slice(lut.rows()))
    }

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
        if self.lut.is_some() {
            self.lens[4][1] = 1.0;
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
            self.shown_depth()?,
            self.nearest(meter),
            self.linear(near),
            self.linear(flare),
        ];
        let uniforms: [&[u8]; 1] = [bytemuck::cast_slice(&self.lens[..])];
        // without a table any buffer does
        let table = [self.lut.as_ref().unwrap_or(&self.srgb).buffer()?];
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
        let lens = StageBindings {
            storage_buffers: &table,
            ..fragment(&read)
        };
        self.cover(cmd, LENS, into, Load::DontCare, lens)
    }
}
