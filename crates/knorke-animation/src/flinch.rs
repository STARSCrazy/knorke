//! What a blow does to a body that stays up: trunk and head give way and swing back.
//!
//! For the picture only, like [`Swing`](crate::Swing).

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use crate::{Limbs, Skeleton, Xform};

/// Something that hit the figure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Blow {
    /// The speed it gives the whole body.
    pub push: Vec3,
    /// Where it hit, as seen from between the feet; its axes are the world's.
    pub at: Vec3,
}

/// How fast trunk and head swing back, in radians a second, and how much of that is damped.
const SPRINGS: [[f32; 2]; 2] = [[8.0, 0.55], [13.0, 0.45]];
/// Radians a second per unit a second of the blow: bending, turning about the length, the head
/// when it is hit itself, and left behind when it is not.
const GIVES: [f32; 4] = [6.0, 25.0, 9.0, -3.5];
/// Farther they do not bend.
const MOST: [f32; 2] = [0.55, 0.5];
/// Above this height a blow bends the body away; below, it folds round it.
const FOLDS: f32 = 1.17;
/// From this height on it is the head that is hit.
pub const HEAD_HIGH: f32 = 1.42;

/// How trunk and head of one figure swing after blows: turn (axis times angle) and its speed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Flinch([[Vec3; 2]; 2]);

impl Flinch {
    /// Moves on by `dt` seconds, takes a new `blow` and adds the swing to `pose` (relative to
    /// the parents). `place` is where the figure stands.
    pub fn step(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        dt: f32,
        blow: Option<Blow>,
    ) {
        if let Some(Blow { push, at }) = blow {
            // a car does not bend it farther than a fist: then it falls anyway
            let push = push * (1.0 / det::max(0.5 * push.length(), 1.0));
            let over = Vec3::new(push.z, 0.0, -push.x);
            let bends = ((at.y - FOLDS) / 0.15).clamp(-0.8, 1.0);
            let turns = Vec3::new(0.0, at.z * push.x - at.x * push.z, 0.0);
            let head = GIVES[if at.y > HEAD_HIGH { 2 } else { 3 }];
            self.0[0][1] += over * (GIVES[0] * bends) + turns * GIVES[1];
            self.0[1][1] += over * head + turns * (0.5 * head);
        }
        if self.0.iter().flatten().all(|v| v.length_squared() < 1e-6) {
            self.0 = Default::default();
            return;
        }
        let steps = (dt.clamp(0.0, 0.1) * 240.0).ceil();
        let h = dt.clamp(0.0, 0.1) / det::max(steps, 1.0);
        for (([turn, speed], [rate, damp]), most) in self.0.iter_mut().zip(SPRINGS).zip(MOST) {
            for _ in 0..steps as u32 {
                *speed += (*turn * -(rate * rate) - *speed * (2.0 * damp * rate)) * h;
                *turn += *speed * h;
            }
            let far = turn.length();
            if far > most {
                *turn *= most / far;
                *speed *= 0.5;
            }
        }

        // from the head down to the hips, which stay as they are
        let joints = skeleton.joints();
        let mut chain = [0; 16];
        let mut count = 0;
        let mut next = Some(limbs.head);
        while let Some(j) = next.filter(|_| count < chain.len()) {
            chain[count] = j;
            count += 1;
            next = joints[usize::from(j)].parent;
        }
        let chain = &chain[..count];
        let find = |joint| chain.iter().position(|&j| j == joint).unwrap_or(0);
        let (neck, chest, pelvis) = (find(limbs.neck), find(limbs.chest), find(limbs.pelvis));
        let parts = [(chest..pelvis, self.0[0][0]), (0..neck + 1, self.0[1][0])];
        let mut above = place.rotation;
        for (i, &j) in chain.iter().enumerate().rev() {
            let own = &mut pose[usize::from(j)].rotation;
            let mut now = above * *own;
            for (part, turn) in &parts {
                let angle = turn.length() / det::max(part.len() as f32, 1.0);
                if part.contains(&i) && angle > 1e-5 {
                    now = Quat::from_axis_angle(turn.normalized(), angle) * now;
                }
            }
            *own = (above.conjugate() * now).normalize();
            above = now;
        }
    }
}
