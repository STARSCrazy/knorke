//! The GPU picture (feature `gpu`, `pr_set_gpu`): `knorke-render3d` draws the frame the CPU
//! renderer drew, from the same scene, and its picture replaces the CPU's RGBA and palette
//! indices. Depth, normals and picks stay the CPU's (Wizardry 7 reads them after `pr_end`).
//!
//! The C API draws immediately; the GPU needs a draw list over the scene. So every draw call
//! between `pr_begin` and `pr_end` is mirrored here: grids into scene grids (one per C grid,
//! synced cell by cell, so only changed columns are rebuilt), triangles into scene meshes (one
//! per call position in the frame, replaced only when the vertices change), sprites and
//! particles as they are. The device is the library's own; `pr_end` waits for the GPU and
//! reads the picture back, so the host sees no GPU object.

use knorke_gpu::kpak::ShaderFormat;
use knorke_gpu::sys::gpu::{
    SDL_GPU_SHADERFORMAT_DXIL, SDL_GPU_SHADERFORMAT_SPIRV,
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUShaderFormat, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::{
    CommandBuffer, Device, DownloadBuffer, Gpu, LiveCounter, ShaderPacks, Texture, TextureDesc,
    device_formats, half_to_f32, preferred_format,
};
use knorke_integration::pixel::prelude::{
    Camera, DrawItem, DrawList, GridMap, Mesh, MeshDraw, Renderer, SceneGrid, Sprite, Vertex,
    particles::Particle,
};
use knorke_math::linear_to_srgb;
use knorke_render3d::{Frame3d, Renderer3d};
use knorke_scene3d::{Scene3d, View};
use knorke_types::{Diagnostic, DiagnosticCode, Handle};

/// The device takes neither SPIR-V nor DXIL, the library's only shader formats.
pub(crate) const NO_FORMAT: DiagnosticCode = DiagnosticCode::new("knorke.pixel_c.gpu.no_format");

/// The packs `build.rs` wrote: SPIR-V for Vulkan, DXIL for D3D12 (Wizardry 7 runs on Windows).
static SPIRV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/knorke-render3d.spirv.kpak"));
static DXIL: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/knorke-render3d.dxil.kpak"));

/// The GPU side of one `PR_Renderer`.
pub(crate) struct GpuPath {
    // Field order is drop order: everything that borrows `device` or `live` comes first. Their
    // `'static` is not true by itself; the boxes below make it true (see `gpu_of`).
    renderer: Renderer3d<'static>,
    target: Option<(Texture<'static>, DownloadBuffer<'static>)>,
    list: DrawList,
    /// Address of a C grid and its copy in the scene. Never removed: a grid destroyed and
    /// another created at the same address is synced like a changed one.
    grids: Vec<(usize, Handle<SceneGrid>)>,
    /// The scene mesh of the n-th triangle call of a frame.
    meshes: Vec<Handle<Mesh>>,
    meshes_used: usize,
    cam: Option<Camera>,
    /// The last picture, valid after a frame drawn on the GPU.
    drawn: bool,
    hdr: Vec<u8>,
    rgba: Vec<u8>,
    indexed: Vec<u8>,
    /// sRGB byte of every half float (the readback is linear RGBA16F).
    srgb: Vec<u8>,
    live: Box<LiveCounter>,
    device: Box<Device>,
}

impl GpuPath {
    /// Opens the library's own device. SDL video must be initialised (the host's `SDL_Init`).
    ///
    /// # Errors
    /// The device or the renderer cannot be created, or the device has no format of the packs.
    pub(crate) fn new() -> Result<Self, Diagnostic> {
        let formats =
            SDL_GPUShaderFormat(SDL_GPU_SHADERFORMAT_SPIRV.0 | SDL_GPU_SHADERFORMAT_DXIL.0);
        let device = Box::new(Device::create(formats, false)?);
        let live = Box::new(LiveCounter::default());
        let gpu = gpu_of(&device, &live);
        let pack = match preferred_format(device_formats(gpu)) {
            Some(ShaderFormat::Spirv) => SPIRV,
            Some(ShaderFormat::Dxil) => DXIL,
            _ => {
                return Err(Diagnostic::error(
                    NO_FORMAT,
                    "the device takes no SPIR-V or DXIL",
                ));
            }
        };
        let mut packs = ShaderPacks::new();
        packs.add(pack)?;
        let renderer = Renderer3d::new(gpu, packs)?;
        let srgb = (0..=u16::MAX)
            .map(|h| (linear_to_srgb(half_to_f32(h)).clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect();
        Ok(Self {
            renderer,
            target: None,
            list: DrawList::new(),
            grids: Vec::new(),
            meshes: Vec::new(),
            meshes_used: 0,
            cam: None,
            drawn: false,
            hdr: Vec::new(),
            rgba: Vec::new(),
            indexed: Vec::new(),
            srgb,
            live,
            device,
        })
    }

    /// `pr_begin`: a new list seen by `cam`.
    pub(crate) fn begin(&mut self, cam: Camera) {
        self.list.clear();
        self.meshes_used = 0;
        self.cam = Some(cam);
        self.drawn = false;
    }

    /// The scene copy of `grid`, brought up to date: cell by cell, so a cell that did not
    /// change marks no column; a new shape replaces the map.
    fn grid(&mut self, scene: &mut Scene3d, grid: &GridMap) -> Handle<SceneGrid> {
        let key = grid as *const GridMap as usize;
        let known = self.grids.iter().find(|(k, _)| *k == key).map(|&(_, h)| h);
        let Some(h) = known.filter(|&h| scene.grids.get(h).is_some()) else {
            let h = scene.grids.insert(SceneGrid::new(grid.clone()));
            self.grids.retain(|(k, _)| *k != key);
            self.grids.push((key, h));
            return h;
        };
        let Some(copy) = scene.grids.get_mut(h) else {
            return h;
        };
        let map = &mut copy.map;
        if (map.width, map.depth, map.levels, map.cell_size)
            != (grid.width, grid.depth, grid.levels, grid.cell_size)
        {
            *map = grid.clone();
            return h;
        }
        for level in 0..grid.levels {
            for z in 0..grid.depth {
                for x in 0..grid.width {
                    let want = grid.cell_at(x as i64, z as i64, level);
                    if map.cell_at(x as i64, z as i64, level) != want
                        && let (Some(want), Some(c)) = (want, map.cell_at_mut(x, z, level))
                    {
                        *c = *want;
                    }
                }
            }
        }
        h
    }

    /// `pr_draw_grid`.
    pub(crate) fn draw_grid(&mut self, scene: &mut Scene3d, grid: &GridMap) {
        let h = self.grid(scene, grid);
        self.list.push(DrawItem::Grid(h));
    }

    /// `pr_draw_triangles` and `pr_draw_triangles_ex`.
    pub(crate) fn draw_triangles(&mut self, scene: &mut Scene3d, verts: &[Vertex], d: MeshDraw) {
        let mesh = self
            .meshes
            .get(self.meshes_used)
            .copied()
            .filter(|&h| scene.meshes.get(h).is_some());
        let h = match mesh {
            Some(h) => {
                if let Some(m) = scene.meshes.get_mut(h)
                    && m.vertices() != verts
                {
                    m.set_vertices(verts);
                }
                h
            }
            None => {
                let h = scene.meshes.insert(Mesh::new(verts));
                self.meshes.truncate(self.meshes_used);
                self.meshes.push(h);
                h
            }
        };
        self.meshes_used += 1;
        self.list.push(DrawItem::Mesh(h, d));
    }

    /// `pr_draw_sprite`.
    pub(crate) fn draw_sprite(&mut self, s: Sprite) {
        self.list.push(DrawItem::Sprite(s));
    }

    /// `pr_draw_particles`.
    pub(crate) fn draw_particles(&mut self, ps: &[Particle]) {
        for &p in ps {
            self.list.push(DrawItem::Particle(p));
        }
    }

    /// `pr_draw_emitters`.
    pub(crate) fn draw_emitters(&mut self, scene: &mut Scene3d, grid: Option<&GridMap>) {
        let h = grid.map(|g| self.grid(scene, g));
        self.list.push(DrawItem::Emitters(h));
    }

    /// `pr_end`, after the CPU frame: draws the list on the GPU, waits and reads the picture
    /// back into [`rgba`](Self::rgba) and, with a palette, [`indexed`](Self::indexed).
    ///
    /// # Errors
    /// A GPU failure; the CPU picture is still there.
    pub(crate) fn end(&mut self, r: &mut Renderer) -> Result<(), Diagnostic> {
        let Some(cam) = self.cam.take() else {
            return Ok(());
        };
        // the CPU's `begin` refreshed the grid caches before this frame's cells were synced
        r.scene_mut().prepare();
        let (w, h) = (r.width, r.height);
        let gpu = gpu_of(&self.device, &self.live);
        if self
            .target
            .as_ref()
            .is_none_or(|(t, _)| (t.desc().width, t.desc().height) != (w as u32, h as u32))
        {
            self.target = None; // the old target goes before the new one is made
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            let desc = TextureDesc::new(
                w as u32,
                h as u32,
                SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
                usage,
            );
            let texture = Texture::new(gpu, desc)?;
            let down = DownloadBuffer::new(gpu, desc.bytes() as u32)?;
            self.target = Some((texture, down));
        }
        let Some((target, down)) = self.target.as_mut() else {
            return Ok(());
        };
        let frame = Frame3d {
            scene: r.scene(),
            list: &self.list,
            view: View::new(&cam, w, h, r.options.snap),
            time: r.time(),
            options: r.options3d(),
            palette: r.palette(),
        };
        self.renderer.prepare(&frame, target.texture_ref())?;
        let mut cmd = CommandBuffer::acquire(gpu.device())?;
        self.renderer.record(&mut cmd, target.texture_ref())?;
        cmd.copy_pass()?
            .download_texture(target.texture_ref(), down)?;
        cmd.submit_and_wait()?;
        self.hdr.resize(w * h * 8, 0);
        down.read(&mut self.hdr)?;
        self.rgba.resize(w * h * 4, 0);
        for (px, out) in self
            .hdr
            .as_chunks::<8>()
            .0
            .iter()
            .zip(self.rgba.as_chunks_mut::<4>().0)
        {
            let c =
                |i: usize| self.srgb[usize::from(u16::from_le_bytes([px[2 * i], px[2 * i + 1]]))];
            *out = [c(0), c(1), c(2), 255];
        }
        self.indexed.clear();
        if let Some(p) = r.palette() {
            self.indexed.extend(
                self.rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| p.nearest([c[0], c[1], c[2]])),
            );
        }
        self.drawn = true;
        Ok(())
    }

    /// RGBA of the last GPU frame; None before one was drawn (the host reads the CPU's).
    pub(crate) fn rgba(&self) -> Option<&[u8]> {
        self.drawn.then_some(self.rgba.as_slice())
    }

    /// Palette indices of the last GPU frame, None without one or without a palette.
    pub(crate) fn indexed(&self) -> Option<&[u8]> {
        (self.drawn && !self.indexed.is_empty()).then_some(self.indexed.as_slice())
    }
}

fn gpu_of(device: &Device, live: &LiveCounter) -> Gpu<'static> {
    // SAFETY: both live in boxes of `GpuPath` that are never moved out or replaced, and they
    // drop after every field holding a `Gpu` (field order), so the references stay valid as
    // long as they are used.
    unsafe { Gpu::new(&*(device as *const Device), &*(live as *const LiveCounter)) }
}
