//! Ambient occlusion (3D-3 C10): shade where little of the light around reaches, laid over the
//! opaque picture before the transparent draws (`AmbientOcclusion` of `look.rs`).
//!
//! Two passes over every pixel. `scene3d_ambient_occlusion.frag` reads the frame's depth buffer
//! and writes how much light each pixel is shut off from into a map of the target's size;
//! `scene3d_ambient_shade.frag` takes the mean over 4 x 4 pixels of it and blends the shade
//! into the picture. The draws of the frame stay as they are: the opaque programs write no
//! second target for it, only the depth target has to be readable.
use super::*;
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;

use crate::look::occlusion_uniform;

/// Format of the map: the share of the light a pixel is shut off from along its line and that
/// line's say, both in 0..1. The shade is the mean of sixteen of them, eight bits each are
/// finer than that.
const FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;
/// The same at half the size, with the view depth.
const HALF_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT;

impl<'d> Renderer3d<'d> {
    /// The ambient occlusion of the frame: its uniform (`None` = off), the map at the target's
    /// size `w` x `h` and the pipelines. After the frame's view uniform and scene format are
    /// set.
    pub(super) fn prepare_ambient(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        self.ambient = o.ambient_occlusion.as_ref().and_then(|a| {
            occlusion_uniform(a, &self.view, &fog_from(&o.fog, &frame.view), &o.look)
        });
        if self.ambient.is_none() {
            return Ok(());
        }
        let (size, format) = if o.ambient_occlusion.is_some_and(|a| a.half_size) {
            ((w.div_ceil(2), h.div_ceil(2)), HALF_FORMAT)
        } else {
            ((w, h), FORMAT)
        };
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        cover::fit(&mut self.ambient_map, self.gpu, size, format, read)?;
        self.pipelines.get(&mut self.shaders, OCCLUSION, format)?;
        if o.around().is_none() {
            self.pipelines
                .get(&mut self.shaders, SHADE, self.scene_format)?;
        }
        Ok(())
    }

    /// Records the two passes after the opaque draws: what each pixel is shut off from into the
    /// map, then the shade over `picture`, the target those draws went into, unless the frame's
    /// relighting takes it from the light around alone.
    pub(super) fn record_ambient(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        uniform: &OcclusionUniform,
    ) -> Result<(), Diagnostic> {
        let shut = map_ref(&self.ambient_map, "the occlusion map")?;
        let read = [self.depth_read()?, self.nearest(shut)];
        let uniforms: [&[u8]; 1] = [bytemuck::cast_slice(&uniform[..])];
        let fragment = |samplers| StageBindings {
            samplers,
            uniforms: &uniforms,
            ..Default::default()
        };
        self.cover(cmd, OCCLUSION, shut, Load::DontCare, fragment(&read[..1]))?;
        if self.relight.is_some_and(|u| u[1][1] > 0.0) {
            return Ok(());
        }
        self.cover(cmd, SHADE, picture, Load::Load, fragment(&read))
    }
}
