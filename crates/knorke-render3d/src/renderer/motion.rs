//! The way everything goes from frame to frame, and the blur of what moves ([`Options3d::motion_blur`]). `scene3d_motion.frag` finds from a pixel's
//! depth where it stood in the last frame's view, and takes the mean along a part of that way.
//!
//! What moved by itself has its vertices of the last frame kept beside the new ones. Only frames
//! with such a thing draw a map of its ways and the longest of them per tile; there a pixel knows
//! what passes over it from beside (after McGuire et al. 2012, "A Reconstruction Filter for Plausible
//! Motion Blur").
use super::*;
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT;

use crate::look::{MotionUniform, WAY_BLOCK, motion_uniform};

/// Seconds after which the last frame's view is too old to have moved from.
const PAUSE: f64 = 0.25;

/// Ways in pixels.
pub(super) const WAYS_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT;
/// `kNobody` of `scene3d_motion.hlsli`.
const NOBODY: f32 = 10_000.0;

/// The motion since the last frame that asked for it.
#[derive(Default)]
pub(super) struct Motion<'d> {
    /// View and time of that frame.
    last: Option<(ViewUniform, f64)>,
    uniform: MotionUniform,
    /// Whether anything asks how a mesh moved: a blur or `temporal.rs`.
    open: bool,
    /// Counts the frames that ask, and whether the newest was recorded.
    frame: u64,
    seen: bool,
    /// Something the frame draws moved by itself.
    pub(super) own: bool,
    /// The ways of what moves by itself, the longest per [`WAY_BLOCK`] and per tile.
    maps: [Option<Texture<'d>>; 3],
}

/// What a mesh keeps for the next frame's motion.
#[derive(Debug, Default)]
pub(super) struct Kept<'d> {
    /// The vertices the last frame with motion blur showed, once the mesh has others.
    last: Option<skin::Vertices<'d>>,
    /// The newest such frame it was in, and its revision there.
    shown: Option<(Revision, u64)>,
    /// It is not where it was in the frame before.
    moved: bool,
}

impl Kept<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        self.last.iter().for_each(|v| v.memory(held));
    }
}

impl Motion<'_> {
    /// The view of the last frame that asked, if it was recorded.
    pub(super) fn last_view(&self) -> Option<&ViewUniform> {
        self.last.as_ref().filter(|_| self.seen).map(|(v, _)| v)
    }

    pub(super) fn recorded(&mut self) {
        self.seen = true;
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        for (name, map) in ["ways", "ways by block", "ways by tile"]
            .iter()
            .zip(&self.maps)
        {
            held.texture(name, map);
        }
    }
}

impl<'d> Renderer3d<'d> {
    /// Whether the frame needs to know what moved.
    pub(super) fn follows(&self) -> bool {
        self.after.contains(&after::After::Motion) || self.gathers().is_some()
    }

    /// The motion since the last frame that asked for it.
    pub(super) fn prepare_motion(&mut self, share: f32, time: f64) {
        let m = &mut self.motion;
        let last = m.last.replace((self.shown, time)).filter(|_| m.seen);
        // a shutter that is not open copies the picture
        m.uniform = last
            .filter(|(_, then)| (0.0..=PAUSE).contains(&(time - then)))
            .and_then(|(last, _)| motion_uniform(&last, &self.shown, share))
            .unwrap_or_default();
        m.open = m.uniform[4][3] > 0.0;
        if let Some(t) = self.temporal.as_mut().filter(|t| t.on) {
            m.open |= t.uniform[4][3] > 0.0;
            m.uniform[6] = t.uniform[6];
        }
        m.frame += 1;
        m.seen = false;
    }

    /// Drops what is kept, in a frame without motion blur.
    pub(super) fn forget_motion(&mut self) {
        if self.motion.last.is_some() {
            self.motion = Motion::default();
            self.meshes
                .iter_mut()
                .for_each(|(_, m)| m.kept = Kept::default());
        }
    }

    /// Takes mesh `handle` out to write it anew: a buffer to write into, and what stays.
    pub(super) fn take_vertices(
        &mut self,
        handle: Handle<Mesh>,
    ) -> (Option<skin::Vertices<'d>>, Kept<'d>) {
        let Some(mut m) = self.meshes.remove(handle) else {
            return (None, Kept::default());
        };
        // a picture of the probe may have written it since
        if m.kept.shown.is_some_and(|(shown, _)| shown == m.revision) {
            let free = m.kept.last.replace(m.buffer);
            return (free, m.kept);
        }
        (Some(m.buffer), m.kept)
    }

    /// Finds whether mesh `handle`, written for this frame, moved since the last.
    pub(super) fn follow(&mut self, handle: Handle<Mesh>) {
        let Some(m) = self.meshes.get_mut(handle) else {
            return;
        };
        let now = self.motion.frame;
        let shown = m.kept.shown.replace((m.revision, now));
        if shown.is_some_and(|(_, frame)| frame == now) {
            return;
        }
        let open = self.motion.open;
        let other = |(was, frame)| frame + 1 == now && was != m.revision;
        let as_many = |last: &skin::Vertices<'_>| last.bytes() == m.buffer.bytes();
        m.kept.moved =
            open && shown.is_some_and(other) && m.kept.last.as_ref().is_some_and(as_many);
    }

    /// What the frame draws that moved by itself, and its vertices.
    fn moving(&self) -> impl Iterator<Item = (&GpuMesh<'d>, u32)> {
        self.draws.iter().filter_map(|d| match *d {
            Draw::Mesh { mesh, vertices, .. } => {
                let mesh = self.meshes.get(mesh).filter(|m| m.kept.moved);
                mesh.map(|m| (m, vertices))
            }
            _ => None,
        })
    }

    /// The maps of the ways, once the frame's draws are known.
    pub(super) fn prepare_ways(
        &mut self,
        full: (u32, u32),
        drawn: (u32, u32),
    ) -> Result<(), Diagnostic> {
        let own = self.moving().next().is_some();
        self.motion.own = own;
        if !own {
            return Ok(());
        }
        if let Some(t) = self.temporal.as_mut().filter(|t| t.on) {
            t.prepare_ways(self.gpu, drawn)?;
        }
        if self.motion.uniform[4][3] == 0.0 {
            return Ok(());
        }
        let mut size = full;
        let blocks = [1, WAY_BLOCK, self.way_blocks()];
        for (map, block) in self.motion.maps.iter_mut().zip(blocks) {
            size = (size.0.div_ceil(block), size.1.div_ceil(block));
            let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
            cover::fit(map, self.gpu, size, WAYS_FORMAT, read)?;
        }
        Ok(())
    }

    /// How many blocks a tile has along a side.
    fn way_blocks(&self) -> u32 {
        self.motion.uniform[5][1] as u32 / WAY_BLOCK
    }

    /// Records the pass from `picture` into `into`.
    pub(super) fn record_motion(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        into: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let uniforms: &[&[u8]] = &[bytemuck::cast_slice(&self.motion.uniform)];
        let [picture, depth] = [self.linear(picture), self.shown_depth()?];
        if !self.motion.own || self.motion.uniform[4][3] == 0.0 {
            let fragment = StageBindings {
                samplers: &[picture, depth],
                uniforms,
                ..Default::default()
            };
            return self.cover(cmd, MOTION, into, Load::DontCare, fragment);
        }
        let map = |k: usize| map_ref(&self.motion.maps[k], "the ways");
        let [ways, blocks, tiles] = [map(0)?, map(1)?, map(2)?];
        match self.gathers() {
            Some(t) => {
                let fragment = StageBindings {
                    samplers: &[self.nearest(t.ways()?)],
                    uniforms,
                    ..Default::default()
                };
                self.cover(cmd, TEMPORAL_WAYS, ways, Load::DontCare, fragment)?;
            }
            None => self.record_ways(cmd, ways, &self.motion.uniform)?,
        }
        for (from, to, block) in [
            (ways, blocks, WAY_BLOCK),
            (blocks, tiles, self.way_blocks()),
        ] {
            let side = [block, 0, 0, 0];
            let fragment = StageBindings {
                samplers: &[self.nearest(from)],
                uniforms: &[bytemuck::bytes_of(&side)],
                ..Default::default()
            };
            self.cover(cmd, WAY_TILES, to, Load::DontCare, fragment)?;
        }
        let fragment = StageBindings {
            samplers: &[picture, depth, self.nearest(ways), self.nearest(tiles)],
            uniforms,
            ..Default::default()
        };
        self.cover(cmd, MOTION_OWN, into, Load::DontCare, fragment)
    }

    /// The ways by `uniform` of what moved by itself, drawn as the scene.
    pub(super) fn record_ways(
        &self,
        cmd: &mut CommandBuffer<'d>,
        ways: TextureRef<'_>,
        uniform: &MotionUniform,
    ) -> Result<(), Diagnostic> {
        let pipeline = self.pipeline(WAYS, WAYS_FORMAT)?;
        let motion: &[u8] = bytemuck::cast_slice(uniform);
        let clear = Load::Clear([NOBODY, 0.0, 0.0, 0.0]);
        let mut pass = cmd.render_pass(&[ColorTarget::new(ways, clear)])?;
        for (m, vertices) in self.moving() {
            let last = m.kept.last.as_ref();
            let last = last.ok_or_else(|| not_prepared("a mesh before"))?;
            let bindings = Bindings {
                vertex: StageBindings {
                    storage_buffers: &[m.buffer.buffer()?, last.buffer()?],
                    uniforms: &[bytemuck::bytes_of(&self.view), motion],
                    ..Default::default()
                },
                fragment: StageBindings {
                    samplers: &[self.depth_read()?],
                    uniforms: &[motion],
                    ..Default::default()
                },
            };
            pass.bind_program(pipeline, &bindings)?;
            pass.draw(vertices, 1, 0, 0)?;
        }
        Ok(())
    }
}
