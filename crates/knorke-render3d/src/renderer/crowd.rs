//! Crowds (`Scene3d::crowds`): one draw call for a mesh at many places. The places lie on the GPU and are written only
//! when they change; the wind bends the mesh in the vertex program (`scene3d_crowd.hlsli`).
use super::*;
use knorke_scene3d::Wind;
use knorke_scene3d::crowd::{Crowd, Placement};
use knorke_scene3d::mesh::MeshDraw;

/// `Place` of `scene3d_crowd.hlsli`.
type GpuPlace = [[f32; 4]; 3];

/// `CrowdDraw` of `scene3d_crowd.hlsli`.
pub(super) type CrowdUniform = [[f32; 4]; 2];

/// The places of a crowd at the revisions they were written from.
#[derive(Debug)]
pub(super) struct GpuCrowd<'d> {
    revision: Revision,
    mesh: Revision,
    pub(super) places: Buffer<'d>,
    /// Around all of them, however the wind bends them.
    pub(super) bounds: Bounds,
    /// Of the largest of them.
    pub(super) scale: f32,
}

/// One draw of a crowd into the picture or a shadow map.
#[derive(Clone, Copy, Debug)]
pub(super) struct CrowdDraw {
    pub(super) crowd: Handle<Crowd>,
    pub(super) mesh: Handle<Mesh>,
    pub(super) vertices: u32,
    pub(super) count: u32,
    /// du, dv, light or caster alpha, texture id (bits).
    pub(super) params: [f32; 4],
    pub(super) uniform: CrowdUniform,
}

fn gpu_place((k, p): (usize, &Placement)) -> GpuPlace {
    let t = p.tint.to_linear();
    let own = knorke_types::unit_f32(knorke_types::splitmix64(k as u64));
    [
        [p.at.x, p.at.y, p.at.z, p.scale],
        [p.turn.x, p.turn.y, p.turn.z, p.turn.w],
        [t.r, t.g, t.b, own],
    ]
}

/// How `wind` bends a crowd by `bend` at `time`.
fn uniform(wind: &Wind, bend: f32, sight: f32, time: f64) -> CrowdUniform {
    let speed = wind.velocity.x.hypot(wind.velocity.z);
    if speed * bend <= 0.0 {
        return [[0.0; 4], [0.0, 0.0, 0.0, sight]];
    }
    let come = |rate: f64| (time * rate).rem_euclid(core::f64::consts::TAU) as f32;
    // the first two are the waves of `Stand`, carried by the wind
    let gusts = [0.7, 1.9].map(|per_unit| come(per_unit * f64::from(speed)));
    [
        [
            wind.velocity.x / speed,
            wind.velocity.z / speed,
            bend * speed,
            wind.gusts.clamp(0.0, 1.0),
        ],
        [gusts[0], gusts[1], come(2.8), sight],
    ]
}

impl<'d> Renderer3d<'d> {
    /// Plans the draws of crowd `handle`; `heights` takes the height range of what casts.
    pub(super) fn prepare_crowd(
        &mut self,
        frame: &Frame3d<'_>,
        handle: Handle<Crowd>,
        d: &MeshDraw,
        casting: bool,
        heights: &mut (f32, f32),
    ) -> Result<(), Diagnostic> {
        let scene = frame.scene;
        let Some(crowd) = scene.crowds.get(handle) else {
            return Ok(());
        };
        let of = crowd.mesh();
        let (tex, off) = scene.textures.resolve(d.texture, frame.time);
        let mesh = scene.meshes.get(of).filter(|m| !m.vertices().is_empty());
        let Some(mesh) = mesh.filter(|_| scene.textures.get(tex).is_some()) else {
            return Ok(());
        };
        if crowd.places().is_empty() {
            return Ok(());
        }
        if self
            .meshes
            .get(of)
            .is_none_or(|m| m.revision != mesh.revision())
        {
            self.write_mesh(of, mesh)?;
        }
        if self
            .crowds
            .get(handle)
            .is_none_or(|c| (c.revision, c.mesh) != (crowd.revision(), mesh.revision()))
        {
            self.write_crowd(handle, crowd, mesh)?;
        }
        let written = self.crowds.get(handle);
        let bounds = written.ok_or_else(|| not_prepared("a crowd"))?.bounds;
        let [du, dv] = off.unwrap_or_default();
        let mut draw = CrowdDraw {
            crowd: handle,
            mesh: of,
            vertices: mesh.vertices().len() as u32,
            count: crowd.places().len() as u32,
            params: [du, dv, d.light, f32::from_bits(tex as u32)],
            uniform: uniform(&scene.wind, crowd.bend, d.sight, frame.time),
        };
        if casting && d.cast {
            merge(heights, (bounds.0.y, bounds.1.y));
            let mut cast = draw;
            cast.params[2] = 1.0;
            cast.uniform[1][3] = 0.0; // a shadow does not end with the sight range
            self.shadow_draws.push(ShadowDraw::Crowd(cast));
        }
        if !shows(&frame.view, &bounds, d.sight) {
            self.stats.culled += 1;
            return Ok(());
        }
        draw.params[3] = unlit(d.channels, tex as u32);
        let cull = d.cull && !self.both_sides;
        let program = CROWD + 2 * usize::from(mesh.vertex_normals().is_some()) + usize::from(!cull);
        let program = program + if self.surfaces { CROWD_NORMALS } else { 0 } + self.rich;
        self.pipelines
            .get(&mut self.shaders, program, self.scene_format)?;
        self.draws.push(Draw::Crowd(program, draw));
        Ok(())
    }

    fn write_crowd(
        &mut self,
        handle: Handle<Crowd>,
        crowd: &Crowd,
        mesh: &Mesh,
    ) -> Result<(), Diagnostic> {
        self.place_scratch.clear();
        self.place_scratch
            .extend(crowd.places().iter().enumerate().map(gpu_place));
        let mut places = match self.crowds.remove(handle) {
            Some(c) => c.places,
            None => Buffer::new(self.gpu, "crowd"),
        };
        places.write(bytemuck::cast_slice(&self.place_scratch))?;
        let far = |v: &knorke_scene3d::Vertex| Vec3::new(v.x, v.y, v.z).length();
        // bent, the top comes to lie beside the farthest side at most
        let reach = 1.42 * mesh.vertices().iter().map(far).fold(0.0, f32::max);
        let ends = crowd.places().iter().flat_map(|p| {
            let reach = Vec3::splat(reach * p.scale.abs());
            [p.at - reach, p.at + reach]
        });
        let written = GpuCrowd {
            revision: crowd.revision(),
            mesh: mesh.revision(),
            places,
            bounds: bounds(ends),
            scale: crowd.places().iter().fold(0.0, |s, p| s.max(p.scale.abs())),
        };
        self.crowds.insert(handle, written);
        self.uploads.push(Upload::Crowd(handle));
        self.stats.mesh_uploads += 1;
        self.pipelines
            .get(&mut self.shaders, SHADOW_CROWD, SHADOW_FORMAT)?;
        Ok(())
    }

    /// The vertices and places draw `d` reads.
    pub(super) fn crowd_buffers(&self, d: &CrowdDraw) -> Result<[BufferRef<'_>; 2], Diagnostic> {
        let mesh = self.meshes.get(d.mesh);
        let crowd = self.crowds.get(d.crowd);
        Ok([
            mesh.ok_or_else(|| not_prepared("a mesh"))?
                .buffer
                .buffer()?,
            crowd
                .ok_or_else(|| not_prepared("a crowd"))?
                .places
                .buffer()?,
        ])
    }

    /// Whether crowd draw `d` can cast on what lies no farther than `reach` from `at`.
    pub(super) fn crowd_reaches(&self, d: &CrowdDraw, at: Vec3, reach: f32) -> bool {
        self.crowds.get(d.crowd).is_some_and(|c| {
            let near = at.max(c.bounds.0).min(c.bounds.1);
            near.distance(at) <= reach
        })
    }
}

impl GpuCrowd<'_> {
    pub(super) fn bounds(&self) -> Bounds {
        self.bounds
    }

    /// Adds what the places look like to `h`.
    pub(super) fn hash_into(&self, h: &mut StableHasher) {
        h.write_u64(self.revision.0);
        h.write_u64(self.mesh.0);
    }
}
