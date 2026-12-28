//! Light that surfaces send on to others near them ([`Options3d::bounce`]): `scene3d_bounce.frag`
//! gathers it from the opaque picture into a map at a quarter of the size, on top of what the last
//! frame's map held at the same places; `relight.rs` lights the picture with it.
use super::*;

use crate::look::OcclusionUniform;

/// `kScale` of `scene3d_bounce.hlsli`.
const SCALE: u32 = 4;

#[derive(Debug)]
pub(super) struct Bounced<'d> {
    /// This frame's map and the last one's, in turn.
    maps: [Texture<'d>; 2],
    now: usize,
    /// The view of the last frame prepared.
    view: ViewUniform,
    /// `Gather` of the program: the view before it; reach, frame, 1 = there is a last map.
    uniform: ViewUniform,
}

impl Bounced<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        self.maps
            .iter()
            .for_each(|m| held.texture("bounced light", m));
    }

    pub(super) fn map(&self) -> TextureRef<'_> {
        self.maps[self.now].texture_ref()
    }
}

impl<'d> Renderer3d<'d> {
    /// The maps for a frame of `w` x `h` and the pipeline, or neither. After the frame's view
    /// uniform is set.
    pub(super) fn prepare_bounce(
        &mut self,
        o: &Options3d,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        /// The rays turn in a circle of so many frames.
        const TURNS: f32 = 64.0;
        let Some(b) = o.bounced() else {
            self.bounce = None;
            return Ok(());
        };
        let (w, h) = (w.div_ceil(SCALE), h.div_ceil(SCALE));
        self.pipelines
            .get(&mut self.shaders, BOUNCE, PICTURE_FORMAT)?;
        let view = self.view;
        if let Some(m) = &mut self.bounce
            && (m.maps[0].desc().width, m.maps[0].desc().height) == (w, h)
        {
            let frame = (m.uniform[5][1] + 1.0) % TURNS;
            m.now ^= 1;
            m.uniform = std::mem::replace(&mut m.view, view);
            m.uniform[5] = [b.reach, frame, 1.0, 0.0];
            return Ok(());
        }
        let usage = SDL_GPUTextureUsageFlags(
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
        );
        // the old ones go before the new ones come
        self.bounce = None;
        let map = || Texture::new(self.gpu, TextureDesc::new(w, h, PICTURE_FORMAT, usage));
        let mut uniform = view;
        uniform[5] = [b.reach, 0.0, 0.0, 0.0];
        self.bounce = Some(Bounced {
            maps: [map()?, map()?],
            now: 0,
            view,
            uniform,
        });
        Ok(())
    }

    /// Records the pass that gathers from `picture`, the opaque draws' target.
    pub(super) fn record_bounce(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        bounce: &Bounced<'d>,
        uniform: &OcclusionUniform,
    ) -> Result<(), Diagnostic> {
        let last = bounce.maps[bounce.now ^ 1].texture_ref();
        let fragment = StageBindings {
            samplers: &[
                self.depth_read()?,
                self.nearest(picture),
                self.nearest(last),
            ],
            storage_textures: &[map_ref(&self.surface, "the surface target")?],
            uniforms: &[
                bytemuck::cast_slice(&uniform[..]),
                bytemuck::cast_slice(&self.light[..]),
                bytemuck::cast_slice(&bounce.uniform[..]),
            ],
            ..Default::default()
        };
        self.cover(cmd, BOUNCE, bounce.map(), Load::DontCare, fragment)
    }
}
