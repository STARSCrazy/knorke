//! Postures told by where hands and feet are, for motions that have to meet what is there: up
//! a crate of any height, up from the floor.

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use super::hands::{THICK, close};
use super::{
    CHEST, ELBOWS, FEET, FINGERS, HANDS, HEAD, HIPS, KNEES, NECK, PELVIS, Points, ROUND, SHOULDERS,
    TOES, Tumble, across, frames, shin_front, thigh_front,
};
use crate::toes::curl;
use crate::{Limbs, Skeleton, Soft, Xform};

/// A posture. Places are the figure's own: it looks along +z, y is up, its left is +x. Left
/// before right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stance {
    /// The middle of the hips. They come lower or nearer if a foot could not reach its place.
    pub hips: Vec3,
    /// How far hips, chest and head lean ahead, in radians: 0 upright, a quarter turn face
    /// down.
    pub lean: [f32; 3],
    /// The same to the left.
    pub side: [f32; 3],
    /// How far the hips turn against the chest about their length, in radians: to its right.
    pub twist: f32,
    /// The wrists.
    pub hands: [Vec3; 2],
    /// How flat each hand lies on something, 0 to 1.
    pub flat: [f32; 2],
    /// How far each hand is closed, 0 to 1. One on the lower end of a shin closes around that.
    pub fists: [f32; 2],
    /// The ankles.
    pub feet: [Vec3; 2],
    /// How far each foot points down, in radians: 0 flat on the floor.
    pub toes: [f32; 2],
    /// How far each knee bends to the side in place of ahead, 0 to 1.
    pub knees: [f32; 2],
    /// How far each foot points on along its shin in place of what `toes` says, 0 to 1.
    pub points: [f32; 2],
}

/// The share of its thickness a lying body keeps.
const LIES: f32 = 0.85;
/// How far the back bends ahead, from the hips to the chest and on to the head, in radians.
const BENDS: [f32; 2] = [0.8, 0.7];
/// The same of knees and elbows.
const BONY: f32 = 0.6;
/// How thick thigh and shin are at both ends.
const THIGH: [f32; 2] = [0.1, 0.065];
const SHIN: [f32; 2] = [0.065, 0.045];
/// The share of its size a soft part keeps under the weight of the body.
const GIVES: f32 = 0.25;
/// How far an ankle bends, as the angle between the foot and what is square to the shin, in
/// radians: up, and until the foot goes on along the shin.
const ANKLE: [f32; 2] = [-0.3, 1.4];
/// How far a foot leans to the side of its shin.
const TILTS: f32 = 0.25;
/// How far the fingers close around a shin.
const GRIPS: f32 = 0.7;
/// How far the toes of a pointed foot bend down, in radians.
const CURLS: f32 = 0.4;
/// Hands or feet farther apart than this are not looked at together.
const APART: f32 = 0.7;
/// How often the trunk is lifted at most.
const LIFTS: usize = 8;
/// The numbers of a [`Stance`].
const NUMBERS: usize = 32;

impl Stance {
    fn numbers(&self) -> [f32; NUMBERS] {
        let [a, b] = self.hands;
        let [c, d] = self.feet;
        let [h, m, k] = self.lean;
        let ([p, q], [r, s]) = (self.flat, self.toes);
        let (v, [i, j]) = (self.hips, self.knees);
        [
            v.x,
            v.y,
            v.z,
            h,
            m,
            k,
            a.x,
            a.y,
            a.z,
            b.x,
            b.y,
            b.z,
            p,
            q,
            c.x,
            c.y,
            c.z,
            d.x,
            d.y,
            d.z,
            r,
            s,
            i,
            j,
            self.twist,
            self.points[0],
            self.points[1],
            self.side[0],
            self.side[1],
            self.side[2],
            self.fists[0],
            self.fists[1],
        ]
    }

    fn of(n: [f32; NUMBERS]) -> Self {
        let v = |i: usize| Vec3::new(n[i], n[i + 1], n[i + 2]);
        Self {
            hips: v(0),
            lean: [n[3], n[4], n[5]],
            hands: [v(6), v(9)],
            flat: [n[12], n[13]],
            feet: [v(14), v(17)],
            toes: [n[20], n[21]],
            knees: [n[22], n[23]],
            twist: n[24],
            points: [n[25], n[26]],
            side: [n[27], n[28], n[29]],
            fists: [n[30], n[31]],
        }
    }

    /// The posture `time` seconds into a motion of `keys` (seconds, posture), in order. It
    /// goes smoothly through them, and what is the same in two of them stays still between
    /// them: a hand on an edge does not slide.
    ///
    /// # Panics
    /// If there are no keys.
    pub fn at(keys: &[(f32, Self)], time: f32) -> Self {
        let next = keys.partition_point(|k| k.0 <= time);
        if next == 0 || next == keys.len() {
            return keys[next.saturating_sub(1)].1;
        }
        let key = |i: usize| (keys[i].0, keys[i].1.numbers());
        let ((ta, a), (tb, b)) = (key(next - 1), key(next));
        let before = (next > 1).then(|| key(next - 2));
        let after = (next + 1 < keys.len()).then(|| key(next + 1));
        let long = tb - ta;
        let t = (time - ta) / long;
        let mut out = [0.0; NUMBERS];
        for (i, out) in out.iter_mut().enumerate() {
            let slope = (b[i] - a[i]) / long;
            // the mean of the slopes on both sides, none where it turns round or rests
            // (Fritsch and Carlson, "Monotone Piecewise Cubic Interpolation", 1980)
            let bend = |other: Option<f32>| match other {
                Some(o) if o * slope > 0.0 => 2.0 * o * slope / (o + slope),
                _ => 0.0,
            };
            let from = bend(before.map(|(t, k)| (a[i] - k[i]) / (ta - t)));
            let to = bend(after.map(|(t, k)| (k[i] - b[i]) / (t - tb)));
            let (t2, t3) = (t * t, t * t * t);
            *out = a[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
                + b[i] * (3.0 * t2 - 2.0 * t3)
                + from * long * (t3 - 2.0 * t2 + t)
                + to * long * (t3 - t2);
        }
        Self::of(out)
    }

    /// All of it moved by `by`.
    pub fn moved(mut self, by: Vec3) -> Self {
        self.hips += by;
        for p in self.hands.iter_mut().chain(&mut self.feet) {
            *p += by;
        }
        self
    }
}

/// Puts a body into a [`Stance`].
#[derive(Clone, Debug, Default)]
pub struct Poser {
    pub(super) body: Tumble,
    pub(super) was: Vec<Xform>,
    pub(super) joints: Vec<Xform>,
    pub(super) tips: Vec<Xform>,
    softs: Vec<Soft>,
    /// The soft parts as the chest sees them: up, ahead and to the left of it, and how big.
    bust: Vec<(Vec3, f32)>,
}

/// The joint between two bones of these lengths that go from `a` towards `c`, on the side of
/// `to`, and where the second one ends.
pub(super) fn between(a: Vec3, c: Vec3, [upper, lower]: [f32; 2], to: Vec3) -> [Vec3; 2] {
    let way = c - a;
    let far = way
        .length()
        .clamp((upper - lower).abs() + 0.02, 0.995 * (upper + lower));
    let way = way.normalized();
    let along = (upper * upper - lower * lower + far * far) / (2.0 * far);
    let off = det::max(upper * upper - along * along, 0.0).sqrt();
    [
        a + way * along + across(to, way).normalized() * off,
        a + way * far,
    ]
}

/// The middle joint of the limb `a`, `b`, `c`, swung about the line between its ends until it is
/// at least `low` high, or as high as it gets.
fn above([a, b, c]: [Vec3; 3], low: f32) -> Vec3 {
    if b.y >= low {
        return b;
    }
    let way = (c - a).normalized();
    let off = across(b - a, way);
    let foot = b - off;
    let up = across(Vec3::new(0.0, 1.0, 0.0), way);
    let high = off.length() * up.length();
    if high < 1e-4 {
        return b;
    }
    let up = up.normalized();
    let cos = ((low - foot.y) / high).clamp(-1.0, 1.0);
    let side = across(off, up).normalized();
    foot + (up * cos + side * det::max(1.0 - cos * cos, 0.0).sqrt()) * off.length()
}

/// The four bones of the legs, left before right and thigh before shin, and how thick they are
/// at both ends.
fn legs(p: &Points) -> [([Vec3; 2], [f32; 2]); 4] {
    [0, 1, 2, 3].map(|n| {
        let i = n / 2;
        if n % 2 == 0 {
            ([p[HIPS[i]], p[KNEES[i]]], THIGH)
        } else {
            ([p[KNEES[i]], p[FEET[i]]], SHIN)
        }
    })
}

/// How deep a ball at `at` is in a bone from `a` to `b` as `thick` as that, and the way out.
fn inside(at: Vec3, round: f32, [a, b]: [Vec3; 2], thick: [f32; 2]) -> (f32, Vec3) {
    let bone = b - a;
    let t = (at - a).dot(bone) / det::max(bone.length_squared(), 1e-6);
    let t = t.clamp(0.0, 1.0);
    let off = at - a - bone * t;
    let thick = thick[0] + (thick[1] - thick[0]) * t;
    (LIES * (round + thick) - off.length(), off.normalized())
}

/// How deep one leg is in the other, the way from the right one to the left one there, and
/// whether that is nearer to the feet than to the knees.
fn crossed(p: &Points) -> (f32, Vec3, bool) {
    let all = legs(p);
    let mut worst = (0.0, Vec3::default(), false);
    for (n, ([a, b], thick)) in all[..2].iter().enumerate() {
        // where the thighs begin they touch
        for t in [0.5, 0.75, 1.0].map(|t: f32| if n == 0 { t } else { t - 0.25 }) {
            let round = thick[0] + (thick[1] - thick[0]) * t;
            for (other, thick) in &all[2..] {
                let (deep, out) = inside(*a + (*b - *a) * t, round, *other, *thick);
                if deep > worst.0 {
                    worst = (deep, out, n == 1 && t > 0.4);
                }
            }
        }
    }
    worst
}

impl Poser {
    /// For a body with these soft parts on its chest.
    pub fn new(softs: &[Soft]) -> Self {
        Self {
            softs: softs.to_vec(),
            ..Self::default()
        }
    }

    /// Brings `pose` (relative to the parents) the share `weight` of the way into `stance`.
    /// Chest and head come to rest on the legs and
    /// on the floor, y = 0, where the stance would have them inside.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint, or `limbs` names one that is not there.
    pub fn pose(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        stance: &Stance,
        weight: f32,
    ) {
        if weight <= 0.0 {
            return;
        }
        let body = &mut self.body;
        if body.joints.is_empty() {
            body.rest = Tumble::rest(limbs, skeleton);
            let [_, chest] = frames(&body.rest.points);
            self.bust.extend(self.softs.iter().map(|soft| {
                let at = skeleton.rest(soft.joint).apply(soft.at) - body.rest.points[CHEST];
                let [up, ahead, left] = chest.map(|way| at.dot(way));
                (Vec3::new(up, ahead, left), soft.round)
            }));
        }
        body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        body.points = body.rests(stance, &self.bust);
        let up = Vec3::new(0.0, 1.0, 0.0);
        let mut fists = stance.fists;
        body.palms = [0, 1].map(|i| {
            // a hand on the floor stays there
            let flat = stance.flat[i];
            let held = body.holds(i, 1.0 - 2.0 * flat);
            fists[i] = det::max(fists[i], held.map_or(0.0, |h| GRIPS * h.0));
            held.unwrap_or((flat, up))
        });
        self.was.clear();
        self.was.extend_from_slice(pose);
        body.write(limbs, skeleton, pose, Xform::IDENTITY, 0.0);
        // the spine bends bit by bit, so the shoulders are not quite where they were planned
        let off = [0, 1].map(|i| {
            body.joints[usize::from(limbs.arms[i][0])].translation - body.points[SHOULDERS[i]]
        });
        body.shift_hands(off);
        pose.copy_from_slice(&self.was);
        let points = body.points;
        body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        body.points = points;
        body.write(limbs, skeleton, pose, Xform::IDENTITY, 0.0);
        for (i, closed) in fists.into_iter().enumerate().filter(|f| f.1 > 0.0) {
            let palm = body.rest.palms[i];
            // the thumb over the fingers of a fist, around a shin it stays off them
            let hooks = stance.fists[i] > 0.5;
            close(limbs, skeleton, pose, (i, None), palm, (closed, hooks), 1.0);
        }
        for (toes, points) in limbs.toes.into_iter().zip(stance.points) {
            curl(skeleton, pose, toes, -CURLS * points);
        }
        for (x, was) in pose.iter_mut().zip(&self.was) {
            *x = was.mix(*x, weight);
        }
    }
}

impl Poser {
    /// Shift a standing body while keeping both ankle targets from the clip.
    /// The caller suppresses this layer during locomotion or reach.
    pub fn balance(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        e: crate::Expression,
    ) {
        let amount = det::max(e.soften, e.brace);
        if amount < 0.001 {
            return;
        }
        let body = &mut self.body;
        if body.joints.is_empty() {
            body.rest = Tumble::rest(limbs, skeleton);
        }
        body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        let clip = body.clip[1];
        // Bend the knees under the hips. The floor is wherever the clip put it.
        let shift = Vec3::new(
            e.shift,
            -0.115 * e.soften - 0.009 * e.brace + 0.065 * e.shake,
            -0.048 * e.soften - 0.028 * e.recline,
        );
        let mut p = clip.map(|point| point + shift);
        for (i, side) in [1., -1.].into_iter().enumerate() {
            let (a, b, c) = (HIPS[i], KNEES[i], FEET[i]);
            let legs = [(clip[b] - clip[a]).length(), (clip[c] - clip[b]).length()];
            let toward = Vec3::new(side * 0.16 + 1.8 * e.shake, 0., 1.);
            [p[b], p[c]] = between(p[a], clip[c], legs, toward);
            p[TOES[i]] = p[c] + (clip[TOES[i]] - clip[c]);
        }
        body.points = p;
        body.palms = [(0., Vec3::new(0., 1., 0.)); 2];
        self.was.clear();
        self.was.extend_from_slice(pose);
        body.write(limbs, skeleton, pose, Xform::IDENTITY, 0.);
        // Keep the original upper-body rotations and blend out the IK pole
        // near full extension to prevent a pop as the knee straightens.
        let mix = (amount * 8.).clamp(0., 1.);
        for (i, (x, was)) in pose.iter_mut().zip(&self.was).enumerate() {
            if i == usize::from(limbs.pelvis)
                || limbs.legs.iter().flatten().any(|&j| usize::from(j) == i)
            {
                *x = was.mix(*x, mix);
            } else {
                *x = *was;
            }
        }
    }

    /// Draw one forearm up as the grip tightens. As the knees yield the
    /// other arm opens for balance. Use only on a standing, free-handed pose.
    pub fn steady_arms(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        e: crate::Expression,
    ) {
        let opening = e.soften.clamp(0., 1.);
        if det::max(e.brace, opening) < 0.001 {
            return;
        }
        let scale = skeleton.rest(limbs.pelvis).translation.y;
        if scale <= 0. {
            return;
        }
        let hands = [0, 1].map(|i| {
            // Grip trails the shoulder. Avoid an instantaneous switch between
            // wrist targets even when the peak ends during an inhale.
            let grip = e.curl[i].clamp(0., 1.);
            let tension = (e.brace * (0.32 + 0.68 * grip)).clamp(0., 1.);
            let (closed, free, pull, spread) = if i == 0 {
                (
                    Vec3::new(0.10, 1.22 + 0.12 * grip, 0.29),
                    Vec3::new(0.35, 0.87, 0.20),
                    0.94,
                    0.36,
                )
            } else {
                (
                    Vec3::new(-0.21, 1.05 + 0.08 * grip, 0.25),
                    Vec3::new(-0.48, 0.98, 0.23),
                    0.63,
                    0.74,
                )
            };
            let a = pull * tension * (1. - opening);
            let b = spread * opening;
            let weight = a + b;
            let target = (closed * a + free * b) * (scale / det::max(0.001, weight));
            (
                super::Goal::Wrist(target + Vec3::new(e.shift, e.lift * 0.55, 0.)),
                weight,
            )
        });
        self.reach(limbs, skeleton, pose, hands);
    }

    /// What a body in the `stance` last taken looks at: its hands or feet if they are before its
    /// face, else what is ahead, or the floor there. With closed fists it is the foot that kicks.
    pub fn focus(&self, stance: &Stance) -> Vec3 {
        let p = &self.body.points;
        let up = (p[HEAD] - p[NECK]).normalized();
        let side = p[SHOULDERS[0]] - p[SHOULDERS[1]];
        let ahead = side.cross(up).normalized();
        if stance.fists[0] > 0.5 && stance.fists[1] > 0.5 {
            let kicks = FEET.map(|i| p[i]).into_iter().find(|f| f.y > p[PELVIS].y);
            if let Some(foot) = kicks {
                return foot;
            }
        }
        let middle = |[a, b]: [usize; 2]| {
            let near = (p[a] - p[b]).length() < APART;
            near.then_some((p[a] + p[b]) * 0.5)
        };
        let feet = FEET.map(|i| Some(p[i]));
        let spots = [middle(HANDS), feet[0], feet[1], middle(FEET)];
        let seen = |at: &Vec3| {
            let way = *at - p[HEAD];
            way.length() > 0.25 && way.normalized().dot(ahead) > 0.75
        };
        spots.into_iter().flatten().find(seen).unwrap_or_else(|| {
            let far = if ahead.y < 0.0 {
                det::min(p[HEAD].y / -ahead.y, 3.0)
            } else {
                3.0
            };
            p[HEAD] + ahead * det::max(far, 0.3)
        })
    }
}

impl Tumble {
    /// How it lies, seen from a figure at `place`; `None` if it does not. What a [`Stance`] cannot
    /// tell, as lying on the side, is left out. `like` is one to go by there.
    pub fn stance(&self, place: Xform, like: &Stance) -> Option<Stance> {
        if !self.falls {
            return None;
        }
        let p = self
            .points
            .map(|p| place.rotation.inv_rotate(p - place.translation));
        let lean = |[a, b]: [usize; 2], like: f32| {
            let bone = p[b] - p[a];
            let sure = Vec3::new(0.0, bone.y, bone.z).length() / bone.length();
            // the shorter way round
            let off = det::atan2(bone.z, bone.y) - like;
            let round = core::f32::consts::TAU;
            let off = off - (off / round + 0.5).floor() * round;
            like + off * ((sure - 0.3) * 2.0).clamp(0.0, 1.0)
        };
        let bones = [[PELVIS, CHEST], [CHEST, NECK], [NECK, HEAD]];
        let mut now = Stance {
            hips: p[PELVIS],
            hands: HANDS.map(|i| p[i]),
            feet: FEET.map(|i| p[i]),
            ..*like
        };
        for i in 0..3 {
            now.lean[i] = lean(bones[i], like.lean[i]);
        }
        for i in 0..2 {
            let foot = p[TOES[i]] - p[FEET[i]];
            let flat = core::f32::consts::FRAC_PI_2 - self.rest.ankles[i];
            now.toes[i] = det::atan2(-foot.y, foot.z) - flat;
            let way = (p[FEET[i]] - p[HIPS[i]]).normalized();
            let knee = across(p[KNEES[i]] - p[HIPS[i]], way);
            now.knees[i] = (knee.x.abs() / det::max(knee.length(), 1e-3)).clamp(0.0, 1.0);
        }
        Some(now)
    }

    /// As [`Tumble::meet`], but with chest and head on the legs and the floor and not in them.
    fn rests(&self, s: &Stance, bust: &[(Vec3, f32)]) -> Points {
        let mut s = *s;
        // some stances ask for more than that
        let bends = [0, 1].map(|i| det::max(BENDS[i], s.lean[i + 1] - s.lean[i]));
        let mut p = self.meet(&s);
        for _ in 0..LIFTS {
            let [_, [up, ahead, left]] = frames(&p);
            let soft = bust.iter().map(|&(at, round)| {
                let at = p[CHEST] + up * at.x + ahead * at.y + left * at.z;
                (at, GIVES * round)
            });
            // how far a ball is in a leg, by how far from `from` it turns
            let deep = |from: usize, (at, round): (Vec3, f32)| {
                let legs = (0..2).flat_map(|i| [(HIPS[i], KNEES[i]), (KNEES[i], FEET[i])]);
                let deep = legs.map(|(a, b)| {
                    let bone = p[b] - p[a];
                    // where the thigh begins belly and hips are one
                    let start = if a == KNEES[0] || a == KNEES[1] {
                        0.0
                    } else {
                        0.3
                    };
                    let t = (at - p[a]).dot(bone) / det::max(bone.length_squared(), 1e-6);
                    let t = t.clamp(start, 1.0);
                    let thick = ROUND[a] + (ROUND[b] - ROUND[a]) * t;
                    LIES * (round + thick) - (at - p[a] - bone * t).length()
                });
                deep.fold(0.0, det::max) / det::max((at - p[from]).length(), 0.1)
            };
            let balls = [CHEST, NECK].map(|i| (p[i], ROUND[i]));
            let trunk = balls.into_iter().chain(soft);
            let trunk = trunk.map(|b| deep(PELVIS, b)).fold(0.0, det::max);
            let head = deep(NECK, (p[HEAD], ROUND[HEAD]));
            // the floor is where the figure stands
            let sunk = |i: usize, share: f32| det::max(share * ROUND[i] - p[i].y, 0.0);
            let knees = det::max(sunk(KNEES[0], BONY), sunk(KNEES[1], BONY));
            let rise = det::max(det::max(sunk(CHEST, LIES), sunk(NECK, LIES)), knees);
            let up = sunk(HEAD, LIES) / (p[HEAD] - p[NECK]).length();
            let (cross, way, low) = crossed(&p);
            if [trunk, head, rise, up, cross].iter().all(|&by| by < 0.005) {
                break;
            }
            if low {
                s.feet[0] += way * (0.5 * cross);
                s.feet[1] -= way * (0.5 * cross);
            } else {
                s.knees = s.knees.map(|k| det::min(k + cross, 1.0));
            }
            s.hips.y += rise;
            // both open the body, as legs are always on its front: at the hips, and the back
            // stays as round as it gets
            s.lean[0] -= trunk;
            s.lean[1] = det::min(s.lean[1], s.lean[0] + bends[0]);
            s.lean[2] = det::min(s.lean[2] - head, s.lean[1] + bends[1]);
            // the head turns up on the side it lies on
            s.lean[2] -= det::min(up, 0.5) * det::sin(s.lean[2]).signum();
            p = self.meet(&s);
        }
        let [_, frame] = frames(&p);
        for i in 0..2 {
            self.clear_arm(&mut p, i, frame, bust);
            let arm = [SHOULDERS, ELBOWS, HANDS].map(|l| p[l[i]]);
            p[ELBOWS[i]] = above(arm, BONY * ROUND[ELBOWS[i]]);
        }
        for (above, joint, tip) in [(ELBOWS, HANDS, FINGERS), (KNEES, FEET, TOES)] {
            for i in 0..2 {
                let (from, low) = (p[joint[i]], ROUND[tip[i]]);
                let way = p[tip[i]] - from;
                if from.y + way.y < low {
                    let level = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
                    let long = way.length();
                    // one that stands on its tip goes on as the bone above it
                    let on = level(from - p[above[i]]);
                    let on = on * 1.0_f32.copysign(level(way).dot(on));
                    let steep = det::max(0.5 - level(way).length() / long, 0.0);
                    let flat = (level(way) + on * steep).normalized();
                    let y = det::min(low - from.y, long);
                    let far = det::max(long * long - y * y, 0.0).sqrt();
                    p[tip[i]] = from + flat * far + Vec3::new(0.0, y, 0.0);
                }
            }
        }
        p
    }

    /// Lays hand `i` around the lower end of the shin it is near, if it is, as much as `most`; how
    /// much, and the way away from there.
    fn holds(&mut self, i: usize, most: f32) -> Option<(f32, Vec3)> {
        let clip = &self.clip[1];
        let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
        let arm = [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])];
        let palm = long(HANDS[i], FINGERS[i]);
        let p = &mut self.points;
        let [shoulder, elbow, hand, fingers] = [SHOULDERS, ELBOWS, HANDS, FINGERS].map(|l| p[l[i]]);
        let [_, left, _, right] = legs(p);
        let near = [left, right].map(|([knee, foot], thick)| {
            let bone = foot - knee;
            // as near to the ankle as the arm gets
            let on = |t: f32| knee + bone * t;
            let near = |at: &Vec3| (*at - shoulder).length() < 1.08 * (arm[0] + arm[1]);
            let at = [1.0, 0.94, 0.88, 0.8, 0.7, 0.6]
                .map(on)
                .into_iter()
                .find(near);
            let at = at.unwrap_or(on(0.5));
            ((hand - at).length() - thick[1], at, bone.normalized())
        });
        let (far, at, bone) = near.into_iter().min_by(|a, b| a.0.total_cmp(&b.0))?;
        let much = det::min((0.2 - far) / 0.08, most).clamp(0.0, 1.0);
        if much <= 0.0 {
            return None;
        }
        // the hand goes past beside the bone and the fingers around behind it, with the thumb up
        let on = across(at - shoulder, bone).normalized();
        let beside = bone.cross(on);
        let thumb = if i == 0 { -bone.y } else { bone.y };
        let beside = beside * if thumb < 0.0 { -1.0 } else { 1.0 };
        let (sin, cos) = (0.87, 0.5);
        let out = beside * sin - on * cos;
        let round = on * sin + beside * cos;
        let wrist = at + out * (SHIN[1] + THICK) - round * (0.6 * palm);
        let wrist = hand + (wrist - hand) * much;
        let was = (fingers - hand).normalized();
        let round = (was * (1.0 - much) + round * much).normalized();
        [p[ELBOWS[i]], p[HANDS[i]]] = between(shoulder, wrist, arm, elbow - shoulder);
        p[FINGERS[i]] = p[HANDS[i]] + round * palm;
        Some((much, out))
    }

    /// Bends the arms so that the hands get where they are from shoulders that are `off`.
    fn shift_hands(&mut self, off: [Vec3; 2]) {
        let clip = &self.clip[1];
        let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
        let p = &mut self.points;
        for (i, off) in off.into_iter().enumerate() {
            let [shoulder, elbow, hand] = [SHOULDERS, ELBOWS, HANDS].map(|l| p[l[i]]);
            let arm = [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])];
            let fingers = p[FINGERS[i]] - hand;
            [p[ELBOWS[i]], p[HANDS[i]]] = between(shoulder, hand - off, arm, elbow - shoulder);
            p[FINGERS[i]] = p[HANDS[i]] + fingers;
        }
    }

    /// Brings arm `i` out of trunk, head and legs: the hand to the skin, the elbow around it.
    fn clear_arm(&self, p: &mut Points, i: usize, frame: [Vec3; 3], bust: &[(Vec3, f32)]) {
        let [up, ahead, left] = frame;
        let still = *p;
        let trunk = [(PELVIS, CHEST), (CHEST, NECK), (HEAD, HEAD)];
        let trunk = trunk.map(|(a, b)| ([still[a], still[b]], [ROUND[a], ROUND[b]]));
        let soft = bust.iter().map(|&(at, round)| {
            let at = still[CHEST] + up * at.x + ahead * at.y + left * at.z;
            ([at; 2], [GIVES * round; 2])
        });
        let body = || trunk.into_iter().chain(legs(&still)).chain(soft.clone());
        let clip = &self.clip[1];
        let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
        let bones = [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])];
        let shoulder = p[SHOULDERS[i]];
        let fingers = p[FINGERS[i]] - p[HANDS[i]];
        for _ in 0..LIFTS {
            // the upper arm begins in the body
            let spots = [0.6, 0.8, 1.0, 1.33, 1.66, 2.0].map(|t: f32| {
                let (elbow, hand) = (p[ELBOWS[i]], p[HANDS[i]]);
                if t <= 1.0 {
                    (t, shoulder + (elbow - shoulder) * t, ROUND[ELBOWS[i]])
                } else {
                    (t, elbow + (hand - elbow) * (t - 1.0), ROUND[HANDS[i]])
                }
            });
            let all = spots.into_iter().flat_map(|(t, at, round)| {
                body().map(move |(bone, thick)| {
                    let (deep, out) = inside(at, round, bone, thick);
                    (deep, out, t)
                })
            });
            let deepest = all.max_by(|a, b| a.0.total_cmp(&b.0));
            let Some((deep, out, t)) = deepest.filter(|d| d.0 > 0.003) else {
                break;
            };
            let by = out * deep;
            let mut hand = p[HANDS[i]] + by * det::max(t - 1.0, 0.0);
            hand.y = det::max(hand.y, det::min(p[HANDS[i]].y, ROUND[HANDS[i]]));
            let elbow = p[ELBOWS[i]] + by * (1.5 * det::min(t, 2.0 - 0.5 * t));
            [p[ELBOWS[i]], p[HANDS[i]]] = between(shoulder, hand, bones, elbow - shoulder);
        }
        p[FINGERS[i]] = p[HANDS[i]] + fingers;
    }

    /// The points of a body that stands as in `clip` and takes the stance `s`.
    fn meet(&self, s: &Stance) -> Points {
        let clip = &self.clip[1];
        let left = Vec3::new(1.0, 0.0, 0.0);
        let leaning = |by: f32| {
            let (sin, cos) = det::sin_cos(by);
            [Vec3::new(0.0, cos, sin), Vec3::new(0.0, -sin, cos), left]
        };
        let mut trunk = s.lean.map(leaning);
        for (frame, by) in trunk.iter_mut().zip(s.side) {
            let over = Quat::from_axis_angle(frame[1], -by);
            *frame = frame.map(|v| over.rotate(v));
        }
        let [mut hips, chest, head] = trunk;
        let turn = Quat::from_axis_angle(hips[0], -s.twist);
        hips = hips.map(|v| turn.rotate(v));
        let own = frames(clip);
        // what is fixed to hips and chest, there
        let put = |[up, ahead, side]: [Vec3; 3], [u, a, l]: [Vec3; 3], v: Vec3| {
            u * v.dot(up) + a * v.dot(ahead) + l * v.dot(side)
        };
        let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
        let mut p = Points::default();
        p[PELVIS] = s.hips;
        let hung = |i: usize| put(own[0], hips, clip[HIPS[i]] - clip[PELVIS]);
        let legs = [0, 1].map(|i| [long(HIPS[i], KNEES[i]), long(KNEES[i], FEET[i])]);
        for i in [0, 1, 0, 1] {
            // legs held up lift nobody who sits off the floor
            let sits = ((0.25 - s.hips.y) / 0.1).clamp(0.0, 1.0);
            let held = ((s.feet[i].y - 0.2) / 0.1).clamp(0.0, 1.0);
            let way = s.feet[i] - (p[PELVIS] + hung(i));
            let over = way.length() - 0.99 * (legs[i][0] + legs[i][1]);
            p[PELVIS] += way.normalized() * (det::max(over, 0.0) * (1.0 - sits * held));
        }
        p[CHEST] = p[PELVIS] + hips[0] * long(PELVIS, CHEST);
        p[NECK] = p[CHEST] + chest[0] * long(CHEST, NECK);
        p[HEAD] = p[NECK] + head[0] * long(NECK, HEAD);
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            p[HIPS[i]] = p[PELVIS] + hung(i);
            let out = hips[2] * side;
            // a hanging leg bends ahead, one held out ahead upwards, and so on
            // round
            let ahead = thigh_front(hips, (s.feet[i] - p[HIPS[i]]).normalized());
            let knee = ahead * (1.0 - s.knees[i]) + out * s.knees[i];
            [p[KNEES[i]], p[FEET[i]]] = between(p[HIPS[i]], s.feet[i], legs[i], knee);
            // the sole flat, but for what the foot points down
            let down = core::f32::consts::FRAC_PI_2 - self.rest.ankles[i] + s.toes[i];
            let (sin, cos) = det::sin_cos(down);
            let foot = turn.rotate(Vec3::new(0.0, -sin, cos)) + out * 0.12;
            // an ankle is a hinge: the foot goes from up to the shin's front to on along it
            let leg = [HIPS, KNEES, FEET].map(|l| p[l[i]]);
            let along = (leg[2] - leg[1]).normalized();
            let front = shin_front(hips, leg);
            let bends = det::atan2(foot.dot(along), foot.dot(front));
            let bends = bends.clamp(ANKLE[0], ANKLE[1]);
            let bends = bends + (ANKLE[1] - bends) * s.points[i];
            let tilt = along.cross(front);
            let tilt = tilt * foot.normalized().dot(tilt).clamp(-TILTS, TILTS);
            let (sin, cos) = det::sin_cos(bends);
            let foot = (along * sin + front * cos + tilt * (1.0 - s.points[i])).normalized();
            p[TOES[i]] = p[FEET[i]] + foot * long(FEET[i], TOES[i]);

            let shoulder = p[CHEST] + put(own[1], chest, clip[SHOULDERS[i]] - clip[CHEST]);
            p[SHOULDERS[i]] = shoulder;
            let arm = [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])];
            // the other way round than a knee
            let elbow = left.cross((s.hands[i] - shoulder).normalized()) + left * (0.4 * side);
            [p[ELBOWS[i]], p[HANDS[i]]] = between(shoulder, s.hands[i], arm, elbow);
            // on from the forearm, or flat and away from the shoulder
            let on = (p[HANDS[i]] - p[ELBOWS[i]]).normalized();
            let away = p[HANDS[i]] - shoulder;
            let away = (Vec3::new(away.x, 0.0, away.z) + Vec3::new(0.0, 0.0, 0.1)).normalized();
            let fingers = (on * (1.0 - s.flat[i]) + away * s.flat[i]).normalized();
            p[FINGERS[i]] = p[HANDS[i]] + fingers * long(HANDS[i], FINGERS[i]);
        }
        p
    }
}
