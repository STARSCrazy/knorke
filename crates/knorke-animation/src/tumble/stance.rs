//! Postures told by where hands and feet are, for motions that have to meet what is there: up
//! a crate of any height, up from the floor.

use knorke_math::{Vec3, Vec3Ext, det};

use super::{
    CHEST, ELBOWS, FEET, FINGERS, HANDS, HEAD, HIPS, KNEES, NECK, PELVIS, Points, SHOULDERS, TOES,
    Tumble, across, frames,
};
use crate::{Limbs, Skeleton, Xform};

/// A posture. Places are the figure's own: it looks along +z, y is up, its left is +x. Left
/// before right.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stance {
    /// The middle of the hips. They come lower or nearer if a foot could not reach its place.
    pub hips: Vec3,
    /// How far hips, chest and head lean ahead, in radians: 0 upright, a quarter turn face
    /// down.
    pub lean: [f32; 3],
    /// The wrists.
    pub hands: [Vec3; 2],
    /// How flat each hand lies on something, 0 to 1.
    pub flat: [f32; 2],
    /// The ankles.
    pub feet: [Vec3; 2],
    /// How far each foot points down, in radians: 0 flat on the floor.
    pub toes: [f32; 2],
    /// How far each knee bends to the side in place of ahead, 0 to 1.
    pub knees: [f32; 2],
}

/// The numbers of a [`Stance`].
const NUMBERS: usize = 24;

impl Stance {
    fn numbers(&self) -> [f32; NUMBERS] {
        let [a, b] = self.hands;
        let [c, d] = self.feet;
        let [h, m, k] = self.lean;
        let ([p, q], [r, s]) = (self.flat, self.toes);
        let (v, [i, j]) = (self.hips, self.knees);
        [
            v.x, v.y, v.z, h, m, k, a.x, a.y, a.z, b.x, b.y, b.z, p, q, c.x, c.y, c.z, d.x, d.y,
            d.z, r, s, i, j,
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
    body: Tumble,
    was: Vec<Xform>,
}

/// The joint between two bones of these lengths that go from `a` towards `c`, on the side of
/// `to`, and where the second one ends.
fn between(a: Vec3, c: Vec3, [upper, lower]: [f32; 2], to: Vec3) -> [Vec3; 2] {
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

impl Poser {
    /// Brings `pose` (relative to the parents) the share `weight` of the way into `stance`.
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
        }
        body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        body.points = body.meet(stance);
        let up = Vec3::new(0.0, 1.0, 0.0);
        body.palms = stance.flat.map(|flat| (flat, up));
        self.was.clear();
        self.was.extend_from_slice(pose);
        body.write(limbs, skeleton, pose, Xform::IDENTITY, 0.0);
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
            -0.048 * e.soften,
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

    /// Brings the wrists of `pose` to these places of the figure's own (see [`Stance`]), left
    /// before right, each the share of the way that comes with it; all but the arms stays.
    ///
    /// # Panics
    /// As [`Poser::pose`].
    pub fn reach(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        hands: [(Vec3, f32); 2],
    ) {
        if hands.iter().all(|h| h.1 <= 0.0) {
            return;
        }
        let body = &mut self.body;
        if body.joints.is_empty() {
            body.rest = Tumble::rest(limbs, skeleton);
        }
        body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        let clip = body.clip[1];
        body.points = clip;
        body.palms = [(0.0, Vec3::new(0.0, 1.0, 0.0)); 2];
        for (i, (hand, _)) in hands.into_iter().enumerate() {
            let p = &mut body.points;
            let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
            let arm = [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])];
            let out = Vec3::new(if i == 0 { 0.5 } else { -0.5 }, -1.0, 0.0);
            [p[ELBOWS[i]], p[HANDS[i]]] = between(p[SHOULDERS[i]], hand, arm, out);
            let on = (p[HANDS[i]] - p[ELBOWS[i]]).normalized();
            p[FINGERS[i]] = p[HANDS[i]] + on * long(HANDS[i], FINGERS[i]);
        }
        self.was.clear();
        self.was.extend_from_slice(pose);
        body.write(limbs, skeleton, pose, Xform::IDENTITY, 0.0);
        for (x, was) in pose.iter_mut().zip(&mut self.was) {
            core::mem::swap(x, was);
        }
        // `was` now has the reaching ones
        for (arm, (_, weight)) in limbs.arms.iter().zip(hands) {
            for j in arm.map(usize::from) {
                pose[j] = pose[j].mix(self.was[j], weight);
            }
        }
    }
}

impl Tumble {
    /// The points of a body that stands as in `clip` and takes the stance `s`.
    fn meet(&self, s: &Stance) -> Points {
        let clip = &self.clip[1];
        let left = Vec3::new(1.0, 0.0, 0.0);
        let leaning = |by: f32| {
            let (sin, cos) = det::sin_cos(by);
            [Vec3::new(0.0, cos, sin), Vec3::new(0.0, -sin, cos), left]
        };
        let [hips, chest, head] = s.lean.map(leaning);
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
            let way = s.feet[i] - (p[PELVIS] + hung(i));
            let over = way.length() - 0.99 * (legs[i][0] + legs[i][1]);
            p[PELVIS] += way.normalized() * det::max(over, 0.0);
        }
        p[CHEST] = p[PELVIS] + hips[0] * long(PELVIS, CHEST);
        p[NECK] = p[CHEST] + chest[0] * long(CHEST, NECK);
        p[HEAD] = p[NECK] + head[0] * long(NECK, HEAD);
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            p[HIPS[i]] = p[PELVIS] + hung(i);
            let out = left * side;
            // a hanging leg bends ahead, one held out ahead upwards, and so on
            // round
            let ahead = (s.feet[i] - p[HIPS[i]]).normalized().cross(left);
            let knee = ahead * (1.0 - s.knees[i]) + out * s.knees[i];
            [p[KNEES[i]], p[FEET[i]]] = between(p[HIPS[i]], s.feet[i], legs[i], knee);
            // the sole flat, but for what the foot points down
            let down = core::f32::consts::FRAC_PI_2 - self.rest.ankles[i] + s.toes[i];
            let (sin, cos) = det::sin_cos(down);
            let foot = (Vec3::new(0.0, -sin, cos) + out * 0.12).normalized();
            p[TOES[i]] = p[FEET[i]] + foot * long(FEET[i], TOES[i]);

            let shoulder = p[CHEST] + put(own[1], chest, clip[SHOULDERS[i]] - clip[CHEST]);
            p[SHOULDERS[i]] = shoulder;
            let arm = [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])];
            // the other way round than a knee
            let elbow = left.cross((s.hands[i] - shoulder).normalized()) + out * 0.4;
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
