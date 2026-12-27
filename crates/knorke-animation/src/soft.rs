//! Soft parts of a body that lag behind it, such as breasts: a [`Wobble`] hangs the middle of
//! each on a damped spring and moves its joint, and with it the skin and whatever clothes are
//! bound to the same joint. Support, as a bra gives, makes the springs stiffer.
//!
//! For the picture, like [`Swing`](crate::Swing): it must not feed the simulation.

use knorke_math::{Quat, Vec3, det};

use crate::swing::{JUMP, LONGEST};
use crate::{Skeleton, Xform};

const STEP: f32 = 1.0 / 120.0;
/// How many times as often a part swings with full support, and how much of the critical
/// damping it has without and with. Set so that running on the spot moves it about as much less
/// as measured on people: 21 mm without a bra, 9 mm in an everyday and 4 mm in a sports bra
/// (ISBS 2011, article 4910, read as an abstract only).
const TIGHTER: f32 = 2.0;
const DAMPING: [f32; 2] = [0.18, 0.45];
/// How much of the way a full support leaves.
const HELD: f32 = 0.45;
/// The hardest jerk of the body it feels, per second and second. A figure in a game starts and
/// stops within a frame, which no body does.
const JERK: f32 = 40.0;

/// A soft part around one joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soft {
    /// The joint its skin hangs on, which no clip moves.
    pub joint: u16,
    /// Its middle, relative to the joint.
    pub at: Vec3,
    /// How far its skin is from there.
    pub round: f32,
    /// How often it swings by itself, per second, without support.
    pub pace: f32,
    /// How far it gets away from its place.
    pub reach: f32,
    /// The most of any point's weight that lies on the joint: the joint moves as much further.
    pub share: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Point {
    /// How far the middle is from where the body has it, and how fast it moves against it.
    off: Vec3,
    speed: Vec3,
    /// Where the body has it, and the speed of the body there.
    target: Vec3,
    body: Vec3,
}

/// The moving state of the soft parts of one figure.
#[derive(Clone, Debug, Default)]
pub struct Wobble {
    softs: Vec<Soft>,
    /// One per soft part; none before the first step.
    points: Vec<Point>,
}

impl Wobble {
    /// The `softs` of one figure.
    pub fn new(softs: Vec<Soft>) -> Self {
        let points = Vec::with_capacity(softs.len());
        Self { softs, points }
    }

    /// As modelled again at the next step, for a figure put somewhere else.
    pub fn restart(&mut self) {
        self.points.clear();
    }

    /// Moves them on by `dt` seconds and shifts their joints in `pose` (relative to the
    /// parents, before [`Skeleton::palette`]). `place` is where the figure stands, `gravity`
    /// the pull there; the modelled shape hangs under `gravity` when it stands upright.
    /// `support` goes from 0, none, to 1, a firm sports bra. `pushes` is by how much something
    /// that touches each part shoves it aside; what is missing is not touched.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint, or a soft part names a joint that is not there.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        dt: f32,
        gravity: Vec3,
        support: f32,
        pushes: &[Vec3],
    ) {
        assert_eq!(pose.len(), skeleton.joints().len(), "one entry per joint");
        let fresh = self.points.len() != self.softs.len();
        self.points.resize(self.softs.len(), Point::default());
        let dt = dt.clamp(0.0, LONGEST);
        let steps = (dt / STEP).ceil();
        let h = dt / det::max(steps, 1.0);
        let support = support.clamp(0.0, 1.0);
        for (i, (soft, p)) in self.softs.iter().zip(&mut self.points).enumerate() {
            let joint = usize::from(soft.joint);
            let mut above = Xform::IDENTITY;
            let mut parent = skeleton.joints()[joint].parent;
            while let Some(j) = parent.map(usize::from) {
                above = pose[j].then(above);
                parent = skeleton.joints()[j].parent;
            }
            let above = place.then(above);
            let frame = above.then(pose[joint]);
            let way = frame.apply(soft.at) - p.target;
            p.target += way;
            if fresh || way.length_squared() > JUMP * JUMP {
                *p = Point {
                    target: p.target,
                    ..Point::default()
                };
                continue;
            }
            if dt <= 0.0 {
                continue;
            }
            let body = way * (1.0 / dt);
            let jerk = (body - p.body) * (1.0 / dt);
            let jerk = jerk * det::min(1.0, JERK / det::max(jerk.length(), 1e-6));
            p.body = body;
            let turned: Quat = frame.rotation * skeleton.rest(soft.joint).rotation.conjugate();
            let push = gravity - turned.rotate(gravity) - jerk;
            let pace = std::f32::consts::TAU * soft.pace * (1.0 + (TIGHTER - 1.0) * support);
            let damping = 2.0 * pace * (DAMPING[0] + (DAMPING[1] - DAMPING[0]) * support);
            let reach = soft.reach * (1.0 - (1.0 - HELD) * support);
            // it springs about where it is shoved to, less far if something holds it
            let shoved = pushes.get(i).copied().unwrap_or_default() * (reach / soft.reach);
            let shoved = shoved * det::min(1.0, reach / det::max(shoved.length(), 1e-6));
            for _ in 0..steps as u32 {
                // skin stretches less the further it is stretched
                let far = p.off.length_squared() / (reach * reach);
                let pull = (p.off - shoved) * (-pace * pace * (1.0 + 2.0 * far));
                p.speed += (pull - p.speed * damping + push) * h;
                p.off += p.speed * h;
                let len = p.off.length();
                if len > reach {
                    let out = p.off * (1.0 / len);
                    p.off = out * reach;
                    p.speed -= out * det::max(p.speed.dot(out), 0.0);
                }
            }
            let shift = p.off * (1.0 / det::max(soft.share, 0.1));
            pose[joint].translation += above.rotation.inv_rotate(shift);
        }
    }
}
