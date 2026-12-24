//! What shoes make of a motion: the feet stand on heels, and a walk gets shorter, narrower
//! steps on high heels, heavier ones in boots. Agreed with the figure editor, which has the
//! same numbers (`docs/3d/figurenformat.md`); they are set by eye.

use knorke_animation::{Clip, Key, Skeleton, Xform};
use knorke_math::{Quat, Vec3, det};
use serde::Deserialize;

/// How a pair of shoes stands and weighs; the default is barefoot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Shoes {
    /// Degrees the heel tips the foot forwards; the toes stay flat.
    pub heel: f32,
    /// From the skin below the ball of the foot down to the ground.
    pub sole: f32,
    /// 0 a light shoe, 1 a heavy boot.
    pub heavy: f32,
}

/// The joints a gait moves.
pub(crate) struct Legs {
    pub pelvis: u16,
    pub spine: [u16; 3],
    /// Thigh, calf, foot and ball, on the left (+x) and on the right.
    pub sides: [[u16; 4]; 2],
}

const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

fn about(axis: Vec3, degrees: f32) -> Quat {
    Quat::from_axis_angle(axis, degrees.to_radians())
}

/// Degrees a limb that hangs down at rest points ahead.
fn pitch(turn: Quat) -> f32 {
    let d = turn.rotate(Vec3::new(0.0, -1.0, 0.0));
    det::atan2(d.z, -d.y).to_degrees()
}

/// `turn` as far from `mean` times `much`.
fn widened(turn: Quat, mean: Quat, much: f32) -> Quat {
    let d = turn * mean.conjugate();
    let side = if d.w < 0.0 { -1.0 } else { 1.0 };
    let axis = Vec3::new(d.x, d.y, d.z) * side;
    let sin = axis.length();
    if sin < 1e-6 {
        return turn;
    }
    let angle = 2.0 * det::atan2(sin, d.w * side);
    Quat::from_axis_angle(axis * (1.0 / sin), angle * much) * mean
}

/// What a motion is to the legs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Walk,
    /// Standing at ease.
    Stand,
    Other,
}

/// Takes the lasting bend out of the knees, ahead and sideways, and leaves the feet where they
/// are under the hips: the calm stances of the collection stand ready to jump.
fn upright(turns: &mut [Quat], mean: &[Quat], legs: &Legs) {
    const BEND: f32 = 3.0;
    for [thigh, calf, ..] in legs.sides {
        let parts = [thigh, calf].map(usize::from);
        let ahead = parts.map(|j| pitch(mean[j]));
        let aside = parts.map(|j| {
            let d = mean[j].rotate(Vec3::new(0.0, -1.0, 0.0));
            det::atan2(d.x, -d.y).to_degrees()
        });
        let leg = [ahead, aside].map(|[up, down]| 0.5 * (up + down));
        for (i, bend) in [(0, BEND), (1, -BEND)] {
            // about x, ahead is the negative way
            let turn = about(Z, leg[1] - aside[i]) * about(X, ahead[i] - leg[0] - bend);
            turns[parts[i]] = turn * turns[parts[i]];
        }
    }
}

impl Shoes {
    /// 1 at 30 degrees, a heel of about 8 cm.
    fn high(&self) -> f32 {
        (self.heel / 30.0).clamp(0.0, 1.3)
    }

    /// Turns of the joints against their rest in model space, changed as walking in these shoes
    /// changes them; `mean` over the whole motion.
    fn stride(&self, turns: &mut [Quat], mean: &[Quat], legs: &Legs) {
        let (k, h) = (self.high(), self.heavy);
        let hip = usize::from(legs.pelvis);
        turns[hip] = widened(turns[hip], mean[hip], 1.0 + 0.6 * k + 0.15 * h);
        for (joints, side) in legs.sides.iter().zip([1.0, -1.0]) {
            let [thigh, calf, foot, _] = joints.map(usize::from);
            let (up, down) = (pitch(turns[thigh]), pitch(turns[calf]));
            let t = ((up - down - 20.0) / 30.0).clamp(0.0, 1.0);
            let lifted = t * t * (3.0 - 2.0 * t);
            let shorter = 0.25 * k * (up - pitch(mean[thigh]));
            let soft = (2.0 * k + 1.5 * h) * (1.0 - lifted);
            let raised = 8.0 * h * lifted;
            let narrow = about(Z, side * 2.5 * (h - k));
            turns[thigh] = narrow * about(X, shorter - soft - raised) * turns[thigh];
            turns[calf] = narrow * about(X, shorter + soft - 0.3 * raised) * turns[calf];
            // the heel takes some of the way of the toes up and down, a stiff boot of the ankle's
            let d = turns[foot].rotate(Z);
            let toe = det::atan2(d.y, d.z).to_degrees();
            let less = if toe > 0.0 { 0.6 } else { 0.35 } * det::min(k, 1.0);
            let stiff = 0.35 * h * lifted * (toe - pitch(turns[calf]));
            turns[foot] = about(X, toe * less + stiff) * turns[foot];
        }
        for joint in legs.spine {
            let turn = &mut turns[usize::from(joint)];
            *turn = about(X, 2.0 * h - 1.5 * k) * *turn;
        }
    }

    /// `clip` in these shoes, with what its `kind` asks for. Every track has a key at the same
    /// times, as [`knorke_animation::retarget`] makes them.
    pub(crate) fn wear(&self, clip: Clip, skeleton: &Skeleton, legs: &Legs, kind: Kind) -> Clip {
        if *self == Self::default() && kind != Kind::Stand {
            return clip;
        }
        let count = clip.tracks.first().map_or(0, |t| t.keys.len());
        let pose_at = |k: usize| {
            let mut pose = Vec::new();
            skeleton.rest_pose(&mut pose);
            for t in &clip.tracks {
                pose[usize::from(t.joint)] = t.keys[k].xform;
            }
            pose
        };
        let turns_of = |local: &[Xform]| {
            let mut pose = local.to_vec();
            skeleton.palette(&mut pose);
            pose
        };
        let poses: Vec<Vec<Xform>> = (0..count).map(pose_at).collect();
        let worlds: Vec<Vec<Xform>> = poses.iter().map(|p| turns_of(p)).collect();
        let mean: Vec<Quat> = (0..skeleton.joints().len())
            .map(|j| {
                let first = worlds[0][j].rotation;
                let sum = worlds.iter().fold([0.0; 4], |sum, w| {
                    let q = w[j].rotation;
                    let side = if q.dot(first) < 0.0 { -1.0 } else { 1.0 };
                    [
                        sum[0] + q.x * side,
                        sum[1] + q.y * side,
                        sum[2] + q.z * side,
                        sum[3] + q.w * side,
                    ]
                });
                Quat::from_xyzw(sum[0], sum[1], sum[2], sum[3]).normalize()
            })
            .collect();
        let place =
            |world: &[Xform], j: u16| world[usize::from(j)].apply(skeleton.rest(j).translation).y;
        // Per foot how high ankle and ball are when it stands, barefoot and in the shoes.
        let tips = about(X, self.heel);
        let stands = legs.sides.map(|[_, _, foot, ball]| {
            let (ankle, ball) = (
                skeleton.rest(foot).translation,
                skeleton.rest(ball).translation,
            );
            let raised = ball.y + tips.rotate(ankle - ball).y;
            [[ankle.y, ball.y], [raised, ball.y]]
        });
        let lowest = |world: &[Xform], shod: usize| {
            let both = legs.sides.iter().zip(&stands);
            both.flat_map(|([_, _, foot, ball], stands)| {
                let [ankle, toes] = stands[shod];
                [place(world, *foot) - ankle, place(world, *ball) - toes]
            })
            .fold(f32::INFINITY, det::min)
        };
        let mut moved = vec![false; skeleton.joints().len()];
        for t in &clip.tracks {
            moved[usize::from(t.joint)] = true;
        }
        let mut out = clip.clone();
        for (k, (mut local, world)) in poses.into_iter().zip(&worlds).enumerate() {
            let mut turns: Vec<Quat> = world.iter().map(|w| w.rotation).collect();
            match kind {
                Kind::Walk => self.stride(&mut turns, &mean, legs),
                Kind::Stand => upright(&mut turns, &mean, legs),
                Kind::Other => {}
            }
            for [_, _, foot, _] in legs.sides {
                turns[usize::from(foot)] = turns[usize::from(foot)] * tips;
            }
            // what the motion does not turn goes with the joint above
            let mut whole: Vec<Quat> = Vec::with_capacity(turns.len());
            for (j, joint) in skeleton.joints().iter().enumerate() {
                let above = (joint.parent).map_or(Quat::IDENTITY, |p| whole[usize::from(p)]);
                if moved[j] {
                    let to = turns[j] * skeleton.rest(j as u16).rotation;
                    local[j].rotation = (above.conjugate() * to).normalize();
                }
                whole.push(above * local[j].rotation);
            }
            let up = lowest(world, 0) + self.sole - lowest(&turns_of(&local), 1);
            let hip = usize::from(legs.pelvis);
            let above = skeleton.joints()[hip].parent;
            let above = above.map_or(Quat::IDENTITY, |p| whole[usize::from(p)]);
            local[hip].translation += above.inv_rotate(Vec3::new(0.0, up, 0.0));
            for t in &mut out.tracks {
                t.keys[k] = Key {
                    xform: local[usize::from(t.joint)],
                    ..t.keys[k]
                };
            }
        }
        out
    }
}
