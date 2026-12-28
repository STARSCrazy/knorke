//! Single hairs (`knorke_scene3d::Hairs`): where they stick to the cards lies on the GPU once per
//! hairstyle; one compute pass a head (`scene3d_hair.comp`) puts them on its posed cards.

use knorke_gpu::sys::gpu::SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ;
use knorke_gpu::{Compute64, ComputeInput, Storage};
use knorke_scene3d::hair::{HairPoint, HairShow, Hairs};

use super::*;

/// Hairs that stick to triangles the mesh does not have.
pub const RENDER3D_HAIR: DiagnosticCode = DiagnosticCode::new("knorke.render3d.mesh.hair");

struct Style<'d> {
    docks: Buffer<'d>,
    /// The cards need more triangles than this.
    last: u32,
    /// Mean width of a hair.
    width: f32,
}

/// The hairs of one posed mesh.
struct Head<'d> {
    /// What they were laid for: pose, hairstyle.
    of: (Revision, Handle<Hairs>),
    /// Hairs laid, of the room for all.
    count: u32,
    points: Storage<'d>,
}

/// Lamps cast single hairs only from so near that a texel of their map is no wider there, in
/// metres: where one hair stands for more than some thirty, their shadow is speckles.
const LAMP_TEXEL: f32 = 0.004;

/// Single hairs that cast shadows.
#[derive(Clone, Copy, Debug)]
pub(super) struct HairCast {
    pub mesh: Handle<Mesh>,
    /// Points of a hair and the texture id, as the program reads them.
    pub params: [f32; 2],
    /// Hairs that lie on the GPU, and vertices of each.
    laid: u32,
    vertices: u32,
    /// All hairs, times their share, and their mean width.
    all: f32,
    width: f32,
    pub centre: Vec3,
}

impl HairCast {
    /// Vertices to draw into a map with such a `texel`: a hair is no thinner there, so fewer
    /// cover what all would.
    pub(super) fn enough(&self, texel: f32) -> u32 {
        enough(self.all, self.width, texel).min(self.laid) * self.vertices
    }

    /// Texel at the hair in the map of a lamp `far` away, `tan` wide and of `res` texels; none
    /// where that is too coarse for hairs.
    pub(super) fn lamp_texel(far: f32, tan: f32, res: u32) -> Option<f32> {
        let texel = 2.0 * far * tan / res as f32;
        (texel <= LAMP_TEXEL).then_some(texel.max(1e-6))
    }
}

/// Of `all` hairs, each as wide as a `pixel`, as many as cover what all do.
fn enough(all: f32, width: f32, pixel: f32) -> u32 {
    (all * (width / pixel).min(1.0)).ceil() as u32
}

/// From the first hair on.
pub(super) struct Hair<'d> {
    kernel: Compute64<'d>,
    styles: HandleMap<Hairs, Style<'d>>,
    /// To upload.
    fresh: Vec<Handle<Hairs>>,
    heads: HandleMap<Mesh, Head<'d>>,
    /// Heads the next `record` lays, and their points.
    jobs: Vec<(Handle<Mesh>, u32)>,
}

/// A point as `scene3d_hair.comp` reads it.
fn docks(hairs: &Hairs) -> impl Iterator<Item = [u32; 4]> {
    let pair = |[a, b]: [f32; 2]| {
        let [a, b] = [a, b].map(|x| (x.clamp(0.0, 1.0) * 65535.0).round() as u32);
        a | b << 16
    };
    let points = hairs.points().iter().enumerate();
    points.map(move |(i, p)| {
        let width = hairs.widths()[i / hairs.per()] / Hairs::WIDEST;
        let shares = p.shares.map(|x| x / 8.0 + 0.5);
        // the root: dark ones need the finer steps
        let off = [
            p.out / HairPoint::REACH * 0.5 + 0.5,
            (p.light * 0.25).sqrt(),
        ];
        [p.triangle, pair(shares), pair(off), pair([width, 0.0])]
    })
}

impl<'d> Renderer3d<'d> {
    /// Plans hairs of `show` on the posed mesh `handle` of `triangles`: as many as cover, each a
    /// pixel wide, what all would, and the same for the finest shadow map they cast into, whose
    /// texel `finest` gives for where they are. Returns the vertices to draw into the picture
    /// and what casts, if there are any.
    pub(super) fn write_hair(
        &mut self,
        handle: Handle<Mesh>,
        (revision, triangles): (Revision, usize),
        show: HairShow,
        hairs: &Hairs,
        (view, finest): (&View, impl Fn(Vec3) -> Option<f32>),
    ) -> Result<Option<(u32, HairCast)>, Diagnostic> {
        let all = hairs.widths().len();
        if all == 0 || show.share <= 0.0 {
            return Ok(None);
        }
        let gpu = self.gpu;
        if self.hair.is_none() {
            self.hair = Some(Hair {
                kernel: Compute64::new(&self.shaders, "scene3d_hair.comp")?,
                styles: HandleMap::new(),
                fresh: Vec::new(),
                heads: HandleMap::new(),
                jobs: Vec::new(),
            });
        }
        let hair = self.hair.as_mut().expect("just made");
        let style = show.hairs;
        if hair.styles.get(style).is_none() {
            let usage = SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ;
            let mut table = Buffer::with_usage(gpu, usage, "hairs");
            let data: Vec<_> = docks(hairs).collect();
            table.write(bytemuck::cast_slice(&data))?;
            let last = data.iter().map(|d| d[0]).max().unwrap_or(0);
            hair.styles.insert(
                style,
                Style {
                    docks: table,
                    last,
                    width: hairs.widths().iter().sum::<f32>() / all as f32,
                },
            );
            hair.fresh.push(style);
            self.stats.mesh_uploads += 1;
        }
        let made = hair.styles.get(style);
        let (last, width) = made.map_or((0, 0.0), |s| (s.last, s.width));
        if last as usize >= triangles {
            return Err(Diagnostic::error(
                RENDER3D_HAIR,
                format!("a hair on triangle {last} of {triangles}"),
            ));
        }
        let centre = self.meshes.get(handle).map_or(view.eye, |m| m.centre);
        let pixel = (centre - view.eye).length().max(0.05) / view.focal;
        let some = all as f32 * show.share.min(1.0);
        let drawn = enough(some, width, pixel);
        let count = drawn.max(finest(centre).map_or(0, |texel| enough(some, width, texel)));
        let per = hairs.per() as u32;
        let of = (revision, style);
        let known = hair.heads.get(handle);
        if known.is_none_or(|h| h.of != of || h.count < count) {
            let points = match hair.heads.remove(handle) {
                Some(h) if h.of.1 == style => h.points,
                _ => Storage::computed(gpu, all as u32 * per * 16)?,
            };
            hair.heads.insert(handle, Head { of, count, points });
            hair.jobs.push((handle, count * per));
        }
        let vertices = (per - 1) * 6;
        let cast = HairCast {
            mesh: handle,
            params: [per, show.texture as u32].map(f32::from_bits),
            laid: count,
            vertices,
            all: some,
            width,
            centre,
        };
        Ok(Some((drawn * vertices, cast)))
    }
}

impl Hair<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        self.styles.iter().for_each(|(_, s)| held.buffer(&s.docks));
        let heads = self.heads.iter();
        heads.for_each(|(_, h)| held.storage("hair points", &h.points));
    }
}

impl<'d> Hair<'d> {
    /// At the start of a frame.
    pub(super) fn retain(&mut self, scene: &Scene3d) {
        self.styles.retain_live(|h| scene.hairs.contains(h));
        self.fresh.retain(|&h| scene.hairs.contains(h));
        self.heads.retain_live(|h| scene.meshes.contains(h));
        self.jobs.retain(|&(h, _)| scene.meshes.contains(h));
    }

    pub(super) fn points(&self, mesh: Handle<Mesh>) -> Result<BufferRef<'_>, Diagnostic> {
        let head = self.heads.get(mesh);
        Ok(head.ok_or_else(|| not_prepared("hair"))?.points.buffer())
    }

    pub(super) fn upload(&mut self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        for h in self.fresh.drain(..) {
            let style = self.styles.get(h);
            style
                .ok_or_else(|| not_prepared("a hairstyle"))?
                .docks
                .upload(copy)?;
        }
        Ok(())
    }

    /// Lays the planned hairs, once their cards are posed.
    pub(super) fn run(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        meshes: &HandleMap<Mesh, GpuMesh<'d>>,
    ) -> Result<(), Diagnostic> {
        for (h, points) in self.jobs.drain(..) {
            let head = self.heads.get(h).ok_or_else(|| not_prepared("hair"))?;
            let style = self.styles.get(head.of.1);
            let style = style.ok_or_else(|| not_prepared("a hairstyle"))?;
            let cards = meshes.get(h).ok_or_else(|| not_prepared("a mesh"))?;
            self.kernel.run(
                cmd,
                ComputeInput::Buffers(&[style.docks.buffer()?, cards.buffer.buffer()?]),
                head.points.buffer(),
                bytemuck::bytes_of(&[points, 0, 0, 0]),
                points.div_ceil(64),
            )?;
        }
        Ok(())
    }
}
