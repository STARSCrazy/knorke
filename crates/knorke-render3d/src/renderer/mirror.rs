//! What smooth surfaces mirror ([`Options3d::reflections`]): `scene3d_mirror.frag` keeps the opaque
//! picture and its depth at half the size, and the next frame's surfaces look along their mirrored
//! rays in it (`MirrorAlong` of `scene3d_light.hlsli`).
use super::*;
use knorke_gpu::{Filter, SamplerBinding, Samplers};

#[derive(Debug)]
pub(super) struct Mirror<'d> {
    picture: Texture<'d>,
    samplers: Samplers<'d>,
    /// The view of the frame that is drawn into it.
    view: ViewUniform,
}

impl Mirror<'_> {
    pub(super) fn picture(&self) -> TextureRef<'_> {
        self.picture.texture_ref()
    }
}

impl<'d> Renderer3d<'d> {
    /// Tells the frame's light about the last picture, if there is one of this size, and gets
    /// ready to take the next.
    pub(super) fn prepare_mirror(
        &mut self,
        o: &Options3d,
        light: &mut FrameLight,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        if !o.reflections || !o.lighting {
            self.mirror = None;
            return Ok(());
        }
        let (w, h) = (w.div_ceil(2), h.div_ceil(2));
        self.pipelines
            .get(&mut self.shaders, MIRROR, PICTURE_FORMAT)?;
        let view = self.view;
        if let Some(m) = &mut self.mirror
            && (m.picture.desc().width, m.picture.desc().height) == (w, h)
        {
            light.set_mirror(&m.view, w, h);
            m.view = view;
            return Ok(());
        }
        let usage = SDL_GPUTextureUsageFlags(
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ.0,
        );
        self.mirror = None;
        self.mirror = Some(Mirror {
            picture: Texture::new(self.gpu, TextureDesc::new(w, h, PICTURE_FORMAT, usage))?,
            samplers: Samplers::new(self.gpu)?,
            view,
        });
        Ok(())
    }

    /// Records the pass that keeps `picture`.
    pub(super) fn record_mirror(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        mirror: &Mirror<'d>,
    ) -> Result<(), Diagnostic> {
        let nearest = mirror.samplers.sampler(Filter::Nearest);
        let size = [self.view[5][0], self.view[5][1], self.view[4][3], 0.0];
        let pipeline = self
            .pipelines
            .pipeline(MIRROR, PICTURE_FORMAT)
            .ok_or_else(|| not_prepared("a pipeline"))?;
        let bindings = Bindings {
            fragment: StageBindings {
                samplers: &[
                    SamplerBinding::new(picture, nearest),
                    SamplerBinding::new(map_ref(&self.depth, "the depth target")?, nearest),
                ],
                uniforms: &[bytemuck::cast_slice(&size)],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pass = cmd.render_pass(&[ColorTarget::new(mirror.picture(), Load::DontCare)])?;
        pass.bind_program(pipeline, &bindings)?;
        pass.draw(3, 1, 0, 0)
    }
}
