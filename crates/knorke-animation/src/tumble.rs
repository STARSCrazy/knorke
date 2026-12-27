//! A figure that falls over: a jointed doll with muscles takes over from the clips.
//!
//! [`Tumble`] keeps twenty points of the body (hips, chest, head, elbows, hands, …) that fall
//! and hold together by position-based dynamics, as [`Cloth`](crate::Cloth) does. Muscles pull
//! them towards the shape the clip has at that moment, relative to the trunk, so a clip of
//! flailing arms still flails. While the trunk falls it looks where it will come down, on the
//! floor or on a [`Block`](crate::Block), and reaches there with both hands; hands that touch
//! give way slowly instead of folding. Afterwards the muscles rest, until the host leads the
//! body back into a clip.
//!
//! No joint bends farther than a person's does ([`Tumble::bend`]). It does not run into that limit
//! at full speed: sinews and muscles brake it before ([`soften`]). A body without strength, tired
//! or out cold ([`Limp::awake`]), goes to the posture in which all its muscles are at rest
//! ([`Tumble::relax`]), and what knocks it over throws arms and legs about ([`Tumble::fling`]).
//! After Lincoln Margison, "Improving ragdolls forever" (2026). Floor and blocks have the
//! last word: also on the way back into the clip nothing reaches into them.
//!
//! For the picture only, like [`Swing`](crate::Swing): the step follows the time between two
//! frames.

use knorke_math::{Quat, Vec3, Vec3Ext, det};
use knorke_types::{splitmix64, unit_f32};

use crate::cloth::held;
use crate::swing::{Around, Flood, LONGEST, arc, mix};
use crate::{Skeleton, Xform};

mod hands;
mod stance;

pub use hands::{Goal, Touch};
pub use stance::{Poser, Stance};

/// Longest step in seconds.
const STEP: f32 = 1.0 / 240.0;
/// Rounds of lengths and contacts in a step.
const ROUNDS: usize = 10;
/// How fast the muscles pull per second: in the air, reaching for the ground, and lying.
const MUSCLES: [f32; 3] = [9.0, 22.0, 2.5];
/// After so many seconds nothing holds a falling body up any more, and how fast that goes.
const TIRES: [f32; 2] = [0.35, 4.0];
/// How fast the trunk is kept from turning over, per second; see [`Tumble::lean`].
const BALANCE: f32 = 14.0;
/// How fast it is kept from rolling over about its length, per second; see [`Tumble::face`].
const SQUARE: f32 = 8.0;
/// The hands reach out this many seconds before the chest comes down.
const FORESIGHT: f32 = 0.7;
/// How fast an arm that carries the body folds, in units a second, and at what share of its
/// length it lets go.
const YIELD: f32 = 1.3;
const FOLDED: f32 = 0.45;
/// Speed upwards of legs that are knocked away, by how much faster than the body they go.
const LIFTS: f32 = 0.6;
/// Faster than that the hands go to the head, and how long they stay there once it lies.
const GUARDS: f32 = 3.5;
const COVERS: f32 = 0.6;
/// From this share of a joint's way to its limit on it gets stiff, how much of its speed that
/// takes per second right at the limit, and how fast it gives way back.
const SOFT: f32 = 0.7;
const BRAKES: f32 = 70.0;
const RECOILS: f32 = 5.0;
/// How fast a body without strength goes to its posture at rest, per second, and how fast that
/// ends once it lies.
const TENSION: f32 = 2.2;
const SETTLED: f32 = 1.0;
/// The most that flings arms and legs, in units a second.
const FLINGS: f32 = 5.0;
/// Grip on the ground, as [`Fabric::friction`](crate::Fabric::friction).
const GRIP: f32 = 0.7;
/// Speed lost per second, in the air and lying.
const DRAG: [f32; 2] = [0.2, 4.0];
/// Up to this [`Limp::hold`] nothing leads it yet.
const SETTLES: f32 = 0.3;
/// The most a point is led back into the clip, in units a second.
const HASTE: f32 = 4.0;
/// Speed lost per second on the way back into the clip.
const STEADY: f32 = 120.0;
/// How fast it is drawn, level, to where the host has it, per second.
const TETHER: f32 = 3.0;

/// The joints of a body with two arms and two legs. Left before right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limbs {
    /// The hips, parent of legs and trunk.
    pub pelvis: u16,
    /// Parent of neck and arms.
    pub chest: u16,
    /// Below the head.
    pub neck: u16,
    /// The head.
    pub head: u16,
    /// Upper arm, forearm, hand.
    pub arms: [[u16; 3]; 2],
    /// Thigh, shin, foot.
    pub legs: [[u16; 3]; 2],
    /// A joint in the middle of a middle finger.
    pub fingers: [u16; 2],
    /// The balls of the feet.
    pub toes: [u16; 2],
}

/// What the host wants of a falling figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limp {
    /// Speed the body as a whole is knocked over with. Counts once, when the fall begins.
    pub push: Vec3,
    /// How high above the feet: up there it goes over, low down its feet go first.
    pub high: f32,
    /// 0 lies and falls by itself, 1 is back in the clip; in between it is led there.
    pub hold: f32,
    /// Out cold it neither catches itself nor covers its head.
    pub awake: bool,
}

// The points.
const PELVIS: usize = 0;
const CHEST: usize = 1;
const NECK: usize = 2;
/// The middle of the skull.
const HEAD: usize = 3;
const SHOULDERS: [usize; 2] = [4, 5];
const ELBOWS: [usize; 2] = [6, 7];
const HANDS: [usize; 2] = [8, 9];
const HIPS: [usize; 2] = [10, 11];
const KNEES: [usize; 2] = [12, 13];
const FEET: [usize; 2] = [14, 15];
const FINGERS: [usize; 2] = [16, 17];
/// The tips.
const TOES: [usize; 2] = [18, 19];
const COUNT: usize = 20;

/// How far the skin is around each point.
const ROUND: [f32; COUNT] = [
    0.13, 0.14, 0.075, 0.12, 0.08, 0.08, 0.05, 0.05, 0.035, 0.035, 0.11, 0.11, 0.08, 0.08, 0.075,
    0.075, 0.025, 0.025, 0.045, 0.045,
];
/// How easily each is moved: 1 over its mass.
const LIGHT: [f32; COUNT] = [
    0.3, 0.3, 0.6, 0.8, 0.6, 0.6, 1.5, 1.5, 2.0, 2.0, 0.4, 0.4, 0.8, 0.8, 1.2, 1.2, 3.0, 3.0, 2.0,
    2.0,
];

/// Two points and how near and how far they may be, as shares of their distance at rest.
type Stick = (usize, usize, f32, f32);

const STICKS: [Stick; 42] = {
    let mut s = [(0, 0, 1.0, 1.0); 42];
    s[0] = (PELVIS, CHEST, 0.9, 1.0);
    s[1] = (CHEST, NECK, 1.0, 1.0);
    s[2] = (NECK, HEAD, 1.0, 1.0);
    s[3] = (HEAD, CHEST, 0.85, 1.0);
    s[4] = (SHOULDERS[0], SHOULDERS[1], 1.0, 1.0);
    s[5] = (HIPS[0], HIPS[1], 1.0, 1.0);
    // a knee does not come to the chest nor the knees and feet into each other
    s[6] = (KNEES[0], KNEES[1], 0.8, 9.0);
    s[7] = (FEET[0], FEET[1], 0.7, 9.0);
    // the trunk does not fold up
    s[40] = (PELVIS, NECK, 0.9, 1.0);
    s[41] = (PELVIS, HEAD, 0.78, 1.0);
    let mut i = 0;
    while i < 2 {
        let o = 1 - i;
        let k = 8 + 16 * i;
        s[k] = (SHOULDERS[i], ELBOWS[i], 1.0, 1.0);
        s[k + 1] = (ELBOWS[i], HANDS[i], 1.0, 1.0);
        s[k + 2] = (HIPS[i], KNEES[i], 1.0, 1.0);
        s[k + 3] = (KNEES[i], FEET[i], 1.0, 1.0);
        s[k + 4] = (PELVIS, HIPS[i], 1.0, 1.0);
        s[k + 5] = (CHEST, SHOULDERS[i], 1.0, 1.0);
        s[k + 6] = (NECK, SHOULDERS[i], 1.0, 1.0);
        s[k + 7] = (HEAD, SHOULDERS[i], 0.8, 1.25);
        // the trunk bends and twists a little
        s[k + 8] = (HIPS[i], CHEST, 0.85, 1.08);
        s[k + 9] = (HIPS[i], SHOULDERS[i], 0.8, 1.1);
        s[k + 10] = (HIPS[i], SHOULDERS[o], 0.85, 1.1);
        s[k + 11] = (SHOULDERS[i], HANDS[i], 0.35, 1.0);
        s[k + 12] = (HIPS[i], FEET[i], 0.4, 1.0);
        s[k + 13] = (KNEES[i], CHEST, 0.35, 9.0);
        s[k + 14] = (HANDS[i], FINGERS[i], 1.0, 1.0);
        s[k + 15] = (FEET[i], TOES[i], 1.0, 1.0);
        i += 1;
    }
    s
};
/// What a hand does not go into: how near it may come to these points.
const BODY: [(usize, f32); 4] = [(PELVIS, 0.18), (CHEST, 0.17), (HEAD, 0.14), (NECK, 0.12)];
/// Bones that lie across an edge between their ends.
const BONES: [(usize, usize); 17] = [
    (PELVIS, CHEST),
    (CHEST, NECK),
    (CHEST, HEAD),
    (CHEST, SHOULDERS[0]),
    (CHEST, SHOULDERS[1]),
    (HIPS[0], SHOULDERS[0]),
    (HIPS[1], SHOULDERS[1]),
    (HIPS[0], KNEES[0]),
    (HIPS[1], KNEES[1]),
    (KNEES[0], FEET[0]),
    (KNEES[1], FEET[1]),
    (FEET[0], TOES[0]),
    (FEET[1], TOES[1]),
    (SHOULDERS[0], ELBOWS[0]),
    (SHOULDERS[1], ELBOWS[1]),
    (ELBOWS[0], HANDS[0]),
    (ELBOWS[1], HANDS[1]),
];

// How far the joints of a grown person bend, in radians (goniometry: the usual clinical norms,
// rounded). Cones: to the front, the back, outwards and inwards.
const SPINE: [f32; 4] = [0.8, 0.4, 0.45, 0.45];
const NAPE: [f32; 4] = [0.9, 0.9, 0.7, 0.7];
const SHOULDER: [f32; 4] = [2.95, 0.87, 2.8, 0.7];
/// To the front with what the small of the back adds, or nobody could squat.
const HIP: [f32; 4] = [2.5, 0.35, 0.8, 0.45];
const WRIST: [f32; 4] = [1.2; 4];
/// The chest twists this far against the hips.
const TWIST: f32 = 0.6;
/// Hinges: the least and the greatest bend, and how far the bone above turns about itself.
/// Never quite straight: a straight one would carry the body for ever.
const ELBOW: [f32; 3] = [0.12, 2.5, 1.3];
const KNEE: [f32; 3] = [0.05, 2.4, 0.7];
/// An ankle's bends count from how the foot stands at rest. Up as far as it bends with the
/// body's weight on it.
const ANKLE: [f32; 3] = [-0.75, 0.6, 0.35];
/// How far a sole tips to its side to lie flat, in radians: towards the other foot and away.
const TIPS: [f32; 2] = [0.6, 0.3];
/// An upper arm turns this far about itself, from the rest pose with the arms out: outwards and
/// inwards, in radians. Beyond that the skin of the shoulder wrings.
const WRINGS: [f32; 2] = [-1.85, 2.2];
/// The forearm turns the hand this far.
const ROLL: f32 = 1.2;

/// The posture in which nothing pulls, as people take it in weightlessness: where each bone
/// points as seen from the hips, or from the chest for what hangs on it, `[up, ahead, out]`.
/// Angles from NASA-STD-3000, "Neutral body posture": hip 128°, knee 133°, ankle 111°, upper arm
/// 36° ahead and 39° out, elbow 122° from the side and 92° from above, head 24° ahead.
const THIGH: [f32; 3] = [-0.62, 0.78, 0.12];
const SHIN: [f32; 3] = [-0.99, 0.09, 0.05];
const FOOT: [f32; 3] = [-0.27, 0.96, 0.05];
const UPPER_ARM: [f32; 3] = [-0.68, 0.49, 0.55];
const FOREARM: [f32; 3] = [0.07, 0.83, -0.56];
const HAND: [f32; 3] = [-0.25, 0.8, -0.54];
const SKULL: [f32; 3] = [0.91, 0.41, 0.0];

/// How far each joint is on its way to its limit, -1 to 1: spine, neck, then thigh, knee,
/// ankle, shoulder, elbow and wrist of either side.
type Strains = [f32; 14];

type Points = [Vec3; COUNT];

/// How one figure falls.
#[derive(Clone, Debug, Default)]
pub struct Tumble {
    points: Points,
    speeds: Points,
    /// Where the clips have the points, in the frame before and in this one.
    clip: [Points; 2],
    /// Per hand that carries: how long its arm may still be.
    brace: [Option<f32>; 2],
    /// Level, the way its head goes, and how high its hips were then.
    way: Vec3,
    tall: f32,
    /// Per hand how flat it lies, 0 to 1, and out of what.
    palms: [(f32, Vec3); 2],
    rest: Rest,
    strains: Strains,
    /// Seconds since it came down.
    lies: Option<f32>,
    /// Seconds since the fall began.
    since: f32,
    falls: bool,
    /// Thrown too fast to catch itself: it covers its head.
    guards: bool,
    /// See [`Limp::awake`].
    awake: bool,
    /// The joints of the clip in the world, for a frame.
    joints: Vec<Xform>,
}

/// What the rest pose tells of the joints.
#[derive(Clone, Copy, Debug, Default)]
struct Rest {
    /// The points themselves.
    points: Points,
    /// Where thighs, then upper arms, have their front, as their joints see it.
    fronts: [[Vec3; 2]; 2],
    /// Where the palms look, as the hands see it.
    palms: [Vec3; 2],
    /// Where the feet have their upper side, as they see it.
    insteps: [Vec3; 2],
    /// Between shin and foot.
    ankles: [f32; 2],
}

/// `v` without its share along the unit vector `axis`.
fn across(v: Vec3, axis: Vec3) -> Vec3 {
    v - axis * v.dot(axis)
}

/// The angle between two vectors.
fn between(a: Vec3, b: Vec3) -> f32 {
    det::atan2(a.cross(b).length(), a.dot(b))
}

/// Where a joint gets to in `h` seconds that `was` at that share of its limit and would be
/// `now` there: the nearer to the limit the more it is braked, and it gives way back a little,
/// all of that if the muscles are `slack` (1) and do not hold it there (0).
fn soften(was: f32, now: f32, [h, slack]: [f32; 2]) -> f32 {
    let deep = ((now.abs() - SOFT) / (1.0 - SOFT)).clamp(0.0, 1.0);
    if deep <= 0.0 {
        return now;
    }
    let side = now.signum();
    let on = det::max((now - was) * side, 0.0);
    let braked = now.abs() - on * (1.0 - 1.0 / (1.0 + BRAKES * deep * h));
    side * det::max(braked - RECOILS * slack * deep * (1.0 - SOFT) * h, SOFT)
}

/// `way` turned back into a cone about `axis` that is `[front, back, out, in]` wide. All unit
/// vectors. `ease` has a say in how far it goes, as a share of the limit.
fn cone(
    way: Vec3,
    [axis, front, out]: [Vec3; 3],
    wide: [f32; 4],
    ease: impl FnOnce(f32) -> f32,
) -> Vec3 {
    let (f, o) = (way.dot(front), way.dot(out));
    let off = det::hypot(f, o);
    if off < 1e-4 {
        return if way.dot(axis) < 0.0 { front } else { way };
    }
    let (f, o) = (f / off, o / off);
    let to_front = f / wide[usize::from(f < 0.0)];
    let to_out = o / wide[2 + usize::from(o < 0.0)];
    // rounder than an ellipse: a knee a little to the side still comes up to the chest
    let most = 1.0 / det::hypot(to_front * to_front, to_out * to_out).sqrt();
    let share = det::atan2(off, way.dot(axis)) / most;
    let kept = det::min(ease(share), 1.0);
    if kept == share {
        return way;
    }
    let (s, c) = det::sin_cos(most * kept);
    axis * c + (front * f + out * o) * s
}

/// `way` turned back to what a hinge allows that continues `axis` and bends towards `to`; `ease`
/// as for a [`cone`], -1 is the least bend.
fn hinge(
    way: Vec3,
    axis: Vec3,
    to: Vec3,
    [least, most, turns]: [f32; 3],
    ease: impl FnOnce(f32) -> f32,
) -> Vec3 {
    let side = axis.cross(to);
    let (t, s) = (way.dot(to), way.dot(side));
    let turn = det::atan2(s, t);
    let kept = turn.clamp(-turns, turns);
    // on the wrong side the nearest is straight
    let off = det::hypot(t, s) * det::max(det::cos(turn - kept), 0.0);
    let (middle, half) = (0.5 * (least + most), 0.5 * (most - least));
    let share = (det::atan2(off, way.dot(axis)) - middle) / half;
    let bend = middle + half * ease(share).clamp(-1.0, 1.0);
    let ((ts, tc), (bs, bc)) = (det::sin_cos(kept), det::sin_cos(bend));
    axis * bc + (to * tc + side * ts) * bs
}

/// Twice the energy of motion.
fn energy(speeds: &Points) -> f32 {
    let one = |(v, light): (&Vec3, &f32)| v.length_squared() / light;
    speeds.iter().zip(&LIGHT).map(one).sum()
}

/// The mass of all points.
const MASS: f32 = {
    let (mut all, mut i) = (0.0, 0);
    while i < COUNT {
        all += 1.0 / LIGHT[i];
        i += 1;
    }
    all
};

/// The mean of all points by mass.
fn mean(points: &Points) -> Vec3 {
    let all = points.iter().zip(&LIGHT);
    all.fold(Vec3::default(), |sum, (p, light)| sum + *p * (1.0 / light)) * (1.0 / MASS)
}

/// Up, to the front and to the left of hips and chest.
fn frames(p: &Points) -> [[Vec3; 3]; 2] {
    trunk(p).map(|[up, side]| {
        let up = up.normalized();
        let side = across(side, up).normalized();
        [up, side.cross(up), side]
    })
}

/// Where a limb's upper bone has its front, for the neutral one and for how the lower bone
/// bends (`sense` 1: to the front, as an elbow): the bent joint shows how it is turned.
fn front(neutral: Vec3, [upper, lower]: [Vec3; 2], sense: f32) -> Vec3 {
    let bent = across(lower, upper) * sense;
    across(neutral * 0.2 + bent, upper).normalized()
}

/// Where a thigh that points `way` has its front as long as nothing turns it about itself: hips
/// `[up, ahead, left]` bring it up ahead first and then out. The shortest way there would wring the skin
/// of a leg that is up and out. Right to the side it is halfway.
fn thigh_front([up, ahead, left]: [Vec3; 3], way: Vec3) -> Vec3 {
    let (a, u) = (way.dot(ahead), way.dot(up));
    // one far out and past square to the trunk keeps its kneecap to the head
    let past = (2.5 * (a * a + u * u).sqrt() - 1.25).clamp(0.0, 1.0);
    let raised = up * a - ahead * if u > 0.0 { u * past } else { u };
    let short = arc(up * -1.0, way).rotate(ahead);
    let sure = det::min(2.5 * raised.length(), 1.0);
    let mixed = raised.normalized() * sure + short * (1.0 - sure);
    let least = across(left.cross(way), way) * 1e-3;
    across(mixed + least, way).normalized()
}

/// The front of the shin of a leg from the hip over the knee to the foot, which hangs on `hips`.
fn shin_front(hips: [Vec3; 3], [hip, knee, foot]: [Vec3; 3]) -> Vec3 {
    let ways = [knee - hip, foot - knee].map(|v| v.normalized());
    let thigh = front(thigh_front(hips, ways[0]), ways, -1.0);
    arc(ways[0], ways[1]).rotate(thigh)
}

/// How far `turn` goes about `axis` beyond [`WRINGS`].
fn wrung(turn: Quat, axis: Vec3) -> f32 {
    let [out, inward] = WRINGS;
    let middle = 0.5 * (out + inward);
    let about = Vec3::new(turn.x, turn.y, turn.z).dot(axis);
    let about = 2.0 * det::atan2(about, turn.w) - middle;
    // the short way round from the middle
    let whole = core::f32::consts::TAU;
    let about = about - whole * (about / whole + 0.5).floor() + middle;
    about - about.clamp(out, inward)
}

/// The turn that brings `up` and `side` of the one to those of the other.
fn turned([up, side]: [Vec3; 2], [to_up, to_side]: [Vec3; 2]) -> Quat {
    let first = arc(up, to_up);
    let axis = to_up.normalized();
    // about the bone, also when it is half a turn
    let (from, to) = (across(first.rotate(side), axis), across(to_side, axis));
    let angle = det::atan2(from.cross(to).dot(axis), from.dot(to));
    Quat::from_axis_angle(axis, angle) * first
}

/// Up and to the side of hips and chest.
fn trunk(p: &Points) -> [[Vec3; 2]; 2] {
    [
        [p[CHEST] - p[PELVIS], p[HIPS[0]] - p[HIPS[1]]],
        [p[NECK] - p[CHEST], p[SHOULDERS[0]] - p[SHOULDERS[1]]],
    ]
}

impl Tumble {
    /// Whether it is falling or lying, and not all in the clip.
    pub fn falls(&self) -> bool {
        self.falls
    }

    /// Where the hands are.
    pub fn hands(&self) -> [Vec3; 2] {
        HANDS.map(|h| self.points[h])
    }

    /// Moves the fall on by `dt` seconds and puts it into `pose` (relative to the parents, as
    /// `Animator::pose` leaves it, before [`Skeleton::palette`]). `place` is where the figure
    /// stands. Without `limp`, and at a hold of 1, `pose` stays as it is; call it all the same,
    /// so that a fall begins with the speed the body has.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint, or `limbs` names one that is not there.
    #[allow(clippy::too_many_arguments)] // the frame's facts, as for `Cloth::step_over`
    pub fn step(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        dt: f32,
        around: &Around<'_>,
        limp: Option<Limp>,
    ) {
        assert_eq!(pose.len(), skeleton.joints().len(), "one entry per joint");
        self.clip.swap(0, 1);
        self.stand(limbs, skeleton, pose, place);
        let Some(limp) = limp.filter(|l| l.hold < 1.0) else {
            self.falls = false;
            // the speed a fall would begin with
            let per = 1.0 / det::max(dt, 1e-3);
            let [old, now] = &self.clip;
            for ((speed, old), now) in self.speeds.iter_mut().zip(old).zip(now) {
                *speed = (*now - *old) * per;
                // put somewhere else, not moved there
                if speed.length_squared() > 100.0 {
                    *speed = Vec3::default();
                }
            }
            return;
        };
        if !self.falls {
            self.begin(limp);
            self.rest = Self::rest(limbs, skeleton);
        }
        let dt = dt.clamp(0.0, LONGEST);
        let steps = (dt / STEP).ceil();
        // at first the clip is only on its way down to where one gets up from
        let hold = det::max(limp.hold - SETTLES, 0.0) / (1.0 - SETTLES);
        for _ in 0..steps as u32 {
            self.substep(dt / steps, around, hold);
        }
        self.write(limbs, skeleton, pose, place, limp.hold);
        self.clear(limbs, skeleton, pose, place, around);
    }

    /// Takes over where `pose` has the joints.
    fn stand(&mut self, limbs: &Limbs, skeleton: &Skeleton, pose: &[Xform], place: Xform) {
        skeleton.placed(pose, place, &mut self.joints);
        self.clip[1] = Self::read(&self.joints, limbs);
    }

    fn rest(l: &Limbs, skeleton: &Skeleton) -> Rest {
        let mut joints = Vec::new();
        skeleton.rest_pose(&mut joints);
        for (j, joint) in skeleton.joints().iter().enumerate() {
            if let Some(parent) = joint.parent {
                joints[j] = joints[usize::from(parent)].then(joints[j]);
            }
        }
        let p = Self::read(&joints, l);
        let own = |j: u16, v: Vec3| joints[usize::from(j)].rotation.conjugate().rotate(v);
        let [hips, chest] = frames(&p);
        let mut rest = Rest {
            points: p,
            ..Rest::default()
        };
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            for (k, ([up, ahead, _], a, b, joint)) in [
                (hips, HIPS[i], KNEES[i], l.legs[i][0]),
                (chest, SHOULDERS[i], ELBOWS[i], l.arms[i][0]),
            ]
            .into_iter()
            .enumerate()
            {
                rest.fronts[k][i] = own(joint, arc(up * -1.0, p[b] - p[a]).rotate(ahead));
            }
            // arms hanging a little off the body have the palms to it and down
            let hand = (p[FINGERS[i]] - p[HANDS[i]]).normalized();
            let palm = across((chest[2] * side + chest[0]) * -1.0, hand).normalized();
            rest.palms[i] = own(l.arms[i][2], palm);
            rest.insteps[i] = own(l.legs[i][2], Vec3::new(0.0, 1.0, 0.0));
            rest.ankles[i] = between(p[FEET[i]] - p[KNEES[i]], p[TOES[i]] - p[FEET[i]]);
        }
        rest
    }

    /// The points of a body with its `joints` there.
    fn read(joints: &[Xform], l: &Limbs) -> Points {
        let at = |j: u16| joints[usize::from(j)].translation;
        let mut p = Points::default();
        (p[PELVIS], p[CHEST], p[NECK]) = (at(l.pelvis), at(l.chest), at(l.neck));
        let up = (at(l.head) - at(l.neck)).normalized();
        p[HEAD] = at(l.head) + up * 0.08;
        for i in 0..2 {
            [p[SHOULDERS[i]], p[ELBOWS[i]], p[HANDS[i]]] = l.arms[i].map(at);
            [p[HIPS[i]], p[KNEES[i]], p[FEET[i]]] = l.legs[i].map(at);
            p[FINGERS[i]] = at(l.fingers[i]);
            let ball = at(l.toes[i]);
            p[TOES[i]] = ball + (ball - p[FEET[i]]).normalized() * 0.05;
        }
        p
    }

    fn begin(&mut self, limp: Limp) {
        let Limp { push, high, .. } = limp;
        let now = &self.clip[1];
        let low = det::min(now[FEET[0]].y, now[FEET[1]].y);
        let tall = det::max(now[HEAD].y - low, 0.3);
        // a rod hit there: it moves and turns about its middle
        let (middle, spread) = (0.56 * tall, 0.26 * 0.26 * tall * tall);
        let arm = high - middle;
        // the floor holds the feet of one that goes over
        let least = if arm > 0.0 { 0.0 } else { -0.8 };
        let flat = Vec3::new(push.x, 0.0, push.z);
        for i in 0..COUNT {
            let part = 1.0 + arm * (now[i].y - low - middle) / spread;
            let part = part.clamp(least, 2.5);
            // legs knocked away leave the floor, or they would only slide a little
            let up = if arm < 0.0 {
                det::max(part - 1.0, 0.0)
            } else {
                0.0
            };
            let up = push.y + LIFTS * up * flat.length();
            self.speeds[i] += flat * part + Vec3::new(0.0, up, 0.0);
        }
        self.awake = limp.awake;
        self.guards = push.length() > GUARDS;
        // with its feet knocked away it falls over what did it
        let over = if arm > 0.0 { 1.0 } else { -1.0 };
        self.way = flat * (over / det::max(flat.length(), 1e-3));
        self.tall = det::max(now[PELVIS].y - low, 0.3);
        self.points = *now;
        (self.brace, self.lies, self.falls) = ([None; 2], None, true);
        self.palms = Default::default();
        self.since = 0.0;
        self.fling(push, arm > 0.0);
        // where the joints are now, they are not braked for
        let points = self.points;
        self.bend(None);
        self.points = points;
    }

    /// What throws the body by `push` throws the arms farther, and unless it hits the legs
    /// (`stands`) these stay behind, for the floor held the feet; no limb quite like the other.
    /// The body as a whole gets nothing of it.
    fn fling(&mut self, push: Vec3, stands: bool) {
        let bits = [push.x, push.y, push.z].map(|v| u64::from(v.to_bits()));
        let seed = bits.into_iter().fold(0, |s, b| splitmix64(s ^ b));
        let random = |k: usize| unit_f32(splitmix64(seed.wrapping_add(k as u64)));
        let flat = Vec3::new(push.x, 0.0, push.z);
        let fast = flat.length();
        let way = flat * (det::min(FLINGS / det::max(fast, 1e-6), 1.0));
        let up = Vec3::new(0.0, way.length(), 0.0);
        let before = mean(&self.speeds);
        for i in 0..2 {
            let by = way * (0.2 + 0.5 * random(i)) + up * (0.1 + 0.5 * random(2 + i));
            // who is about to cover the head holds them nearer
            let by = by * if self.guards && self.awake { 0.4 } else { 1.0 };
            self.speeds[ELBOWS[i]] += by * 0.5;
            self.speeds[HANDS[i]] += by;
            self.speeds[FINGERS[i]] += by;
            if stands {
                let by = way * -(0.1 + 0.5 * random(4 + i));
                self.speeds[KNEES[i]] += by * 0.5;
                self.speeds[FEET[i]] += by;
                self.speeds[TOES[i]] += by;
            }
        }
        let by = mean(&self.speeds) - before;
        self.speeds.iter_mut().for_each(|v| *v -= by);
    }

    /// Where the chest will come down and in how many seconds.
    fn landing(&self, around: &Around<'_>) -> (Vec3, f32) {
        let (p, v) = (self.points[CHEST], self.speeds[CHEST]);
        let g = det::max(-around.gravity.y, 0.1);
        let under = |at: Vec3| {
            let tops = around.blocks.iter().filter_map(|b| b.top(at));
            let below = tops.filter(|top| *top < p.y + 0.1);
            below.fold(around.floor, det::max)
        };
        let mut ground = under(p);
        let mut t = 0.0;
        // once more with the height of what lies there
        for _ in 0..2 {
            let fall = det::max(p.y - ground - ROUND[CHEST], 0.0);
            t = (v.y + det::max(v.y * v.y + 2.0 * g * fall, 0.0).sqrt()) / g;
            ground = under(p + v * t);
        }
        let mut at = p + v * t;
        at.y = ground;
        (at, t)
    }

    /// One step of `h` seconds.
    fn substep(&mut self, h: f32, around: &Around<'_>, hold: f32) {
        let mut old = self.points;
        self.since += h;
        let fresh = det::exp(-TIRES[1] * det::max(self.since - TIRES[0], 0.0));
        let strength = if self.awake { fresh } else { 0.0 };
        let still = if self.lies.is_some() {
            1.0
        } else {
            1.0 - fresh
        };
        let rests = self.lies.map_or(1.0, |t| det::exp(-SETTLED * t));
        // who gets up does not swing on
        let drag = DRAG[0] + (DRAG[1] - DRAG[0]) * still + STEADY * hold;
        let drag = 1.0 / (1.0 + drag * h);
        // who gets up carries himself
        let weight = (1.0 - hold) * (1.0 - hold);
        for i in 0..COUNT {
            let under = around.water.filter(|w| self.points[i].y < w.level);
            // a body with air in its lungs rises a little
            let falls = if under.is_some() { -Flood::WEIGHS } else { 1.0 };
            self.speeds[i] = (self.speeds[i] + around.gravity * (h * weight * falls)) * drag;
            if let Some(water) = under {
                self.speeds[i] += (water.flow - self.speeds[i]) * det::min(3.0 * h, 1.0);
            }
            self.points[i] += self.speeds[i] * h;
        }
        // how little the muscles hold; lying it comes to rest
        let slack = self.lies.map_or(1.0 - strength, |_| rests);
        // the swing is braked, not what the muscles do on purpose
        if hold <= 0.0 {
            let before = self.points;
            // arms that reach out or cover the head do not give way
            let busy = self.awake && (self.guards || self.lies.is_none());
            self.bend(Some([h * rests, if busy { 0.0 } else { slack }]));
            self.balance(&before, true);
        }
        let pull = |rate: f32| 1.0 - 1.0 / (1.0 + rate * h);

        let (lively, whole) = (energy(&self.speeds), mean(&self.speeds));

        // What pulls from here on moves the body but gives it no speed, or it would swing.
        let free = self.points;
        // level to where the host has it
        let off = (self.clip[1][PELVIS] - self.points[PELVIS]) * pull(TETHER);
        for p in &mut self.points {
            *p += Vec3::new(off.x, 0.0, off.z);
        }

        let own = self.points;
        let (landing, seconds) = self.landing(around);
        let fall = self.speeds[CHEST].y < 0.5;
        let covers = self.awake && self.guards && self.lies.unwrap_or(0.0) < COVERS;
        let reaches =
            self.awake && !self.guards && self.lies.is_none() && fall && seconds < FORESIGHT;
        // lying it goes limp
        let muscles = match self.lies {
            None => MUSCLES[0] * strength,
            Some(t) if self.awake => MUSCLES[2] * det::exp(-2.0 * t),
            Some(_) => 0.0,
        };
        self.flex(pull(muscles), reaches);
        if reaches {
            self.reach(landing, around, pull(MUSCLES[1]));
        }
        if covers {
            self.cover(pull(MUSCLES[1]));
        }
        // once it lies its weight alone decides, or it would sit up
        if self.lies.is_none() {
            self.relax(around, pull(TENSION * slack * (1.0 - hold)));
            self.lean(landing.y, strength, pull(BALANCE * strength));
        }
        self.face(pull(SQUARE * (1.0 - hold)));
        self.balance(&own, hold > 0.0);
        if hold > 0.0 {
            // led back: the nearer to the end, the firmer
            let k = pull(60.0 * hold * hold);
            for (p, to) in self.points.iter_mut().zip(&self.clip[1]) {
                let by = (*to - *p) * k;
                // no faster than one gets up, or it is torn round what stands in the way
                *p += by * det::min(HASTE * h / det::max(by.length(), 1e-6), 1.0);
            }
        }

        for i in 0..COUNT {
            old[i] += self.points[i] - free[i];
        }

        let mut touched = [None; COUNT];
        for _ in 0..ROUNDS {
            self.hold_together(hold);
            let before = self.points;
            self.bend(None);
            self.balance(&before, true);
            self.touch(&old, around, &mut touched);
        }
        for i in 0..2 {
            let far = (self.points[HANDS[i]] - self.points[SHOULDERS[i]]).length();
            // also on its fingertips, or it would stand on them like on stilts
            let on = touched[HANDS[i]].or(touched[FINGERS[i]]);
            self.brace[i] = match self.brace[i] {
                _ if hold > 0.0 || !(on.is_some() || self.brace[i].is_some()) => None,
                // carries until the arm is folded
                Some(long) => Some(det::max(long - YIELD * h, 0.0)),
                None => Some(far),
            };
            let (flat, out) = &mut self.palms[i];
            *flat += (f32::from(on.is_some()) - *flat) * pull(12.0);
            *out = on.unwrap_or(*out);
        }
        let down = [PELVIS, CHEST, HEAD].iter().any(|&i| touched[i].is_some());
        self.lies = match self.lies {
            Some(t) => Some(t + h),
            None => down.then_some(0.0),
        };
        for i in 0..COUNT {
            self.speeds[i] = (self.points[i] - old[i]) * (1.0 / h);
        }
        // Bones, joints and ground only take speed away or pass it on: off the limbs, not off
        // the fall of the whole, which nothing throws up again.
        let now = mean(&self.speeds);
        let up = det::min(now.y, det::max(whole.y, 0.0));
        let whole = Vec3::new(now.x, up, now.z);
        let more = energy(&self.speeds);
        let fall = MASS * now.length_squared();
        let part = det::max(lively - fall, 0.0) / det::max(more - fall, 1e-9);
        let part = det::min(part, 1.0).sqrt();
        for v in &mut self.speeds {
            *v = whole + (*v - now) * part;
        }
    }

    /// What a body does with its own limbs does not move it as a whole, nor turn it: takes
    /// those shares out of the way since `before`, the second one if `turning`.
    fn balance(&mut self, before: &Points, turning: bool) {
        let middle = mean(before);
        let by = mean(&self.points) - middle;
        if !turning {
            self.points.iter_mut().for_each(|p| *p -= by);
            return;
        }
        // the spin, and the columns of the inertia
        let mut spin = Vec3::default();
        let mut inertia = [Vec3::default(); 3];
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(Vec3::from);
        for i in 0..COUNT {
            let (mass, arm) = (1.0 / LIGHT[i], before[i] - middle);
            spin += arm.cross(self.points[i] - before[i] - by) * mass;
            for (column, axis) in inertia.iter_mut().zip(axes) {
                *column += arm.cross(axis.cross(arm)) * mass;
            }
        }
        let [a, b, c] = inertia;
        let whole = a.dot(b.cross(c));
        let turn = Vec3::new(
            spin.dot(b.cross(c)),
            spin.dot(c.cross(a)),
            spin.dot(a.cross(b)),
        ) * (1.0 / det::max(whole, 1e-6));
        for i in 0..COUNT {
            self.points[i] -= by + turn.cross(before[i] - middle);
        }
    }

    /// The muscles: towards the shape of the clip, relative to the trunk.
    fn flex(&mut self, k: f32, reaches: bool) {
        let clip = self.clip[1];
        let (was, is) = (trunk(&clip), trunk(&self.points));
        let [hips, chest] = [0, 1].map(|i| turned(was[i], is[i]));
        // how hard, and what each hangs on; the head is held up best of all
        let mut pulls = [(CHEST, NECK, hips, 0.5); 14];
        pulls[1] = (NECK, HEAD, chest, 2.0);
        for i in 0..2 {
            let arm = if reaches { 0.3 } else { 1.0 };
            let along = |turn: Quat, a: usize, b: usize| {
                arc(
                    turn.rotate(clip[b] - clip[a]),
                    self.points[b] - self.points[a],
                ) * turn
            };
            let k = 2 + 6 * i;
            pulls[k] = (SHOULDERS[i], ELBOWS[i], chest, arm);
            pulls[k + 1] = (ELBOWS[i], HANDS[i], chest, arm);
            pulls[k + 2] = (HIPS[i], KNEES[i], hips, 1.0);
            pulls[k + 3] = (KNEES[i], FEET[i], hips, 1.0);
            // hands and feet keep to forearm and shin
            pulls[k + 4] = (HANDS[i], FINGERS[i], along(chest, ELBOWS[i], HANDS[i]), 1.0);
            pulls[k + 5] = (FEET[i], TOES[i], along(hips, KNEES[i], FEET[i]), 1.0);
        }
        for (from, to, turn, share) in pulls {
            let mut want = self.points[from] + turn.rotate(clip[to] - clip[from]);
            if to == HEAD && self.lies.is_none() {
                // away from where it falls
                want.y += 0.08;
            }
            self.pull([from, to], want, det::min(k * share, 1.0));
        }
    }

    /// Brings the end of a bone the share `k` of the way to `want`, against its beginning.
    fn pull(&mut self, [from, to]: [usize; 2], want: Vec3, k: f32) {
        let by = (want - self.points[to]) * k;
        let all = LIGHT[from] + LIGHT[to];
        self.points[to] += by * (LIGHT[to] / all);
        self.points[from] -= by * (LIGHT[from] / all);
    }

    /// Muscles at rest: towards the posture in which none is stretched. Weaker than any weight.
    fn relax(&mut self, around: &Around<'_>, k: f32) {
        let [hips, chest] = frames(&self.points);
        let weighs = around.gravity.y < 0.0;
        let on = FEET.map(|i| weighs && self.points[i].y < around.floor + 2.0 * ROUND[i]);
        let mut to =
            |[up, ahead, left]: [Vec3; 3], a: usize, b: usize, way: [f32; 3], side: f32| {
                let long = (self.points[b] - self.points[a]).length();
                let way = up * way[0] + ahead * way[1] + left * (way[2] * side);
                let want = self.points[a] + way.normalized() * long;
                self.pull([a, b], want, k);
            };
        to(chest, NECK, HEAD, SKULL, 0.0);
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            to(chest, SHOULDERS[i], ELBOWS[i], UPPER_ARM, side);
            to(chest, ELBOWS[i], HANDS[i], FOREARM, side);
            to(chest, HANDS[i], FINGERS[i], HAND, side);
            // a leg on the ground would carry the body in a squat
            if on[i] {
                continue;
            }
            to(hips, HIPS[i], KNEES[i], THIGH, side);
            to(hips, KNEES[i], FEET[i], SHIN, side);
            to(hips, FEET[i], TOES[i], FOOT, side);
        }
    }

    /// Keeps it from going head over heels when arms and legs swing: the trunk leans the way it
    /// was pushed as far as the hips have come down to the `ground` and the `strength` has gone,
    /// and lies level in the end.
    fn lean(&mut self, ground: f32, strength: f32, k: f32) {
        let high = (self.points[PELVIS].y - ground - ROUND[PELVIS]) / (self.tall - ROUND[PELVIS]);
        let high = high.clamp(0.0, 1.0) * strength;
        let up = (Vec3::new(0.0, high, 0.0) + self.way * (1.0 - high)).normalized();
        let long = (self.points[CHEST] - self.points[PELVIS]).length();
        let by = (self.points[PELVIS] + up * long - self.points[CHEST]) * (0.5 * k);
        for i in [CHEST, NECK, HEAD, SHOULDERS[0], SHOULDERS[1]] {
            self.points[i] += by;
        }
        for i in [PELVIS, HIPS[0], HIPS[1]] {
            self.points[i] -= by;
        }
    }

    /// Keeps it on its back or its front, whichever way it was knocked: shoulders and hips stay
    /// level and across the way. One knocked over sideways may roll.
    fn face(&mut self, k: f32) {
        let across = Vec3::new(self.way.z, 0.0, -self.way.x);
        for pair in [SHOULDERS, HIPS] {
            let side = self.points[pair[0]] - self.points[pair[1]];
            let square = side.dot(across) / det::max(side.length(), 1e-6);
            let by = (across * (side.length() * square.signum()) - side) * (0.5 * k * square.abs());
            self.points[pair[0]] += by;
            self.points[pair[1]] -= by;
        }
    }

    /// Both hands to the sides of the head, the knees drawn up.
    fn cover(&mut self, k: f32) {
        let [[_, ahead, left], _] = frames(&self.points);
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            let goal = self.points[HEAD] + left * (0.13 * side) + ahead * 0.08;
            let by = (goal - self.points[HANDS[i]]) * k;
            self.points[HANDS[i]] += by;
            self.points[FINGERS[i]] += by;
            self.points[ELBOWS[i]] += by * 0.5;
            self.points[CHEST] -= by * 0.1;
            let knee = self.points[HIPS[i]] + ahead * 0.38 + left * (0.05 * side);
            let by = (knee - self.points[KNEES[i]]) * (0.4 * k);
            self.points[KNEES[i]] += by;
            self.points[FEET[i]] += by;
            self.points[TOES[i]] += by;
            self.points[PELVIS] -= by * 0.2;
        }
    }

    /// Both hands to where the chest will come down, a little ahead and to the sides.
    fn reach(&mut self, landing: Vec3, around: &Around<'_>, k: f32) {
        let level = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let ahead = level(self.speeds[CHEST]);
        let ahead = ahead * (0.2 / det::max(ahead.length(), 0.5));
        let wide = level(self.points[SHOULDERS[0]] - self.points[SHOULDERS[1]]).normalized();
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            // the hand flat, its fingers the way it falls
            let long = (self.points[FINGERS[i]] - self.points[HANDS[i]]).length();
            let flat = self.points[HANDS[i]] + self.way * long;
            let by = (flat - self.points[FINGERS[i]]) * k;
            self.points[FINGERS[i]] += by;
            if self.brace[i].is_some() {
                continue;
            }
            let mut goal = landing + ahead + wide * (0.27 * side);
            // the top of a crate there, or the floor beside it
            for b in around.blocks {
                if let Some((n, deep)) = b.out(goal, 0.03) {
                    goal += n * deep;
                }
            }
            goal.y += ROUND[HANDS[i]];
            let (shoulder, elbow) = (self.points[SHOULDERS[i]], self.points[ELBOWS[i]]);
            let hand = self.points[HANDS[i]];
            let long = (elbow - shoulder).length() + (hand - elbow).length();
            let way = goal - shoulder;
            // the arm a little bent, or it cannot give way
            let far = det::min(way.length(), 0.93 * long);
            let by = (shoulder + way.normalized() * far - hand) * k;
            self.points[HANDS[i]] += by;
            self.points[FINGERS[i]] += by;
            self.points[ELBOWS[i]] += by * 0.5;
            // the trunk turns the other way
            self.points[CHEST] -= by * 0.1;
        }
    }

    fn stick(&mut self, a: usize, b: usize, low: f32, high: f32) {
        let along = self.points[b] - self.points[a];
        let len = along.length();
        let want = len.clamp(low, high);
        if len > 1e-6 && want != len {
            let by = along * ((len - want) / (len * (LIGHT[a] + LIGHT[b])));
            self.points[a] += by * LIGHT[a];
            self.points[b] -= by * LIGHT[b];
        }
    }

    /// Lengths of the bones and how far the joints bend.
    fn hold_together(&mut self, hold: f32) {
        // not off the clip: bent there, the trunk would be too short here
        let clip = self.rest.points;
        let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
        let bone = |a: usize, m: usize, b: usize| long(a, m) + long(m, b);
        for (a, b, low, high) in STICKS {
            let rest = match (a, b) {
                (SH_L | SH_R, HA_L | HA_R) => bone(a, a + 2, b),
                (HI_L | HI_R, FO_L | FO_R) => bone(a, a + 2, b),
                (KN_L | KN_R, CHEST) => long(PELVIS, CHEST) + long(HIPS[0], KNEES[0]),
                (KN_L, KN_R) | (FO_L, FO_R) => long(HIPS[0], HIPS[1]),
                _ => long(a, b),
            };
            self.stick(a, b, rest * low, rest * high);
        }
        for i in 0..2 {
            if let Some(long) = self.brace[i] {
                let least = FOLDED * bone(SHOULDERS[i], ELBOWS[i], HANDS[i]);
                // folded that far it has done its part and lets go
                if long > least {
                    // no longer either: a straight arm would carry the body like a stilt
                    self.stick(SHOULDERS[i], HANDS[i], long, long + 0.03);
                }
            }
            if hold < 0.5 {
                for (b, near) in BODY {
                    self.stick(HANDS[i], b, near, 9.0);
                }
            }
        }
    }

    /// Turns the bone from `chain[0]` to `chain[1]` to `way`; what hangs on it comes along.
    fn aim(&mut self, chain: &[usize], way: Vec3) {
        let (a, b) = (chain[0], chain[1]);
        let bone = self.points[b] - self.points[a];
        let by = way * bone.length() - bone;
        let all = LIGHT[a] + LIGHT[b];
        self.points[a] -= by * (LIGHT[a] / all);
        for &i in &chain[1..] {
            self.points[i] += by * (LIGHT[b] / all);
        }
    }

    /// Bends every joint back to what it can. With `soft`, it brakes those that come
    /// near to it, see [`soften`].
    fn bend(&mut self, soft: Option<[f32; 2]>) {
        let mut strains = self.strains;
        let mut ease = |joint: usize, now: f32| {
            let was = &mut strains[joint];
            *was = soft
                .map_or(now, |by| soften(*was, now, by))
                .clamp(-1.0, 1.0);
            *was
        };
        let way = |p: &Points, a: usize, b: usize| (p[b] - p[a]).normalized();
        // from the hips outwards
        let [hips, _] = frames(&self.points);
        let kept = cone(way(&self.points, CHEST, NECK), hips, SPINE, |s| ease(0, s));
        self.aim(&[CHEST, NECK, HEAD, SHOULDERS[0], SHOULDERS[1]], kept);
        let [hips, chest] = frames(&self.points);
        let side = across(chest[2], hips[0]);
        let twist = det::atan2(hips[2].cross(side).dot(hips[0]), hips[2].dot(side));
        let over = twist - twist.clamp(-TWIST, TWIST);
        for (pair, by) in [(SHOULDERS, -0.5 * over), (HIPS, 0.5 * over)] {
            let turn = Quat::from_axis_angle(hips[0], by);
            let middle = mix([self.points[pair[0]], self.points[pair[1]]], 0.5);
            for i in pair {
                self.points[i] = middle + turn.rotate(self.points[i] - middle);
            }
        }
        let [hips, chest] = frames(&self.points);
        let kept = cone(way(&self.points, NECK, HEAD), chest, NAPE, |s| ease(1, s));
        self.aim(&[NECK, HEAD], kept);
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            for (k, ([up, ahead, left], [a, b, c, d], wide, sense, lower)) in [
                (hips, [HIPS[i], KNEES[i], FEET[i], TOES[i]], HIP, -1.0, KNEE),
                (
                    chest,
                    [SHOULDERS[i], ELBOWS[i], HANDS[i], FINGERS[i]],
                    SHOULDER,
                    1.0,
                    ELBOW,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let j = 2 + 6 * i + 3 * k;
                let down = up * -1.0;
                let upper = way(&self.points, a, b);
                let upper = cone(upper, [down, ahead, left * side], wide, |s| ease(j, s));
                self.aim(&[a, b, c, d], upper);
                let neutral = arc(down, upper).rotate(ahead);
                let shin = way(&self.points, b, c);
                let shin = hinge(shin, upper, neutral * sense, lower, |s| ease(j + 1, s));
                self.aim(&[b, c, d], shin);
                let ahead = arc(upper, shin).rotate(front(neutral, [upper, shin], sense));
                let end = way(&self.points, c, d);
                let end = if sense < 0.0 {
                    let [least, most, turns] = ANKLE;
                    let rest = self.rest.ankles[i];
                    let can = [rest + least, rest + most, turns];
                    hinge(end, shin, ahead, can, |s| ease(j + 2, s))
                } else {
                    cone(end, [shin, ahead, shin.cross(ahead)], WRIST, |s| {
                        ease(j + 2, s)
                    })
                };
                self.aim(&[c, d], end);
            }
        }
        self.strains = strains;
    }

    /// Out of the floor and the blocks, with grip; `touched` learns which way out.
    fn touch(&mut self, old: &Points, around: &Around<'_>, touched: &mut [Option<Vec3>; COUNT]) {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let out = |p: Vec3, was: Vec3, round: f32| {
            let (mut at, mut on) = (p, None);
            let mut push = |(n, deep): (Vec3, f32)| {
                at += n * deep;
                at -= held(at - was, n, GRIP * deep);
                on = Some(n);
            };
            for b in around.blocks {
                if let Some(way) = b.out(p, round) {
                    push(way);
                }
            }
            let deep = around.floor + round - p.y;
            if deep > 0.0 {
                push((up, deep));
            }
            on.map(|n| (at - p, n))
        };
        for (a, b) in BONES {
            for t in [0.25, 0.5, 0.75] {
                let middle = |p: &Points| p[a] * (1.0 - t) + p[b] * t;
                let round = ROUND[a] * (1.0 - t) + ROUND[b] * t;
                if let Some((by, _)) = out(middle(&self.points), middle(old), round) {
                    // more to the nearer end, so that the spot itself comes out
                    let per = 1.0 / ((1.0 - t) * (1.0 - t) + t * t);
                    self.points[a] += by * ((1.0 - t) * per);
                    self.points[b] += by * (t * per);
                }
            }
        }
        for i in 0..COUNT {
            if let Some((by, n)) = out(self.points[i], old[i], ROUND[i]) {
                self.points[i] += by;
                touched[i] = Some(n);
            }
        }
    }

    /// The turned joints are not quite where the points are. What is still in the ground or a
    /// block takes the whole figure out.
    fn clear(
        &self,
        l: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        around: &Around<'_>,
    ) {
        let points = Self::read(&self.joints, l);
        let mut by = Vec3::default();
        for _ in 0..4 {
            let ways = (0..COUNT).flat_map(|i| {
                let (p, round) = (points[i] + by, ROUND[i]);
                let floor = (Vec3::new(0.0, 1.0, 0.0), around.floor + round - p.y);
                let blocks = around.blocks.iter().filter_map(move |b| b.out(p, round));
                blocks.chain(core::iter::once(floor))
            });
            let Some((n, deep)) = ways.max_by(|a, b| a.1.total_cmp(&b.1)) else {
                return;
            };
            if deep <= 0.0 {
                break;
            }
            by += n * deep;
        }
        let pelvis = usize::from(l.pelvis);
        let parent = skeleton.joints()[pelvis].parent;
        let parent = parent.map_or(place, |p| self.joints[usize::from(p)]);
        let at = self.joints[pelvis].translation + by;
        pose[pelvis].translation = parent.inverse().then(Xform::at(at)).translation;
    }

    /// Turns the joints of `pose` so that they lie at the points.
    fn write(
        &mut self,
        l: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        hold: f32,
    ) {
        let (clip, p) = (&self.clip[1], &self.points);
        let (was, is) = (trunk(clip), trunk(p));
        let [hips, chest] = [0, 1].map(|i| turned(was[i], is[i]));
        // a bone turns with what it hangs on and then the shortest way to its points
        let bone = |base: Quat, a: usize, b: usize| {
            arc(base.rotate(clip[b] - clip[a]), p[b] - p[a]) * base
        };
        let t = ((hold - 0.8) * 5.0).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        let mut turns = [(l.pelvis, hips); 15];
        turns[1] = (l.chest, chest);
        turns[2] = (l.neck, bone(chest, NECK, HEAD));
        let frames = frames(p);
        for i in 0..2 {
            for (k, (frame, [a, b, c, d], [upper, lower, end], sense)) in [
                (
                    frames[0],
                    [HIPS[i], KNEES[i], FEET[i], TOES[i]],
                    l.legs[i],
                    -1.0,
                ),
                (
                    frames[1],
                    [SHOULDERS[i], ELBOWS[i], HANDS[i], FINGERS[i]],
                    l.arms[i],
                    1.0,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                // the way the lower bone bends shows how the upper one is turned
                let ways = [p[b] - p[a], p[c] - p[b]].map(|v| v.normalized());
                let neutral = if k == 0 {
                    thigh_front(frame, ways[0])
                } else {
                    arc(frame[0] * -1.0, ways[0]).rotate(frame[1])
                };
                let own = self.joints[usize::from(upper)].rotation;
                let was = [clip[b] - clip[a], own.rotate(self.rest.fronts[k][i])];
                let mut first = turned(was, [ways[0], front(neutral, ways, sense)]);
                if k == 1 {
                    let joint = skeleton.joints()[usize::from(upper)];
                    let holds = joint.parent.map_or(place.rotation, |j| {
                        chest * self.joints[usize::from(j)].rotation
                    });
                    let along = skeleton.joints()[usize::from(lower)].rest.translation;
                    let along = joint.rest.rotation.rotate(along).normalized();
                    let side = if i == 0 { 1.0 } else { -1.0 };
                    let turn = holds.conjugate() * first * own * joint.rest.rotation.conjugate();
                    let over = wrung(turn, along * side);
                    first = Quat::from_axis_angle(ways[0], -over * side) * first;
                }
                let mut second = bone(first, b, c);
                let mut third = bone(second, c, d);
                if k == 1 {
                    // the palm to what it lies on; half of that turns the forearm
                    let (flat, out) = self.palms[i];
                    let fingers = (p[d] - p[c]).normalized();
                    let own = self.joints[usize::from(end)].rotation;
                    let palm = (third * own).rotate(self.rest.palms[i]);
                    let want = across(out * -1.0, fingers);
                    let roll = det::atan2(palm.cross(want).dot(fingers), palm.dot(want));
                    // on edge it turns either way: then rather not
                    let sure = det::min(want.length() * 2.0, 1.0);
                    let roll = roll.clamp(-ROLL, ROLL) * flat * sure * (1.0 - t);
                    second = Quat::from_axis_angle(ways[1], 0.5 * roll) * second;
                    third = Quat::from_axis_angle(fingers, roll) * third;
                } else {
                    // a foot that nearly stands is tipped flat
                    let foot = (p[d] - p[c]).normalized();
                    let own = self.joints[usize::from(end)].rotation;
                    let top = (third * own).rotate(self.rest.insteps[i]);
                    let stands = ((top.y - 0.4) * 2.5).clamp(0.0, 1.0);
                    let want = across(Vec3::new(0.0, 1.0, 0.0), foot);
                    let roll = det::atan2(top.cross(want).dot(foot), top.dot(want));
                    let side = if i == 0 { -1.0 } else { 1.0 };
                    let roll = (roll * side).clamp(-TIPS[1], TIPS[0]) * side;
                    third = Quat::from_axis_angle(foot, roll * stands * (1.0 - t)) * third;
                }
                let n = 3 + 3 * k + 6 * i;
                (turns[n], turns[n + 1], turns[n + 2]) =
                    ((upper, first), (lower, second), (end, third));
            }
        }
        // between hips and chest the spine turns bit by bit
        let joints = skeleton.joints();
        let mut spine = [0; 8];
        let mut count = 0;
        let mut at = joints[usize::from(l.chest)].parent;
        while let Some(j) = at.filter(|&j| j != l.pelvis && count < spine.len()) {
            spine[count] = j;
            count += 1;
            at = joints[usize::from(j)].parent;
        }
        let mut world: Vec<Xform> = std::mem::take(&mut self.joints);
        // `world` holds the clip's joints until each is replaced, parents first
        for (j, joint) in joints.iter().enumerate() {
            let parent = joint.parent.map_or(place, |p| world[usize::from(p)]);
            let mut now = parent.then(pose[j]);
            let own = world[j].rotation;
            if let Some((_, turn)) = turns.iter().find(|(k, _)| usize::from(*k) == j) {
                now.rotation = *turn * own;
            } else if let Some(k) = spine[..count].iter().position(|&s| usize::from(s) == j) {
                let share = (count - k) as f32 / (count + 1) as f32;
                let between = Xform::new(Vec3::default(), hips)
                    .mix(Xform::new(Vec3::default(), chest), share);
                now.rotation = between.rotation * own;
            }
            if j == usize::from(l.pelvis) {
                now.translation = p[PELVIS];
            }
            let mut own = parent.inverse().then(now);
            own.rotation = own.rotation.normalize();
            pose[j] = own.mix(pose[j], t);
            world[j] = parent.then(pose[j]);
        }
        self.joints = world;
    }
}

// Names for patterns: an array's entry is none.
const SH_L: usize = SHOULDERS[0];
const SH_R: usize = SHOULDERS[1];
const HA_L: usize = HANDS[0];
const HA_R: usize = HANDS[1];
const HI_L: usize = HIPS[0];
const HI_R: usize = HIPS[1];
const KN_L: usize = KNEES[0];
const KN_R: usize = KNEES[1];
const FO_L: usize = FEET[0];
const FO_R: usize = FEET[1];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_joint_slows_down_before_its_limit() {
        // 5 and 14 radians a second for a knee
        for fast in [4.0, 12.0] {
            for side in [1.0, -1.0] {
                let (mut at, mut speed) = (0.0, fast * side);
                assert_eq!(soften(at, speed * STEP, [STEP, 1.0]), speed * STEP, "free");
                let mut end = None;
                for _ in 0..480 {
                    let was = at;
                    at = soften(was, was + speed * STEP, [STEP, 1.0]);
                    speed = (at - was) / STEP;
                    if at.abs() >= 1.0 {
                        end = end.or(Some(speed.abs()));
                    }
                }
                let end = end.unwrap_or(0.0);
                assert!(end < 0.35 * fast, "{fast}: still {end} at the limit");
                assert!(at.abs() < 1.0, "it gives way back: {at}");
            }
        }
    }
}
