//! Geometry submission: quads, grids, sprites and triangle lists.

use super::*;
use crate::grid::Part;
use knorke_scene3d::mesh::face_normal;

impl RendererCore {
    pub(super) fn proj(v: &View) -> Proj {
        Proj {
            near: v.near,
            tan_l: v.tan_l,
            tan_r: v.tan_r,
            tan_t: v.tan_t,
            tan_b: v.tan_b,
            focal: v.focal,
            cx: v.cx,
            cy: v.cy,
        }
    }

    /// Record a quad as two world-space shadow casters (only while lighting is on).
    pub(super) fn record_quad(&mut self, store: &Textures, q: &Quad) {
        let q = self.resolve_quad(store, q);
        self.record_resolved(&q);
    }

    pub(super) fn record_resolved(&mut self, q: &Quad) {
        if !self.options.lighting || q.texture < 0 {
            return;
        }
        let texture = q.texture as usize;
        for idx in [[0, 1, 2], [0, 2, 3]] {
            self.casters.push(ShadowCaster {
                tri: idx.map(|i| q.corners[i]),
                uv: idx.map(|i| q.uv[i]),
                texture,
                wrap: q.wrap,
                alpha: 1.0,
                sun_only: false,
            });
        }
    }

    /// Blend settings for the next transparent draw call; None for BLEND_NONE or an unknown mode.
    pub fn next_blend(&mut self, mode: i32, alpha: f32) -> Option<Blend> {
        let b = Blend::new(mode, alpha, self.blend_order)?;
        self.blend_order += 1;
        Some(b)
    }

    pub(super) fn draw_quad(
        &mut self,
        store: &Textures,
        q: &Quad,
        cull: bool,
        cast: bool,
        id: u32,
        blend: Option<Blend>,
    ) {
        let q = &self.resolve_quad(store, q);
        if cast {
            self.record_resolved(q);
        }
        let Some(view) = self.view else { return };
        let Some(tex) = store.as_slice().get(q.texture.max(0) as usize) else {
            return;
        };
        if q.texture < 0 {
            return;
        }
        let p = Self::proj(&view);
        let cv: [ClipVert; 4] = std::array::from_fn(|i| ClipVert {
            pos: view.to_view(q.corners[i]),
            u: q.uv[i][0],
            v: q.uv[i][1],
            light: q.light,
        });
        // one level for the whole face: texels per pixel at the face centre, along the texture's u axis
        let face_lod = {
            let centre = (q.corners[0] + q.corners[1] + q.corners[2] + q.corners[3]) * 0.25;
            let z = view.to_view(centre).z.max(view.near);
            let len = (q.corners[1] - q.corners[0]).length();
            let du = (q.uv[1][0] - q.uv[0][0]).abs();
            if len > 0.0 && du > 0.0 {
                (tex.width as f32 * du / len * z / view.focal)
                    .max(1e-6)
                    .log2()
            } else {
                f32::NAN
            }
        };
        let per_face = !q.wrap && self.options.face_lod;
        let m = Material {
            texture: tex,
            wrap: q.wrap,
            cull_back: cull,
            normal: q.normal,
            lod: self.options.texture_lod,
            lod_bias: self.options.lod_bias,
            lod_dither: self.options.lod_dither,
            face_lod: if per_face { face_lod } else { f32::NAN },
            id,
            blend,
        };
        draw_triangle(&mut self.gbuf, &p, &[cv[0], cv[1], cv[2]], &m);
        draw_triangle(&mut self.gbuf, &p, &[cv[0], cv[2], cv[3]], &m);
    }

    /// Draws the cells of a grid map (walls, floors, ceilings, doors) within `Options::draw_distance`.
    /// Builds every visible column's quads anew; [`Renderer::draw_grid_mesh`] reads them from a
    /// cache instead (same image).
    pub fn draw_grid(&mut self, store: &Textures, grid: &GridMap) {
        self.grid_columns(store, grid, None);
    }

    /// As [`Renderer::draw_grid`], with the quads from `mesh` (refreshed from `grid`). A mesh that
    /// is not current for `grid` is ignored: the quads are built anew, so the image is always right.
    pub fn draw_grid_mesh(&mut self, store: &Textures, grid: &GridMap, mesh: &GridMesh) {
        self.grid_columns(store, grid, Some(mesh).filter(|m| m.is_current(grid)));
    }

    /// The grid draw loop: columns z, then x, then level (this order fixes depth ties, blend order
    /// and pick ids).
    fn grid_columns(&mut self, store: &Textures, grid: &GridMap, mesh: Option<&GridMesh>) {
        if !self.frame_open {
            return;
        }
        let Some(view) = self.view else { return };
        let mut quads = std::mem::take(&mut self.quads);
        let mut ends = std::mem::take(&mut self.level_ends);
        let s = grid.cell_size;
        let limit = self.options.draw_distance;
        let lighting = self.options.lighting;
        let shadow_range = self.shadow_half();
        for z in 0..grid.depth {
            for x in 0..grid.width {
                let cx = (x as f32 + 0.5) * s - view.eye.x;
                let cz = (z as f32 + 0.5) * s - view.eye.z;
                let dist = (cx * cx + cz * cz).sqrt();
                let visible = !(limit > 0.0 && dist > limit + s);
                let shadowing = lighting && dist <= shadow_range + s;
                if !visible && !shadowing {
                    continue;
                }
                match mesh.and_then(|m| m.column(x, z)) {
                    Some((q, e)) => self.draw_grid_column(store, x, z, q, e, visible),
                    None => {
                        quads.clear();
                        ends.clear();
                        for level in 0..grid.levels {
                            grid.cell_quads(x, z, level, &mut quads);
                            ends.push(quads.len() as u32);
                        }
                        self.draw_grid_column(store, x, z, &quads, &ends, visible);
                    }
                }
                if shadowing {
                    // reads opacity at the current animation frame: not cached
                    quads.clear();
                    grid.shadow_quads(x, z, &|t| self.texture_opaque(store, t), &mut quads);
                    quads.iter().for_each(|q| self.record_shadow_only(store, q));
                }
            }
        }
        self.quads = quads;
        self.level_ends = ends;
    }

    /// Draws (or only records as casters, when not `visible`) the quads of one grid column;
    /// `level_end[level]` is the end of that level's quads.
    fn draw_grid_column(
        &mut self,
        store: &Textures,
        x: usize,
        z: usize,
        quads: &[Quad],
        level_end: &[u32],
        visible: bool,
    ) {
        let lighting = self.options.lighting;
        let mut start = 0;
        for (level, &end) in level_end.iter().enumerate() {
            for q in &quads[start..end as usize] {
                if q.alpha < 1.0 {
                    // see-through wall: stippled shadow, not pickable
                    let b = Blend::new(BLEND_ALPHA, q.alpha, 0);
                    self.record_see_through(store, q, b);
                    if visible {
                        let b = self.next_blend(BLEND_ALPHA, q.alpha);
                        self.draw_quad(store, q, true, false, 0, b);
                    }
                } else if visible {
                    let id = self.pick_id(PickEntry {
                        kind: PICK_GRID,
                        tag: 0,
                        cell_x: x as i32,
                        cell_z: z as i32,
                        level: level as i32,
                        side: q.side,
                        part: q.part,
                    });
                    // a back face repeats its front's geometry: one shadow caster is enough
                    self.draw_quad(
                        store,
                        q,
                        true,
                        lighting && !q.part.contains(Part::BACK),
                        id,
                        None,
                    );
                } else if !q.part.contains(Part::BACK) {
                    self.record_quad(store, q);
                }
            }
            start = end as usize;
        }
    }

    pub(super) fn draw_sprite_body(&mut self, store: &Textures, s: &Sprite) {
        if !self.frame_open {
            return;
        }
        let Some(view) = self.view else { return };
        let (right, normal) = if s.flags & SPRITE_BILLBOARD != 0 {
            (
                view.flat_right,
                Vec3::new(-view.forward.x, 0.0, -view.forward.z).normalized(),
            )
        } else {
            let (sy, cy) = s.yaw.sin_cos();
            // Facing direction for yaw 0 is +z (south): the sprite looks at a viewer standing south of it.
            (Vec3::new(cy, 0.0, sy), Vec3::new(-sy, 0.0, cy))
        };
        let hw = right * (s.width * 0.5);
        let base = s.position;
        let top = Vec3::new(0.0, s.height, 0.0);
        let (u0, u1) = if s.flags & SPRITE_FLIP_X != 0 {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        let q = Quad {
            corners: [base - hw + top, base + hw + top, base + hw, base - hw],
            uv: [[u0, 0.0], [u1, 0.0], [u1, 1.0], [u0, 1.0]],
            texture: s.texture,
            light: s.light,
            normal,
            wrap: false,
            side: -1,
            alpha: 1.0,
            part: Part::WALL,
        };
        if let Some(b) = self.next_blend(s.blend, s.alpha) {
            self.record_see_through_sprite(store, s, &q, Some(b));
            self.draw_quad(store, &q, false, false, 0, Some(b));
            return;
        }
        let id = self.pick_id(PickEntry {
            kind: PICK_SPRITE,
            tag: s.tag,
            cell_x: -1,
            cell_z: -1,
            level: -1,
            side: -1,
            part: Part::WALL,
        });
        if self.options.lighting && s.flags & SPRITE_NO_SHADOW == 0 && s.texture >= 0 {
            if s.flags & SPRITE_BILLBOARD != 0 {
                let (texture, scroll) = self.resolve_texture(store, s.texture);
                self.billboards.push(ShadowBillboard {
                    base,
                    width: s.width,
                    height: s.height,
                    texture: texture as usize,
                    flip: s.flags & SPRITE_FLIP_X != 0,
                    scroll,
                    alpha: 1.0,
                });
                self.draw_quad(store, &q, false, false, id, None);
                return;
            }
            self.draw_quad(store, &q, false, true, id, None);
            return;
        }
        self.draw_quad(store, &q, false, false, id, None);
    }

    /// Draw a triangle list (three vertices per triangle), flat-shaded with face normals.
    pub fn draw_triangles(
        &mut self,
        store: &Textures,
        verts: &[Vertex],
        texture: i32,
        light: f32,
        cull: bool,
    ) {
        self.draw_triangles_ex(
            store,
            verts,
            texture,
            light,
            cull,
            true,
            0,
            1.0,
            crate::blend::BLEND_NONE,
        );
    }

    /// Like `draw_triangles`; `cast` = false keeps the mesh out of the shadow casters, `tag` is reported by `pick`.
    /// `blend` BLEND_ALPHA / BLEND_ADD with `alpha` draws it see-through (then no shadow, not pickable).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_triangles_ex(
        &mut self,
        store: &Textures,
        verts: &[Vertex],
        texture: i32,
        light: f32,
        cull: bool,
        cast: bool,
        tag: u32,
        alpha: f32,
        blend: i32,
    ) {
        let d = MeshDraw {
            texture,
            light,
            cull,
            cast,
            tag,
            alpha,
            blend,
        };
        self.draw_tris(store, verts, None, &d);
    }

    /// Draw a mesh with its cached face normals; the same image as `draw_triangles_ex` with
    /// the mesh's vertices and `d`'s parameters.
    pub fn draw_mesh(&mut self, store: &Textures, mesh: &Mesh, d: &MeshDraw) {
        self.draw_tris(store, mesh.vertices(), Some(mesh.normals()), d);
    }

    /// Shared body: `normals` holds one normal per triangle, or `None` to compute them here.
    fn draw_tris(
        &mut self,
        store: &Textures,
        verts: &[Vertex],
        normals: Option<&[Vec3]>,
        d: &MeshDraw,
    ) {
        let MeshDraw {
            texture,
            light,
            cull,
            cast,
            tag,
            alpha,
            blend,
        } = *d;
        if !self.frame_open {
            return;
        }
        let Some(view) = self.view else { return };
        if texture < 0 {
            return;
        }
        let blend = self.next_blend(blend, alpha);
        let stipple = self.stipple_alpha(blend);
        let cast = cast && (blend.is_none() || stipple.is_some());
        let id = if blend.is_some() {
            0
        } else {
            self.pick_id(PickEntry {
                kind: PICK_MESH,
                tag,
                cell_x: -1,
                cell_z: -1,
                level: -1,
                side: -1,
                part: Part::WALL,
            })
        };
        let (texture, off) = self.resolve_texture(store, texture);
        let [du, dv] = off.unwrap_or([0.0, 0.0]);
        let scrolled = off.is_some();
        let Some(tex) = store.as_slice().get(texture as usize) else {
            return;
        };
        let p = Self::proj(&view);
        let m_base = Material {
            texture: tex,
            wrap: true,
            cull_back: cull,
            normal: Vec3::default(),
            lod: self.options.texture_lod,
            lod_bias: self.options.lod_bias,
            lod_dither: self.options.lod_dither,
            face_lod: f32::NAN,
            id,
            blend,
        };
        for (k, t) in verts.as_chunks::<3>().0.iter().enumerate() {
            let w: [Vec3; 3] = std::array::from_fn(|i| Vec3::new(t[i].x, t[i].y, t[i].z));
            let normal = match normals {
                Some(n) => n[k],
                None => face_normal(t),
            };
            if cast && self.options.lighting {
                self.casters.push(ShadowCaster {
                    tri: w,
                    uv: std::array::from_fn(|i| {
                        if scrolled {
                            [t[i].u + du, t[i].v + dv]
                        } else {
                            [t[i].u, t[i].v]
                        }
                    }),
                    texture: texture as usize,
                    wrap: true,
                    alpha: stipple.unwrap_or(1.0),
                    sun_only: false,
                });
            }
            let cv: [ClipVert; 3] = std::array::from_fn(|i| ClipVert {
                pos: view.to_view(w[i]),
                u: if scrolled { t[i].u + du } else { t[i].u },
                v: if scrolled { t[i].v + dv } else { t[i].v },
                light,
            });
            let m = Material { normal, ..m_base };
            draw_triangle(&mut self.gbuf, &p, &cv, &m);
        }
    }
}

#[cfg(test)]
mod grid_mesh_tests {
    use super::*;

    fn scene() -> (Renderer, GridMap) {
        let mut r = Renderer::new(96, 64).unwrap();
        let px: Vec<u8> = (0..16u32)
            .flat_map(|i| [(i * 16) as u8, 90, (255 - i * 16) as u8, 255])
            .collect();
        let t = r.add_texture(Texture::from_rgba(4, 4, &px).unwrap());
        let mut g = GridMap::with_levels(8, 8, 2, 1.0);
        for (i, c) in g.cells_mut().iter_mut().enumerate() {
            c.floor_texture = t;
            c.side_texture = t;
            c.floor_height = (i % 3) as f32 * 0.25;
            if i % 11 == 0 {
                c.walls[i % 4].texture = t;
                c.walls[i % 4].alpha = if i % 2 == 0 { 0.5 } else { 1.0 };
            }
        }
        (r, g)
    }

    type Frame = (Vec<u8>, Vec<Option<(i32, i32, i32, i32)>>);

    fn frame(r: &mut Renderer, g: &GridMap, mesh: Option<&GridMesh>) -> Frame {
        let cam = Camera {
            position: Vec3::new(4.0, 1.2, 7.5),
            ..Camera::default()
        };
        r.begin(&cam);
        match mesh {
            Some(m) => r.draw_grid_mesh(g, m),
            None => r.draw_grid(g),
        }
        r.end();
        let picks = (0..64)
            .map(|i| {
                r.pick(i * 3 % 96, i)
                    .map(|p| (p.cell_x, p.cell_z, p.level, p.side))
            })
            .collect();
        (r.rgba().to_vec(), picks)
    }

    #[test]
    fn cached_grid_draws_the_same_image_and_picks() {
        let (mut r, mut g) = scene();
        r.options.pick = true;
        let mut mesh = GridMesh::new();
        mesh.refresh(&mut g);
        let fresh = frame(&mut r, &g, None);
        assert!(fresh.1.iter().any(Option::is_some));
        assert_eq!(frame(&mut r, &g, Some(&mesh)), fresh);
        // a stale mesh is ignored rather than drawn
        g.cell_mut(4, 5).unwrap().walls[0].texture = 0;
        let fresh = frame(&mut r, &g, None);
        assert_eq!(frame(&mut r, &g, Some(&mesh)), fresh);
        mesh.refresh(&mut g);
        assert_eq!(frame(&mut r, &g, Some(&mesh)), fresh);
    }
}

#[cfg(test)]
mod mesh_tests {
    use super::*;
    use crate::blend::{BLEND_ADD, BLEND_ALPHA};

    type Frame = (Vec<u8>, Vec<Option<u32>>, Vec<ShadowCaster>);

    fn frame(r: &mut Renderer, verts: &[Vertex], mesh: Option<&Mesh>, d: &MeshDraw) -> Frame {
        r.begin(&Camera::default());
        match mesh {
            Some(m) => r.draw_mesh(m, d),
            None => r.draw_triangles_ex(
                verts, d.texture, d.light, d.cull, d.cast, d.tag, d.alpha, d.blend,
            ),
        }
        let casters = r.casters.clone();
        r.end();
        let picks = (0..64)
            .map(|i| r.pick(i * 3 % 96, i).map(|p| p.tag))
            .collect();
        (r.rgba().to_vec(), picks, casters)
    }

    #[test]
    fn cached_normals_draw_the_same_image_picks_and_casters() {
        let mut r = Renderer::new(96, 64).unwrap();
        r.options.pick = true;
        r.options.lighting = true;
        let px: Vec<u8> = (0..16u32)
            .flat_map(|i| [(i * 16) as u8, 90, (255 - i * 16) as u8, 255])
            .collect();
        let t = r.add_texture(Texture::from_rgba(4, 4, &px).unwrap());
        // a bumpy fan in front of the camera, both windings, so culling and normals matter
        let mut verts = Vec::new();
        for k in 0..12 {
            let a = k as f32 * 0.5;
            let p = |x: f32, y: f32, z: f32, u: f32| Vertex { x, y, z, u, v: y };
            let (x0, x1) = (a.cos() * 2.0, (a + 0.5).cos() * 2.0);
            let (y0, y1) = (a.sin() * 1.5, (a + 0.5).sin() * 1.5);
            let tri = [
                p(0.0, 0.0, -3.0, 0.5),
                p(x0, y0, -4.0 + 0.1 * k as f32, 0.0),
                p(x1, y1, -4.2, 1.0),
            ];
            if k % 2 == 0 {
                verts.extend(tri);
            } else {
                verts.extend([tri[0], tri[2], tri[1]]);
            }
        }
        verts.push(verts[0]); // trailing partial triangle is ignored on both paths
        let mesh = Mesh::new(&verts);
        let base = MeshDraw::new(t, 0.8, true);
        for d in [
            base,
            MeshDraw {
                cull: false,
                tag: 7,
                ..base
            },
            MeshDraw {
                blend: BLEND_ALPHA,
                alpha: 0.5,
                ..base
            },
            MeshDraw {
                blend: BLEND_ADD,
                alpha: 0.7,
                cast: false,
                ..base
            },
        ] {
            let fresh = frame(&mut r, &verts, None, &d);
            assert_eq!(frame(&mut r, &verts, Some(&mesh), &d), fresh, "{d:?}");
        }
        let opaque = frame(
            &mut r,
            &verts,
            None,
            &MeshDraw {
                cull: false,
                tag: 7,
                ..base
            },
        );
        assert!(opaque.1.contains(&Some(7)));
        assert!(!opaque.2.is_empty());
    }
}
