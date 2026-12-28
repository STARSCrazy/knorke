//! What bright light does inside the lens ([`Flare`] of `look.rs`), drawn at a quarter of the size
//! before the lens lays it over the picture: `scene3d_flare_bright.frag` takes the light above the
//! threshold, `scene3d_flare_spread.frag` blurs it row by row and then column by column, and
//! `scene3d_flare_glass.frag` makes glow, ghosts, ring and dirt of that.
use super::*;

use crate::look::flare_uniform;

impl<'d> Renderer3d<'d> {
    /// The flare for a picture of `w` x `h`: its uniform, maps and pipelines.
    pub(super) fn prepare_flare(
        &mut self,
        flare: &Flare,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        self.flare = flare_uniform(flare, (w, h));
        let quarter = (w.div_ceil(4), h.div_ceil(4));
        for map in &mut self.flare_maps {
            let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
            cover::fit(map, self.gpu, quarter, PICTURE_FORMAT, read)?;
        }
        for program in [FLARE_BRIGHT, FLARE_SPREAD, FLARE_GLASS] {
            self.pipelines
                .get(&mut self.shaders, program, PICTURE_FORMAT)?;
        }
        Ok(())
    }

    /// Records the passes over `picture` and returns the map with the flare.
    pub(super) fn record_flare(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
    ) -> Result<TextureRef<'_>, Diagnostic> {
        let map = |k: usize| map_ref(&self.flare_maps[k], "the flare");
        let (a, b) = (map(0)?, map(1)?);
        // the spread's direction is the row the other two do not read
        let along = |x: f32, y: f32| [self.flare[0], self.flare[1], [x, y, 0.0, 0.0]];
        for (program, from, into, uniform) in [
            (FLARE_BRIGHT, picture, a, along(0.0, 0.0)),
            (FLARE_SPREAD, a, b, along(1.0, 0.0)),
            (FLARE_SPREAD, b, a, along(0.0, 1.0)),
            (FLARE_GLASS, a, b, along(0.0, 0.0)),
        ] {
            let fragment = StageBindings {
                samplers: &[self.linear(from)],
                uniforms: &[bytemuck::cast_slice(&uniform)],
                ..Default::default()
            };
            self.cover(cmd, program, into, Load::DontCare, fragment)?;
        }
        Ok(b)
    }
}
