//! Meshes that bend what is seen through them (`MeshDraw::bend`): `scene3d_mirror.frag` keeps the
//! picture and its depth in full size right before the first of them, and `scene3d_bend.frag` looks
//! along the refracted rays in it. They are drawn after what is farther away, as every transparent
//! draw, but hide by their depth: one does not show another behind it.
use super::*;

/// Whether `d` bends what is behind it.
fn bends(d: &MeshDraw) -> bool {
    d.bend > 0.0 && d.blend == BLEND_ALPHA && d.texture >= 0
}

impl<'d> Renderer3d<'d> {
    /// The copy and the pipelines, if anything in the frame's list bends. Before the chain of
    /// `after.rs`, which then gives the scene a picture that can be read.
    pub(super) fn prepare_bend(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let bent = |i: &DrawItem| matches!(i, DrawItem::Mesh(_, d) if bends(d));
        // the probe's small pictures show glass as it is without
        self.bends =
            frame.options.inspect.is_none() && !self.probing && frame.list.items().iter().any(bent);
        if !self.bends {
            if !self.probing {
                self.behind = None;
            }
            return Ok(());
        }
        let read = SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ;
        cover::fit(&mut self.behind, self.gpu, (w, h), PICTURE_FORMAT, read)?;
        for p in [MIRROR, BEND, BEND + 1] {
            // the scene draws into a picture of the chain
            self.pipelines.get(&mut self.shaders, p, PICTURE_FORMAT)?;
        }
        Ok(())
    }

    /// How much a mesh drawn as `d` bends in this frame.
    pub(super) fn bend_of(&self, d: &MeshDraw) -> f32 {
        if self.bends && bends(d) { d.bend } else { 0.0 }
    }

    /// Records the pass that keeps `picture` and the frame's depth.
    pub(super) fn record_behind(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let into = map_ref(&self.behind, "the picture behind glass")?;
        self.keep_picture(cmd, picture, into, true)
    }
}
