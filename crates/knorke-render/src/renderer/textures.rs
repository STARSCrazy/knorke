//! The renderer with its own texture store: [`Renderer`] keeps the immediate API (3D-1 C5a).
//! [`RendererCore`] holds no textures; every call that samples or checks one takes the
//! store (`&Textures`) as a parameter, so a scene can own it and two renderers can share it.

use std::ops::{Deref, DerefMut};

use super::*;

/// The software renderer with its own textures: a [`RendererCore`] plus a [`Textures`] store.
/// Everything without textures is reached through `Deref`.
pub struct Renderer {
    core: RendererCore,
    textures: Textures,
}

impl Deref for Renderer {
    type Target = RendererCore;
    fn deref(&self) -> &RendererCore {
        &self.core
    }
}

impl DerefMut for Renderer {
    fn deref_mut(&mut self) -> &mut RendererCore {
        &mut self.core
    }
}

impl Renderer {
    /// A renderer for frames of `width x height` pixels (1..=8192 each).
    pub fn new(width: usize, height: usize) -> Option<Renderer> {
        Some(Renderer {
            core: RendererCore::new(width, height)?,
            textures: Textures::default(),
        })
    }

    /// The texture store.
    pub fn texture_store(&self) -> &Textures {
        &self.textures
    }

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

    /// The renderer's textures by id (for a light pass's alpha test).
    pub fn textures(&self) -> &[Texture] {
        self.textures.as_slice()
    }

    /// Per texture id: no texel of the base level has alpha below 128.
    pub fn textures_opaque(&self) -> &[bool] {
        self.textures.opaque()
    }

    /// Changes on every texture change (add, replace, new level): the store's revision.
    pub fn texture_generation(&self) -> u64 {
        self.textures.revision().0
    }

    /// Legacy sky: texture `texture` repeated `repeats` times around the horizon; -1 removes it.
    pub fn set_sky(&mut self, texture: i32, repeats: f32) {
        self.core.set_sky(&self.textures, texture, repeats);
    }

    /// New backdrop; its id (never reused), or None for an invalid backdrop (unknown kind or
    /// texture, band height <= 0, numbers not finite).
    pub fn create_backdrop(&mut self, b: crate::backdrop::Backdrop) -> Option<u32> {
        self.core.create_backdrop(&self.textures, b)
    }

    /// Changes a backdrop; false for an unknown id or an invalid backdrop (then nothing changes).
    pub fn set_backdrop(&mut self, id: u32, b: crate::backdrop::Backdrop) -> bool {
        self.core.set_backdrop(&self.textures, id, b)
    }

    /// Starts a frame (see [`RendererCore::begin`]); applies `contour_falloff` to the textures.
    pub fn begin(&mut self, cam: &Camera) {
        self.core.prepare_textures(&mut self.textures);
        self.core.begin(cam);
    }

    /// Draws a grid map (see [`RendererCore::draw_grid`]).
    pub fn draw_grid(&mut self, grid: &GridMap) {
        self.core.draw_grid(&self.textures, grid);
    }

    /// Draws a grid map from its cache (see [`RendererCore::draw_grid_mesh`]).
    pub fn draw_grid_mesh(&mut self, grid: &GridMap, mesh: &GridMesh) {
        self.core.draw_grid_mesh(&self.textures, grid, mesh);
    }

    /// Draws a sprite (see [`RendererCore::draw_sprite`]).
    pub fn draw_sprite(&mut self, s: &Sprite) {
        self.core.draw_sprite(&self.textures, s);
    }

    /// Draw a triangle list (three vertices per triangle), flat-shaded with face normals.
    pub fn draw_triangles(&mut self, verts: &[Vertex], texture: i32, light: f32, cull: bool) {
        self.core
            .draw_triangles(&self.textures, verts, texture, light, cull);
    }

    /// See [`RendererCore::draw_triangles_ex`].
    #[allow(clippy::too_many_arguments)]
    pub fn draw_triangles_ex(
        &mut self,
        verts: &[Vertex],
        texture: i32,
        light: f32,
        cull: bool,
        cast: bool,
        tag: u32,
        alpha: f32,
        blend: i32,
    ) {
        self.core.draw_triangles_ex(
            &self.textures,
            verts,
            texture,
            light,
            cull,
            cast,
            tag,
            alpha,
            blend,
        );
    }

    /// Draws a mesh with its cached normals (see [`RendererCore::draw_mesh`]).
    pub fn draw_mesh(&mut self, mesh: &Mesh, d: &MeshDraw) {
        self.core.draw_mesh(&self.textures, mesh, d);
    }

    /// Draws the persistent emitters (see [`RendererCore::draw_emitters`]).
    pub fn draw_emitters(&mut self, grid: Option<&GridMap>) {
        self.core.draw_emitters(&self.textures, grid);
    }

    /// Draws a particle list (see [`RendererCore::draw_particles`]).
    pub fn draw_particles(&mut self, list: &[Particle]) {
        self.core.draw_particles(&self.textures, list);
    }

    /// Finishes the frame without a light pass (see [`RendererCore::end`]).
    pub fn end(&mut self) {
        self.core.end(&self.textures);
    }

    /// Finishes the frame with the light values of a light pass (see [`RendererCore::end_lit`]).
    pub fn end_lit<L: Column<[f32; 3]> + Sync, P: Column<[f32; 3]>>(
        &mut self,
        light: FrameLight<L, P>,
        par: &impl Parallel,
    ) {
        self.core.end_lit(&self.textures, light, par);
    }
}

impl RendererCore {
    /// Texture id to sample and texture coordinate offset for id `id` at the current time.
    pub(super) fn resolve_texture(&self, store: &Textures, id: i32) -> (i32, Option<[f32; 2]>) {
        store.resolve(id, self.time)
    }

    /// Quad with its animation frame and scroll offset applied.
    pub(super) fn resolve_quad(&self, store: &Textures, q: &Quad) -> Quad {
        store.resolve_quad(q, self.time)
    }

    /// Applies the frame options that live in the textures (`contour_falloff` with
    /// `texture_lod`). Call before [`begin`](Self::begin) when the store belongs to a scene.
    pub fn prepare_textures(&self, store: &mut Textures) {
        if self.options.texture_lod {
            store.set_contour_falloff(self.options.contour_falloff);
        }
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

    /// Legacy sky: texture `texture` of `store` repeated `repeats` times around the horizon; -1
    /// (or an unknown id) removes it.
    pub fn set_sky(&mut self, store: &Textures, texture: i32, repeats: f32) {
        self.sky = if texture >= 0 && (texture as usize) < store.len() {
            Some((texture as usize, if repeats > 0.0 { repeats } else { 1.0 }))
        } else {
            None
        };
    }
}
