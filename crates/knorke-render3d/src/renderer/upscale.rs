//! A smaller picture into a larger target.
use super::*;

const UPSCALE: ProgramIndex = 0;
const SHARPEN: ProgramIndex = 1;

/// Brings a picture to a larger target so that edges stay sharp and run without steps, after AMD's
/// FSR 1: draw the 3D scene smaller where the GPU is short of time, and what lies over it, text
/// above all, at full size. Two passes, independent of the renderer that drew the picture; it
/// needs the pack [`SHADER_PACKS`]. [`DynamicResolution`](crate::DynamicResolution) picks the size.
///
/// The picture is linear light and should have smooth edges ([`Options3d::smooth_edges`]): steps
/// are enlarged with everything else, as are noise and film grain. From about two thirds of the
/// width and height on up it is hard to tell from the full size, below half it shows. Detail the
/// small picture does not have it cannot bring back.
#[derive(Debug)]
pub struct Upscaler<'d> {
    gpu: Gpu<'d>,
    shaders: ShaderLibrary<'d>,
    pipelines: PipelineCache<'d>,
    samplers: Samplers<'d>,
    /// The enlarged picture before it is sharpened.
    large: Option<Texture<'d>>,
}

impl<'d> Upscaler<'d> {
    /// Takes the shader packs; fails if the pack [`SHADER_PACKS`] is not among them.
    pub fn new(gpu: Gpu<'d>, packs: ShaderPacks) -> Result<Self, Diagnostic> {
        let shaders = ShaderLibrary::from_packs(gpu, packs)?;
        let full = "scene3d_backdrop.vert";
        let programs = [
            ProgramDesc::new(full, "scene3d_upscale.frag", Blend::Opaque),
            ProgramDesc::new(full, "scene3d_sharpen.frag", Blend::Opaque),
        ];
        Ok(Self {
            gpu,
            pipelines: PipelineCache::new(&shaders, &programs)?,
            shaders,
            samplers: Samplers::new(gpu)?,
            large: None,
        })
    }

    /// Everything that can fail or allocate for a target like `into`; nothing while its size and
    /// format stay. The picture may change its size freely.
    pub fn prepare(&mut self, into: TextureRef<'_>) -> Result<(), Diagnostic> {
        let size = (into.width(), into.height());
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        cover::fit(&mut self.large, self.gpu, size, PICTURE_FORMAT, read)?;
        for (program, format) in [(UPSCALE, PICTURE_FORMAT), (SHARPEN, into.format())] {
            self.pipelines.get(&mut self.shaders, program, format)?;
        }
        Ok(())
    }

    /// Records both passes from `picture` (`SAMPLER` usage) into the whole of `into`; `sharpen`
    /// from 0 (only enlarged) to 1. It gives no edge a bright or dark seam. Never submits
    /// (ADR 0002).
    pub fn record(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        into: TextureRef<'_>,
        sharpen: f32,
    ) -> Result<(), Diagnostic> {
        let large = map_ref(&self.large, "the enlarged picture")?;
        if (large.width(), large.height()) != (into.width(), into.height()) {
            return Err(Diagnostic::error(
                RENDER3D_INVALID_TARGET,
                "record got another target than prepare",
            ));
        }
        let size = |t: TextureRef<'_>| [t.width() as f32, t.height() as f32];
        let ([w, h], [wide, high]) = (size(picture), size(into));
        let uniform = [w, h, wide, high, sharpen.clamp(0.0, 1.0), 0.0, 0.0, 0.0];
        for (program, from, into) in [(UPSCALE, picture, large), (SHARPEN, large, into)] {
            let pipeline = self.pipelines.pipeline(program, into.format());
            let pipeline = pipeline.ok_or_else(|| not_prepared("a pipeline"))?;
            let sampler = self.samplers.sampler(knorke_gpu::Filter::Linear);
            let fragment = StageBindings {
                samplers: &[knorke_gpu::SamplerBinding::new(from, sampler)],
                uniforms: &[bytemuck::cast_slice(&uniform)],
                ..Default::default()
            };
            cover::cover_with(cmd, pipeline, into, Load::DontCare, fragment)?;
        }
        Ok(())
    }
}
