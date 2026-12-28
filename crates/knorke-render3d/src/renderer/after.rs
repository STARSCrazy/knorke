//! What happens to the finished picture on its way into the target, or into the picture of the look
//! pass: a chain of passes, each reads what the one before it wrote. With any the scene draws into
//! a picture of the renderer's own.
use super::*;

/// One pass of the chain, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum After {
    /// `motion.rs`.
    Motion,
    /// `lens.rs`; also with [`Options3d::reflections`] or bending glass alone, which read the
    /// picture.
    Lens,
    /// The host's, by its place in `effects`.
    Effect(usize),
    /// [`Options3d::smooth_edges`]: `scene3d_edges.frag`.
    Edges,
}

impl<'d> Renderer3d<'d> {
    /// The chain of a frame of `w` x `h`, its pictures and pipelines. After the look pass has set
    /// the scene's format, which the last pass takes over as its own target's.
    pub(super) fn prepare_after(
        &mut self,
        frame: &Frame3d<'_>,
        (w, h): (u32, u32),
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        self.after.clear();
        if o.motion_blur > 0.0 {
            self.after.push(After::Motion);
        }
        if self.follows() {
            self.prepare_motion(o.motion_blur, frame.time);
        } else if o.inspect.is_none() && !self.probing {
            self.forget_motion();
        }
        let lens = o.lens() || self.bends || (self.lut.is_some() && o.inspect.is_none());
        if lens {
            self.after.push(After::Lens);
        }
        if o.inspect.is_none() {
            let on = |(k, e): (usize, &effect::Effect<'_>)| e.is_on().then_some(After::Effect(k));
            self.after
                .extend(self.effects.iter().enumerate().filter_map(on));
        }
        // a palette is about hard pixels
        if o.smooth_edges && !(o.quantize && frame.palette.is_some()) {
            self.after.push(After::Edges);
        }
        if self.after.is_empty() {
            return Ok(());
        }
        let format = std::mem::replace(&mut self.scene_format, PICTURE_FORMAT);
        for (k, map) in self.between.iter_mut().take(self.after.len()).enumerate() {
            let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
            let new = cover::fit(map, self.gpu, (w, h), PICTURE_FORMAT, read)?;
            // the second one also comes when a pass is switched on, and the eye stays used to the light
            if new && k == 0 {
                self.metered = None;
            }
        }
        for (k, what) in self.after.iter().enumerate() {
            let last = k + 1 == self.after.len();
            let into = if last { format } else { PICTURE_FORMAT };
            let program = match what {
                After::Motion => {
                    // those too that only frames need in which something moves by itself: it would
                    // stutter just as it starts to
                    for (program, into) in [
                        (WAYS, motion::WAYS_FORMAT),
                        (WAY_TILES, motion::WAYS_FORMAT),
                        (MOTION_OWN, into),
                    ] {
                        self.pipelines.get(&mut self.shaders, program, into)?;
                    }
                    MOTION
                }
                After::Lens => LENS,
                After::Effect(k) => {
                    self.effects[*k].prepare(&mut self.shaders, into)?;
                    continue;
                }
                After::Edges => EDGES,
            };
            self.pipelines.get(&mut self.shaders, program, into)?;
        }
        if lens {
            self.prepare_lens(frame, w, h)?;
        }
        Ok(())
    }

    /// Where the scene draws if the chain ends in `finished`.
    pub(super) fn scene_target<'a>(
        &'a self,
        finished: TextureRef<'a>,
    ) -> Result<TextureRef<'a>, Diagnostic> {
        if self.after.is_empty() {
            return Ok(finished);
        }
        map_ref(&self.between[0], "the picture")
    }

    /// Whether something reads the frame's depth once all is drawn.
    pub(super) fn reads_depth_after(&self) -> bool {
        !self.after.is_empty() || self.gathers().is_some()
    }

    /// Records the chain; the finished picture goes into `finished`.
    pub(super) fn record_after(
        &self,
        cmd: &mut CommandBuffer<'d>,
        finished: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        for (k, what) in self.after.iter().enumerate() {
            let from = map_ref(&self.between[k % 2], "the picture")?;
            let into = if k + 1 == self.after.len() {
                finished
            } else {
                map_ref(&self.between[(k + 1) % 2], "the picture")?
            };
            match what {
                After::Motion => self.record_motion(cmd, from, into)?,
                After::Lens => self.record_lens(cmd, from, into)?,
                After::Effect(k) => self.record_effect(cmd, &self.effects[*k], from, into)?,
                After::Edges => {
                    let fragment = StageBindings {
                        samplers: &[self.linear(from)],
                        ..Default::default()
                    };
                    self.cover(cmd, EDGES, into, Load::DontCare, fragment)?;
                }
            }
        }
        Ok(())
    }
}
