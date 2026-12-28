//! Mist that shows the light in it (`Mist` of `look.rs`) and the scene's banks of fog, laid over
//! the opaque picture after the ambient occlusion and before the transparent draws.
//!
//! `scene3d_mist.frag` walks the rays of one pixel in 4 x 4 through the frame's shadow maps into
//! a map a quarter as wide and high as the target; `scene3d_mist_lay.frag` spreads that over the
//! picture along the edges of the depth buffer. With banks it is `scene3d_fogs.frag` that walks
//! and `scene3d_smooth_lay.frag` that spreads.
use super::*;

use crate::look::{fog_uniform, mist_uniform};

/// Pixels a side of a texel of the map (`kCoarse` of `scene3d_mist.hlsli`).
const COARSE: u32 = 4;

impl<'d> Renderer3d<'d> {
    /// The mist of the frame: its uniform (`None` = off), the map for a target of `w` x `h` and
    /// the pipelines. After the frame's view uniform and scene format are set.
    pub(super) fn prepare_mist(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        self.fogs = None;
        let mist = o.mist.as_ref().filter(|_| o.lighting);
        self.mist = mist.and_then(|m| mist_uniform(m, &self.view, frame.time));
        if o.lighting
            && o.inspect.is_none()
            && !self.probing
            && let Some((mist, fogs)) =
                fog_uniform(&frame.scene.fogs, o.mist.as_ref(), &self.view, frame.time)
        {
            self.mist = Some(mist);
            self.fogs = Some(fogs);
        }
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
        let (walk, lay, _) = self.mist_programs();
        self.pipelines
            .get(&mut self.shaders, walk, PICTURE_FORMAT)?;
        self.pipelines
            .get(&mut self.shaders, lay, self.scene_format)?;
        Ok(())
    }

    /// The programs that walk and spread, and how many uniforms the first has.
    pub(super) fn mist_programs(&self) -> (ProgramIndex, ProgramIndex, usize) {
        if self.fogs.is_some() {
            (FOGS, SMOOTH_LAY, 4)
        } else {
            (MIST, MIST_LAY, 3)
        }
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
        let none = [];
        let fogs = self.fogs.as_ref().map_or(&none[..], |f| &f[..]);
        let uniforms: [&[u8]; 4] = [
            bytemuck::cast_slice(&uniform[..]),
            bytemuck::cast_slice(&self.light[..]),
            bytemuck::cast_slice(&self.look[..]),
            bytemuck::cast_slice(fogs),
        ];
        let (program, spread, count) = self.mist_programs();
        let masks = [self.infos.buffer()?, self.texels.buffer()?];
        let walk = StageBindings {
            samplers: &read[..1],
            storage_textures: shadows,
            storage_buffers: if self.rich > 0 { &masks } else { &[] },
            uniforms: &uniforms[..count],
        };
        self.cover(cmd, program + self.rich, map, Load::DontCare, walk)?;
        let lay = StageBindings {
            samplers: &read,
            uniforms: &uniforms[..1],
            ..Default::default()
        };
        self.cover(cmd, spread, picture, Load::Load, lay)
    }
}
