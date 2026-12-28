//! Skinned meshes (3D-3 C13): the rest pose lies on the GPU once per figure, a frame uploads
//! only the joints of each posed mesh, and one compute pass a mesh (`scene3d_skin.comp`) writes
//! the vertices every other pass reads.

use knorke_gpu::sys::gpu::SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ;
use knorke_gpu::{Compute64, ComputeInput, Storage};
use knorke_scene3d::mesh::{Hard, JointMotion, PRESSES, Pose, Press, SOAKS, Skin, Soak};

use super::*;

/// A posed mesh has fewer joints than the skin of its body names.
pub const RENDER3D_POSE: DiagnosticCode = DiagnosticCode::new("knorke.render3d.mesh.pose");

/// The vertices of a mesh as the draws read them.
#[derive(Debug)]
pub(super) enum Vertices<'d> {
    Written(Buffer<'d>),
    /// By the compute pass.
    Posed(Storage<'d>),
}

impl Vertices<'_> {
    pub(super) fn buffer(&self) -> Result<BufferRef<'_>, Diagnostic> {
        match self {
            Self::Written(b) => b.buffer(),
            Self::Posed(s) => Ok(s.buffer()),
        }
    }

    pub(super) fn bytes(&self) -> u32 {
        match self {
            Self::Written(b) => b.bytes,
            Self::Posed(s) => s.buffer().size(),
        }
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        match self {
            Self::Written(b) => held.buffer(b),
            Self::Posed(s) => held.storage("posed mesh", s),
        }
    }
}

/// One vertex of a rest pose as `scene3d_skin.comp` reads it: a `MeshVertex`, then four joints
/// and four weights, 16 bits each, then where it goes when wet and, packed, the normal there and
/// how covered it is.
type SkinVertex = [[u32; 4]; 4];

struct Body<'d> {
    revision: Revision,
    rest: Buffer<'d>,
}

struct Job {
    mesh: Handle<Mesh>,
    body: Handle<Mesh>,
    vertices: u32,
    /// In `Skins::joints`.
    first: u32,
    /// Wet places in `Skins::soaks`: the first and how many.
    soaks: [u32; 2],
    /// The same of `Skins::presses`.
    presses: [u32; 2],
}

/// From the first posed mesh on.
pub(super) struct Skins<'d> {
    kernel: Compute64<'d>,
    bodies: HandleMap<Mesh, Body<'d>>,
    /// Rest poses to upload.
    fresh: Vec<Handle<Mesh>>,
    /// The poses the next `record` takes, and their joints.
    jobs: Vec<Job>,
    joints: Vec<JointMotion>,
    soaks: Vec<Soak>,
    presses: Vec<Press>,
    table: Buffer<'d>,
}

fn skin_vertices(mesh: &Mesh, skin: &Skin) -> impl Iterator<Item = SkinVertex> {
    let pair = |a: u16, b: u16| u32::from(a) | u32::from(b) << 16;
    // three of 9 bits and one of 4; no cloth: 0
    let nine = |v: f32| (v.clamp(-1.0, 1.0) * 255.0 + 255.0).round() as u32;
    let clung = move |i: usize| {
        mesh.clung().get(i).map_or([0; 4], |c| {
            let n = nine(c.normal.x) | nine(c.normal.y) << 9 | nine(c.normal.z) << 18;
            let covered = (c.covered.clamp(0.0, 1.0) * 8.0).round() as u32;
            let [x, y, z] = [c.by.x, c.by.y, c.by.z].map(f32::to_bits);
            [x, y, z, n | covered << 27 | 1 << 31]
        })
    };
    mesh_vertices(mesh)
        .zip(skin.joints().iter().zip(skin.weights()))
        .enumerate()
        .map(move |(i, ([a, b], (j, w)))| {
            let w = w.map(|w| (w.clamp(0.0, 1.0) * 65535.0).round() as u16);
            [
                a.map(f32::to_bits),
                b.map(f32::to_bits),
                [
                    pair(j[0], j[1]),
                    pair(j[2], j[3]),
                    pair(w[0], w[1]),
                    pair(w[2], w[3]),
                ],
                clung(i),
            ]
        })
}

impl<'d> Renderer3d<'d> {
    /// Plans mesh `handle` as `body` in `pose` for the next `record`.
    pub(super) fn write_pose(
        &mut self,
        handle: Handle<Mesh>,
        revision: Revision,
        pose: &Pose,
        body: &Mesh,
        skin: &Skin,
    ) -> Result<(), Diagnostic> {
        if pose.joints().len() < skin.joint_count() {
            return Err(Diagnostic::error(
                RENDER3D_POSE,
                format!(
                    "a pose of {} joints for a skin on {}",
                    pose.joints().len(),
                    skin.joint_count()
                ),
            ));
        }
        let gpu = self.gpu;
        if self.skins.is_none() {
            self.skins = Some(Skins {
                kernel: Compute64::new(&self.shaders, "scene3d_skin.comp")?,
                bodies: HandleMap::new(),
                fresh: Vec::new(),
                jobs: Vec::new(),
                joints: Vec::new(),
                soaks: Vec::new(),
                presses: Vec::new(),
                table: Buffer::with_usage(gpu, SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ, "joints"),
            });
        }
        let (buffer, kept) = self.take_vertices(handle);
        let skins = self.skins.as_mut().expect("just made");
        let of = pose.body();
        if skins
            .bodies
            .get(of)
            .is_none_or(|b| b.revision != body.revision())
        {
            let mut rest =
                Buffer::with_usage(gpu, SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ, "rest pose");
            let data: Vec<SkinVertex> = skin_vertices(body, skin).collect();
            rest.write(bytemuck::cast_slice(&data))?;
            let revision = body.revision();
            skins.bodies.insert(of, Body { revision, rest });
            skins.fresh.push(of);
            self.stats.mesh_uploads += 1;
        }
        let vertices = body.vertices().len() as u32;
        let bytes = vertices * size_of::<MeshVertex>() as u32;
        let buffer = match buffer {
            Some(Vertices::Posed(s)) if s.buffer().size() == bytes => s,
            _ => Storage::computed(gpu, bytes)?,
        };
        let (low, high) = skin.bounds(pose.joints());
        self.meshes.insert(
            handle,
            GpuMesh {
                revision,
                buffer: Vertices::Posed(buffer),
                centre: (low + high) * 0.5,
                bounds: (low, high),
                kept,
            },
        );
        skins.jobs.push(Job {
            mesh: handle,
            body: of,
            vertices,
            first: skins.joints.len() as u32,
            soaks: [skins.soaks.len(), pose.soaks().len()].map(|n| n as u32),
            presses: [skins.presses.len(), pose.presses().len()].map(|n| n as u32),
        });
        skins.joints.extend_from_slice(pose.joints());
        skins.soaks.extend_from_slice(pose.soaks());
        skins.presses.extend_from_slice(pose.presses());
        self.stats.skinned += vertices;
        Ok(())
    }
}

impl Skins<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        self.bodies.iter().for_each(|(_, b)| held.buffer(&b.rest));
        held.buffer(&self.table);
    }
}

impl<'d> Skins<'d> {
    /// At the start of a frame.
    pub(super) fn retain(&mut self, scene: &Scene3d) {
        self.bodies.retain_live(|h| scene.meshes.contains(h));
        self.fresh.retain(|&h| scene.meshes.contains(h));
        self.jobs.retain(|j| scene.meshes.contains(j.mesh));
    }

    /// At the end of `prepare`.
    pub(super) fn write(&mut self) -> Result<(), Diagnostic> {
        if self.jobs.is_empty() {
            return Ok(());
        }
        self.table.write(bytemuck::cast_slice(&self.joints))
    }

    pub(super) fn upload(&mut self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        for h in self.fresh.drain(..) {
            let body = self.bodies.get(h);
            body.ok_or_else(|| not_prepared("a rest pose"))?
                .rest
                .upload(copy)?;
        }
        if !self.jobs.is_empty() {
            self.table.upload(copy)?;
        }
        Ok(())
    }

    /// Writes the vertices of the planned poses.
    pub(super) fn run(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        meshes: &HandleMap<Mesh, GpuMesh<'d>>,
    ) -> Result<(), Diagnostic> {
        for j in self.jobs.drain(..) {
            let rest = self.bodies.get(j.body);
            let rest = rest.ok_or_else(|| not_prepared("a rest pose"))?;
            let mesh = meshes.get(j.mesh).ok_or_else(|| not_prepared("a mesh"))?;
            let [from, count] = j.soaks;
            let mut job = [[0_u32; 4]; 1 + 2 * SOAKS + 3 * PRESSES];
            job[0] = [j.vertices, j.first, count, j.presses[1]];
            let soaks = &self.soaks[from as usize..(from + count) as usize];
            for (to, s) in job[1..].as_chunks_mut::<2>().0.iter_mut().zip(soaks) {
                to[0] = [s.at.x, s.at.y, s.at.z, s.radius].map(f32::to_bits);
                let much = if s.slime { -s.much } else { s.much };
                to[1] = [s.run, much, 0.0, 0.0].map(f32::to_bits);
            }
            let [from, count] = j.presses.map(|n| n as usize);
            let to = job[1 + 2 * SOAKS..].as_chunks_mut::<3>().0.iter_mut();
            for (to, p) in to.zip(&self.presses[from..from + count]) {
                let four = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
                *to = match p.by {
                    Hard::Bone([(a, r), (b, s)]) => {
                        [four(a, r), four(b, s), [0.0, 0.0, 0.0, p.bulge]]
                    }
                    Hard::Ball(at, r) => [four(at, r), four(at, r), [1.0, 0.0, 0.0, p.bulge]],
                    // no ball is less than nothing
                    Hard::Box(at, half, q) => {
                        [four(at, -1.0), four(half, p.bulge), [q.x, q.y, q.z, q.w]]
                    }
                }
                .map(|v| v.map(f32::to_bits));
            }
            self.kernel.run(
                cmd,
                ComputeInput::Buffers(&[rest.rest.buffer()?, self.table.buffer()?]),
                mesh.buffer.buffer()?,
                bytemuck::cast_slice(&job),
                j.vertices.div_ceil(64),
            )?;
        }
        self.joints.clear();
        self.soaks.clear();
        self.presses.clear();
        Ok(())
    }
}
