//! Hands that go somewhere: to a place on the own body, around a thing, down to the floor. The
//! trunk bends and the knees give as far as the arms need it.

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use super::stance::between;
use super::{ELBOWS, FINGERS, HANDS, Poser, SHOULDERS, Tumble, across};
use crate::polish::stem;
use crate::{Limbs, Skeleton, Xform};

/// Where a hand goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// The wrist to this place of the figure's own (see [`Stance`](super::Stance)), if the arm is
    /// long enough. The hand goes on from the forearm, and all but the arm stays.
    Wrist(Vec3),
    /// The palm flat on the body: a place of a joint's own, and the way out of the body there.
    Body {
        /// The joint that carries the place.
        joint: u16,
        /// The place, as the joint sees it.
        at: Vec3,
        /// The way out, one unit long, as the joint sees it.
        out: Vec3,
    },
    /// The palm on a thing, at a place of the figure's own.
    Thing {
        /// The place.
        at: Vec3,
        /// The way from the thing into the palm, one unit long.
        out: Vec3,
        /// Where the fingers point.
        fingers: Vec3,
        /// How far they close around it, 0 to 1.
        curl: f32,
    },
}

/// How far a whole bend takes the hips down and back, for legs one unit long. That comes later
/// than the lean.
const SINKS: [f32; 2] = [0.64, 0.2];
/// How far it leans the hips, the spine on top of that, and the neck back up, in radians.
const LEANS: [f32; 3] = [0.9, 0.85, -0.6];
/// How much of the lean an arm that has nothing to do leaves out: it hangs.
const HANGS: f32 = 0.85;
/// How much of an arm is used before the trunk helps.
const STRETCH: f32 = 0.96;
/// From the bones of a hand to its palm.
const THICK: f32 = 0.022;
/// How far each joint of a finger turns in a fist, in radians, and one of the thumb.
const CLOSED: [f32; 2] = [1.35, 0.6];

/// Where a palm lies, in the figure's own space.
struct Palm {
    at: Vec3,
    out: Vec3,
    fingers: Option<Vec3>,
    curl: f32,
}

impl Goal {
    fn palm(&self, joints: &[Xform]) -> Option<Palm> {
        match *self {
            Self::Wrist(_) => None,
            Self::Body { joint, at, out } => {
                let on = joints[usize::from(joint)];
                Some(Palm {
                    at: on.apply(at),
                    out: on.rotation.rotate(out),
                    fingers: None,
                    curl: 0.12,
                })
            }
            Self::Thing {
                at,
                out,
                fingers,
                curl,
            } => Some(Palm {
                at,
                out,
                fingers: Some(fingers),
                curl,
            }),
        }
    }
}

impl Palm {
    /// Where the wrist of arm `i` goes, and where the fingers point; `hand` is how far the
    /// middle of the fingers is from it.
    fn wrist(&self, shoulder: Vec3, i: usize, hand: f32) -> [Vec3; 2] {
        let fingers = self.fingers.unwrap_or_else(|| {
            // on along the arm, and to the middle of the body where that goes into it
            let inward = Vec3::new(if i == 0 { -0.45 } else { 0.45 }, 0.0, 0.0);
            across((self.at - shoulder).normalized() + inward, self.out).normalized()
        });
        [self.at + self.out * THICK - fingers * (0.6 * hand), fingers]
    }
}

/// Bends the trunk ahead by `much`, 0 to 1, and the knees by the share `deep` of that; the feet
/// stay. `joints` are those of
/// `pose` after that.
fn stoop(
    limbs: &Limbs,
    skeleton: &Skeleton,
    pose: &mut [Xform],
    joints: &mut Vec<Xform>,
    [much, deep]: [f32; 2],
) {
    skeleton.placed(pose, Xform::IDENTITY, joints);
    if much <= 0.0 {
        return;
    }
    let ankles = [0, 1].map(|i| joints[usize::from(limbs.legs[i][2])]);
    let hang = limbs.arms.map(|arm| joints[usize::from(arm[0])].rotation);
    let long = (0..2).map(|i| {
        let [hip, knee, ankle] = limbs.legs[i].map(|j| skeleton.rest(j).translation);
        0.5 * ((knee - hip).length() + (ankle - knee).length())
    });
    let long: f32 = long.sum();
    let above = |j: usize| skeleton.joints()[j].parent.map(usize::from);
    let pelvis = usize::from(limbs.pelvis);
    let mut spine = usize::from(limbs.chest);
    while let Some(p) = above(spine).filter(|&p| p != pelvis) {
        spine = p;
    }
    let left = Vec3::new(1.0, 0.0, 0.0);
    for (j, lean) in [pelvis, spine, usize::from(limbs.neck)]
        .into_iter()
        .zip(LEANS)
    {
        let turn = Quat::from_axis_angle(left, lean * much);
        let (parent, own) = (
            above(j).map_or(Quat::IDENTITY, |p| joints[p].rotation),
            joints[j],
        );
        // the turns of those below add up by themselves
        pose[j].rotation = (parent.conjugate() * (turn * own.rotation)).normalize();
        if j == pelvis {
            let by = Vec3::new(0.0, -SINKS[0], -SINKS[1]) * (long * much * much * deep);
            pose[j].translation += parent.inv_rotate(by);
        }
    }
    skeleton.placed(pose, Xform::IDENTITY, joints);
    for (leg, ankle) in limbs.legs.iter().zip(ankles) {
        let ahead = Vec3::new(0.0, 0.0, 0.05);
        stem(pose, joints, skeleton, Xform::IDENTITY, *leg, ankle, ahead);
    }
    for (arm, hang) in limbs.arms.iter().zip(hang) {
        let j = usize::from(arm[0]);
        let parent = above(j).map_or(Quat::IDENTITY, |p| joints[p].rotation);
        let down = Xform::new(pose[j].translation, parent.conjugate() * hang);
        pose[j] = pose[j].mix(down, HANGS);
    }
    skeleton.placed(pose, Xform::IDENTITY, joints);
}

impl Poser {
    /// Brings the hands of `pose` to their goals, left before right, each the share of the way
    /// that comes with it.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint, or `limbs` or a goal names one that is not there.
    pub fn reach(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        hands: [(Goal, f32); 2],
    ) {
        if hands.iter().all(|h| h.1 <= 0.0) {
            return;
        }
        let Self { body, was, joints } = self;
        if body.joints.is_empty() {
            body.rest = Tumble::rest(limbs, skeleton);
        }
        body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        let clip = body.clip[1];
        let long = |a: usize, b: usize| (clip[b] - clip[a]).length();
        let arms = [0, 1].map(|i| [long(SHOULDERS[i], ELBOWS[i]), long(ELBOWS[i], HANDS[i])]);
        let palms = [0, 1].map(|i| long(HANDS[i], FINGERS[i]));

        // as far down as the arms need it
        was.clear();
        was.extend_from_slice(pose);
        // the knees come down with the hips, so on the body that is little help: only if the back
        // alone does not get there
        let onto = |goal: &Goal| matches!(goal, Goal::Body { .. });
        let all = hands
            .iter()
            .all(|(goal, weight)| *weight <= 0.0 || onto(goal));
        let mut deep = if all { 0.4 } else { 1.0 };
        let mut much = 0.0;
        for (i, (goal, weight)) in hands.iter().enumerate() {
            let mut far = |bend: f32, deep: f32| {
                pose.copy_from_slice(was);
                stoop(limbs, skeleton, pose, joints, [bend, deep]);
                let shoulder = joints[usize::from(limbs.arms[i][0])].translation;
                goal.palm(joints).is_some_and(|palm| {
                    let [wrist, _] = palm.wrist(shoulder, i, palms[i]);
                    (wrist - shoulder).length() > STRETCH * (arms[i][0] + arms[i][1])
                })
            };
            if *weight <= 0.0 || !far(0.0, deep) {
                continue;
            }
            if far(1.0, deep) {
                deep = 1.0;
            }
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..9 {
                let middle = 0.5 * (low + high);
                *(if far(middle, deep) {
                    &mut low
                } else {
                    &mut high
                }) = middle;
            }
            much = det::max(much, high * weight);
        }
        pose.copy_from_slice(was);
        if much > 0.0 {
            stoop(limbs, skeleton, pose, joints, [much, deep]);
            body.stand(limbs, skeleton, pose, Xform::IDENTITY);
        } else {
            skeleton.placed(pose, Xform::IDENTITY, joints);
        }

        body.points = body.clip[1];
        body.palms = [(0.0, Vec3::new(0.0, 1.0, 0.0)); 2];
        for (i, (goal, _)) in hands.iter().enumerate() {
            let p = &mut body.points;
            let (shoulder, side) = (p[SHOULDERS[i]], if i == 0 { 1.0 } else { -1.0 });
            let mut out = Vec3::new(0.5 * side, -1.0, 0.0);
            let palm = goal.palm(joints);
            let (wrist, fingers) = match (goal, &palm) {
                (Goal::Wrist(at), _) => (*at, None),
                (_, Some(palm)) => {
                    let [wrist, fingers] = palm.wrist(shoulder, i, palms[i]);
                    // over the shoulder the elbow goes ahead and out
                    let high = ((wrist.y - shoulder.y) / 0.3 + 0.5).clamp(0.0, 1.0);
                    out += Vec3::new(0.6 * side, 0.3, 0.7) * high;
                    body.palms[i] = (1.0, palm.out);
                    (wrist, Some(fingers))
                }
                (_, None) => continue,
            };
            [p[ELBOWS[i]], p[HANDS[i]]] = between(shoulder, wrist, arms[i], out);
            let on = fingers.unwrap_or_else(|| (p[HANDS[i]] - p[ELBOWS[i]]).normalized());
            p[FINGERS[i]] = p[HANDS[i]] + on * palms[i];
        }
        was.clear();
        was.extend_from_slice(pose);
        body.write(limbs, skeleton, was, Xform::IDENTITY, 0.0);
        for (i, (goal, weight)) in hands.iter().enumerate() {
            for j in limbs.arms[i].map(usize::from) {
                pose[j] = pose[j].mix(was[j], *weight);
            }
            if let Some(palm) = goal.palm(joints) {
                close(
                    limbs,
                    skeleton,
                    pose,
                    i,
                    body.rest.palms[i],
                    palm.curl,
                    *weight,
                );
            }
        }
    }
}

/// Closes the fingers of hand `i` by `curl`; `palm` is where that looks, as the hand sees it.
fn close(
    limbs: &Limbs,
    skeleton: &Skeleton,
    pose: &mut [Xform],
    i: usize,
    palm: Vec3,
    curl: f32,
    weight: f32,
) {
    let hand = limbs.arms[i][2];
    let rest = skeleton.rest(hand);
    let way = (skeleton.rest(limbs.fingers[i]).translation - rest.translation).normalized();
    let axis = way.cross(rest.rotation.rotate(palm)).normalized();
    // the fingers, parents first: all that hangs on the hand, up to its last joints
    let first = usize::from(hand) + 1;
    let joints = skeleton.joints();
    for (j, joint) in joints.iter().enumerate().skip(first) {
        let mut up = joint.parent;
        while let Some(p) = up.filter(|&p| p > hand) {
            up = joints[usize::from(p)].parent;
        }
        if up != Some(hand) {
            continue;
        }
        let Some(next) = (j + 1..joints.len()).find(|&k| joints[k].parent == Some(j as u16)) else {
            // the last of its finger has nowhere to point; it turns on with the one before
            turn(pose, skeleton, j, axis, CLOSED[0] * curl, weight);
            continue;
        };
        let at = |j: usize| skeleton.rest(j as u16).translation;
        let along = (at(next) - at(j)).normalized().dot(way);
        let closed = CLOSED[usize::from(along < 0.75)];
        turn(pose, skeleton, j, axis, closed * curl, weight);
    }
}

/// Joint `j` as in the rest pose and turned about `axis` of that.
fn turn(pose: &mut [Xform], skeleton: &Skeleton, j: usize, axis: Vec3, by: f32, weight: f32) {
    let own = skeleton.rest(j as u16).rotation.inv_rotate(axis);
    let mut to = skeleton.joints()[j].rest;
    to.rotation = (to.rotation * Quat::from_axis_angle(own, by)).normalize();
    pose[j] = pose[j].mix(to, weight);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Joint;

    /// A body of sticks that looks along +z.
    fn body() -> (Skeleton, Limbs) {
        let at = [
            (None, [0.0, 0.95, 0.0]),
            (Some(0), [0.0, 0.3, 0.0]),
            (Some(1), [0.0, 0.2, 0.0]),
            (Some(2), [0.0, 0.1, 0.0]),
            (Some(1), [0.17, 0.15, 0.0]),
            (Some(4), [0.03, -0.27, -0.02]),
            (Some(5), [0.0, -0.25, 0.04]),
            (Some(1), [-0.17, 0.15, 0.0]),
            (Some(7), [-0.03, -0.27, -0.02]),
            (Some(8), [0.0, -0.25, 0.04]),
            (Some(0), [0.1, 0.0, 0.0]),
            (Some(10), [0.0, -0.44, 0.03]),
            (Some(11), [0.0, -0.43, -0.04]),
            (Some(0), [-0.1, 0.0, 0.0]),
            (Some(13), [0.0, -0.44, 0.03]),
            (Some(14), [0.0, -0.43, -0.04]),
            (Some(6), [0.0, -0.09, 0.02]),
            (Some(9), [0.0, -0.09, 0.02]),
            (Some(12), [0.0, -0.06, 0.13]),
            (Some(15), [0.0, -0.06, 0.13]),
        ];
        let joints = at.map(|(parent, [x, y, z])| Joint {
            parent,
            rest: Xform::at(Vec3::new(x, y, z)),
        });
        let limbs = Limbs {
            pelvis: 0,
            chest: 1,
            neck: 2,
            head: 3,
            arms: [[4, 5, 6], [7, 8, 9]],
            legs: [[10, 11, 12], [13, 14, 15]],
            fingers: [16, 17],
            toes: [18, 19],
        };
        (Skeleton::new(joints.to_vec()).unwrap(), limbs)
    }

    #[test]
    fn a_hand_gets_to_the_head_the_knee_and_the_floor_and_the_feet_stay() {
        let (skeleton, limbs) = body();
        let up = Vec3::new(0.0, 1.0, 0.0);
        let ahead = Vec3::new(0.0, 0.0, 1.0);
        let on = |joint, at, out| Goal::Body { joint, at, out };
        let goals = [
            ("head", on(3, Vec3::new(-0.05, 0.15, 0.05), up), false),
            ("knee", on(14, Vec3::new(0.0, 0.0, 0.06), ahead), true),
            (
                "floor",
                Goal::Thing {
                    at: Vec3::new(-0.15, 0.05, 0.35),
                    out: up,
                    fingers: ahead,
                    curl: 1.0,
                },
                true,
            ),
        ];
        let mut rest = Vec::new();
        skeleton.rest_pose(&mut rest);
        let mut joints = Vec::new();
        skeleton.placed(&rest, Xform::IDENTITY, &mut joints);
        let before = joints.clone();
        for (name, goal, stoops) in goals {
            let mut pose = rest.clone();
            let hands = [(Goal::Wrist(Vec3::default()), 0.0), (goal, 1.0)];
            Poser::default().reach(&limbs, &skeleton, &mut pose, hands);
            skeleton.placed(&pose, Xform::IDENTITY, &mut joints);
            let palm = goal.palm(&joints).unwrap();
            let (hand, fingers) = (joints[9].translation, joints[17].translation);
            let middle = hand + (fingers - hand) * 0.6;
            let off = (middle - palm.at - palm.out * THICK).length();
            assert!(off < 0.02, "{name}: {off} off");
            assert_eq!(joints[0].translation.y < 0.94, stoops, "{name}");
            for leg in [12, 15] {
                let moved = (joints[leg].translation - before[leg].translation).length();
                assert!(moved < 0.005, "{name}: a foot moved {moved}");
            }
        }
    }
}
