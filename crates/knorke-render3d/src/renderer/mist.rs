//! Mist that shows the light in it (`Mist` of `look.rs`), laid over the opaque picture after the
//! ambient occlusion and before the transparent draws.
//!
//! `scene3d_mist.frag` walks the rays of one pixel in 4 x 4 through the frame's shadow maps into
//! a map a quarter as wide and high as the target; `scene3d_mist_lay.frag` spreads that over the
//! picture along the edges of the depth buffer.
use super::*;

use crate::look::mist_uniform;

/// Pixels a side of a texel of the map (`kCoarse` of `scene3d_mist.hlsli`).
const COARSE: u32 = 4;

impl<'d> Renderer3d<'d> {
    /// The mist of the frame: its uniform (`None` = off), the map for a target of `w` x `h` and
    /// the pipelines. After the frame's view uniform and scene format are set.
    pub(super) fn prepare_mist(
        &mut self,
        options: &Options3d,
        time: f64,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let mist = options.mist.as_ref().filter(|_| options.lighting);
        self.mist = mist.and_then(|m| mist_uniform(m, &self.view, time));
        if self.mist.is_none() {
            return Ok(());
        }
        cover::fit(
            &mut self.mist_map,
            self.gpu,
            (w.div_ceil(COARSE), h.div_ceil(COARSE)),
            PICTURE_FORMAT,
            SDL_GPU_TEXTUREUSAGE_SAMPLER,
        )?;
        self.pipelines
            .get(&mut self.shaders, MIST, PICTURE_FORMAT)?;
        self.pipelines
            .get(&mut self.shaders, MIST_LAY, self.scene_format)?;
        Ok(())
    }

    /// Records both passes; `picture` is the target the opaque draws went into, `shadows` the
    /// sun's map and the lamps'.
    pub(super) fn record_mist(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        shadows: &[TextureRef<'_>],
        uniform: &MistUniform,
    ) -> Result<(), Diagnostic> {
        let map = map_ref(&self.mist_map, "the mist")?;
        let read = [self.depth_read()?, self.nearest(map)];
        let uniforms: [&[u8]; 3] = [
            bytemuck::cast_slice(&uniform[..]),
            bytemuck::cast_slice(&self.light[..]),
            bytemuck::cast_slice(&self.look[..]),
        ];
        let masks = [self.infos.buffer()?, self.texels.buffer()?];
        let walk = StageBindings {
            samplers: &read[..1],
            storage_textures: shadows,
            storage_buffers: if self.lamps > 0 { &masks } else { &[] },
            uniforms: &uniforms,
        };
        self.cover(cmd, MIST + self.lamps, map, Load::DontCare, walk)?;
        let lay = StageBindings {
            samplers: &read,
            uniforms: &uniforms[..1],
            ..Default::default()
        };
        self.cover(cmd, MIST_LAY, picture, Load::Load, lay)
    }
}
