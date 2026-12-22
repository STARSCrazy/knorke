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
use knorke_gpu::{Filter, SamplerBinding, Samplers};

use crate::look::occlusion_uniform;

/// Format of the map: the share of the light a pixel is shut off from along its line and that
/// line's say, both in 0..1. The shade is the mean of sixteen of them, eight bits each are
/// finer than that.
const FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R8G8_UNORM;

/// The first pass's map and the sampler it and the depth buffer are read with.
#[derive(Debug)]
pub(super) struct AmbientMaps<'d> {
    shut: Texture<'d>,
    samplers: Samplers<'d>,
}

impl<'d> AmbientMaps<'d> {
    /// The first pass's map.
    pub(super) fn shut(&self) -> &Texture<'d> {
        &self.shut
    }
}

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
        self.ambient = o
            .ambient_occlusion
            .as_ref()
            .and_then(|a| occlusion_uniform(a, &self.view, &o.fog, &o.look));
        if self.ambient.is_none() {
            return Ok(());
        }
        let size = |m: &AmbientMaps<'_>| (m.shut.desc().width, m.shut.desc().height);
        if self.ambient_maps.as_ref().map(size) != Some((w, h)) {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            // the old map goes before the new one comes
            self.ambient_maps = None;
            self.ambient_maps = Some(AmbientMaps {
                shut: Texture::new(self.gpu, TextureDesc::new(w, h, FORMAT, usage))?,
                samplers: Samplers::new(self.gpu)?,
            });
        }
        self.pipelines.get(&mut self.shaders, OCCLUSION, FORMAT)?;
        self.pipelines
            .get(&mut self.shaders, SHADE, self.scene_format)?;
        Ok(())
    }

    /// Records the two passes after the opaque draws: what each pixel is shut off from into the
    /// map, then the shade over `picture`, the target those draws went into.
    pub(super) fn record_ambient(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        uniform: &OcclusionUniform,
    ) -> Result<(), Diagnostic> {
        let maps = self
            .ambient_maps
            .as_ref()
            .ok_or_else(|| not_prepared("the occlusion map"))?;
        let pipeline = |p: ProgramIndex, format| {
            self.pipelines
                .pipeline(p, format)
                .ok_or_else(|| not_prepared("a pipeline"))
        };
        // read texel by texel; the sampler only fetches four of them at once
        let nearest = maps.samplers.sampler(Filter::Nearest);
        let shut = maps.shut.texture_ref();
        let read = [
            SamplerBinding::new(map_ref(&self.depth, "the depth target")?, nearest),
            SamplerBinding::new(shut, nearest),
        ];
        let uniforms: [&[u8]; 1] = [bytemuck::cast_slice(&uniform[..])];
        let bindings = |samplers| Bindings {
            fragment: StageBindings {
                samplers,
                uniforms: &uniforms,
                ..Default::default()
            },
            ..Default::default()
        };
        {
            let mut pass = cmd.render_pass(&[ColorTarget::new(shut, Load::DontCare)])?;
            pass.bind_program(pipeline(OCCLUSION, FORMAT)?, &bindings(&read[..1]))?;
            pass.draw(3, 1, 0, 0)?;
        }
        let mut pass = cmd.render_pass(&[ColorTarget::new(picture, Load::Load)])?;
        pass.bind_program(pipeline(SHADE, self.scene_format)?, &bindings(&read))?;
        pass.draw(3, 1, 0, 0)
    }
}
