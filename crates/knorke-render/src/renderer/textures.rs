//! The renderer with its own scene: [`Renderer`] keeps the immediate API (3D-1 C5a/C5b).
//! [`RendererCore`] holds no textures; every call that samples or checks one takes the
//! store (`&Textures`) as a parameter, so a scene can own it and two renderers can share it.

use std::ops::{Deref, DerefMut};

use super::*;

/// The software renderer with its own scene: a [`RendererCore`] plus a [`Scene3d`] (textures,
/// grids, meshes). Immediate draws read the scene's textures; [`draw_list`](Self::draw_list)
/// draws from the scene. Everything without textures is reached through `Deref`.
pub struct Renderer {
    core: RendererCore,
    scene: Scene3d,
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
            scene: Scene3d::new(),
        })
    }

    /// The scene (textures, grids, meshes).
    pub fn scene(&self) -> &Scene3d {
        &self.scene
    }

    /// The scene, mutably; [`begin`](Self::begin) brings its grid caches up to date.
    pub fn scene_mut(&mut self) -> &mut Scene3d {
        &mut self.scene
    }

    /// Draws `list` from the scene, in list order (see [`RendererCore::draw_list`]).
    pub fn draw_list(&mut self, list: &DrawList) {
        self.core.draw_list(&self.scene, list);
    }

    /// Adds a texture and returns its id.
    pub fn add_texture(&mut self, t: Texture) -> i32 {
        self.scene.textures.add(t)
    }

    /// Replaces texture `id`; false for an unknown id.
    pub fn replace_texture(&mut self, id: i32, t: Texture) -> bool {
        self.scene.textures.replace(id, t)
    }

    /// Animated texture: a new texture id that draws `frames[anim_frame(time, fps, n)]` at the
    /// renderer time. Frames must be existing textures that are not animations themselves.
    /// Returns -1 for no frames, an invalid frame or fps <= 0 (or NaN).
    pub fn add_texture_anim(&mut self, frames: &[i32], fps: f32) -> i32 {
        self.scene.textures.add_anim(frames, fps)
    }

    /// Scrolls texture `id` by (du, dv) texture coordinates per second of renderer time. Applies
    /// wherever the id is drawn (also clamped faces, which then repeat). False for an unknown id.
    pub fn set_texture_scroll(&mut self, id: i32, du: f32, dv: f32) -> bool {
        self.scene.textures.set_scroll(id, du, dv)
    }

    /// Gives texture `id` a far level of its own (see Texture::add_level).
    pub fn add_texture_level(&mut self, id: i32, level: Texture) -> bool {
        self.scene.textures.add_level(id, level)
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
        self.scene.textures.set_level_contour(id, level, mask)
    }

    /// Automatic contour mask from the picture of texture `id` (see Texture::contour_auto);
    /// strength 0 removes the mask.
    pub fn texture_contour_auto(&mut self, id: i32, strength: f32) -> bool {
        self.scene.textures.contour_auto(id, strength)
    }

    /// Texture `id`, if any.
    pub fn texture(&self, id: i32) -> Option<&Texture> {
        self.scene.textures.get(id)
    }

    /// The renderer's textures by id (for a light pass's alpha test).
    pub fn textures(&self) -> &[Texture] {
        self.scene.textures.as_slice()
    }

    /// Per texture id: no texel of the base level has alpha below 128.
    pub fn textures_opaque(&self) -> &[bool] {
        self.scene.textures.opaque()
    }

    /// Changes on every texture change (add, replace, new level): the store's revision.
    pub fn texture_generation(&self) -> u64 {
        self.scene.textures.revision().0
    }

    /// Legacy sky: texture `texture` repeated `repeats` times around the horizon; -1 removes it.
    pub fn set_sky(&mut self, texture: i32, repeats: f32) {
        let s = &mut self.scene;
        s.backdrops.set_sky(&s.textures, texture, repeats);
    }

    /// New backdrop; its id (never reused), or None for an invalid backdrop (unknown kind or
    /// texture, band height <= 0, numbers not finite).
    pub fn create_backdrop(&mut self, b: crate::backdrop::Backdrop) -> Option<u32> {
        let s = &mut self.scene;
        s.backdrops.create(&s.textures, b)
    }

    /// Changes a backdrop; false for an unknown id or an invalid backdrop (then nothing changes).
    pub fn set_backdrop(&mut self, id: u32, b: crate::backdrop::Backdrop) -> bool {
        let s = &mut self.scene;
        s.backdrops.set(&s.textures, id, b)
    }

    /// Removes a backdrop; false for an unknown or destroyed id.
    pub fn destroy_backdrop(&mut self, id: u32) -> bool {
        self.scene.backdrops.destroy(id)
    }

    /// Backdrop `id`, if it exists.
    pub fn backdrop(&self, id: u32) -> Option<crate::backdrop::Backdrop> {
        self.scene.backdrops.get(id)
    }

    /// Starts a frame (see [`RendererCore::begin`]) after the scene's sync point
    /// ([`RendererCore::prepare`]).
    pub fn begin(&mut self, cam: &Camera) {
        self.core.prepare(&mut self.scene);
        self.core.begin(cam);
    }

    /// Draws a grid map (see [`RendererCore::draw_grid`]).
    pub fn draw_grid(&mut self, grid: &GridMap) {
        self.core.draw_grid(&self.scene.textures, grid);
    }

    /// Draws a grid map from its cache (see [`RendererCore::draw_grid_mesh`]).
    pub fn draw_grid_mesh(&mut self, grid: &GridMap, mesh: &GridMesh) {
        self.core.draw_grid_mesh(&self.scene.textures, grid, mesh);
    }

    /// Draws a sprite (see [`RendererCore::draw_sprite`]).
    pub fn draw_sprite(&mut self, s: &Sprite) {
        self.core.draw_sprite(&self.scene.textures, s);
    }

    /// Draw a triangle list (three vertices per triangle), flat-shaded with face normals.
    pub fn draw_triangles(&mut self, verts: &[Vertex], texture: i32, light: f32, cull: bool) {
        self.core
            .draw_triangles(&self.scene.textures, verts, texture, light, cull);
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
            &self.scene.textures,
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
        self.core.draw_mesh(&self.scene.textures, mesh, d);
    }

    /// Creates a persistent emitter in the scene; ids are never reused. Drawn by
    /// [`draw_emitters`](Self::draw_emitters).
    pub fn create_emitter(&mut self, e: Emitter) -> u32 {
        self.scene.emitters.create(e)
    }

    /// Replaces an emitter and keeps its id; false for an unknown or destroyed id.
    pub fn set_emitter(&mut self, id: u32, e: Emitter) -> bool {
        self.scene.emitters.set(id, e)
    }

    /// Removes an emitter; false for an unknown or destroyed id.
    pub fn destroy_emitter(&mut self, id: u32) -> bool {
        self.scene.emitters.destroy(id)
    }

    /// Draws the scene's emitters (see [`RendererCore::draw_emitters`]).
    pub fn draw_emitters(&mut self, grid: Option<&GridMap>) {
        self.core
            .draw_emitters(&self.scene.emitters, &self.scene.textures, grid);
    }

    /// Draws a particle list (see [`RendererCore::draw_particles`]).
    pub fn draw_particles(&mut self, list: &[Particle]) {
        self.core.draw_particles(&self.scene.textures, list);
    }

    /// Finishes the frame without a light pass (see [`RendererCore::end`]).
    pub fn end(&mut self) {
        self.core.end(&self.scene);
    }

    /// Finishes the frame with the light values of a light pass (see [`RendererCore::end_lit`]).
    pub fn end_lit<L: Column<[f32; 3]> + Sync, P: Column<[f32; 3]>>(
        &mut self,
        light: FrameLight<L, P>,
        par: &impl Parallel,
    ) {
        self.core.end_lit(&self.scene, light, par);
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

    /// Sync point of a scene before [`begin`](Self::begin): rebuilds changed grid columns and
    /// applies the texture options ([`prepare_textures`](Self::prepare_textures)).
    pub fn prepare(&self, scene: &mut Scene3d) {
        scene.prepare();
        self.prepare_textures(&mut scene.textures);
    }

    /// Draws one item from `scene`; an unknown handle draws nothing.
    pub fn draw_item(&mut self, scene: &Scene3d, item: &DrawItem) {
        let store = &scene.textures;
        match *item {
            DrawItem::Grid(h) => {
                if let Some(g) = scene.grids.get(h) {
                    self.draw_grid_mesh(store, &g.map, g.mesh());
                }
            }
            DrawItem::Mesh(h, d) => {
                if let Some(m) = scene.meshes.get(h) {
                    self.draw_mesh(store, m, &d);
                }
            }
            DrawItem::Crowd(..) | DrawItem::Swarm(_) | DrawItem::Ribbon(_) => {}
            DrawItem::Sprite(s) => self.draw_sprite(store, &s),
            DrawItem::Emitters(grid) => {
                let grid = grid.and_then(|h| scene.grids.get(h)).map(|g| &g.map);
                self.draw_emitters(&scene.emitters, store, grid);
            }
            DrawItem::Particle(p) => self.draw_particles(store, &[p]),
        }
    }

    /// Draws every item of `list` in order. The image equals the same immediate draws.
    pub fn draw_list(&mut self, scene: &Scene3d, list: &DrawList) {
        for item in list.items() {
            self.draw_item(scene, item);
        }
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

    /// The output palette as set, for a GPU renderer drawing the same frame.
    pub fn palette(&self) -> Option<&Palette> {
        self.palette.as_ref()
    }
}

#[cfg(test)]
mod scene_tests {
    use super::*;
    use crate::blend::{BLEND_ALPHA, BLEND_NONE};
    use crate::grid::NORTH;
    use crate::particles::EMIT_SPARKS;
    use knorke_scene3d::scene::SceneGrid;

    type Frame = (Vec<u8>, Vec<Option<(u32, i32, i32)>>, Vec<ShadowCaster>);

    /// Immediate draws (`list` = false) or the same frame as a draw list from the scene.
    fn frame(r: &mut Renderer, list: &mut DrawList, use_list: bool, f: u32) -> Frame {
        let cam = Camera {
            position: Vec3::new(3.0 + 0.1 * f as f32, 1.4, 7.0),
            pitch: -0.3,
            ..Camera::default()
        };
        let grid = r.scene().grids.handle_at(0).unwrap();
        let mesh = r.scene().meshes.handle_at(0).unwrap();
        let tex = 0;
        let sprite = |alpha: f32, blend: i32, x: f32| Sprite {
            position: Vec3::new(x, 0.0, 4.5),
            width: 0.6,
            height: 1.0,
            texture: tex,
            flags: SPRITE_BILLBOARD,
            yaw: 0.0,
            light: 1.0,
            tag: 3,
            alpha,
            blend,
        };
        let d = MeshDraw {
            tag: 9,
            ..MeshDraw::new(tex, 0.9, false)
        };
        r.set_time(f64::from(f) / 30.0);
        // a door that moves every frame: its columns are rebuilt at the sync point in `begin`
        r.scene_mut()
            .grids
            .get_mut(grid)
            .unwrap()
            .map
            .cell_mut(2, 2)
            .unwrap()
            .walls[NORTH]
            .open = 0.1 * f as f32;
        r.begin(&cam);
        list.clear();
        list.push(DrawItem::Grid(grid));
        list.push(DrawItem::Mesh(mesh, d));
        list.push(DrawItem::Sprite(sprite(1.0, BLEND_NONE, 2.0)));
        list.push(DrawItem::Sprite(sprite(0.5, BLEND_ALPHA, 3.5)));
        list.push(DrawItem::Emitters(Some(grid)));
        if use_list {
            r.draw_list(list);
        } else {
            let g = r.scene().grids.get(grid).unwrap().map.clone();
            let m = r.scene().meshes.get(mesh).unwrap().clone();
            r.draw_grid(&g);
            r.draw_mesh(&m, &d);
            r.draw_sprite(&sprite(1.0, BLEND_NONE, 2.0));
            r.draw_sprite(&sprite(0.5, BLEND_ALPHA, 3.5));
            r.draw_emitters(Some(&g));
        }
        let casters = r.casters.clone();
        r.end();
        let picks = (0..96)
            .map(|i| {
                r.pick(i % 96, i * 2 % 64)
                    .map(|p| (p.tag, p.cell_x, p.cell_z))
            })
            .collect();
        (r.rgba().to_vec(), picks, casters)
    }

    fn renderer() -> Renderer {
        let mut r = Renderer::new(96, 64).unwrap();
        r.options.pick = true;
        r.options.lighting = true;
        let px: Vec<u8> = (0..16u32)
            .flat_map(|i| [(i * 16) as u8, 90, (255 - i * 16) as u8, 255])
            .collect();
        let t = r.add_texture(Texture::from_rgba(4, 4, &px).unwrap());
        let mut g = GridMap::new(6, 6, 1.0);
        for (i, c) in g.cells_mut().iter_mut().enumerate() {
            c.floor_texture = t;
            c.side_texture = t;
            c.floor_height = (i % 3) as f32 * 0.2;
        }
        g.cell_mut(2, 2).unwrap().walls[NORTH] = crate::grid::Wall {
            texture: t,
            leaf_texture: t,
            leaf_u0: 0.2,
            leaf_u1: 0.8,
            leaf_top: 0.8,
            ..crate::grid::Wall::default()
        };
        r.scene_mut().grids.insert(SceneGrid::new(g));
        let v = |x: f32, y: f32, z: f32| Vertex {
            x,
            y,
            z,
            u: x,
            v: y,
        };
        let tent = Mesh::new(&[v(3.0, 0.0, 4.0), v(3.5, 0.9, 4.3), v(4.0, 0.0, 4.0)]);
        r.scene_mut().meshes.insert(tent);
        r.create_emitter(crate::particles::Emitter {
            kind: EMIT_SPARKS,
            position: Vec3::new(3.0, 0.5, 4.0),
            box_size: Vec3::new(0.2, 0.2, 0.2),
            rate: 40.0,
            speed: 0.0,
            size: 0.0,
            color: Srgba8::rgb(0xff, 0xa0, 0x40),
            texture: -1,
            wind: [0.0, 0.0],
            seed: 7,
        });
        r
    }

    #[test]
    fn draw_list_equals_immediate_draws() {
        let (mut a, mut b) = (renderer(), renderer());
        let mut list = DrawList::new();
        for f in 0..6 {
            let immediate = frame(&mut a, &mut list, false, f);
            assert!(immediate.1.iter().any(|p| p.is_some_and(|p| p.0 == 9)));
            assert!(!immediate.2.is_empty());
            assert_eq!(frame(&mut b, &mut list, true, f), immediate, "frame {f}");
        }
    }
}
