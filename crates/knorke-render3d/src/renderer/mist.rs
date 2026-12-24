//! Mist that shows the light in it (`Mist` of `look.rs`), laid over the opaque picture after the
//! ambient occlusion and before the transparent draws.
//!
//! `scene3d_mist.frag` walks the rays of one pixel in 4 x 4 through the frame's shadow maps into
//! a map a quarter as wide and high as the target; `scene3d_mist_lay.frag` spreads that over the
//! picture along the edges of the depth buffer.
use super::*;
use knorke_gpu::{Filter, SamplerBinding, Samplers};

use crate::look::mist_uniform;

/// Pixels a side of a texel of the map (`kCoarse` of `scene3d_mist.hlsli`).
const COARSE: u32 = 4;

/// The first pass's map and the sampler it and the depth buffer are bound with.
#[derive(Debug)]
pub(super) struct MistMap<'d> {
    map: Texture<'d>,
    samplers: Samplers<'d>,
}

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
        let size = (w.div_ceil(COARSE), h.div_ceil(COARSE));
        let has = |m: &MistMap<'_>| (m.map.desc().width, m.map.desc().height);
        if self.mist_map.as_ref().map(has) != Some(size) {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            // the old map goes before the new one comes
            self.mist_map = None;
            let desc = TextureDesc::new(size.0, size.1, PICTURE_FORMAT, usage);
            self.mist_map = Some(MistMap {
                map: Texture::new(self.gpu, desc)?,
                samplers: Samplers::new(self.gpu)?,
            });
        }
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
        let mist = self
            .mist_map
            .as_ref()
            .ok_or_else(|| not_prepared("the mist"))?;
        let pipeline = |p: ProgramIndex, format| {
            self.pipelines
                .pipeline(p, format)
                .ok_or_else(|| not_prepared("a pipeline"))
        };
        // read texel by texel
        let nearest = mist.samplers.sampler(Filter::Nearest);
        let map = mist.map.texture_ref();
        let read = [
            SamplerBinding::new(map_ref(&self.depth, "the depth target")?, nearest),
            SamplerBinding::new(map, nearest),
        ];
        let uniforms: [&[u8]; 3] = [
            bytemuck::cast_slice(&uniform[..]),
            bytemuck::cast_slice(&self.light[..]),
            bytemuck::cast_slice(&self.look[..]),
        ];
        {
            let mut pass = cmd.render_pass(&[ColorTarget::new(map, Load::DontCare)])?;
            let bindings = Bindings {
                fragment: StageBindings {
                    samplers: &read[..1],
                    storage_textures: shadows,
                    uniforms: &uniforms,
                    ..Default::default()
                },
                ..Default::default()
            };
            pass.bind_program(pipeline(MIST, PICTURE_FORMAT)?, &bindings)?;
            pass.draw(3, 1, 0, 0)?;
        }
        let mut pass = cmd.render_pass(&[ColorTarget::new(picture, Load::Load)])?;
        let bindings = Bindings {
            fragment: StageBindings {
                samplers: &read,
                uniforms: &uniforms[..1],
                ..Default::default()
            },
            ..Default::default()
        };
        pass.bind_program(pipeline(MIST_LAY, self.scene_format)?, &bindings)?;
        pass.draw(3, 1, 0, 0)
    }
}
