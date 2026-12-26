//! Postures told by where hands and feet are, for motions that have to meet what is there: up
//! a crate of any height, up from the floor.

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use super::{
    CHEST, ELBOWS, FEET, FINGERS, HANDS, HEAD, HIPS, KNEES, NECK, PELVIS, Points, ROUND, SHOULDERS,
    TOES, Tumble, across, frames,
};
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
    /// How far the hips turn against the chest about their length, in radians: to its right.
    pub twist: f32,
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

/// The share of its thickness a lying body keeps.
const LIES: f32 = 0.85;
/// How far the back bends ahead, from the hips to the chest and on to the head, in radians.
const BENDS: [f32; 2] = [0.8, 0.7];
/// The same of knees and elbows.
const BONY: f32 = 0.6;
/// How often the trunk is lifted at most.
const LIFTS: usize = 8;
/// The numbers of a [`Stance`].
const NUMBERS: usize = 25;

impl Stance {
    fn numbers(&self) -> [f32; NUMBERS] {
        let [a, b] = self.hands;
        let [c, d] = self.feet;
        let [h, m, k] = self.lean;
        let ([p, q], [r, s]) = (self.flat, self.toes);
        let (v, [i, j]) = (self.hips, self.knees);
        [
            v.x, v.y, v.z, h, m, k, a.x, a.y, a.z, b.x, b.y, b.z, p, q, c.x, c.y, c.z, d.x, d.y,
            d.z, r, s, i, j, self.twist,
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
        body.palms = stance.flat.map(|flat| (flat, up));
        self.was.clear();
        self.was.extend_from_slice(pose);
        body.write(limbs, skeleton, pose, Xform::IDENTITY, 0.0);
        for (x, was) in pose.iter_mut().zip(&self.was) {
            *x = was.mix(*x, weight);
        }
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
                (at, round)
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
            if det::max(det::max(trunk, head), det::max(rise, up)) < 0.005 {
                break;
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
        for i in 0..2 {
            let arm = [SHOULDERS, ELBOWS, HANDS].map(|l| p[l[i]]);
            p[ELBOWS[i]] = above(arm, BONY * ROUND[ELBOWS[i]]);
        }
        for (joint, tip) in [(HANDS, FINGERS), (FEET, TOES)] {
            for i in 0..2 {
                let (from, low) = (p[joint[i]], ROUND[tip[i]]);
                let way = p[tip[i]] - from;
                if from.y + way.y < low {
                    let flat = Vec3::new(way.x, 0.0, way.z).normalized();
                    let long = way.length();
                    let y = det::min(low - from.y, long);
                    let far = det::max(long * long - y * y, 0.0).sqrt();
                    p[tip[i]] = from + flat * far + Vec3::new(0.0, y, 0.0);
                }
            }
        }
        p
    }

    /// The points of a body that stands as in `clip` and takes the stance `s`.
    fn meet(&self, s: &Stance) -> Points {
        let clip = &self.clip[1];
        let left = Vec3::new(1.0, 0.0, 0.0);
        let leaning = |by: f32| {
            let (sin, cos) = det::sin_cos(by);
            [Vec3::new(0.0, cos, sin), Vec3::new(0.0, -sin, cos), left]
        };
        let [mut hips, chest, head] = s.lean.map(leaning);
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
            let way = s.feet[i] - (p[PELVIS] + hung(i));
            let over = way.length() - 0.99 * (legs[i][0] + legs[i][1]);
            p[PELVIS] += way.normalized() * det::max(over, 0.0);
        }
        p[CHEST] = p[PELVIS] + hips[0] * long(PELVIS, CHEST);
        p[NECK] = p[CHEST] + chest[0] * long(CHEST, NECK);
        p[HEAD] = p[NECK] + head[0] * long(NECK, HEAD);
        for (i, side) in [1.0, -1.0].into_iter().enumerate() {
            p[HIPS[i]] = p[PELVIS] + hung(i);
            let out = hips[2] * side;
            // a hanging leg bends ahead, one held out ahead upwards, and so on
            // round
            let ahead = (s.feet[i] - p[HIPS[i]]).normalized().cross(hips[2]);
            let knee = ahead * (1.0 - s.knees[i]) + out * s.knees[i];
            [p[KNEES[i]], p[FEET[i]]] = between(p[HIPS[i]], s.feet[i], legs[i], knee);
            // the sole flat, but for what the foot points down
            let down = core::f32::consts::FRAC_PI_2 - self.rest.ankles[i] + s.toes[i];
            let (sin, cos) = det::sin_cos(down);
            let foot = turn.rotate(Vec3::new(0.0, -sin, cos)) + out * 0.12;
            let foot = foot.normalized();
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
