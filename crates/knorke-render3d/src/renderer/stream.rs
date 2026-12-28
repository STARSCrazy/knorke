//! Budgeted page residency. Host-side prefetch only predicts demand, never decides
//! what to draw. The compute pass can render a different view from the same cache.
use super::*;
use crate::geometry::{Geometry, Node, invalid, vertex};
use knorke_gpu::{
    Compute64, Storage,
    sys::gpu::{SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ, SDL_GPUBufferUsageFlags},
};
use knorke_scene3d::mesh::face_normal;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::Arc;

/// Hard page pool limit and per-update I/O limit. Page zero is pinned.
/// Commands, node metadata, staging and the scene proxy are separate from the page pool.
#[derive(Clone, Copy, Debug)]
pub struct GeometryBudget {
    /// Bytes available for resident, expanded triangle data.
    pub bytes: u32,
    /// Maximum number of detail pages fetched per update.
    pub loads: u32,
    /// Estimated screen-space error in pixels. Zero requests original triangles.
    pub pixels: f32,
}

/// Optional light-space selection and camera LOD hysteresis. Both default off.
#[derive(Clone, Copy, Debug, Default)]
pub struct GeometryDetail {
    /// Maximum estimated error in shadow texels. Zero selects the finest
    /// available cut. None casts the coarse proxy.
    pub shadow_texels: Option<f32>,
    /// Retain refined groups until their error falls below 80% of the threshold.
    pub stable: bool,
}

/// Current usage, independent of how often the mesh appears in the draw list.
#[derive(Clone, Copy, Debug, Default)]
pub struct Residency {
    /// Bytes reserved for resident pages.
    pub bytes: u32,
    /// Pages currently in that pool, including the root.
    pub pages: u32,
    /// Simultaneous page slots, including dedicated slots for large pages.
    pub capacity: u32,
    /// Reachable nodes the GPU evaluates.
    pub candidates: u32,
    /// Requested splits deferred by the pool or the upload budget in the last update.
    pub deferred: u32,
    /// Cumulative replacements of occupied page slots.
    pub evictions: u64,
    /// Cumulative loads of previously evicted pages.
    pub reloads: u64,
    /// Uploaded vertex bytes pending the next record.
    pub pending: u32,
}

/// A static copy in world space. Model indices follow insertion order.
#[derive(Clone, Copy, Debug)]
pub struct GeometryInstance {
    /// Index in the supplied model array.
    pub model: usize,
    /// World-space translation.
    pub offset: Vec3,
}

#[derive(Debug)]
struct Model {
    asset: Geometry,
    base: usize,
    offsets: Vec<Vec3>,
}

#[derive(Debug)]
pub(super) struct Batch {
    pub offset: Vec3,
    pub first: u32,
    pub count: u32,
}

const NONE: usize = usize::MAX;
type Record = [[f32; 4]; 3];
const VERTEX_BYTES: u32 = size_of::<MeshVertex>() as u32;

/// One fixed root, optional dedicated slots for large outliers, then a ring of
/// interchangeable slots. No relocation, compaction or allocation while moving.
#[derive(Debug)]
struct Layout {
    offsets: Vec<u32>,
    first_shared: usize,
    bytes: u32,
}

impl Layout {
    fn plan(
        nodes: &[Node],
        roots: &[usize],
        budget: u32,
        slots: &mut [usize],
    ) -> Result<Self, Diagnostic> {
        let size = |i: usize| nodes[i].vertices as u32 * VERTEX_BYTES;
        let mut offsets = Vec::new();
        let mut root = 0u32;
        for &i in roots {
            slots[i] = offsets.len();
            offsets.push(root);
            root = root
                .checked_add(size(i))
                .filter(|&b| b <= budget)
                .ok_or_else(|| invalid("no space for all geometry roots"))?;
        }
        let mut remaining = budget - root;
        let mut order: Vec<_> = (0..nodes.len()).filter(|&i| slots[i] == NONE).collect();
        order.sort_unstable_by_key(|&i| (Reverse(size(i)), i));
        // After reserving the k largest pages exactly, the next largest is the
        // minimum safe stride for every other page. Maximise interchangeable
        // capacity so a model with many outliers can still follow the camera.
        let (mut fixed, mut shared, mut stride) = (0, 0, 0);
        for (k, &i) in order.iter().enumerate() {
            let width = size(i);
            let count = (remaining / width) as usize;
            if count > shared {
                (fixed, shared, stride) = (k, count, width);
            }
            if width > remaining {
                break;
            }
            remaining -= width;
        }
        // If every page fits, reserve the exact sum, even for irregular sizes.
        if order.iter().map(|&i| u64::from(size(i))).sum::<u64>() <= u64::from(budget - root) {
            (fixed, shared, stride) = (order.len(), 0, 0);
        }
        let first_shared = roots.len() + fixed;
        offsets.reserve(fixed + shared);
        let mut bytes = root;
        for &i in &order[..fixed] {
            slots[i] = offsets.len();
            offsets.push(bytes);
            bytes += size(i);
        }
        for _ in 0..shared {
            offsets.push(bytes);
            bytes += stride;
        }
        debug_assert!(bytes <= budget && offsets.len() <= nodes.len());
        Ok(Self {
            offsets,
            first_shared,
            bytes,
        })
    }
}

#[derive(Debug)]
struct CopyRegion {
    offset: u32,
    at: u32,
    bytes: u32,
}

#[derive(Debug)]
pub(super) struct Stream<'d> {
    loader: Option<Box<GeometryLoader>>,
    token: Arc<()>,
    pub(super) revision: Revision,
    pixels: f32,
    pub(super) detail: GeometryDetail,
    pub(super) generation: u64,
    pub(super) fade: bool,
    metadata_dirty: bool,
    pub(super) pool: Storage<'d>,
    capacity: u32,
    pub(super) indirect: Storage<'d>,
    metadata: UploadBuffer<'d>,
    transfer: UploadBuffer<'d>,
    tree: Vec<(usize, u32)>,
    pub(super) batches: Vec<Batch>,
    history: (u64, u64),
    pub(super) records: Vec<Record>,
    pub(super) active: bool,
    pages: u32,
    deferred: u32,
}

/// Movable I/O and decompression state. A host may run this on its own worker.
/// The renderer continues using the previous complete tree until the loader returns.
#[derive(Debug)]
pub struct GeometryLoader {
    token: Arc<()>,
    models: Vec<Model>,
    seen: Vec<bool>,
    history: (u64, u64),
    budget: GeometryBudget,
    layout: Layout,
    // Both directions let us evict without walking the full on-disk hierarchy.
    slots: Vec<usize>,
    owners: Vec<usize>,
    pinned: Vec<bool>,
    cursor: usize,
    queue: BinaryHeap<(bool, u32, usize, usize)>,
    pending: Vec<CopyRegion>,
    vertices: Vec<MeshVertex>,
    deferred: u32,
    pages: u32,
}

fn support(n: Node, eye: Vec3, a: Vec3) -> f32 {
    let [x, y, z] = n.centre;
    let [dx, dy, dz] = n.extent;
    (Vec3::new(x, y, z) - eye).dot(a) + dx * a.x.abs() + dy * a.y.abs() + dz * a.z.abs()
}

fn priority(n: Node, v: &View) -> Option<f32> {
    let f = v.forward;
    if support(n, v.eye, f) < v.near
        || [
            v.right + f * v.tan_l,
            f * v.tan_r - v.right,
            f * v.tan_t - v.up,
            v.up + f * v.tan_b,
        ]
        .iter()
        .any(|a| support(n, v.eye, *a) < 0.)
    {
        return None;
    }
    let depth = (-support(n, v.eye, f * -1.)).max(v.near);
    Some(n.error * v.focal / depth)
}

impl<'d> Stream<'d> {
    fn new(
        gpu: Gpu<'d>,
        assets: impl IntoIterator<Item = Geometry>,
        instances: &[GeometryInstance],
        budget: GeometryBudget,
    ) -> Result<(Self, Mesh), Diagnostic> {
        let mut nodes = Vec::new();
        let mut roots = Vec::new();
        let mut models = Vec::new();
        let mut largest = 0;
        for asset in assets {
            let base = nodes.len();
            roots.push(base);
            largest = largest.max(asset.page_bytes());
            nodes.extend_from_slice(&asset.nodes);
            models.push(Model {
                asset,
                base,
                offsets: Vec::new(),
            });
        }
        let pages = nodes.len();
        let mut proxy = Vec::new();
        for &GeometryInstance { model, offset } in instances {
            let m = models
                .get_mut(model)
                .ok_or_else(|| invalid("unknown geometry model"))?;
            if ![offset.x, offset.y, offset.z]
                .iter()
                .all(|x| x.is_finite() && x.abs() <= 1e12)
            {
                return Err(invalid("invalid geometry translation"));
            }
            m.offsets.push(offset);
            proxy.extend(m.asset.proxy().vertices().iter().map(|&v| {
                knorke_scene3d::sprite::Vertex {
                    x: v.x + offset.x,
                    y: v.y + offset.y,
                    z: v.z + offset.z,
                    ..v
                }
            }));
        }
        if models.is_empty() || models.iter().any(|m| m.offsets.is_empty()) {
            return Err(invalid("each model needs an instance"));
        }
        let proxy = Mesh::new(&proxy);
        if !budget.pixels.is_finite() || budget.pixels < 0. || budget.loads == 0 {
            return Err(invalid("invalid geometry budget"));
        }
        let mut slots = vec![NONE; pages];
        let layout = Layout::plan(&nodes, &roots, budget.bytes, &mut slots)?;
        let bytes = layout.bytes;
        let size = layout.offsets.len();
        let capacity = size as u32;
        let commands = models
            .iter()
            .try_fold(0usize, |n, m| {
                m.offsets
                    .len()
                    .checked_mul(m.asset.pages().min(size))?
                    .checked_add(n)
            })
            .filter(|&n| n <= 65535 * 64)
            .ok_or_else(|| invalid("too many geometry commands"))? as u32;
        let root_bytes = roots
            .iter()
            .map(|&i| nodes[i].vertices as u32 * VERTEX_BYTES)
            .sum::<u32>();
        let staging = budget
            .loads
            .saturating_mul(largest)
            .saturating_add(root_bytes)
            .min(bytes);
        let mut metadata = UploadBuffer::new(
            gpu,
            SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ,
            commands * 48,
            "geometry tree",
        );
        metadata.reserve(u64::from(commands) * 48)?;
        let mut transfer =
            UploadBuffer::new(gpu, SDL_GPUBufferUsageFlags(0), staging, "geometry pages");
        transfer.reserve(staging.into())?;
        let revision = proxy.revision();
        let token = Arc::new(());
        let mut loader = Box::new(GeometryLoader {
            token: token.clone(),
            models,
            seen: vec![false; pages],
            history: (0, 0),
            budget,
            cursor: layout.first_shared,
            layout,
            slots,
            owners: vec![NONE; size],
            pinned: vec![false; size],
            queue: BinaryHeap::with_capacity(size),
            pending: Vec::with_capacity(size),
            vertices: Vec::with_capacity(staging as usize / 32),
            deferred: 0,
            pages: roots.len() as u32,
        });
        for (slot, m) in loader.models.iter_mut().enumerate() {
            loader.owners[slot] = m.base;
            loader.vertices.extend(mesh_vertices(m.asset.proxy()));
            m.asset.root = Mesh::default();
        }
        loader.pending.push(CopyRegion {
            offset: 0,
            at: 0,
            bytes: root_bytes,
        });
        Ok((
            Self {
                loader: Some(loader),
                token,
                revision,
                pixels: budget.pixels,
                detail: GeometryDetail::default(),
                generation: 0,
                fade: false,
                metadata_dirty: false,
                pool: Storage::graphics(gpu, bytes)?,
                capacity,
                indirect: Storage::indirect(gpu, commands)?,
                metadata,
                transfer,
                tree: Vec::with_capacity(size),
                records: Vec::with_capacity(commands as usize),
                batches: Vec::with_capacity(instances.len()),
                history: (0, 0),
                active: false,
                pages: 0,
                deferred: 0,
            },
            proxy,
        ))
    }
}

impl GeometryLoader {
    fn resident(&self, i: usize) -> bool {
        let slot = self.slots[i];
        slot != NONE && self.owners[slot] == i
    }

    fn next_slot(&mut self) -> Result<usize, Diagnostic> {
        for _ in self.layout.first_shared..self.owners.len() {
            let slot = self.cursor;
            self.cursor += 1;
            if self.cursor == self.owners.len() {
                self.cursor = self.layout.first_shared;
            }
            if !self.pinned[slot] {
                return Ok(slot);
            }
        }
        Err(invalid("no evictable geometry slot"))
    }

    fn load(&mut self, model: usize, i: usize) -> Result<(), Diagnostic> {
        let slot = if self.slots[i] < self.layout.first_shared {
            self.slots[i]
        } else {
            self.next_slot()?
        };
        // Decode before committing an eviction. A failed read leaves the old slot intact.
        let m = &mut self.models[model];
        let points = m.asset.read(i - m.base)?;
        self.history.1 += u64::from(self.seen[i]);
        self.seen[i] = true;
        if self.owners[slot] != NONE {
            self.history.0 += 1;
            self.slots[self.owners[slot]] = NONE;
        } else {
            self.pages += 1;
        }
        self.pinned[slot] = true;
        self.slots[i] = slot;
        self.owners[slot] = i;
        let offset = self.vertices.len() as u32 * 32;
        for tri in points.as_chunks::<3>().0 {
            let t = tri.map(vertex);
            let n = face_normal(&t);
            self.vertices
                .extend(t.map(|v| [[v.x, v.y, v.z, v.u], [v.v, n.x, n.y, n.z]]));
        }
        self.pending.push(CopyRegion {
            offset,
            at: self.layout.offsets[slot],
            bytes: points.len() as u32 * 32,
        });
        Ok(())
    }

    fn request(&mut self, model: usize, i: usize, view: &View, light: Option<&ShadowDemand>) {
        let m = &self.models[model];
        let local = i - m.base;
        let left = local * 2 + 1;
        if left >= m.asset.pages() {
            return;
        }
        // One queue entry per page, even if a thousand copies want it.
        if let Some(score) = m
            .offsets
            .iter()
            .filter_map(|&offset| {
                priority(
                    m.asset.nodes[local],
                    &View {
                        eye: view.eye - offset,
                        ..*view
                    },
                )
            })
            .max_by(f32::total_cmp)
            && (self.budget.pixels == 0. || score > 0.8 * self.budget.pixels)
        {
            // Prefer a complete resident split when estimates are close. Otherwise
            // a small camera movement can exchange two equally useful groups each frame.
            let left = m.base + left;
            let ready = self.resident(left) && self.resident(left + 1);
            let weight = if ready { 1.15 } else { 1. };
            self.queue
                .push((true, (score * weight).to_bits(), model, i));
        } else if let Some(light) = light {
            let n = m.asset.nodes[local];
            let best = m
                .offsets
                .iter()
                .filter_map(|&offset| light.score(n, offset))
                .max_by(f32::total_cmp);
            if let Some(score) = best {
                self.queue.push((false, score.to_bits(), model, i));
            }
        }
    }

    /// Fetch at most one batch. Even after an I/O failure, return the loader to the
    /// renderer so it can consume valid pages and retry missing ones later.
    pub fn prefetch(&mut self, view: &View) -> Result<(), Diagnostic> {
        self.fetch(view, None)
    }

    fn fetch(&mut self, view: &View, light: Option<&ShadowDemand>) -> Result<(), Diagnostic> {
        // Do not overwrite staging while the last batch is still waiting for record.
        if self.pending.last().is_some_and(|p| p.at != 0) {
            return Ok(());
        }
        self.pinned.fill(false);
        self.pinned[..self.models.len()].fill(true);
        self.queue.clear();
        self.deferred = 0;
        for model in 0..self.models.len() {
            self.request(model, self.models[model].base, view, light);
        }
        let mut free = self.owners.len() - self.layout.first_shared;
        let mut loads = self.budget.loads;
        while let Some((camera, _, model, parent)) = self.queue.pop() {
            // Complete the camera frontier first. Do not disturb its fallback
            // when even one visible split is waiting for capacity or I/O.
            if !camera && self.deferred > 0 {
                break;
            }
            let left = parent * 2 + 1 - self.models[model].base;
            let children = [left, left + 1];
            // Dedicated pages never compete for the ring. NONE is an unloaded
            // shared page and thus also consumes one reservation.
            let needed = children
                .iter()
                .filter(|&&i| self.slots[i] >= self.layout.first_shared)
                .count();
            if free < needed {
                self.deferred += u32::from(camera);
                continue;
            }
            free -= needed;
            for i in children {
                if self.resident(i) {
                    self.pinned[self.slots[i]] = true;
                }
            }
            for i in children {
                if !self.resident(i) && loads > 0 {
                    self.load(model, i)?;
                    loads -= 1;
                }
            }
            if children.iter().all(|&i| self.resident(i)) {
                for i in children {
                    self.request(model, i, view, light);
                }
            } else {
                self.deferred += u32::from(camera);
            }
        }
        Ok(())
    }
}

impl<'d> Stream<'d> {
    fn pending(&self) -> Option<&GeometryLoader> {
        self.loader.as_deref().filter(|l| !l.pending.is_empty())
    }

    pub(super) fn prepare(&mut self, view: &View) -> Result<(), Diagnostic> {
        self.rebuild()?;
        if self.fade && self.pixels > 0. {
            // Breadth-first order. Children inherit exactly the ranks given up
            // by their parent, even when several levels transition at once.
            for i in 0..self.records.len() {
                let rec = self.records[i];
                let parent = rec[2][2].to_bits();
                let end = if parent == u32::MAX {
                    16
                } else {
                    ranks(self.records[parent as usize][1][3]).0
                };
                let begin = if rec[2][3].to_bits() == 0 || end == 0 {
                    0
                } else {
                    let n = record_node(&rec);
                    let z = (-support(n, view.eye, view.forward * -1.)).max(view.near);
                    let ratio = n.error * view.focal / (self.pixels * z);
                    let width = if self.detail.stable { 0.14 } else { 0.20 };
                    let steps = |start: f32| {
                        ((ratio - start) * (16. / width)).round().clamp(0., 16.) as u32
                    };
                    ranks(rec[1][3])
                        .0
                        .clamp(steps(1. - width), steps(0.8))
                        .min(end)
                };
                let code = -((begin * 17 + end + 1) as f32);
                if code != rec[1][3] {
                    self.records[i][1][3] = code;
                    self.metadata_dirty = true;
                }
            }
        } else if self.detail.stable && self.pixels > 0. {
            for rec in &mut self.records {
                if rec[2][3].to_bits() == 0 {
                    continue;
                }
                let n = record_node(rec);
                let z = (-support(n, view.eye, view.forward * -1.)).max(view.near);
                let limit = if rec[1][3] > 0. {
                    rec[1][3]
                } else {
                    self.pixels
                };
                let keep = if n.error * view.focal > limit * z {
                    self.pixels * 0.8
                } else {
                    0.
                };
                if keep != rec[1][3] {
                    rec[1][3] = keep;
                    self.metadata_dirty = true;
                }
            }
        }
        if self.metadata_dirty {
            let bytes: &[u8] = bytemuck::cast_slice(&self.records);
            self.metadata.map()?.bytes()[..bytes.len()].copy_from_slice(bytes);
        }
        Ok(())
    }

    fn rebuild(&mut self) -> Result<(), Diagnostic> {
        self.active = true;
        let Some(loader) = self.loader.as_deref().filter(|l| !l.pending.is_empty()) else {
            return Ok(());
        };
        self.pages = loader.pages;
        self.deferred = loader.deferred;
        self.history = loader.history;
        self.batches.clear();
        self.records.clear();
        for m in &loader.models {
            for &offset in &m.offsets {
                let first = self.records.len();
                self.tree.clear();
                self.tree.push((0, u32::MAX));
                while self.records.len() - first < self.tree.len() {
                    let index = self.records.len();
                    let (i, parent) = self.tree[index - first];
                    let left = 2 * i + 1;
                    let split = left < m.asset.pages()
                        && loader.resident(m.base + left)
                        && loader.resident(m.base + left + 1);
                    if split {
                        self.tree
                            .extend([(left, index as u32), (left + 1, index as u32)]);
                    }
                    let n = m.asset.nodes[i];
                    let [x, y, z] = n.centre;
                    let [dx, dy, dz] = n.extent;
                    let start = loader.layout.offsets[loader.slots[m.base + i]] / VERTEX_BYTES;
                    self.records.push([
                        [x + offset.x, y + offset.y, z + offset.z, n.error],
                        [dx, dy, dz, 0.],
                        [start, n.vertices as u32, parent, split as u32].map(f32::from_bits),
                    ]);
                }
                self.batches.push(Batch {
                    offset,
                    first: first as u32,
                    count: (self.records.len() - first) as u32,
                });
            }
        }
        self.metadata_dirty = true;
        self.generation = self.generation.wrapping_add(1);
        let bytes: &[u8] = bytemuck::cast_slice(&loader.vertices);
        self.transfer.map()?.bytes()[..bytes.len()].copy_from_slice(bytes);
        Ok(())
    }

    pub(super) fn upload(&self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        if let Some(loader) = self.pending() {
            for p in &loader.pending {
                copy.upload_region(&self.transfer, p.offset, self.pool.buffer(), p.at, p.bytes)?;
            }
        }
        if self.metadata_dirty {
            copy.upload_to_buffer(&self.metadata, self.records.len() as u32 * 48)?;
        }
        Ok(())
    }

    pub(super) fn select(
        &self,
        cmd: &mut CommandBuffer<'d>,
        kernel: &Compute64<'d>,
        occlusion: Option<&mut super::occlusion::Occlusion<'d>>,
        pyramid: Option<(BufferRef<'_>, [f32; 2])>,
        view: &View,
    ) -> Result<(), Diagnostic> {
        let v = |p: Vec3, w: f32| [p.x, p.y, p.z, w];
        let count = self.records.len() as u32;
        let uniform = [
            v(view.eye, self.pixels),
            v(view.right, view.focal),
            v(view.up, f32::from_bits(count)),
            v(view.forward, view.near),
            [view.tan_l, view.tan_r, view.tan_t, view.tan_b],
        ];
        let nodes = self
            .metadata
            .buffer_ref()
            .ok_or_else(|| not_prepared("geometry tree"))?;
        if let Some((levels, [w, h])) = pyramid {
            let mut params = [[0.; 4]; 6];
            params[..5].copy_from_slice(&uniform);
            params[5] = [view.cx, view.cy, w, h];
            return kernel.run(
                cmd,
                knorke_gpu::ComputeInput::Buffers(&[nodes, levels]),
                self.indirect.buffer(),
                bytemuck::bytes_of(&params),
                count.div_ceil(64),
            );
        }
        let (kernel, bytes) = if let Some(o) = occlusion {
            o.data[..5].copy_from_slice(&uniform);
            (&o.kernel, bytemuck::cast_slice(&o.data[..]))
        } else {
            (kernel, bytemuck::bytes_of(&uniform))
        };
        kernel.dispatch(cmd, nodes, self.indirect.buffer(), bytes, count)
    }

    /// How many splits lead from the root to the page of record `i`.
    fn depth(&self, mut i: u32) -> u32 {
        let mut n = 0;
        while let parent = self.records[i as usize][2][2].to_bits()
            && parent != u32::MAX
        {
            (i, n) = (parent, n + 1);
        }
        n
    }

    /// How fine a page of `batch` is by its record: 0 the root, 1 the deepest that is loaded.
    pub(super) fn fineness(&self, batch: &Batch) -> impl Fn(u32) -> f32 {
        let all = batch.first..batch.first + batch.count;
        let deepest = all.map(|i| self.depth(i)).fold(1, u32::max) as f32;
        move |i| self.depth(i) as f32 / deepest
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.storage("geometry pool", &self.pool);
        held.storage("geometry draws", &self.indirect);
        held.upload(&self.metadata);
        held.upload(&self.transfer);
    }

    pub(super) fn uploaded(&mut self) {
        self.metadata_dirty = false;
        if let Some(loader) = self.loader.as_mut() {
            loader.pending.clear();
            loader.vertices.clear();
        }
    }
}

impl<'d> Renderer3d<'d> {
    /// Insert the coarse proxy in the scene. Draw its handle like any mesh. The GPU
    /// uses virtual geometry for opaque colour draws and optionally their shadows.
    /// Editing the proxy detaches the stream at the next prepare.
    pub fn insert_geometry(
        &mut self,
        scene: &mut Scene3d,
        asset: Geometry,
        budget: GeometryBudget,
    ) -> Result<Handle<Mesh>, Diagnostic> {
        self.insert_geometry_scene(
            scene,
            [asset],
            &[GeometryInstance {
                model: 0,
                offset: Vec3::default(),
            }],
            budget,
        )
    }

    /// Insert a static set sharing one material, page pool and per-update load limit.
    /// The returned handle addresses the combined proxy and all GPU draws.
    pub fn insert_geometry_scene(
        &mut self,
        scene: &mut Scene3d,
        assets: impl IntoIterator<Item = Geometry>,
        instances: &[GeometryInstance],
        budget: GeometryBudget,
    ) -> Result<Handle<Mesh>, Diagnostic> {
        if self.selector.is_none() {
            self.selector = Some(Compute64::new(&self.shaders, "scene3d_select.comp")?);
        }
        let (stream, proxy) = Stream::new(self.gpu, assets, instances, budget)?;
        // One shared identity index buffer, large enough for the largest pool.
        // Indirect draws select a subrange without relying on backend-specific vertex IDs.
        let bytes = stream.pool.buffer().size() / 8;
        if self.indices.capacity() < bytes {
            let mut indices = UploadBuffer::new(
                self.gpu,
                knorke_gpu::sys::gpu::SDL_GPU_BUFFERUSAGE_INDEX,
                bytes,
                "geometry indices",
            );
            indices.reserve(bytes.into())?;
            let mut mapped = indices.map()?;
            for (i, b) in mapped.bytes().as_chunks_mut::<4>().0.iter_mut().enumerate() {
                b.copy_from_slice(&(i as u32).to_ne_bytes());
            }
            drop(mapped);
            self.indices = indices;
            self.indices_pending = true;
        }
        let h = scene.meshes.insert(proxy);
        self.streams.insert(h, stream);
        Ok(h)
    }

    /// Enable complementary 4x4 coverage masks for opaque detail transitions.
    /// This can increase draw calls and raster work near a split.
    pub fn set_geometry_fade(&mut self, h: Handle<Mesh>, enabled: bool) -> Result<(), Diagnostic> {
        let s = self
            .streams
            .get_mut(h)
            .ok_or_else(|| invalid("no geometry for mesh"))?;
        if s.fade != enabled {
            s.fade = enabled;
            for rec in &mut s.records {
                rec[1][3] = 0.;
            }
            s.metadata_dirty = true;
            self.target = None;
        }
        Ok(())
    }

    /// Configure an opaque virtual mesh before preparing the frame.
    pub fn set_geometry_detail(
        &mut self,
        h: Handle<Mesh>,
        detail: GeometryDetail,
    ) -> Result<(), Diagnostic> {
        if detail
            .shadow_texels
            .is_some_and(|x| !x.is_finite() || x < 0.)
        {
            return Err(invalid("invalid shadow tolerance"));
        }
        let s = self
            .streams
            .get_mut(h)
            .ok_or_else(|| invalid("no geometry for mesh"))?;
        if s.detail.stable && !detail.stable {
            for rec in &mut s.records {
                rec[1][3] = 0.;
            }
            s.metadata_dirty = true;
        }
        s.detail = detail;
        self.target = None;
        Ok(())
    }

    /// Synchronous prediction with shadow requests below all camera requests.
    /// Use instead of prefetch_geometry for a shadow-casting mesh.
    pub fn prefetch_geometry_lit(
        &mut self,
        h: Handle<Mesh>,
        frame: &Frame3d<'_>,
    ) -> Result<(), Diagnostic> {
        let s = self
            .streams
            .get_mut(h)
            .ok_or_else(|| invalid("no geometry for mesh"))?;
        let loader = s
            .loader
            .as_mut()
            .ok_or_else(|| invalid("no loader for mesh"))?;
        let light = s
            .detail
            .shadow_texels
            .filter(|_| frame.options.lighting)
            .map(|limit| ShadowDemand::new(frame, limit));
        self.target = None;
        loader.fetch(self.frozen.as_ref().unwrap_or(&frame.view), light.as_ref())
    }

    /// Picks the detail of virtual geometry for `view` instead of the frame's own view, until
    /// `None` ends it: walk around and see what was picked from there. For looking into
    /// mistakes, not for play.
    pub fn freeze_selection(&mut self, view: Option<View>) {
        self.frozen = view;
        self.target = None;
    }

    /// Synchronously prefetch up to the configured page limit before prepare.
    /// The host can skip this call (no I/O), or use a predicted view. Selection
    /// always uses the actual frame camera, including on frames without prefetch.
    pub fn prefetch_geometry(&mut self, h: Handle<Mesh>, view: &View) -> Result<(), Diagnostic> {
        let loader = self
            .streams
            .get_mut(h)
            .and_then(|s| s.loader.as_mut())
            .ok_or_else(|| invalid("no loader for mesh"))?;
        self.target = None;
        loader.prefetch(self.frozen.as_ref().unwrap_or(view))
    }

    /// After recording the root, lend the loader to a host worker. Returns None
    /// while a batch awaits upload, a worker owns the loader, or the mesh is gone.
    pub fn take_geometry_loader(&mut self, h: Handle<Mesh>) -> Option<Box<GeometryLoader>> {
        let s = self.streams.get_mut(h)?;
        if s.pending().is_some() {
            return None;
        }
        s.loader.take()
    }

    /// Reattach before prepare. A stale completion (even from another renderer with
    /// identical handles) returns the loader unchanged, without touching live data.
    pub fn return_geometry_loader(
        &mut self,
        h: Handle<Mesh>,
        loader: Box<GeometryLoader>,
    ) -> Result<(), Box<GeometryLoader>> {
        let Some(s) = self.streams.get_mut(h) else {
            return Err(loader);
        };
        if s.loader.is_some() || !Arc::ptr_eq(&s.token, &loader.token) {
            return Err(loader);
        }
        self.target = None;
        s.loader = Some(loader);
        Ok(())
    }

    /// The last recorded indirect commands and their count for explicit host diagnostics.
    /// Each 20-byte command starts with the selected index count, zero when culled.
    pub fn geometry_commands(&self, h: Handle<Mesh>) -> Option<(BufferRef<'_>, u32)> {
        let s = self.streams.get(h)?;
        (s.active && s.pending().is_none()).then(|| (s.indirect.buffer(), s.records.len() as u32))
    }

    /// One entry per indirect command in GPU order. Returns the world centre,
    /// tree depth and first vertex in the shared pool for diagnostic overlays.
    pub fn geometry_candidates(
        &self,
        h: Handle<Mesh>,
    ) -> Option<impl Iterator<Item = (Vec3, u32, u32)> + '_> {
        let s = self.streams.get(h)?;
        if !s.active || s.pending().is_some() {
            return None;
        }
        Some(s.records.iter().enumerate().map(|(i, record)| {
            let [x, y, z, _] = record[0];
            (
                Vec3::new(x, y, z),
                s.depth(i as u32),
                record[2][0].to_bits(),
            )
        }))
    }

    /// Live cache counters for a virtual mesh.
    pub fn residency(&self, h: Handle<Mesh>) -> Option<Residency> {
        let s = self.streams.get(h)?;
        Some(Residency {
            bytes: s.pool.buffer().size(),
            capacity: s.capacity,
            pages: s.loader.as_ref().map_or(s.pages, |l| l.pages),
            candidates: s.records.len() as u32,
            deferred: s.loader.as_ref().map_or(s.deferred, |l| l.deferred),
            evictions: s.loader.as_ref().map_or(s.history, |l| l.history).0,
            reloads: s.loader.as_ref().map_or(s.history, |l| l.history).1,
            pending: s.pending().map_or(0, |l| l.vertices.len() as u32 * 32),
        })
    }
}

// Negative values encode a half-open interval of Bayer ranks. Nonnegative
// values remain reserved for discrete selection and split hysteresis.
pub(super) fn ranks(value: f32) -> (u32, u32) {
    if value >= 0. {
        return (0, 16);
    }
    let code = (-value) as u32 - 1;
    (code / 17, code % 17)
}

fn record_node(r: &Record) -> Node {
    let mut n = Node::default();
    n.centre.copy_from_slice(&r[0][..3]);
    n.extent.copy_from_slice(&r[1][..3]);
    n.error = r[0][3];
    n
}

fn xyz(v: [f32; 4]) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

/// Error in map texels. A cube uses the same radial criterion on all six faces
/// so a group crossing an edge uses the same cut on either side.
fn light_error(n: Node, origin: Vec3, half: f32, res: f32) -> f32 {
    let distance = if half > 0. {
        half
    } else {
        let [x, y, z] = n.centre;
        let d = Vec3::new(x, y, z) - origin;
        (d.x.abs() - n.extent[0])
            .max(d.y.abs() - n.extent[1])
            .max(d.z.abs() - n.extent[2])
            .max(0.01)
    };
    n.error * res / (2. * distance)
}

fn in_map(n: Node, rows: &SunRows, offset: Vec3) -> bool {
    let origin = xyz(rows[0]) - offset;
    let half = rows[0][3];
    let f = xyz(rows[3]);
    if half == 0. && support(n, origin, f) < 0.01 {
        return false;
    }
    let axis = if half > 0. { Vec3::default() } else { f };
    [xyz(rows[1]), xyz(rows[2])]
        .into_iter()
        .all(|a| support(n, origin, axis + a) >= -half && support(n, origin, axis - a) >= -half)
}

struct ShadowDemand {
    sun: Option<SunRows>,
    sun_res: f32,
    /// Per shadowing point light: place, reach, texels of a map as wide as a cube face.
    points: [(Vec3, f32, f32); MAX_LIGHTS],
    count: usize,
    limit: f32,
}

impl ShadowDemand {
    fn new(frame: &Frame3d<'_>, limit: f32) -> Self {
        let o = &frame.options;
        let v = &frame.view;
        let lights = &frame.scene.lights;
        let res = o.shadow_res.max(1);
        let sun = lights
            .sun
            .and_then(|s| sun_box(&s, v.eye, o.shadow_half, res as usize, 0., 0.))
            .map(|b| sun_rows(&b));
        let mut result = Self {
            sun,
            sun_res: res as f32,
            points: [(Vec3::default(), 0., 0.); MAX_LIGHTS],
            count: 0,
            limit,
        };
        let picked = FrameLight::new(
            lights,
            &view_uniform(v, 1, 1),
            frame.time,
            true,
            o.light_levels,
        );
        for &(id, _) in picked.picked() {
            if let Some(l) = lights.get(id).filter(|l| l.shadows) {
                let tan = l.cone.map_or(1., |c| c.shape().map_tan());
                let res = o.lamp_res(l) as f32 / tan;
                result.points[result.count] = (l.pos, l.radius, res);
                result.count += 1;
            }
        }
        result
    }
    fn score(&self, n: Node, offset: Vec3) -> Option<f32> {
        let mut score = -1f32;
        if let Some(rows) = &self.sun
            && in_map(n, rows, offset)
        {
            score = light_error(n, xyz(rows[0]) - offset, rows[0][3], self.sun_res);
        }
        for &(pos, radius, res) in &self.points[..self.count] {
            let eye = pos - offset;
            let [x, y, z] = n.centre;
            let [a, b, c] = n.extent;
            if (x - eye.x).abs() <= radius + a
                && (y - eye.y).abs() <= radius + b
                && (z - eye.z).abs() <= radius + c
            {
                score = score.max(light_error(n, eye, 0., res));
            }
        }
        (score >= 0. && (self.limit == 0. || score > self.limit)).then_some(score)
    }
}

impl Stream<'_> {
    /// Around all copies of the mesh.
    pub(super) fn bounds(&self) -> Bounds {
        bounds(self.batches.iter().flat_map(|b| {
            let root = &self.records[b.first as usize];
            let (middle, reach) = (xyz(root[0]) + b.offset, xyz(root[1]));
            [middle - reach, middle + reach]
        }))
    }

    pub(super) fn shadow_pages(
        &self,
        rows: &SunRows,
        res: u32,
        limit: f32,
    ) -> impl Iterator<Item = ([f32; 4], u32)> + '_ {
        let rows = *rows;
        // a cone's map spreads its texels over another angle than a cube face (axes 1 long)
        let res = match rows[0][3] {
            0. => res as f32 * xyz(rows[1]).length(),
            _ => res as f32,
        };
        let split = move |rec: &Record| {
            rec[2][3].to_bits() != 0
                && (limit == 0.
                    || light_error(record_node(rec), xyz(rows[0]), rows[0][3], res) > limit)
        };
        self.batches.iter().flat_map(move |batch| {
            let first = batch.first as usize;
            self.records[first..first + batch.count as usize]
                .iter()
                .filter_map(move |rec| {
                    if split(rec) || !in_map(record_node(rec), &rows, Vec3::default()) {
                        return None;
                    }
                    let mut parent = rec[2][2].to_bits();
                    while parent != u32::MAX {
                        let p = &self.records[parent as usize];
                        if !split(p) {
                            return None;
                        }
                        parent = p[2][2].to_bits();
                    }
                    let o = batch.offset;
                    Some(([o.x, o.y, o.z, rec[2][0]], rec[2][1].to_bits()))
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(triangles: &[usize]) -> Vec<Node> {
        let mut nodes = vec![Node::default(); triangles.len()];
        for (node, n) in nodes.iter_mut().zip(triangles) {
            node.vertices = n * 3;
        }
        nodes
    }

    #[test]
    fn outliers_do_not_set_the_stride_for_every_page() {
        let nodes = model(&[8, 6, 6, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
        let mut slots = vec![NONE; nodes.len()];
        let plan = Layout::plan(&nodes, &[0], 26 * 96, &mut slots).unwrap();
        assert_eq!(plan.bytes, 26 * 96);
        assert_eq!(plan.first_shared, 3);
        assert_eq!(plan.offsets.len(), 9);
        assert_eq!(&slots[..3], &[0, 1, 2]);
        assert_eq!(plan.offsets[3], 20 * 96);
        assert!(slots[3..].iter().all(|&s| s == NONE));
    }

    #[test]
    fn every_budget_preserves_capacity_and_fits_every_assigned_page() {
        for nodes in [
            model(&[1]),
            model(&[4; 15]),
            model(&[2, 13, 5, 2, 1, 4, 12]),
            model(&[9, 7, 5, 2, 2, 2, 2, 3, 1, 1, 1, 1, 1, 1, 1]),
        ] {
            let size = |n: &Node| n.vertices as u32 * VERTEX_BYTES;
            let total: u32 = nodes.iter().map(size).sum();
            let largest = nodes.iter().map(size).max().unwrap();
            for budget in (0..=total + 96).chain([u32::MAX]) {
                let mut slots = vec![NONE; nodes.len()];
                let result = Layout::plan(&nodes, &[0], budget, &mut slots);
                if budget < size(&nodes[0]) {
                    assert!(result.is_err());
                    continue;
                }
                let layout = result.unwrap();
                let capacity = layout.offsets.len();
                assert!(capacity >= nodes.len().min((budget / largest) as usize));
                assert!(capacity <= nodes.len() && layout.bytes <= budget);
                assert_eq!(slots[0], 0);
                assert_eq!(layout.offsets[0], 0);
                if budget >= total {
                    assert_eq!(capacity, nodes.len());
                    assert_eq!(layout.bytes, total);
                }
                for (j, &at) in layout.offsets.iter().enumerate() {
                    let end = layout.offsets.get(j + 1).copied().unwrap_or(layout.bytes);
                    assert!(end > at && at.is_multiple_of(96));
                    if j < layout.first_shared {
                        let i = slots.iter().position(|&s| s == j).unwrap();
                        assert_eq!(end - at, size(&nodes[i]));
                    } else {
                        assert!(
                            nodes
                                .iter()
                                .zip(&slots)
                                .all(|(n, &s)| s != NONE || size(n) <= end - at)
                        );
                    }
                }
            }
        }
    }
}
