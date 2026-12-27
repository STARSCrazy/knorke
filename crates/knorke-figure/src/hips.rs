//! The skin around the hips when both legs go far up and out to the side. A thigh alone does not
//! get that far: the pelvis rolls after it, and the skin between the legs stays with the pelvis.

use knorke_animation::{Joint, Limbs, Skeleton, Xform};
use knorke_math::{Quat, Vec3, Vec3Ext, det};

use crate::hang::between;
use crate::model::Model;

/// How far a thigh turns against the pelvis before that rolls along, how much of the rest it
/// takes and how far it goes at most, in radians.
const ROLLS: [f32; 3] = [1.9, 0.75, 0.6];
/// How far the skin between the legs turns with a thigh that is out to the side, in radians.
const FOLLOWS: f32 = 0.2;
/// How far that skin goes from the middle to the side, and from the hip down the thigh: where it
/// begins to end, and over which length.
const WIDE: f32 = 0.13;
const DEEP: [f32; 2] = [0.075, 0.145];
/// How far the skin of the pelvis goes down and ahead there, or a hollow would stay. The higher
/// the legs, the more of it: all of it below a leg that hangs would stand out as a wedge.
const FILLS: Vec3 = Vec3::new(0.0, -0.058, 0.03);
/// How much farther its middle goes, and how far that reaches to the side, up from the hips and to
/// the back: where it begins to end, and over which length.
const MIDDLE: Vec3 = Vec3::new(0.0, -0.016, 0.036);
const MIDDLE_WIDE: [f32; 2] = [0.02, 0.12];
const MIDDLE_UP: [f32; 2] = [-0.04, 0.14];
const MIDDLE_BACK: f32 = 0.06;

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// See the module.
#[derive(Clone, Debug)]
pub(crate) struct Hips {
    limbs: Limbs,
    /// Joints for the skin between the legs, left before right; as the thighs but for far out.
    inner: [u16; 2],
    /// A joint for the skin of the pelvis between them; as the pelvis but for legs far out.
    middle: u16,
    /// What rolls, from the pelvis up, and its share.
    rolls: Vec<(u16, f32)>,
}

impl Hips {
    /// Gives the inner skin of the thighs of `model` its own joints. `skeleton` is the one without
    /// them.
    pub(crate) fn new(model: &mut Model, skeleton: &Skeleton) -> Option<Self> {
        let limbs = model.limbs?;
        let first = model.joints.len() as u16;
        let sides = limbs.legs.map(|[thigh, knee, _]| {
            let hip = skeleton.rest(thigh).translation;
            let bone = (skeleton.rest(knee).translation - hip).normalized();
            (thigh, hip, bone)
        });
        for (thigh, ..) in sides {
            let joint: Joint = model.joints[usize::from(thigh)];
            model.joints.push(joint);
        }
        let pelvis = limbs.pelvis;
        let joint = model.joints[usize::from(pelvis)];
        model.joints.push(joint);
        let up = sides[0].1.y;
        for part in &mut model.parts {
            for (v, on) in part.vertices.iter().zip(&mut part.bindings) {
                let mut give = |from: u16, to: u16, share: f32| {
                    let Some(k) = on.joints.iter().position(|&j| j == from) else {
                        return;
                    };
                    let goes = on.weights[k] * share;
                    if goes > 0.0 {
                        on.weights[k] -= goes;
                        let goes = ([to; 4], [goes, 0.0, 0.0, 0.0]);
                        (on.joints, on.weights) = between((on.joints, on.weights), goes);
                    }
                };
                for (i, (thigh, hip, bone)) in sides.into_iter().enumerate() {
                    let along = (Vec3::new(v.x, v.y, v.z) - hip).dot(bone);
                    let inner = (1.0 - smooth(v.x.abs() / WIDE))
                        * (1.0 - smooth((along - DEEP[0]) / DEEP[1]));
                    give(thigh, first + i as u16, inner);
                }
                let middle = (1.0 - smooth((v.x.abs() - MIDDLE_WIDE[0]) / MIDDLE_WIDE[1]))
                    * (1.0 - smooth((v.y - up - MIDDLE_UP[0]) / MIDDLE_UP[1]))
                    * smooth((v.z + MIDDLE_BACK) / MIDDLE_BACK);
                give(pelvis, first + 2, middle);
            }
        }
        let parent = |j: &u16| model.joints[usize::from(*j)].parent;
        let spine = std::iter::successors(parent(&limbs.chest), parent);
        let mut rolls: Vec<_> = spine.take_while(|&j| j != limbs.pelvis).collect();
        rolls.push(limbs.pelvis);
        let all = rolls.len() as f32;
        // most of it in the low back: about 0.5 and 0.2 above the pelvis, as the figure editor does
        let share = |(k, j)| {
            let t = (k + 1) as f32 / all;
            (j, 0.5 * (t + t * t))
        };
        Some(Self {
            limbs,
            inner: [first, first + 1],
            middle: first + 2,
            rolls: rolls.into_iter().enumerate().map(share).collect(),
        })
    }

    /// The joints it added.
    pub(crate) fn added(&self) -> [u16; 3] {
        [self.inner[0], self.inner[1], self.middle]
    }

    /// Moves the skin in `palette`, that of the pose to be drawn.
    pub(crate) fn step(&self, skeleton: &Skeleton, palette: &mut [Xform]) {
        let pelvis = usize::from(self.limbs.pelvis);
        let hips = palette[pelvis].rotation;
        let thighs = self.limbs.legs.map(|leg| leg[0]);
        let at = thighs.map(|j| palette[usize::from(j)].apply(skeleton.rest(j).translation));
        // how far each leg is out to the side
        let legs = self.limbs.legs.map(|[thigh, knee, _]| {
            let rest = skeleton.rest(knee).translation - skeleton.rest(thigh).translation;
            let way = palette[usize::from(thigh)]
                .rotation
                .rotate(rest.normalized());
            let way = hips.inv_rotate(way);
            let out = way.x * 1.0_f32.copysign(skeleton.rest(thigh).translation.x);
            // from hanging to straight up
            (smooth((out - 0.25) / 0.55), 0.5 + 0.5 * way.y)
        });
        let apart = legs.map(|leg| leg.0);
        let of_both = |by: fn(f32) -> f32| {
            let [a, b] = legs.map(|(apart, up)| apart * by(up));
            0.5 * (a + b)
        };
        let both = of_both(|_| 1.0);
        let fills = FILLS * of_both(|up| 0.2 + 0.85 * up);
        let middle_fills = MIDDLE * of_both(|up| smooth((up - 0.5) / 0.4));
        let turned = |hips: Quat, thigh: u16| {
            let turn = hips.conjugate() * palette[usize::from(thigh)].rotation;
            // the short way round
            let axis = Vec3::new(turn.x, turn.y, turn.z) * 1.0_f32.copysign(turn.w);
            (
                axis.normalized(),
                2.0 * det::atan2(axis.length(), turn.w.abs()),
            )
        };
        let far = thighs.map(|j| det::max(turned(hips, j).1 - ROLLS[0], 0.0));
        let roll = det::min(ROLLS[1] * 0.5 * (far[0] + far[1]), ROLLS[2]) * both;
        let rolled = |share: f32| {
            let axis = hips.rotate(Vec3::new(1.0, 0.0, 0.0));
            Quat::from_axis_angle(axis, -roll * share)
        };
        let hips = rolled(1.0) * hips;
        let inner = [0, 1].map(|i| {
            let (axis, by) = turned(hips, thighs[i]);
            let by = by + (det::min(by, FOLLOWS) - by) * apart[i];
            let rotation = (hips * Quat::from_axis_angle(axis, by)).normalize();
            let rest = skeleton.rest(thighs[i]).translation;
            Xform {
                translation: at[i] - rotation.rotate(rest),
                rotation,
            }
        });
        let middle = (at[0] + at[1]) * 0.5;
        for &(j, share) in &self.rolls {
            let (by, x) = (rolled(share), &mut palette[usize::from(j)]);
            x.rotation = (by * x.rotation).normalize();
            x.translation = middle + by.rotate(x.translation - middle);
        }
        palette[pelvis].translation += hips.rotate(fills);
        palette[usize::from(self.middle)] = Xform {
            translation: palette[pelvis].translation + hips.rotate(middle_fills),
            ..palette[pelvis]
        };
        for (j, x) in self.inner.into_iter().zip(inner) {
            palette[usize::from(j)] = x;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hips_roll_after_legs_far_out_and_up_and_stay_else() {
        let at = |parent, x, y| Joint {
            parent,
            rest: Xform::at(Vec3::new(x, y, 0.0)),
        };
        let joints = vec![
            at(None, 0.0, 0.95),
            at(Some(0), 0.0, 0.1),
            at(Some(1), 0.0, 0.2),
            at(Some(0), 0.1, 0.0),
            at(Some(3), 0.0, -0.4),
            at(Some(0), -0.1, 0.0),
            at(Some(5), 0.0, -0.4),
            at(Some(0), 0.1, 0.0),
            at(Some(0), -0.1, 0.0),
            at(None, 0.0, 0.95),
        ];
        let skeleton = Skeleton::new(joints).unwrap();
        let hips = Hips {
            limbs: Limbs {
                pelvis: 0,
                chest: 2,
                neck: 2,
                head: 2,
                arms: [[2; 3]; 2],
                legs: [[3, 4, 4], [5, 6, 6]],
                fingers: [2; 2],
                toes: [4, 6],
            },
            inner: [7, 8],
            middle: 9,
            rolls: vec![(1, 0.5), (0, 1.0)],
        };
        // how far the legs go up ahead, and then out
        let step = |up: f32, out: f32| {
            let mut pose = Vec::new();
            skeleton.rest_pose(&mut pose);
            for (j, side) in [(3, 1.0), (5, -1.0)] {
                let up = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -up);
                let out = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), out * side);
                pose[j].rotation = out * up;
            }
            skeleton.palette(&mut pose);
            let was = pose.clone();
            hips.step(&skeleton, &mut pose);
            (was, pose)
        };
        let near = |a: Xform, b: Xform| {
            let p = Vec3::new(0.05, 0.9, 0.1);
            (a.apply(p) - b.apply(p)).length()
        };
        for up in [0.0, 1.5, 2.5] {
            let (was, is) = step(up, 0.0);
            for (j, like) in [(0, 0), (1, 1), (3, 3), (5, 5), (7, 3), (8, 5), (9, 0)] {
                assert!(near(is[j], was[like]) < 1e-4, "{up}: {j}");
            }
        }
        // a leg that hangs out to the side leaves less to fill than one that is up as well
        let filled = |up: f32| {
            let (was, is) = step(up, 0.7);
            (is[9].translation - was[0].translation).length()
        };
        assert!(filled(1.2) < filled(1.8));
        let (was, is) = step(2.4, 1.0);
        let rolls = is[0].rotation.rotate(Vec3::new(0.0, 1.0, 0.0));
        let by = det::atan2(-rolls.z, rolls.y);
        // the top of the pelvis towards the belly as seen from the legs: backwards
        assert!((0.2..ROLLS[2] + 0.01).contains(&by), "{by}");
        assert!(near(is[2], was[2]) < 1e-4 && near(is[3], was[3]) < 1e-4);
        assert!(near(is[7], was[3]) > 0.02 && near(is[9], is[0]) > 0.02);
    }
}
