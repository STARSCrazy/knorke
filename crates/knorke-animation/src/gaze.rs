//! Eyes and a head that look at something: a [`Gaze`] picks what is interesting and turns the
//! joints of a pose there, on top of whatever clip plays.
//!
//! The eyes jump, the head follows slower and only as far as needed, and while it still turns
//! the eyes stay on the target. For the picture only, like [`crate::Swing`].

use knorke_math::{Quat, Vec3, det};
use knorke_types::{Seed, unit_f32};

use crate::{Skeleton, Xform};

/// The joints that look. The figure looks along +z with +y up in its rest pose.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    /// The head.
    pub head: u16,
    /// Joints that turn, parents first, and the share of the turn each takes: a little for the
    /// chest, the rest for neck and head.
    pub turning: Vec<(u16, f32)>,
    /// The eyeballs, children of the head, each in the middle of its ball.
    pub eyes: [u16; 2],
}

/// Something a figure may look at, in the space it stands in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interest {
    /// Stays the same from frame to frame.
    pub id: u32,
    /// Where it is.
    pub at: Vec3,
    /// How much it draws the eyes: 1 a person close by.
    pub pull: f32,
}

/// Yaw to the figure's left and pitch downwards, in radians.
type Turn = [f32; 2];

/// How far the eyes turn in the head, and the head on the body.
const EYES: Turn = [0.6, 0.4];
const HEAD: Turn = [1.2, 0.6];
/// Up to here the eyes go alone.
const LAZY: Turn = [0.12, 0.1];
/// What is further round than this is not seen.
const SEEN: f32 = 1.9;
/// Radians a second the eyes jump.
const JUMP: f32 = 9.0;
/// How quickly the head follows, per second.
const FOLLOW: f32 = 7.0;
/// Without anything to look at the eyes rest this far ahead.
const AHEAD: f32 = 4.0;

/// Where one figure looks. The state between two frames.
#[derive(Clone, Copy, Debug)]
pub struct Gaze {
    seed: Seed,
    draws: u64,
    /// The interest looked at and how long.
    on: Option<u32>,
    since: f32,
    patience: f32,
    /// The gaze and the head against the pose of the clip.
    eyes: Turn,
    head: Turn,
    speed: Turn,
    /// Small wandering of the eyes, and of the head with a tilt; the seconds to the next.
    dart: Turn,
    next_dart: f32,
    sway: [f32; 3],
    sway_to: [f32; 3],
    next_sway: f32,
    glance: Turn,
}

impl Gaze {
    /// Looks ahead; figures with different seeds do not move alike.
    pub fn new(seed: Seed) -> Self {
        Self {
            seed,
            draws: 0,
            on: None,
            since: 0.0,
            patience: 0.0,
            eyes: [0.0; 2],
            head: [0.0; 2],
            speed: [0.0; 2],
            dart: [0.0; 2],
            next_dart: 0.0,
            sway: [0.0; 3],
            sway_to: [0.0; 3],
            next_sway: 0.0,
            glance: [0.; 2],
        }
    }

    /// Lower the gaze for one step. The eyes move first and the head follows.
    pub fn glance_down(&mut self, radians: f32) {
        self.glance_at(0., radians.clamp(0., EYES[1]));
    }

    /// One-step offset in radians, positive to the actor's left and down.
    pub fn glance_at(&mut self, yaw: f32, pitch: f32) {
        self.glance = [yaw.clamp(-EYES[0], EYES[0]), pitch.clamp(-EYES[1], EYES[1])];
    }

    /// The [`Interest::id`] looked at.
    pub fn target(&self) -> Option<u32> {
        self.on
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.draws += 1;
        low + (high - low) * unit_f32(self.seed.derive(self.draws).0)
    }

    /// Turns `pose` (relative to the parents, before [`Skeleton::palette`]) of a figure placed
    /// by `place` towards the most interesting of `interests`; `None` lets go, and the head
    /// falls back to the clip. Returns how far the eyes are
    /// turned in the head, yaw to the figure's left and pitch downwards, for the lids
    /// ([`crate::Face::step`]).
    pub fn step(
        &mut self,
        look: &Look,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        interests: Option<&[Interest]>,
        seconds: f32,
    ) -> [f32; 2] {
        let limp = interests.is_none();
        let interests = interests.unwrap_or(&[]);
        // The head as the clip holds it, as a turn from its rest.
        let rest = |joint| skeleton.rest(joint);
        let head = in_model(skeleton, pose, look.head);
        let facing = head.rotation * rest(look.head).rotation.conjugate();
        let eye_rest = (rest(look.eyes[0]).translation + rest(look.eyes[1]).translation) * 0.5;
        let from = head.apply(rest(look.head).inverse().apply(eye_rest));
        let back = place.inverse();
        let towards = |at: Vec3| facing.inv_rotate(back.apply(at) - from);

        self.choose(interests, &towards, seconds);
        let target = interests.iter().find(|i| Some(i.id) == self.on);
        let way = target.map_or(Vec3::new(0.0, 0.0, AHEAD), |i| towards(i.at));
        let distance = det::max(way.length(), 0.2);

        if limp {
            (self.dart, self.sway_to) = ([0.0; 2], [0.0; 3]);
        } else {
            self.wander(target.is_some(), seconds);
        }
        let [yaw, pitch] = angles(way);
        let glance = core::mem::take(&mut self.glance);
        let goal = [
            yaw + self.dart[0] + glance[0],
            pitch + self.dart[1] + glance[1],
        ];
        let ease = 1.0 - det::exp(-1.5 * seconds);
        for (sway, to) in self.sway.iter_mut().zip(self.sway_to) {
            *sway += (to - *sway) * ease;
        }
        for k in 0..2 {
            let jump = JUMP * seconds;
            self.eyes[k] += (goal[k] - self.eyes[k]).clamp(-jump, jump);
            // The head goes most of the way beyond what the eyes do alone.
            let beyond = det::max(goal[k].abs() - LAZY[k], 0.0) * 0.8;
            let to = beyond.copysign(goal[k]).clamp(-HEAD[k], HEAD[k]) + self.sway[k];
            // A spring without overshoot, exact for any length of step.
            let off = self.head[k] - to;
            let run = self.speed[k] + FOLLOW * off;
            let decay = det::exp(-FOLLOW * seconds);
            self.head[k] = to + (off + run * seconds) * decay;
            self.speed[k] = (self.speed[k] - FOLLOW * run * seconds) * decay;
        }

        for &(joint, share) in &look.turning {
            let tilt = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), self.sway[2] * share);
            let turn = turned(self.head.map(|a| a * share)) * tilt;
            let now = in_model(skeleton, pose, joint).rotation;
            let new = facing * turn * facing.conjugate() * now;
            set_rotation(skeleton, pose, joint, new);
        }
        // From where the head is now the eyes point at the target itself.
        let point = from + facing.rotate(turned(self.eyes).rotate(Vec3::new(0.0, 0.0, distance)));
        let head = in_model(skeleton, pose, look.head);
        let facing = head.rotation * rest(look.head).rotation.conjugate();
        let mut mean = [0.0; 2];
        for joint in look.eyes {
            let ball = in_model(skeleton, pose, joint).translation;
            let mut turn = angles(facing.inv_rotate(point - ball));
            for k in 0..2 {
                turn[k] = turn[k].clamp(-EYES[k], EYES[k]);
                mean[k] += turn[k] * 0.5;
            }
            let new = facing * turned(turn) * rest(joint).rotation;
            set_rotation(skeleton, pose, joint, new);
        }
        mean
    }

    /// Stays with what it looks at until something else draws more or it has seen enough.
    fn choose(&mut self, interests: &[Interest], towards: &impl Fn(Vec3) -> Vec3, seconds: f32) {
        self.since += seconds;
        let bored = self.since > self.patience;
        let mut best = (0.0, None);
        for i in interests {
            let way = towards(i.at);
            let [yaw, _] = angles(way);
            if yaw.abs() > SEEN {
                continue;
            }
            let mut worth = i.pull * (1.0 - 0.3 * yaw.abs() / SEEN) / (1.0 + 0.1 * way.length());
            if Some(i.id) == self.on {
                worth *= if bored { 0.4 } else { 1.5 };
            }
            if worth > best.0 {
                best = (worth, Some(i.id));
            }
        }
        if best.1 != self.on || bored {
            self.on = best.1;
            self.since = 0.0;
            self.patience = self.between(2.5, 7.0);
        }
    }

    /// Eyes are never quite still, and without a target they look about.
    fn wander(&mut self, busy: bool, seconds: f32) {
        self.next_dart -= seconds;
        if self.next_dart <= 0.0 {
            let far = if busy { 0.03 } else { 0.35 };
            self.dart = [self.between(-far, far), self.between(-0.3 * far, 0.5 * far)];
            self.next_dart = if busy {
                self.between(0.3, 1.5)
            } else {
                self.between(1.0, 4.0)
            };
        }
        self.next_sway -= seconds;
        if self.next_sway <= 0.0 {
            self.sway_to = [
                self.between(-0.06, 0.06),
                self.between(-0.03, 0.06),
                self.between(-0.07, 0.07),
            ];
            self.next_sway = self.between(1.0, 5.0);
        }
    }
}

/// The turn from +z to `way`.
fn angles(way: Vec3) -> Turn {
    [
        det::atan2(way.x, way.z),
        -det::atan2(way.y, det::hypot(way.x, way.z)),
    ]
}

fn turned([yaw, pitch]: Turn) -> Quat {
    Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw)
        * Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), pitch)
}

/// Where a joint of a pose is in model space.
fn in_model(skeleton: &Skeleton, pose: &[Xform], joint: u16) -> Xform {
    let mut at = pose[usize::from(joint)];
    let mut above = skeleton.joints()[usize::from(joint)].parent;
    while let Some(parent) = above {
        at = pose[usize::from(parent)].then(at);
        above = skeleton.joints()[usize::from(parent)].parent;
    }
    at
}

/// Gives a joint a rotation in model space.
fn set_rotation(skeleton: &Skeleton, pose: &mut [Xform], joint: u16, rotation: Quat) {
    let parent = skeleton.joints()[usize::from(joint)].parent;
    let parent = parent.map_or(Quat::IDENTITY, |p| in_model(skeleton, pose, p).rotation);
    pose[usize::from(joint)].rotation = (parent.conjugate() * rotation).normalize();
}
