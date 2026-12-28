//! What smooth surfaces mirror ([`Options3d::reflections`]): `scene3d_mirror.frag` keeps the opaque
//! picture and its depth at half the size, and the next frame's surfaces look along their mirrored
//! rays in it (`MirrorAlong` of `scene3d_light.hlsli`).
use super::*;

#[derive(Debug)]
pub(super) struct Mirror<'d> {
    picture: Texture<'d>,
    /// The view of the frame that is drawn into it.
    view: ViewUniform,
}

impl Mirror<'_> {
    pub(super) fn picture(&self) -> TextureRef<'_> {
        self.picture.texture_ref()
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("mirrored picture", &self.picture);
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
        self.keep_picture(cmd, picture, mirror.picture(), false)
    }

    /// `picture` and its view depth into `into`, at half its size or in `full`.
    pub(super) fn keep_picture(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        into: TextureRef<'_>,
        full: bool,
    ) -> Result<(), Diagnostic> {
        let size = [
            self.view[5][0],
            self.view[5][1],
            self.view[4][3],
            f32::from(u8::from(full)),
        ];
        let fragment = StageBindings {
            samplers: &[self.nearest(picture), self.depth_read()?],
            uniforms: &[bytemuck::cast_slice(&size)],
            ..Default::default()
        };
        self.cover(cmd, MIRROR, into, Load::DontCare, fragment)
    }
}
