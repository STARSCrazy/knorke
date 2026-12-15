//! Texture, palette and sky management. The texture store itself is
//! `knorke_scene3d::textures::Textures`; these methods keep the renderer's API.

use super::*;

impl Renderer {
    /// Adds a texture and returns its id.
    pub fn add_texture(&mut self, t: Texture) -> i32 {
        self.textures.add(t)
    }

    /// Replaces texture `id`; false for an unknown id.
    pub fn replace_texture(&mut self, id: i32, t: Texture) -> bool {
        self.textures.replace(id, t)
    }

    /// Animated texture: a new texture id that draws `frames[anim_frame(time, fps, n)]` at the
    /// renderer time. Frames must be existing textures that are not animations themselves.
    /// Returns -1 for no frames, an invalid frame or fps <= 0 (or NaN).
    pub fn add_texture_anim(&mut self, frames: &[i32], fps: f32) -> i32 {
        self.textures.add_anim(frames, fps)
    }

    /// Scrolls texture `id` by (du, dv) texture coordinates per second of renderer time. Applies
    /// wherever the id is drawn (also clamped faces, which then repeat). False for an unknown id.
    pub fn set_texture_scroll(&mut self, id: i32, du: f32, dv: f32) -> bool {
        self.textures.set_scroll(id, du, dv)
    }

    /// Texture id to sample and texture coordinate offset for id `id` at the current time.
    pub(super) fn resolve_texture(&self, id: i32) -> (i32, Option<[f32; 2]>) {
        self.textures.resolve(id, self.time)
    }

    /// Quad with its animation frame and scroll offset applied.
    pub(super) fn resolve_quad(&self, q: &Quad) -> Quad {
        self.textures.resolve_quad(q, self.time)
    }

    /// Gives texture `id` a far level of its own (see Texture::add_level).
    pub fn add_texture_level(&mut self, id: i32, level: Texture) -> bool {
        self.textures.add_level(id, level)
    }

    /// Contour mask of texture `id` (one byte per texel, 0 = normal, 1..255 = importance; None
    /// removes it); rebuilds its levels. False for an unknown id or a wrong size.
    pub fn set_texture_contour(&mut self, id: i32, mask: Option<&[u8]>) -> bool {
        self.set_texture_level_contour(id, 0, mask)
    }

    /// Mask for level `level` of texture `id` (0 = the texture, 1.. = caller-made far levels,
    /// widest first; see Texture::set_level_contour).
    pub fn set_texture_level_contour(
        &mut self,
        id: i32,
        level: usize,
        mask: Option<&[u8]>,
    ) -> bool {
        self.textures.set_level_contour(id, level, mask)
    }

    /// Automatic contour mask from the picture of texture `id` (see Texture::contour_auto);
    /// strength 0 removes the mask.
    pub fn texture_contour_auto(&mut self, id: i32, strength: f32) -> bool {
        self.textures.contour_auto(id, strength)
    }

    /// Texture `id`, if any.
    pub fn texture(&self, id: i32) -> Option<&Texture> {
        self.textures.get(id)
    }

    /// Output palette (RGB triples, at most 256); empty removes it. False for a bad length.
    pub fn set_palette(&mut self, rgb: &[u8]) -> bool {
        if rgb.is_empty() {
            self.palette = None;
            return true;
        }
        match Palette::new(rgb) {
            Some(p) => {
                self.palette = Some(p);
                true
            }
            None => false,
        }
    }

    /// Legacy sky: texture `texture` repeated `repeats` times around the horizon; -1 removes it.
    pub fn set_sky(&mut self, texture: i32, repeats: f32) {
        self.sky = if texture >= 0 && (texture as usize) < self.textures.len() {
            Some((texture as usize, if repeats > 0.0 { repeats } else { 1.0 }))
        } else {
            None
        };
    }
}
