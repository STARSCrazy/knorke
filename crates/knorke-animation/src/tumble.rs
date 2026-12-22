//! A figure that falls over: a jointed doll with muscles takes over from the clips.
//!
//! [`Tumble`] keeps sixteen points of the body (hips, chest, head, elbows, hands, …) that fall
//! and hold together by position-based dynamics, as [`Cloth`](crate::Cloth) does. Muscles pull
//! them towards the shape the clip has at that moment, relative to the trunk, so a clip of
//! flailing arms still flails. While the trunk falls it looks where it will come down, on the
//! floor or on a [`Block`](crate::Block), and reaches there with both hands; hands that touch
//! give way slowly instead of folding. Afterwards the muscles rest, until the host leads the
//! body back into a clip.
//!
//! For the picture only, like [`Swing`](crate::Swing): the step follows the time between two
//! frames.

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use crate::cloth::held;
use crate::swing::{Around, LONGEST, arc, mix};
use crate::{Skeleton, Xform};

/// Longest step in seconds.
const STEP: f32 = 1.0 / 240.0;
/// Rounds of lengths and contacts in a step.
const ROUNDS: usize = 6;
/// How fast the muscles pull per second: in the air, reaching for the ground, and lying.
const MUSCLES: [f32; 3] = [9.0, 22.0, 2.5];
/// How fast the trunk is kept from turning over, per second; see [`Tumble::lean`].
const BALANCE: f32 = 14.0;
/// The hands reach out this many seconds before the chest comes down.
const FORESIGHT: f32 = 0.7;
/// How fast an arm that carries the body folds, in units a second, and at what share of its
/// length it lets go.
const YIELD: f32 = 1.3;
const FOLDED: f32 = 0.45;
/// Grip on the ground, as [`Fabric::friction`](crate::Fabric::friction).
const GRIP: f32 = 0.7;
/// Speed lost per second, in the air and lying.
const DRAG: [f32; 2] = [0.2, 4.0];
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
}

/// What the host wants of a falling figure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limp {
    /// Speed that knocks it over, at the height of its head; the feet get none of it. Counts
    /// once, when the fall begins.
    pub push: Vec3,
    /// 0 lies and falls by itself, 1 is back in the clip; in between it is led there.
    pub hold: f32,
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
const COUNT: usize = 16;

/// How far the skin is around each point.
const ROUND: [f32; COUNT] = [
    0.1, 0.11, 0.07, 0.1, 0.07, 0.07, 0.045, 0.045, 0.035, 0.035, 0.1, 0.1, 0.06, 0.06, 0.06, 0.06,
];
/// How easily each is moved: 1 over its mass.
const LIGHT: [f32; COUNT] = [
    0.3, 0.3, 0.6, 0.8, 0.6, 0.6, 1.5, 1.5, 2.0, 2.0, 0.4, 0.4, 0.8, 0.8, 1.2, 1.2,
];

/// Two points and how near and how far they may be, as shares of their distance at rest.
type Stick = (usize, usize, f32, f32);

const STICKS: [Stick; 36] = {
    let mut s = [(0, 0, 1.0, 1.0); 36];
    s[0] = (PELVIS, CHEST, 0.9, 1.0);
    s[1] = (CHEST, NECK, 1.0, 1.0);
    s[2] = (NECK, HEAD, 1.0, 1.0);
    s[3] = (HEAD, CHEST, 0.85, 1.0);
    s[4] = (SHOULDERS[0], SHOULDERS[1], 1.0, 1.0);
    s[5] = (HIPS[0], HIPS[1], 1.0, 1.0);
    // a knee does not come to the chest nor the knees and feet into each other
    s[6] = (KNEES[0], KNEES[1], 0.8, 9.0);
    s[7] = (FEET[0], FEET[1], 0.7, 9.0);
    let mut i = 0;
    while i < 2 {
        let o = 1 - i;
        let k = 8 + 14 * i;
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
        i += 1;
    }
    s
};
/// What a hand does not go into: how near it may come to these points.
const BODY: [(usize, f32); 4] = [(PELVIS, 0.18), (CHEST, 0.17), (HEAD, 0.14), (NECK, 0.12)];
/// Bones that lie across an edge with their middle.
const BONES: [(usize, usize); 9] = [
    (PELVIS, CHEST),
    (HIPS[0], KNEES[0]),
    (HIPS[1], KNEES[1]),
    (KNEES[0], FEET[0]),
    (KNEES[1], FEET[1]),
    (SHOULDERS[0], ELBOWS[0]),
    (SHOULDERS[1], ELBOWS[1]),
    (ELBOWS[0], HANDS[0]),
    (ELBOWS[1], HANDS[1]),
];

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
    /// Level, the way it was pushed, and how high its hips were then.
    way: Vec3,
    tall: f32,
    /// Seconds since it came down.
    lies: Option<f32>,
    falls: bool,
    /// The joints of the clip in the world, for a frame.
    joints: Vec<Xform>,
}

/// The turn that brings `up` and `side` of the one to those of the other.
fn turned([up, side]: [Vec3; 2], [to_up, to_side]: [Vec3; 2]) -> Quat {
    let first = arc(up, to_up);
    let axis = to_up.normalized();
    let flat = |v: Vec3| v - axis * v.dot(axis);
    arc(flat(first.rotate(side)), flat(to_side)) * first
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
        self.joints.clear();
        for (x, joint) in pose.iter().zip(skeleton.joints()) {
            let parent = joint.parent.map_or(place, |p| self.joints[usize::from(p)]);
            self.joints.push(parent.then(*x));
        }
        self.clip.swap(0, 1);
        self.clip[1] = self.read(limbs);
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
            self.begin(limp.push);
        }
        let dt = dt.clamp(0.0, LONGEST);
        let steps = (dt / STEP).ceil();
        for _ in 0..steps as u32 {
            self.substep(dt / steps, around, limp.hold);
        }
        self.write(limbs, skeleton, pose, place, limp.hold);
    }

    /// The points of the clip.
    fn read(&self, l: &Limbs) -> Points {
        let at = |j: u16| self.joints[usize::from(j)].translation;
        let mut p = Points::default();
        (p[PELVIS], p[CHEST], p[NECK]) = (at(l.pelvis), at(l.chest), at(l.neck));
        let up = (at(l.head) - at(l.neck)).normalized();
        p[HEAD] = at(l.head) + up * 0.08;
        for i in 0..2 {
            [p[SHOULDERS[i]], p[ELBOWS[i]], p[HANDS[i]]] = l.arms[i].map(at);
            [p[HIPS[i]], p[KNEES[i]], p[FEET[i]]] = l.legs[i].map(at);
        }
        p
    }

    fn begin(&mut self, push: Vec3) {
        let now = &self.clip[1];
        let low = det::min(now[FEET[0]].y, now[FEET[1]].y);
        let tall = det::max(now[HEAD].y - low, 0.3);
        for i in 0..COUNT {
            self.speeds[i] += push * ((now[i].y - low) / tall).clamp(0.0, 1.0);
        }
        let flat = Vec3::new(push.x, 0.0, push.z);
        self.way = flat * (1.0 / det::max(flat.length(), 1e-3));
        self.tall = det::max(now[PELVIS].y - low, 0.3);
        self.points = *now;
        (self.brace, self.lies, self.falls) = ([None; 2], None, true);
    }

    /// Where the chest will come down and in how many seconds.
    fn landing(&self, around: &Around<'_>) -> (Vec3, f32) {
        let (p, v) = (self.points[CHEST], self.speeds[CHEST]);
        let g = det::max(-around.gravity.y, 0.1);
        let under = |at: Vec3| {
            let on = around.blocks.iter().filter(|b| {
                (b.low.x..b.high.x).contains(&at.x)
                    && (b.low.z..b.high.z).contains(&at.z)
                    && b.high.y < p.y + 0.1
            });
            on.fold(around.floor, |h, b| det::max(h, b.high.y))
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
        let drag = 1.0 / (1.0 + DRAG[usize::from(self.lies.is_some())] * h);
        for i in 0..COUNT {
            self.speeds[i] = (self.speeds[i] + around.gravity * h) * drag;
            self.points[i] += self.speeds[i] * h;
        }
        let pull = |rate: f32| 1.0 - 1.0 / (1.0 + rate * h);

        // What pulls from here on moves the body but gives it no speed, or it would swing.
        let free = self.points;
        // level to where the host has it
        let off = (self.clip[1][PELVIS] - self.points[PELVIS]) * pull(TETHER);
        for p in &mut self.points {
            *p += Vec3::new(off.x, 0.0, off.z);
        }

        let (landing, seconds) = self.landing(around);
        let fall = self.speeds[CHEST].y < 0.5;
        let reaches = self.lies.is_none() && fall && seconds < FORESIGHT;
        // lying it goes limp
        let muscles = match self.lies {
            None => MUSCLES[0],
            Some(t) => MUSCLES[2] * det::exp(-2.0 * t),
        };
        self.flex(pull(muscles), reaches);
        if self.lies.is_none() {
            self.lean(landing.y, pull(BALANCE));
        }
        if reaches {
            self.reach(landing, around, pull(MUSCLES[1]));
        }
        if hold > 0.0 {
            // led back: the nearer to the end, the firmer
            let k = pull(40.0 * hold * hold);
            for (p, to) in self.points.iter_mut().zip(&self.clip[1]) {
                *p += (*to - *p) * k;
            }
        }

        for i in 0..COUNT {
            old[i] += self.points[i] - free[i];
        }

        let mut touched = [false; COUNT];
        for _ in 0..ROUNDS {
            self.hold_together(hold);
            self.touch(&old, around, &mut touched);
        }
        for i in 0..2 {
            let far = (self.points[HANDS[i]] - self.points[SHOULDERS[i]]).length();
            self.brace[i] = match self.brace[i] {
                _ if hold > 0.0 || !(touched[HANDS[i]] || self.brace[i].is_some()) => None,
                // carries until the arm is folded
                Some(long) => Some(det::max(long - YIELD * h, 0.0)),
                None => Some(far),
            };
        }
        let down = [PELVIS, CHEST, HEAD].iter().any(|&i| touched[i]);
        self.lies = match self.lies {
            Some(t) => Some(t + h),
            None => down.then_some(0.0),
        };
        for i in 0..COUNT {
            self.speeds[i] = (self.points[i] - old[i]) * (1.0 / h);
        }
    }

    /// The muscles: towards the shape of the clip, relative to the trunk.
    fn flex(&mut self, k: f32, reaches: bool) {
        let clip = &self.clip[1];
        let (was, is) = (trunk(clip), trunk(&self.points));
        let [hips, chest] = [0, 1].map(|i| turned(was[i], is[i]));
        // how hard, and what each hangs on; the head is held up best of all
        let mut pulls = [(CHEST, NECK, hips, 0.5); 10];
        pulls[1] = (NECK, HEAD, chest, 2.0);
        for i in 0..2 {
            let arm = if reaches { 0.3 } else { 1.0 };
            pulls[2 + 4 * i] = (SHOULDERS[i], ELBOWS[i], chest, arm);
            pulls[3 + 4 * i] = (ELBOWS[i], HANDS[i], chest, arm);
            pulls[4 + 4 * i] = (HIPS[i], KNEES[i], hips, 1.0);
            pulls[5 + 4 * i] = (KNEES[i], FEET[i], hips, 1.0);
        }
        for (from, to, turn, share) in pulls {
            let mut want = self.points[from] + turn.rotate(clip[to] - clip[from]);
            if to == HEAD && self.lies.is_none() {
                // away from where it falls
                want.y += 0.08;
            }
            let by = (want - self.points[to]) * det::min(k * share, 1.0);
            let all = LIGHT[from] + LIGHT[to];
            self.points[to] += by * (LIGHT[to] / all);
            self.points[from] -= by * (LIGHT[from] / all);
        }
    }

    /// Keeps it from going head over heels when arms and legs swing: the trunk leans the way it
    /// was pushed as far as the hips have come down to the `ground`, and lies level in the end.
    fn lean(&mut self, ground: f32, k: f32) {
        let high = (self.points[PELVIS].y - ground - ROUND[PELVIS]) / (self.tall - ROUND[PELVIS]);
        let high = high.clamp(0.0, 1.0);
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

    /// Both hands to where the chest will come down, a little ahead and to the sides.
    fn reach(&mut self, landing: Vec3, around: &Around<'_>, k: f32) {
        let level = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let ahead = level(self.speeds[CHEST]);
        let ahead = ahead * (0.2 / det::max(ahead.length(), 0.5));
        let wide = level(self.points[SHOULDERS[0]] - self.points[SHOULDERS[1]]).normalized();
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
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
        // the clip's bones are as long as the figure's; limits are measured on its limbs
        let clip = self.clip[1];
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
                    self.stick(SHOULDERS[i], HANDS[i], long, 9.0);
                }
            }
            if hold < 0.5 {
                for (b, near) in BODY {
                    self.stick(HANDS[i], b, near, 9.0);
                }
            }
            // a knee bends to the front only
            let [hip, knee, foot] = [HIPS[i], KNEES[i], FEET[i]].map(|k| self.points[k]);
            let side = self.points[HIPS[0]] - self.points[HIPS[1]];
            let front = side.cross(foot - hip).normalized() * -1.0;
            let front = if front.length_squared() > 0.5 {
                front
            } else {
                continue;
            };
            let wrong = -(knee - mix([hip, foot], 0.5)).dot(front);
            if wrong > 0.0 {
                self.points[KNEES[i]] += front * wrong;
            }
        }
    }

    /// Out of the floor and the blocks, with grip.
    fn touch(&mut self, old: &Points, around: &Around<'_>, touched: &mut [bool; COUNT]) {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let out = |p: Vec3, was: Vec3, round: f32| {
            let mut at = p;
            let ground = (around.floor + round > p.y).then_some((up, around.floor + round - p.y));
            let blocks = around.blocks.iter().filter_map(|b| b.out(p, round));
            for (n, deep) in blocks.chain(ground) {
                at += n * deep;
                at -= held(at - was, n, GRIP * deep);
            }
            (at != p).then(|| at - p)
        };
        for i in 0..COUNT {
            if let Some(by) = out(self.points[i], old[i], ROUND[i]) {
                self.points[i] += by;
                touched[i] = true;
            }
        }
        for (a, b) in BONES {
            let middle = |p: &Points| mix([p[a], p[b]], 0.5);
            let round = 0.8 * det::min(ROUND[a], ROUND[b]);
            if let Some(by) = out(middle(&self.points), middle(old), round) {
                self.points[a] += by;
                self.points[b] += by;
            }
        }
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
        let mut turns = [(l.pelvis, hips); 12];
        turns[1] = (l.chest, chest);
        turns[2] = (l.neck, bone(chest, NECK, HEAD));
        for i in 0..2 {
            let upper = bone(chest, SHOULDERS[i], ELBOWS[i]);
            let thigh = bone(hips, HIPS[i], KNEES[i]);
            turns[3 + 4 * i] = (l.arms[i][0], upper);
            turns[4 + 4 * i] = (l.arms[i][1], bone(upper, ELBOWS[i], HANDS[i]));
            turns[5 + 4 * i] = (l.legs[i][0], thigh);
            turns[6 + 4 * i] = (l.legs[i][1], bone(thigh, KNEES[i], FEET[i]));
        }
        let turns = &turns[..11];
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
        let t = hold * hold * (3.0 - 2.0 * hold);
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
            world[j] = now;
            let mut own = parent.inverse().then(now);
            own.rotation = own.rotation.normalize();
            pose[j] = own.mix(pose[j], t);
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
