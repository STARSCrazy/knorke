//! The blur of a moving camera ([`Options3d::motion_blur`]): `scene3d_motion.frag` finds from a
//! pixel's depth where it stood in the last frame, and takes the mean along a part of that way.
use super::*;

use crate::look::motion_uniform;

/// Seconds after which the last frame's view is too old to have moved from.
const PAUSE: f64 = 0.25;

impl<'d> Renderer3d<'d> {
    /// The motion since the last frame that asked for it.
    pub(super) fn prepare_motion(&mut self, share: f32, time: f64) {
        let last = self.last_view.replace((self.view, time));
        let motion = last
            .filter(|(_, then)| (0.0..=PAUSE).contains(&(time - then)))
            .and_then(|(last, _)| motion_uniform(&last, &self.view, share));
        // a shutter that is not open copies the picture
        self.motion = motion.unwrap_or_default();
    }

    /// Records the pass from `picture` into `into`.
    pub(super) fn record_motion(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        into: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let fragment = StageBindings {
            samplers: &[self.linear(picture), self.depth_read()?],
            uniforms: &[bytemuck::cast_slice(&self.motion)],
            ..Default::default()
        };
        self.cover(cmd, MOTION, into, Load::DontCare, fragment)
    }
}
