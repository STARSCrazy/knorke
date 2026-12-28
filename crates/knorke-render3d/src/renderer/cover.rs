//! What the passes over the whole picture share: their pipeline, their maps and the draw itself.
use super::*;
use knorke_gpu::{Filter, SamplerBinding};

impl<'d> Renderer3d<'d> {
    pub(super) fn pipeline(
        &self,
        program: ProgramIndex,
        format: SDL_GPUTextureFormat,
    ) -> Result<PipelineRef<'_>, Diagnostic> {
        self.pipelines
            .pipeline(program, format)
            .ok_or_else(|| not_prepared("a pipeline"))
    }

    /// `texture` read texel by texel.
    pub(super) fn nearest<'a>(&'a self, texture: TextureRef<'a>) -> SamplerBinding<'a> {
        SamplerBinding::new(texture, self.samplers.sampler(Filter::Nearest))
    }

    /// `texture` mixed between its texels.
    pub(super) fn linear<'a>(&'a self, texture: TextureRef<'a>) -> SamplerBinding<'a> {
        SamplerBinding::new(texture, self.samplers.sampler(Filter::Linear))
    }

    /// The frame's depth, for a program that reads it.
    pub(super) fn depth_read(&self) -> Result<SamplerBinding<'_>, Diagnostic> {
        Ok(self.nearest(map_ref(&self.depth, "the depth target")?))
    }

    /// A pass of its own that covers `into` with `program`.
    pub(super) fn cover(
        &self,
        cmd: &mut CommandBuffer<'d>,
        program: ProgramIndex,
        into: TextureRef<'_>,
        load: Load,
        fragment: StageBindings<'_>,
    ) -> Result<(), Diagnostic> {
        let pipeline = self.pipeline(program, into.format())?;
        cover_with(cmd, pipeline, into, load, fragment)
    }
}

/// [`Renderer3d::cover`] with a pipeline of another cache.
pub(super) fn cover_with(
    cmd: &mut CommandBuffer<'_>,
    pipeline: PipelineRef<'_>,
    into: TextureRef<'_>,
    load: Load,
    fragment: StageBindings<'_>,
) -> Result<(), Diagnostic> {
    let bindings = Bindings {
        fragment,
        ..Default::default()
    };
    let mut pass = cmd.render_pass(&[ColorTarget::new(into, load)])?;
    pass.bind_program(pipeline, &bindings)?;
    pass.draw(3, 1, 0, 0)
}

/// Makes `map` anew if it has another size than `w` x `h` or another format: a target programs also read, sampled
/// or texel by texel. True if it is new and so holds nothing.
pub(super) fn fit<'d>(
    map: &mut Option<Texture<'d>>,
    gpu: Gpu<'d>,
    (w, h): (u32, u32),
    format: SDL_GPUTextureFormat,
    read: SDL_GPUTextureUsageFlags,
) -> Result<bool, Diagnostic> {
    if map
        .as_ref()
        .is_some_and(|m| (m.desc().width, m.desc().height, m.desc().format) == (w, h, format))
    {
        return Ok(false);
    }
    // the old one goes before the new one comes
    *map = None;
    let usage = SDL_GPUTextureUsageFlags(SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | read.0);
    *map = Some(Texture::new(gpu, TextureDesc::new(w, h, format, usage))?);
    Ok(true)
}
