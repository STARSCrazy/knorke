//! Light taken away from the finished opaque picture where the surface programs, which do not
//! know its depth, gave too much of it: contact shadows (`Options3d::contact_shadows`) and
//! ambient occlusion on the light around alone (`AmbientOcclusion::ambient_only`).
//!
//! `scene3d_contact.frag` looks for what stands right before each pixel in the light, into a map
//! of the target's size; `scene3d_relight.frag` lights each pixel once more, before and after,
//! and multiplies the picture by what is left.
use super::*;
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;

use crate::look::OcclusionUniform;

/// Format of the contact map: how much of the sun and of the strongest lamp reaches the pixel.
const FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;

impl<'d> Renderer3d<'d> {
    /// The map for a target of `w` x `h` and the pipelines, if the frame takes light away
    /// (`self.relight`). After the frame's scene format is set.
    pub(super) fn prepare_relight(&mut self, w: u32, h: u32) -> Result<(), Diagnostic> {
        let Some(uniform) = &self.relight else {
            return Ok(());
        };
        if uniform[4][0] > 0.0 {
            cover::fit(
                &mut self.contact_map,
                self.gpu,
                (w, h),
                FORMAT,
                SDL_GPU_TEXTUREUSAGE_SAMPLER,
            )?;
            self.pipelines.get(&mut self.shaders, CONTACT, FORMAT)?;
        }
        for program in [RELIGHT, RELIGHT_FOG] {
            self.pipelines
                .get(&mut self.shaders, program, self.scene_format)?;
        }
        Ok(())
    }

    /// Records the passes over `picture`, the target the opaque draws went into; `sun` and `lamps`
    /// are their shadow maps, `probe` the probe's table or any buffer. The normals come
    /// from the opaque programs' second target.
    pub(super) fn record_relight(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        [sun, lamps]: [TextureRef<'_>; 2],
        probe: BufferRef<'_>,
        uniform: &OcclusionUniform,
    ) -> Result<(), Diagnostic> {
        // any texture does for a map the uniform turns off
        let depth = self.depth_read()?;
        let mut read = [depth, depth, depth];
        if uniform[1][1] > 0.0 {
            read[2] = self.nearest(map_ref(&self.ambient_map, "the occlusion map")?);
        }
        let surface = map_ref(&self.surface, "the surface target")?;
        let light: &[u8] = bytemuck::cast_slice(&self.light[..]);
        if uniform[4][0] > 0.0 {
            let map = map_ref(&self.contact_map, "the contact shadows")?;
            read[1] = self.nearest(map);
            let walk = StageBindings {
                samplers: &read[..1],
                storage_textures: &[surface],
                uniforms: &[bytemuck::cast_slice(&uniform[..]), light],
                ..Default::default()
            };
            self.cover(cmd, CONTACT, map, Load::DontCare, walk)?;
        }
        let lay = |cmd: &mut CommandBuffer<'d>, program, uniform: &OcclusionUniform| {
            let fragment = StageBindings {
                samplers: &read,
                storage_textures: &[sun, lamps, surface],
                storage_buffers: &[probe],
                uniforms: &[bytemuck::cast_slice(&uniform[..]), light],
            };
            self.cover(cmd, program, picture, Load::Load, fragment)
        };
        lay(cmd, RELIGHT, uniform)?;
        if uniform[2][3] == 0.0 {
            return Ok(());
        }
        // the multiplication took the fog's share of the colour with it
        let mut second = *uniform;
        second[4][3] = 1.0;
        lay(cmd, RELIGHT_FOG, &second)
    }
}
