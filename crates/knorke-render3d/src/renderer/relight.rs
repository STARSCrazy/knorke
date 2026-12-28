//! The light of the finished opaque picture corrected where the surface programs, which do not
//! know its depth, gave too much or too little of it: contact shadows (`Options3d::contact_shadows`),
//! ambient occlusion on the light around alone (`AmbientOcclusion::ambient_only`), the shadows of
//! the scene's capsules (`Scene3d::capsules`) and the light other surfaces send on (`bounce.rs`).
//!
//! `scene3d_contact.frag` looks for what stands right before each pixel in the light, into a map
//! of the target's size; `scene3d_relight.frag` lights each pixel once more, before and after,
//! and multiplies the picture by what is left.
use super::*;
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;

use crate::look::{OcclusionUniform, relight_uniform};

/// Format of the contact map: how much of the sun and of the strongest lamp reaches the pixel.
const FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;

/// `GpuCapsule` of `scene3d_capsule.hlsli`.
pub(super) type GpuCapsule = [[f32; 4]; 2];

impl<'d> Renderer3d<'d> {
    /// What changes the light of the frame: its uniform and the capsules. After the frame's view
    /// uniform is set.
    pub(super) fn plan_relight(&mut self, frame: &Frame3d<'_>) -> Result<(), Diagnostic> {
        let o = &frame.options;
        self.capsule_list.clear();
        if o.lighting && o.inspect.is_none() && !self.probing {
            let all = frame.scene.capsules.iter().filter(|c| c.radius > 0.0);
            self.capsule_list.extend(all.map(|c| {
                [
                    [c.a.x, c.a.y, c.a.z, c.radius],
                    [c.b.x, c.b.y, c.b.z, c.soft],
                ]
            }));
        }
        let count = self.capsule_list.len();
        if count > 0 {
            self.capsules
                .write(bytemuck::cast_slice(&self.capsule_list))?;
        }
        self.relight = relight_uniform(
            o.contact(),
            o.around(),
            count,
            o.bounced(),
            &self.view,
            &fog_from(&o.fog, &frame.view),
            &o.look,
        );
        Ok(())
    }

    /// The map for a target of `w` x `h` and the pipelines, if the frame's light changes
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
    /// are their shadow maps, `lit` the tables the
    /// surface programs read. The normals come from the opaque programs' second target.
    pub(super) fn record_relight(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        [sun, lamps]: [TextureRef<'_>; 2],
        [infos, texels, _, probe, many]: [BufferRef<'_>; 5],
        uniform: &OcclusionUniform,
    ) -> Result<(), Diagnostic> {
        // any texture does for a map the uniform turns off
        let depth = self.depth_read()?;
        let mut read = [depth; 4];
        if uniform[1][1] > 0.0 {
            read[2] = self.nearest(map_ref(&self.ambient_map, "the occlusion map")?);
        }
        if let Some(bounce) = &self.bounce {
            read[3] = self.nearest(bounce.map());
        }
        let surface = map_ref(&self.surface, "the surface target")?;
        let light: &[u8] = bytemuck::cast_slice(&self.light[..]);
        if uniform[4][0] > 0.0 {
            let map = map_ref(&self.contact_map, "the contact shadows")?;
            read[1] = self.nearest(map);
            let walk = StageBindings {
                samplers: &read[..1],
                storage_textures: &[surface],
                storage_buffers: &[infos, texels],
                uniforms: &[bytemuck::cast_slice(&uniform[..]), light],
            };
            self.cover(cmd, CONTACT, map, Load::DontCare, walk)?;
        }
        let capsules = if self.capsule_list.is_empty() {
            probe
        } else {
            self.capsules.buffer()?
        };
        let lay = |cmd: &mut CommandBuffer<'d>, program, uniform: &OcclusionUniform| {
            let fragment = StageBindings {
                samplers: &read,
                storage_textures: &[sun, lamps, surface],
                storage_buffers: &[probe, capsules, infos, texels, many],
                uniforms: &[
                    bytemuck::cast_slice(&uniform[..]),
                    light,
                    bytemuck::cast_slice(&self.look[..]),
                ],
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
