//! Current-frame conservative depth for solid architectural panels.
//! Only a whole, inset tile can occlude. A missed tile costs work, never coverage.
use super::*;
use knorke_gpu::Compute64;
use knorke_scene3d::Vertex;

#[derive(Debug)]
pub(super) struct Occlusion<'d> {
    pub active: bool,
    pub kernel: Compute64<'d>,
    // Five camera vectors, screen, then 512 + 128 + 32 + 8 depths.
    pub data: [[f32; 4]; 176],
}

impl Renderer3d<'_> {
    /// Like prepare, with GPU occlusion tests against solid two-sided mesh panels
    /// in this frame. Panels use triangle pairs ABC, ACD or ACB, ADC. Transparent,
    /// masked, virtual and backface-culled meshes never act as blockers.
    /// Calling ordinary prepare disables the test again, including after a teleport.
    pub fn prepare_occluded(
        &mut self,
        frame: &Frame3d<'_>,
        target: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        self.prepare(frame, target)?;
        if self.active_streams.is_empty() {
            return Ok(());
        }
        if self.occlusion.is_none() {
            self.occlusion = Some(Box::new(Occlusion {
                active: false,
                kernel: Compute64::new(&self.shaders, "scene3d_occluded.comp")?,
                data: [[0.; 4]; 176],
            }));
        }
        let o = self
            .occlusion
            .as_deref_mut()
            .ok_or_else(|| not_prepared("occlusion"))?;
        let v = &frame.view;
        let size = [target.width() as f32, target.height() as f32];
        o.data[5] = [v.cx, v.cy, size[0], size[1]];
        let depth = o.data[6..].as_flattened_mut();
        depth[..512].fill(f32::INFINITY);
        for draw in &self.draws {
            let Draw::Mesh {
                mesh,
                cull: false,
                params,
                ..
            } = *draw
            else {
                continue;
            };
            if self.streams.get(mesh).is_some() {
                continue;
            }
            let id = params[3].to_bits() as i32;
            let textures = &frame.scene.textures;
            if !textures.opaque().get(id as usize).copied().unwrap_or(false)
                || textures.get(id).is_none_or(|t| t.custom_levels)
            {
                continue;
            }
            let Some(m) = frame.scene.meshes.get(mesh) else {
                continue;
            };
            // Large arbitrary triangle soups are not architectural blockers.
            if m.triangle_count() > 128 {
                continue;
            }
            for pair in m.vertices().as_chunks::<6>().0 {
                panel(pair, v, size, depth);
            }
        }
        if !depth[..512].iter().any(|d| d.is_finite()) {
            return Ok(());
        }
        // Each parent stores the farthest child. A single uncovered child
        // therefore prevents the parent from rejecting a group.
        let mut start = 0;
        for w in [32, 16, 8] {
            let end = start + w * w / 2;
            for y in 0..w / 4 {
                for x in 0..w / 2 {
                    let i = start + 2 * y * w + 2 * x;
                    depth[end + y * w / 2 + x] = depth[i]
                        .max(depth[i + 1])
                        .max(depth[i + w])
                        .max(depth[i + w + 1]);
                }
            }
            start = end;
        }
        o.active = true;
        Ok(())
    }
}

fn panel(pair: &[Vertex; 6], v: &View, size: [f32; 2], depth: &mut [f32]) {
    let [a, b, c, d, e, f] = *pair;
    if a != d {
        return;
    }
    let points = if c == e {
        [a, b, c, f]
    } else if b == f {
        [a, c, b, e]
    } else {
        return;
    };
    let mut far = 0f32;
    let mut screen = [[0.; 2]; 4];
    for (out, p) in screen.iter_mut().zip(points) {
        let delta = Vec3::new(p.x, p.y, p.z) - v.eye;
        let z = delta.dot(v.forward);
        if !z.is_finite() || z <= v.near {
            return;
        }
        far = far.max(z);
        *out = [
            v.cx + delta.dot(v.right) * v.focal / z,
            v.cy - delta.dot(v.up) * v.focal / z,
        ];
        if out.iter().any(|a| !a.is_finite() || a.abs() > 65536.) {
            return;
        }
    }
    // Require strict convexity in screen space and the same winding throughout.
    let mut edges = [[0.; 3]; 4];
    let mut sign = 0.;
    let dx = size[0] / 32.;
    let dy = size[1] / 16.;
    for i in 0..4 {
        let [x, y] = screen[i];
        let [u, w] = screen[(i + 1) % 4];
        let [s, t] = screen[(i + 2) % 4];
        let (nx, ny) = (y - w, u - x);
        let turn = nx * (s - x) + ny * (t - y);
        if i == 0 {
            sign = turn.signum();
        }
        if turn * sign <= 0. {
            return;
        }
        let (nx, ny) = (nx * sign, ny * sign);
        // Minimise the edge equation over the entire tile plus two pixels.
        edges[i] = [
            nx,
            ny,
            nx * x + ny * y + nx.abs() * (dx * 0.5 + 2.) + ny.abs() * (dy * 0.5 + 2.),
        ];
    }
    for y in 0..16 {
        for x in 0..32 {
            let px = (x as f32 + 0.5) * dx;
            let py = (y as f32 + 0.5) * dy;
            if edges.iter().all(|&[a, b, c]| a * px + b * py > c) {
                let z = &mut depth[y * 32 + x];
                *z = z.min(far);
            }
        }
    }
}

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET, SDL_GPU_TEXTUREUSAGE_SAMPLER,
    SDL_GPUTextureUsageFlags,
};
use knorke_gpu::{ComputeInput, Filter, Samplers, Storage, TextureDesc};

pub(super) struct DepthPyramid<'d> {
    pub split: usize,
    pub skip: usize,
    tiles: Compute64<'d>,
    reduce: Compute64<'d>,
    pub select: Compute64<'d>,
    samplers: Samplers<'d>,
    base: Storage<'d>,
    pub levels: Storage<'d>,
}

impl<'d> DepthPyramid<'d> {
    pub(super) fn build(
        &self,
        cmd: &mut CommandBuffer<'d>,
        depth: TextureRef<'_>,
        near: f32,
    ) -> Result<(), Diagnostic> {
        self.tiles.run(
            cmd,
            ComputeInput::Sampled(depth, self.samplers.sampler(Filter::Nearest)),
            self.base.buffer(),
            bytemuck::bytes_of(&[depth.width(), depth.height(), near.to_bits(), 0]),
            512,
        )?;
        self.reduce.run(
            cmd,
            ComputeInput::Buffers(&[self.base.buffer()]),
            self.levels.buffer(),
            bytemuck::bytes_of(&[32u32, 0, 0, 0]),
            8,
        )
    }
}

impl Renderer3d<'_> {
    /// Render foreground meshes and grids first, then test virtual geometry against
    /// their actual depth. Put blockers before virtual objects in draw order. If
    /// the first mesh is virtual, it can itself block subsequent distinct streams.
    /// No depth is reused from a previous view. Falls back to ordinary selection
    /// when there is no suitable pair of foreground and background draws.
    pub fn prepare_depth_occluded(
        &mut self,
        frame: &Frame3d<'_>,
        target: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        self.prepare(frame, target)?;
        if self.active_streams.is_empty() {
            return Ok(());
        }
        let mut foreground = false;
        let mut skip = 0;
        let mut split = 0;
        for (i, d) in self.draws.iter().enumerate() {
            match *d {
                Draw::Mesh { mesh, .. } if self.streams.get(mesh).is_some() => {
                    if !foreground {
                        skip = 1;
                        foreground = true;
                    } else if skip == 0 || mesh != self.active_streams[0] {
                        split = i;
                        break;
                    }
                }
                Draw::Grid { .. } | Draw::Mesh { .. } => foreground = true,
                _ => {}
            }
        }
        if split == 0 {
            return Ok(());
        }
        if self.pyramid.is_none() {
            self.pyramid = Some(Box::new(DepthPyramid {
                split: 0,
                skip: 0,
                tiles: Compute64::new(&self.shaders, "scene3d_depth_tiles.comp")?,
                reduce: Compute64::new(&self.shaders, "scene3d_depth_reduce.comp")?,
                select: Compute64::new(&self.shaders, "scene3d_depth_select.comp")?,
                samplers: Samplers::new(self.gpu)?,
                base: Storage::compute(self.gpu, 512 * 4)?,
                levels: Storage::compute(self.gpu, 680 * 4)?,
            }));
        }
        if self
            .depth
            .as_ref()
            .is_none_or(|d| d.desc().usage.0 & SDL_GPU_TEXTUREUSAGE_SAMPLER.0 == 0)
        {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            self.depth = Some(Texture::new(
                self.gpu,
                TextureDesc::new(target.width(), target.height(), DEPTH_FORMAT, usage),
            )?);
        }
        if let Some(p) = self.pyramid.as_mut() {
            p.split = split;
            p.skip = skip;
        }
        Ok(())
    }
}
