//! What the items of a frame's list become: its draws, the transparent entries the renderer sorts
//! and the shadow casters.

use super::*;
use knorke_scene3d::mesh::{MeshDraw, Pose, Skin};
use knorke_scene3d::{HairShow, Sun, Wet};

/// What every item of a frame is collected with.
#[derive(Clone, Copy)]
pub(super) struct Collect<'a> {
    pub frame: &'a Frame3d<'a>,
    pub light: &'a FrameLight,
    /// Of the target.
    pub size: (u32, u32),
    /// The sun, if it casts shadows.
    pub sun: Option<Sun>,
    /// Anything casts: the sun or a picked point light.
    pub casting: bool,
    /// Its bits.
    pub material_count: f32,
}

impl Collect<'_> {
    /// The alpha of a see-through caster as the CPU's `stipple_alpha` (lighting is on while
    /// anything casts): alpha blended draws with some alpha, at most 1.
    fn stipple(&self, alpha: f32) -> Option<f32> {
        (self.frame.options.shadow_stipple && alpha > 0.0).then_some(if alpha < 1.0 {
            alpha
        } else {
            1.0
        })
    }

    fn grid_params(&self, farthest: f32, first: usize) -> GridParams {
        let eye = self.frame.view.eye;
        let first = f32::from_bits(first as u32);
        let count = self.material_count;
        [eye.x, eye.z, farthest, count, first, 0.0, 0.0, 0.0]
    }

    /// How far the column of `quad` is from the eye, as the grid shader (and the CPU grid loop)
    /// applies the draw distance.
    fn column_distance(&self, quad: &GridQuad) -> f32 {
        let eye = self.frame.view.eye;
        let (x, z) = (quad[5][2] - eye.x, quad[5][3] - eye.z);
        (x * x + z * z).sqrt()
    }

    fn view_depth(&self, at: Vec3) -> f32 {
        self.frame.view.to_view(at).z
    }
}

/// A mesh of the list that is drawn.
#[derive(Clone, Copy)]
struct MeshItem<'a> {
    handle: Handle<Mesh>,
    draw: &'a MeshDraw,
    mesh: &'a Mesh,
    /// A posed mesh draws the triangles of its body.
    posed: Option<(&'a Pose, &'a Mesh, &'a Skin)>,
    /// du, dv, light, texture id (bits)
    params: [f32; 4],
}

impl<'a> MeshItem<'a> {
    fn body(&self) -> &'a Mesh {
        self.posed.map_or(self.mesh, |(_, body, _)| body)
    }

    fn vertices(&self) -> u32 {
        self.body().vertices().len() as u32
    }
}

/// `wet` as the last four of the parameters of [`Draw::Mesh`]: up to which height, how much and
/// slime, what shows through, and what is worn there.
fn wet_params(wet: &Wet) -> [f32; 4] {
    let u = wet.under;
    // whole numbers this large are exact
    let under = u32::from(u.r) | u32::from(u.g) << 8 | u32::from(u.b) << 16;
    // the lining with 5 bits each, how much shows of both with 4
    let l = wet.lining;
    let bits = |v: u8, n: u32| u32::from(v) >> (8 - n);
    // `TakeMuch` of scene3d_strand.hlsli
    let s = wet.slime;
    let much = (255.0 * wet.much.clamp(0.0, 1.0)).round() as u32;
    let slime = bits(s.r, 5) << 8 | bits(s.g, 5) << 13 | bits(s.b, 5) << 18;
    let much = much | slime | u32::from(s.a > 0) << 23;
    let lining = bits(l.r, 5) | bits(l.g, 5) << 5 | bits(l.b, 5) << 10;
    let lining = lining | bits(u.a, 4) << 15 | bits(l.a, 4) << 19;
    [wet.to, much as f32, under as f32, lining as f32]
}

impl<'d> Renderer3d<'d> {
    /// Collects the whole list in its order; returns the height range of its casters.
    pub(super) fn collect_items(&mut self, c: Collect<'_>) -> Result<(f32, f32), Diagnostic> {
        let mut heights = NO_HEIGHTS;
        // the CPU's frame budget counts every particle handed to drawing, drawn or not
        let mut particles = 0usize;
        for item in c.frame.list.items() {
            match *item {
                DrawItem::Grid(handle) => self.collect_grid(c, handle, &mut heights)?,
                DrawItem::Mesh(handle, ref draw) => {
                    self.collect_mesh(c, handle, draw, &mut heights)?;
                }
                DrawItem::Sprite(ref sprite) => self.collect_sprite(c, sprite, &mut heights),
                DrawItem::Emitters(grid) => self.collect_emitters(c, grid, &mut particles),
                DrawItem::Particle(ref p) => {
                    if particles < PARTICLE_BUDGET {
                        particles += 1;
                        self.push_particle(c.frame, c.light, p, 1.0, c.size);
                    }
                }
            }
        }
        Ok(heights)
    }

    fn collect_grid(
        &mut self,
        c: Collect<'_>,
        handle: Handle<SceneGrid>,
        heights: &mut (f32, f32),
    ) -> Result<(), Diagnostic> {
        let Some(grid) = c.frame.scene.grids.get(handle) else {
            return Ok(());
        };
        if !grid.mesh().is_current(&grid.map) {
            return Err(Diagnostic::error(
                RENDER3D_STALE_GRID,
                "a grid changed after Scene3d::prepare",
            ));
        }
        if self.grids.get(handle).is_none() {
            self.grids.insert(handle, GpuGrid::default());
        }
        let written = self.write_grid(handle, grid).and_then(|()| {
            if c.casting {
                self.write_shadow_quads(handle, grid)
            } else {
                Ok(())
            }
        });
        if let Err(e) = written {
            // its chunks count as written: start over next frame
            self.grids.remove(handle);
            return Err(e);
        }
        let cell_size = grid.map.cell_size;
        let limit = c.frame.options.draw_distance;
        let farthest = if limit > 0.0 {
            limit + cell_size
        } else {
            f32::INFINITY
        };
        if c.casting {
            self.cast_grid(c, handle, cell_size, farthest, heights)?;
        }
        let g = self
            .grids
            .get(handle)
            .ok_or_else(|| not_prepared("a grid"))?;
        for (chunk, &quads) in g.quads.iter().enumerate() {
            if quads > 0 {
                self.draws.push(Draw::Grid {
                    grid: handle,
                    chunk: chunk as u32,
                    vertices: quads * 6,
                    params: c.grid_params(farthest, 0),
                });
            }
        }
        for &(quad, alpha) in g.glass.iter().flatten() {
            if c.column_distance(&quad) > farthest {
                continue;
            }
            let what = GlassKind::Quad {
                quad,
                cull: true,
                alpha,
                add: false,
            };
            push_glass(&mut self.glass, c.view_depth(quad_centre(&quad)), what);
        }
        Ok(())
    }

    /// The casters of a written grid. The CPU grid loop records those of the columns it draws and
    /// of those within the shadow box; the shadow-only quads of the latter only.
    fn cast_grid(
        &mut self,
        c: Collect<'_>,
        handle: Handle<SceneGrid>,
        cell_size: f32,
        farthest: f32,
        heights: &mut (f32, f32),
    ) -> Result<(), Diagnostic> {
        let g = self
            .grids
            .get(handle)
            .ok_or_else(|| not_prepared("a grid"))?;
        let near_sun = c.frame.options.shadow_half + cell_size;
        let cast = if c.frame.options.draw_distance > 0.0 {
            farthest.max(near_sun)
        } else {
            f32::INFINITY
        };
        let chunks = g.quads.iter().zip(&g.shadow_quads).enumerate();
        for (chunk, (&quads, &shadow_quads)) in chunks {
            for (shadow_only, n, farthest) in [(false, quads, cast), (true, shadow_quads, near_sun)]
            {
                if n > 0 {
                    self.shadow_draws.push(ShadowDraw::Chunk {
                        grid: handle,
                        chunk: chunk as u32,
                        shadow_only,
                        vertices: n * 6,
                        farthest,
                    });
                }
            }
            merge(heights, g.heights[chunk]);
            merge(heights, g.shadow_heights[chunk]);
        }
        // the CPU records every see-through quad of those columns, back faces too, as a stippled
        // caster
        for &(mut quad, alpha) in g.glass.iter().flatten() {
            let Some(alpha) = c.stipple(alpha) else {
                continue;
            };
            if c.column_distance(&quad) > cast {
                continue;
            }
            quad[5][0] = alpha;
            quad[5][1] = f32::from_bits(quad[5][1].to_bits() & !NO_CAST);
            quad_heights(&[quad], heights);
            self.caster_quads.push(quad);
        }
        Ok(())
    }

    fn collect_mesh(
        &mut self,
        c: Collect<'_>,
        handle: Handle<Mesh>,
        draw: &MeshDraw,
        heights: &mut (f32, f32),
    ) -> Result<(), Diagnostic> {
        let scene = c.frame.scene;
        if draw.texture < 0 {
            return Ok(());
        }
        let Some(mesh) = scene.meshes.get(handle) else {
            return Ok(());
        };
        #[cfg(feature = "virtual-geometry")]
        if self
            .streams
            .get(handle)
            .is_some_and(|s| s.revision != mesh.revision())
        {
            self.streams.remove(handle);
        }
        let (texture, offset) = scene.textures.resolve(draw.texture, c.frame.time);
        let [du, dv] = offset.unwrap_or([0.0, 0.0]);
        let item = MeshItem {
            handle,
            draw,
            mesh,
            posed: mesh.pose().and_then(|pose| {
                let body = scene.meshes.get(pose.body())?;
                Some((pose, body, body.skin()?))
            }),
            params: [du, dv, draw.light, f32::from_bits(texture as u32)],
        };
        if scene.textures.get(texture).is_none() || item.body().vertices().is_empty() {
            return Ok(());
        }
        let blend = blend_mode(draw.blend);
        if self.needs_proxy(c, handle, draw, blend.is_some())
            && self
                .meshes
                .get(handle)
                .is_none_or(|m| m.revision != mesh.revision())
        {
            match item.posed {
                Some((pose, body, skin)) => {
                    self.write_pose(handle, mesh.revision(), pose, body, skin)?;
                }
                None => self.write_mesh(handle, mesh)?,
            }
        }
        let Some(add) = blend else {
            return self.collect_solid_mesh(c, item, heights);
        };
        if let Some(alpha) = c
            .stipple(draw.alpha)
            .filter(|_| c.casting && draw.cast && !add)
        {
            self.cast_mesh(handle, item.vertices(), item.params, alpha, heights)?;
        }
        let centre = self
            .meshes
            .get(handle)
            .ok_or_else(|| not_prepared("a mesh"))?
            .centre;
        let what = GlassKind::Mesh {
            mesh: handle,
            vertices: item.vertices(),
            params: item.params,
            cull: draw.cull,
            alpha: draw.alpha,
            add,
        };
        push_glass(&mut self.glass, c.view_depth(centre), what);
        Ok(())
    }

    /// Whether a pass draws the vertices of the mesh itself. The proxy of virtual geometry can be
    /// much larger than the pool for repeated instances, so it is only uploaded for such a pass.
    #[cfg(feature = "virtual-geometry")]
    fn needs_proxy(
        &self,
        c: Collect<'_>,
        handle: Handle<Mesh>,
        draw: &MeshDraw,
        blended: bool,
    ) -> bool {
        self.streams
            .get(handle)
            .is_none_or(|s| blended || (c.casting && draw.cast && s.detail.shadow_texels.is_none()))
    }

    #[cfg(not(feature = "virtual-geometry"))]
    #[allow(clippy::unused_self)] // as with virtual geometry
    fn needs_proxy(&self, _: Collect<'_>, _: Handle<Mesh>, _: &MeshDraw, _: bool) -> bool {
        true
    }

    fn collect_solid_mesh(
        &mut self,
        c: Collect<'_>,
        item: MeshItem<'_>,
        heights: &mut (f32, f32),
    ) -> Result<(), Diagnostic> {
        let MeshItem { handle, draw, .. } = item;
        #[cfg(feature = "virtual-geometry")]
        if let Some(stream) = self.streams.get_mut(handle)
            && !stream.active
        {
            self.active_streams.push(handle);
            stream.prepare(self.frozen.as_ref().unwrap_or(&c.frame.view))?;
        }
        let [du, dv, light, texture] = item.params;
        let wet = wet_params(&draw.wet);
        self.draws.push(Draw::Mesh {
            mesh: handle,
            vertices: item.vertices(),
            params: [du, dv, light, texture, wet[0], wet[1], wet[2], wet[3]],
            cull: draw.cull,
            smooth: item.body().vertex_normals().is_some(),
        });
        if let Some(show) = draw.hairs
            && item.posed.is_some()
        {
            self.collect_hairs(c, item, show, [wet[0], wet[1]])?;
        }
        if !(c.casting && draw.cast) {
            return Ok(());
        }
        #[cfg(feature = "virtual-geometry")]
        if let Some(s) = self
            .streams
            .get(handle)
            .filter(|s| s.detail.shadow_texels.is_some())
        {
            for b in &s.batches {
                let root = &s.records[b.first as usize];
                merge(heights, (root[0][1] - root[1][1], root[0][1] + root[1][1]));
            }
            self.shadow_draws.push(ShadowDraw::Mesh {
                mesh: handle,
                vertices: item.vertices(),
                params: [du, dv, 1.0, texture],
                virtual_pages: true,
            });
            return Ok(());
        }
        self.cast_mesh(handle, item.vertices(), item.params, 1.0, heights)
    }

    /// The single hairs on a posed mesh.
    fn collect_hairs(
        &mut self,
        c: Collect<'_>,
        item: MeshItem<'_>,
        show: HairShow,
        wet: [f32; 2],
    ) -> Result<(), Diagnostic> {
        let (scene, o) = (c.frame.scene, &c.frame.options);
        let Some(hairs) = scene.hairs.get(show.hairs) else {
            return Ok(());
        };
        if scene.textures.get(show.texture).is_none() {
            return Ok(());
        }
        let cards = (item.mesh.revision(), item.body().triangle_count());
        let casts = show.cast && c.casting && item.draw.cast;
        let texels = o.shadow_res.max(1) as f32;
        let sun =
            (casts && c.sun.is_some() && o.shadow_near > 0.0).then(|| 2.0 * o.shadow_near / texels);
        let finest = |at: Vec3| {
            let picked = c.light.picked().iter().filter(|_| casts);
            let lamps = picked.filter_map(|&(id, _)| {
                let l = scene.lights.get(id).filter(|l| l.shadows)?;
                let tan = l.cone.map_or(1.0, |c| c.shape().map_tan());
                let far = (l.pos - at).length();
                HairCast::lamp_texel(far, tan, o.point_shadow_res.max(1))
            });
            lamps.chain(sun).reduce(f32::min)
        };
        let view = &c.frame.view;
        let planned = self.write_hair(item.handle, cards, show, hairs, (view, finest))?;
        let Some((vertices, cast)) = planned else {
            return Ok(());
        };
        self.hair_draws.push(Draw::Hairs {
            mesh: item.handle,
            vertices,
            params: [
                f32::from_bits(hairs.per() as u32),
                f32::from(u8::from(sun.is_some())),
                item.draw.light,
                f32::from_bits(show.texture as u32),
                wet[0],
                wet[1],
                0.0,
                0.0,
            ],
        });
        if casts {
            let sun = sun.map_or(0, |texel| cast.enough(texel));
            self.hair_casts.push((cast, sun));
        }
        Ok(())
    }

    /// An unknown texture is culled in the shader; sprites have no draw distance (as on the CPU).
    fn collect_sprite(&mut self, c: Collect<'_>, s: &Sprite, heights: &mut (f32, f32)) {
        let eye = c.frame.view.eye;
        let mut quad = grid_quad(&s.quad(&c.frame.view), [eye.x, eye.z]);
        // point lights light a billboard as facing them and look up its shadow on its axis (the
        // CPU's BILLBOARD samples); sprites have no draw distance, so the axis takes the column
        // centre's place
        if s.flags & SPRITE_BILLBOARD != 0 {
            quad[5][2] = s.position.x;
            quad[5][3] = s.position.z;
            quad[6][3] = 1.0;
        }
        let blend = blend_mode(s.blend);
        // opaque, or stippled when alpha blended
        let alpha = match blend {
            None => Some(1.0),
            Some(false) => c.stipple(s.alpha),
            Some(true) => None,
        };
        if let Some(alpha) = alpha
            && c.casting
            && s.flags & SPRITE_NO_SHADOW == 0
            && s.texture >= 0
        {
            self.cast_sprite(s, quad, alpha, heights);
        }
        if let Some(add) = blend {
            let what = GlassKind::Quad {
                quad,
                cull: false,
                alpha: s.alpha,
                add,
            };
            push_glass(&mut self.glass, c.view_depth(quad_centre(&quad)), what);
            return;
        }
        match self.draws.last_mut() {
            Some(Draw::Sprites { quads, .. }) => *quads += 1,
            _ => self.draws.push(Draw::Sprites {
                quads: 1,
                params: c.grid_params(f32::INFINITY, self.sprite_quads.len()),
            }),
        }
        self.sprite_quads.push(quad);
    }

    /// A sprite casts as the CPU's `draw_sprite_body` records it: a billboard turned towards each
    /// light, any other one its face.
    fn cast_sprite(&mut self, s: &Sprite, face: GridQuad, alpha: f32, heights: &mut (f32, f32)) {
        if s.flags & SPRITE_BILLBOARD != 0 {
            widen(heights, s.position.y);
            widen(heights, s.position.y + s.height);
            self.billboards.push(Sprite { alpha, ..*s });
        } else {
            let mut caster = face;
            caster[5][0] = alpha;
            quad_heights(&[caster], heights);
            self.caster_quads.push(caster);
        }
    }

    /// The particles of the scene's emitters, as long as the frame's budget lasts.
    fn collect_emitters(
        &mut self,
        c: Collect<'_>,
        grid: Option<Handle<SceneGrid>>,
        particles: &mut usize,
    ) {
        let scene = c.frame.scene;
        if scene.emitters.is_empty() || *particles >= PARTICLE_BUDGET {
            return;
        }
        let grid = grid.and_then(|h| scene.grids.get(h)).map(|g| &g.map);
        let mut emitted = std::mem::take(&mut self.emitted);
        scene.emitters.particles(c.frame.time, grid, &mut emitted);
        for e in emitted.iter().take(PARTICLE_BUDGET - *particles) {
            *particles += 1;
            self.push_particle(c.frame, c.light, &e.particle, e.stretch, c.size);
        }
        self.emitted = emitted;
    }
}
