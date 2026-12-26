//! Hands that go somewhere: to a place on the own body, around a thing, down to the floor. The
//! trunk bends and the knees give as far as the arms need it.

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use super::stance::between;
use super::{ELBOWS, FINGERS, HANDS, Poser, SHOULDERS, Tumble, across};
use crate::polish::stem;
use crate::swing::arc;
use crate::{Limbs, Skeleton, Xform};

/// Where a hand goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// The wrist to this place of the figure's own (see [`Stance`](super::Stance)), if the arm is
    /// long enough. The hand goes on from the forearm, and all but the arm stays.
    Wrist(Vec3),
    /// The hand on the body: a place of a joint's own, and the way out of the body there.
    Body {
        /// The joint that carries the place.
        joint: u16,
        /// The place, as the joint sees it.
        at: Vec3,
        /// The way out, one unit long, as the joint sees it.
        out: Vec3,
        /// What of the hand lies there.
        with: Touch,
    },
    /// The palm on the body between two places, as it slides from one to the other.
    Between {
        /// The joint that carries the one place, that, and the way out of the body there, as the
        /// joint sees them.
        from: (u16, Vec3, Vec3),
        /// The same of the other.
        to: (u16, Vec3, Vec3),
        /// How far it is from the one to the other, 0 to 1.
        part: f32,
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
        /// It squats for it with its back rather upright, as for a load, and does not bend over.
        squats: bool,
    },
}

/// What of a hand lies on the body. Directions are as the joint sees them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    /// The palm, the fingers on along the arm.
    Palm,
    /// The palm with the fingers this way and the elbow far out.
    Akimbo(Vec3),
    /// Only the tip of the index finger, which points this way.
    Tip(Vec3),
    /// Only the pad of the index finger, which lies on at a slant and points on along the arm.
    Pad,
    /// The palm, from over the shoulder with the elbow up, the hand this way. At the place its
    /// fingers hook into those of the other hand; the head turns away.
    Over(Vec3),
    /// The back of the hand, from below with the elbow down, else the same.
    Under(Vec3),
}

/// How far a whole bend takes the hips down and back, for legs one unit long. That comes later
/// than the lean.
const SINKS: [f32; 2] = [0.64, 0.2];
/// How far it leans the hips, the spine on top of that, and the neck back up, in radians.
const LEANS: [f32; 3] = [0.9, 0.85, -0.6];
/// How much of the lean and of the way down is left in a squat.
const SQUATS: [f32; 2] = [0.5, 1.2];
/// How far the shoulders turn, in radians, to bring down that of a hand that goes to the body alone.
/// More pulls a cape off the back, and from 0.25 on a knee jerks.
const TURNS: f32 = 0.15;
/// How much of the lean an arm that has nothing to do leaves out: it hangs.
const HANGS: f32 = 0.85;
/// How much of an arm is used before the trunk helps.
const STRETCH: f32 = 0.96;
/// From the bones of a hand to its palm.
const THICK: f32 = 0.022;
/// From the end of the bones of a finger to its pad.
const PAD: f32 = 0.006;
/// How far the back bulges under a hand when the shoulder blades move.
const BULGES: f32 = 0.02;
/// When the fingers of two hands hook into each other: how far straight ones would go past that
/// place, how far the hand from above is behind the other, both for fingers one unit long, and how
/// far they close.
const HOOKS: [f32; 2] = [1.05, 0.93];
const HOOKED: f32 = 0.5;
/// Where upper arm and forearm point with the hand beside the head, and with it behind the back but
/// off that: out, up, ahead.
const BESIDE: [[f32; 3]; 2] = [[1.0, 0.35, 0.15], [0.1, 1.0, 0.1]];
const BEHIND: [[f32; 3]; 2] = [[0.45, -1.0, -0.65], [-0.7, 0.1, -0.35]];
/// How steeply it stands on the skin at least and at most: the share of its way that goes into it.
const STEEP: [f32; 2] = [0.4, 0.8];
/// From the shoulder to where the elbow is about when a finger strokes the belly, and the face: out,
/// up, ahead.
const ELBOW: [[f32; 3]; 2] = [[0.12, -0.25, 0.0], [0.15, -0.05, 0.3]];
/// How far each joint of a finger turns in a fist, in radians, and one of the thumb.
const CLOSED: [f32; 2] = [1.35, 0.6];
/// How far the shoulder goes up per radian an upper arm is raised, from which angle on, and at
/// most.
const SHRUGS: [f32; 3] = [0.25, 0.6, 0.45];
/// How far it goes ahead with an arm that points ahead, across the body and back, and at most.
const FOLLOWS: [f32; 4] = [0.22, 0.3, 0.3, 0.4];
/// How far neck and head each turn away from an arm that is raised beside them, and tilt, in
/// radians.
const AWAY: [f32; 2] = [0.3, 0.06];
/// How often the way of a finger tip is put right.
const AIMS: usize = 4;

/// How the tip of a finger touches: the index finger, and the middle one from over the shoulder or
/// from below.
#[derive(Clone, Copy, PartialEq)]
enum Tip {
    Points,
    Lies,
    Over,
    Under,
}

/// Where a palm lies, in the figure's own space.
struct Palm {
    at: Vec3,
    out: Vec3,
    fingers: Option<Vec3>,
    curl: f32,
    tip: Option<Tip>,
    /// Which way the elbow points, more than it would.
    elbow: Vec3,
}

impl Goal {
    fn palm(&self, joints: &[Xform]) -> Option<Palm> {
        match *self {
            Self::Wrist(_) => None,
            Self::Body {
                joint,
                at,
                out,
                with,
            } => {
                let on = joints[usize::from(joint)];
                let out = on.rotation.rotate(out);
                let palm = Palm {
                    at: on.apply(at),
                    out,
                    fingers: None,
                    curl: 0.12,
                    tip: None,
                    elbow: Vec3::default(),
                };
                Some(match with {
                    Touch::Palm => palm,
                    Touch::Akimbo(way) => Palm {
                        fingers: Some(on.rotation.rotate(way)),
                        elbow: out * 2.0 + Vec3::new(0.0, 0.6, -0.8),
                        ..palm
                    },
                    Touch::Tip(way) => Palm {
                        fingers: Some(on.rotation.rotate(way)),
                        curl: 0.9,
                        tip: Some(Tip::Points),
                        ..palm
                    },
                    Touch::Over(way) => Palm {
                        at: palm.at + out * BULGES,
                        fingers: Some(on.rotation.rotate(way)),
                        curl: HOOKED,
                        tip: Some(Tip::Over),
                        ..palm
                    },
                    Touch::Under(way) => Palm {
                        at: palm.at + out * BULGES,
                        fingers: Some(on.rotation.rotate(way)),
                        curl: HOOKED,
                        tip: Some(Tip::Under),
                        ..palm
                    },
                    Touch::Pad => Palm {
                        at: palm.at + out * PAD,
                        curl: 0.6,
                        tip: Some(Tip::Lies),
                        ..palm
                    },
                })
            }
            Self::Between { from, to, part } => {
                let [a, b] = [from, to].map(|(joint, at, out)| {
                    let on = joints[usize::from(joint)];
                    (on.apply(at), on.rotation.rotate(out))
                });
                Some(Palm {
                    at: a.0 + (b.0 - a.0) * part,
                    out: (a.1 + (b.1 - a.1) * part).normalized(),
                    fingers: None,
                    curl: 0.12,
                    tip: None,
                    elbow: Vec3::default(),
                })
            }
            Self::Thing {
                at,
                out,
                fingers,
                curl,
                ..
            } => Some(Palm {
                at,
                out,
                fingers: Some(fingers),
                curl,
                tip: None,
                elbow: Vec3::default(),
            }),
        }
    }
}

impl Palm {
    /// Whether its fingers hook into those of the other hand.
    fn hooks(&self) -> bool {
        matches!(self.tip, Some(Tip::Over | Tip::Under))
    }

    /// Where straight fingers end for those that hook at its place, `finger` long.
    fn hooked(mut self, finger: f32) -> Self {
        if let Some(way) = self.fingers.filter(|_| self.hooks()) {
            let behind = f32::from(u8::from(self.tip == Some(Tip::Over)));
            self.at += (way * HOOKS[0] + self.out * (HOOKS[1] * behind)) * finger;
        }
        self
    }

    /// Where the wrist of arm `i` goes, and where the fingers point; `hand` is how far the
    /// middle of the fingers is from it.
    fn wrist(&self, shoulder: Vec3, i: usize, hand: f32) -> [Vec3; 2] {
        let side = if i == 0 { 1.0 } else { -1.0 };
        let fingers = self.fingers.unwrap_or_else(|| {
            if self.tip == Some(Tip::Lies) {
                // from about where the elbow is: down at the side, or up before the body
                let way = self.at - shoulder;
                let high = (way.y / 0.3 + 1.0).clamp(0.0, 1.0);
                let [low, up] = ELBOW.map(|[x, y, z]| Vec3::new(x * side, y, z));
                let way = (way - low - (up - low) * high).normalized();
                let most = STEEP[0] + (STEEP[1] - STEEP[0]) * ((way.y + 1.0) * 2.0).clamp(0.0, 1.0);
                let steep = (-way.dot(self.out)).clamp(STEEP[0], most);
                let on = across(way, self.out).normalized();
                return on * (1.0 - steep * steep).sqrt() - self.out * steep;
            }
            // on along the arm, and to the middle of the body where that goes into it
            let inward = Vec3::new(-0.45 * side, 0.0, 0.0);
            across((self.at - shoulder).normalized() + inward, self.out).normalized()
        });
        if self.tip.is_some() {
            return [self.at - fingers * (1.6 * hand), fingers];
        }
        [self.at + self.out * THICK - fingers * (0.6 * hand), fingers]
    }
}

/// Bends the trunk ahead by the share `leans` of `much`, 0 to 1, and takes the hips down by the
/// share `deep` and back by the share `back` of that; the feet stay. `turns` is how far the shoulders turn down to the left, or to the right
/// below 0. `joints` are those of `pose` after that.
fn stoop(
    limbs: &Limbs,
    skeleton: &Skeleton,
    pose: &mut [Xform],
    joints: &mut Vec<Xform>,
    much: f32,
    [leans, deep, back, turns]: [f32; 4],
) {
    skeleton.placed(pose, Xform::IDENTITY, joints);
    if much <= 0.0 {
        return;
    }
    let ankles = [0, 1].map(|i| joints[usize::from(limbs.legs[i][2])]);
    let toes = limbs.toes.map(|j| joints[usize::from(j)].translation);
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
    let ahead = Vec3::new(0.0, 0.0, 1.0);
    for ((j, lean), turn) in [pelvis, spine, usize::from(limbs.neck)]
        .into_iter()
        .zip(LEANS)
        .zip([0.0, -1.0, 0.6])
    {
        let turn = Quat::from_axis_angle(ahead, turn * turns * much)
            * Quat::from_axis_angle(left, lean * leans * much);
        let (parent, own) = (
            above(j).map_or(Quat::IDENTITY, |p| joints[p].rotation),
            joints[j],
        );
        // the turns of those below add up by themselves
        pose[j].rotation = (parent.conjugate() * (turn * own.rotation)).normalize();
        if j == pelvis {
            let by = Vec3::new(0.0, -SINKS[0] * deep, -SINKS[1] * back) * (long * much * much);
            pose[j].translation += parent.inv_rotate(by);
        }
    }
    skeleton.placed(pose, Xform::IDENTITY, joints);
    for ((leg, ankle), toes) in limbs.legs.iter().zip(ankles).zip(toes) {
        // the lower, the more the knee goes over the foot: where that of a straight leg is does not
        // say much
        let foot = toes - ankle.translation;
        let foot = Vec3::new(foot.x, 0.0, foot.z).normalized();
        let ahead = Vec3::new(0.0, 0.0, 0.05) + foot * (0.4 * much);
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

/// Lets the shoulder of arm `i` go along with its upper arm, which points along `way`.
fn shrug(
    limbs: &Limbs,
    skeleton: &Skeleton,
    pose: &mut [Xform],
    joints: &[Xform],
    (i, way, weight): (usize, Vec3, f32),
) {
    let above = skeleton.joints()[usize::from(limbs.arms[i][0])].parent;
    let Some(j) = above.filter(|&j| j != limbs.chest) else {
        return;
    };
    let chest =
        joints[usize::from(limbs.chest)].rotation * skeleton.rest(limbs.chest).rotation.conjugate();
    let side = if i == 0 { 1.0 } else { -1.0 };
    let way = chest.inv_rotate(way);
    let raised = det::atan2(Vec3::new(way.x, 0.0, way.z).length(), -way.y);
    let up = (SHRUGS[0] * (raised - SHRUGS[1])).clamp(0.0, SHRUGS[2]);
    let [ahead, over, back, most] = FOLLOWS;
    let ahead = way.z * if way.z > 0.0 { ahead } else { back };
    let ahead = (ahead + over * det::max(-way.x * side, 0.0)).clamp(-most, most);
    let turn = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), up * side * weight)
        * Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), -ahead * side * weight);
    let own = joints[usize::from(j)].rotation;
    let parent = skeleton.joints()[usize::from(j)].parent;
    let parent = parent.map_or(Quat::IDENTITY, |p| joints[usize::from(p)].rotation);
    pose[usize::from(j)].rotation =
        (parent.conjugate() * chest * turn * chest.conjugate() * own).normalize();
}

impl Poser {
    /// Leans the trunk back by `back` radians, against a load before it.
    pub fn lean(&mut self, limbs: &Limbs, skeleton: &Skeleton, pose: &mut [Xform], back: f32) {
        let above = |j: usize| skeleton.joints()[j].parent.map(usize::from);
        let mut spine = usize::from(limbs.chest);
        while let Some(p) = above(spine).filter(|&p| p != usize::from(limbs.pelvis)) {
            spine = p;
        }
        let left = Vec3::new(1.0, 0.0, 0.0);
        for (j, by) in [(spine, -back), (usize::from(limbs.neck), 0.8 * back)] {
            skeleton.placed(pose, Xform::IDENTITY, &mut self.joints);
            let parent = above(j).map_or(Quat::IDENTITY, |p| self.joints[p].rotation);
            let turn = Quat::from_axis_angle(left, by) * self.joints[j].rotation;
            pose[j].rotation = (parent.conjugate() * turn).normalize();
        }
    }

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
        let Self {
            body,
            was,
            joints,
            tips,
        } = self;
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
        let onto = |goal: &Goal| matches!(goal, Goal::Body { .. } | Goal::Between { .. });
        let all = hands
            .iter()
            .all(|(goal, weight)| *weight <= 0.0 || onto(goal));
        let squats = |goal: &Goal| matches!(goal, Goal::Thing { squats: true, .. });
        let squats = hands
            .iter()
            .any(|(goal, weight)| *weight > 0.0 && squats(goal));
        // what is above the hips comes along when it bends
        skeleton.placed(pose, Xform::IDENTITY, joints);
        let hips = joints[usize::from(limbs.pelvis)].translation.y;
        let above = hands.map(|(goal, _)| {
            matches!(goal, Goal::Body { .. }) && goal.palm(joints).is_some_and(|p| p.at.y > hips)
        });
        // the shoulder of a hand that goes down alone turns down to it
        let down = [0, 1].map(|i| if above[i] { 0.0 } else { hands[i].1 });
        let turns = TURNS * (down[0] - down[1]) * f32::from(u8::from(all));
        // from 1 on it is the knees that give more, and the back comes up again: the head stays
        // above the hips
        let share = |bend: f32| match (all, squats) {
            (true, _) => {
                let deep = det::max(bend - 1.0, 0.0);
                let [low, back] = [0.3 + 0.8 * deep, 1.0 + 0.1 * deep];
                [0.9 - 0.25 * deep, low, back, turns]
            }
            (_, true) => [SQUATS[0], SQUATS[1], SQUATS[1], 0.0],
            _ => [1.0, 1.0, 1.0, 0.0],
        };
        let most = if all { 2.0 } else { 1.0 };
        let mut much = 0.0;
        for (i, (goal, weight)) in hands.iter().enumerate() {
            let mut far = |bend: f32| {
                pose.copy_from_slice(was);
                let much = det::min(bend, 1.0);
                stoop(limbs, skeleton, pose, joints, much, share(bend));
                let shoulder = joints[usize::from(limbs.arms[i][0])].translation;
                goal.palm(joints).is_some_and(|palm| {
                    let [wrist, _] = palm.wrist(shoulder, i, palms[i]);
                    (wrist - shoulder).length() > STRETCH * (arms[i][0] + arms[i][1])
                })
            };
            if *weight <= 0.0 || above[i] || !far(0.0) {
                continue;
            }
            let (mut low, mut high) = (0.0, most);
            for _ in 0..10 {
                let middle = 0.5 * (low + high);
                *(if far(middle) { &mut low } else { &mut high }) = middle;
            }
            much = det::max(much, high * weight);
        }
        pose.copy_from_slice(was);
        if much > 0.0 {
            let share = share(much);
            stoop(limbs, skeleton, pose, joints, det::min(much, 1.0), share);
        } else {
            skeleton.placed(pose, Xform::IDENTITY, joints);
        }

        // hands that hook are laid by their straight fingers
        for (i, (goal, weight)) in hands.iter().enumerate() {
            if goal.palm(joints).is_some_and(|p| p.hooks()) {
                let palm = body.rest.palms[i];
                close(limbs, skeleton, pose, (i, None), palm, (0.0, true), *weight);
            }
        }
        let tipped = |goal: &Goal| goal.palm(joints).is_some_and(|p| p.tip.is_some());
        let mut off = [Vec3::default(); 2];
        let rounds = if hands.iter().any(|(goal, _)| tipped(goal)) {
            AIMS
        } else {
            1
        };
        let fingers = [0, 1].map(|i| {
            let from = skeleton.rest(limbs.fingers[i]).translation;
            (tip(limbs, skeleton, i, Some(Tip::Over)) - from).length()
        });
        // once more before that, for the way of the arms the shoulders follow
        for round in 0..=rounds {
            body.stand(limbs, skeleton, pose, Xform::IDENTITY);
            body.points = body.clip[1];
            body.palms = [(0.0, Vec3::new(0.0, 1.0, 0.0)); 2];
            for (i, (goal, weight)) in hands.iter().enumerate() {
                let p = &mut body.points;
                let (shoulder, side) = (p[SHOULDERS[i]], if i == 0 { 1.0 } else { -1.0 });
                let mut out = Vec3::new(0.5 * side, -1.0, 0.0);
                let palm = goal.palm(joints).map(|p| p.hooked(fingers[i]));
                let (wrist, fingers) = match (goal, &palm) {
                    (Goal::Wrist(at), _) => (*at, None),
                    (_, Some(palm)) => {
                        let [wrist, fingers] = palm.wrist(shoulder, i, palms[i]);
                        // over the shoulder the elbow goes ahead and out
                        let high = ((wrist.y - shoulder.y) / 0.3 + 0.5).clamp(0.0, 1.0);
                        // and before the trunk if the hand goes across that
                        let over = ((shoulder.x - wrist.x) * side / 0.2).clamp(0.0, 1.0);
                        out += Vec3::new(0.6 * side, 0.3, 0.7) * high + palm.elbow;
                        if onto(goal) && palm.out.z > 0.0 {
                            out += Vec3::new(0.6 * side, 0.2, 1.4) * over;
                        }
                        // behind the back it goes up from the one hand and down from the other, and out
                        if palm.hooks() {
                            let away = if fingers.y < 0.0 { 2.0 } else { -2.0 };
                            out = Vec3::new(0.2 * side, away, 0.0);
                        }
                        let faces = match palm.tip {
                            Some(Tip::Points) => Vec3::new(0.5 * side, 0.7, 0.3),
                            Some(Tip::Under) => palm.out * -1.0,
                            _ => palm.out,
                        };
                        body.palms[i] = (1.0, faces);
                        (wrist + off[i], Some(fingers))
                    }
                    (_, None) => continue,
                };
                [p[ELBOWS[i]], p[HANDS[i]]] = between(shoulder, wrist, arms[i], out);
                let on = fingers.unwrap_or_else(|| (p[HANDS[i]] - p[ELBOWS[i]]).normalized());
                p[FINGERS[i]] = p[HANDS[i]] + on * palms[i];
                if round == 0 && *weight > 0.0 {
                    let way = (p[ELBOWS[i]] - shoulder).normalized();
                    shrug(limbs, skeleton, pose, joints, (i, way, *weight));
                }
            }
            if round == 0 {
                skeleton.placed(pose, Xform::IDENTITY, joints);
                continue;
            }
            was.clear();
            was.extend_from_slice(pose);
            body.write(limbs, skeleton, was, Xform::IDENTITY, 0.0);
            if round < rounds {
                skeleton.placed(was, Xform::IDENTITY, tips);
                for (i, (goal, _)) in hands.iter().enumerate() {
                    // it may be on the other arm, which moves as well
                    if let Some(palm) = goal.palm(tips).filter(|p| p.tip.is_some()) {
                        let palm = palm.hooked(fingers[i]);
                        let hand = limbs.arms[i][2];
                        let tip = skeleton
                            .rest(hand)
                            .inverse()
                            .apply(tip(limbs, skeleton, i, palm.tip));
                        off[i] += palm.at - tips[usize::from(hand)].apply(tip);
                    }
                }
            }
        }
        // hands that hook go by way of there: not up behind the back, not through it
        let hooks = |goal: &Goal| goal.palm(joints).is_some_and(|p| p.hooks());
        if hands.iter().any(|(goal, w)| *w < 1.0 && hooks(goal)) {
            body.stand(limbs, skeleton, pose, Xform::IDENTITY);
            body.points = body.clip[1];
            for (i, side) in [1.0, -1.0].into_iter().enumerate() {
                let p = &mut body.points;
                let tip = hands[i].0.palm(joints).and_then(|p| p.tip);
                let (way, faces) = match tip {
                    Some(Tip::Under) => (BEHIND, 1.0),
                    _ => (BESIDE, -1.0),
                };
                let [out, up] = way.map(|[x, y, z]| Vec3::new(x * side, y, z).normalized());
                p[ELBOWS[i]] = p[SHOULDERS[i]] + out * arms[i][0];
                p[HANDS[i]] = p[ELBOWS[i]] + up * arms[i][1];
                p[FINGERS[i]] = p[HANDS[i]] + up * palms[i];
                body.palms[i] = (1.0, Vec3::new(0.0, 0.0, faces));
            }
            tips.clear();
            tips.extend_from_slice(pose);
            body.write(limbs, skeleton, tips, Xform::IDENTITY, 0.0);
        }
        for (i, (goal, weight)) in hands.iter().enumerate() {
            let hooks = hooks(goal);
            for j in limbs.arms[i].map(usize::from) {
                pose[j] = if hooks && *weight < 1.0 {
                    let [up, on] = [*weight, *weight - 0.4].map(|w| {
                        let w = (w / 0.6).clamp(0.0, 1.0);
                        w * w * (3.0 - 2.0 * w)
                    });
                    pose[j].mix(tips[j], up).mix(was[j], on)
                } else {
                    pose[j].mix(was[j], *weight)
                };
            }
            if let Some(palm) = goal.palm(joints) {
                if palm.tip == Some(Tip::Over) {
                    let side = if i == 0 { 1.0 } else { -1.0 };
                    make_room(limbs, skeleton, pose, joints, side * *weight);
                }
                let points = (palm.tip)
                    .filter(|t| matches!(t, Tip::Points | Tip::Lies))
                    .and_then(|_| index(limbs, skeleton, i));
                close(
                    limbs,
                    skeleton,
                    pose,
                    (i, points),
                    body.rest.palms[i],
                    (palm.curl, palm.hooks()),
                    *weight,
                );
            }
        }
    }
}

/// Turns the head away from a raised arm, that of the left for `much` above 0.
fn make_room(limbs: &Limbs, skeleton: &Skeleton, pose: &mut [Xform], joints: &[Xform], much: f32) {
    let [yaw, tilt] = AWAY.map(|by| by * much);
    let turn = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), tilt)
        * Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), -yaw);
    for j in [limbs.neck, limbs.head].map(usize::from) {
        let parent = skeleton.joints()[j].parent;
        let parent = parent.map_or(Quat::IDENTITY, |p| joints[usize::from(p)].rotation);
        // as the parent sees it: that of the neck carries on to the head
        let turn = parent.conjugate() * turn * parent;
        pose[j].rotation = (turn * pose[j].rotation).normalize();
    }
}

/// The joint above `j` that hangs right on `hand`.
fn finger(skeleton: &Skeleton, hand: u16, j: usize) -> Option<usize> {
    let mut j = j;
    loop {
        match skeleton.joints()[j].parent {
            Some(up) if up == hand => return Some(j),
            Some(up) if up > hand => j = usize::from(up),
            _ => return None,
        }
    }
}

/// The last joint of the index finger of hand `i`: of all but the thumb the one next to that.
fn index(limbs: &Limbs, skeleton: &Skeleton, i: usize) -> Option<usize> {
    let hand = limbs.arms[i][2];
    let joints = skeleton.joints();
    let at = |j: usize| skeleton.rest(j as u16).translation;
    let from = at(usize::from(hand));
    let way = (at(usize::from(limbs.fingers[i])) - from).normalized();
    let ends = || {
        (usize::from(hand) + 1..joints.len()).filter(|&j| {
            finger(skeleton, hand, j).is_some()
                && !joints.iter().any(|k| k.parent == Some(j as u16))
        })
    };
    let along = |j: usize| (at(j) - from).dot(way);
    let thumb = ends().min_by(|&a, &b| along(a).total_cmp(&along(b)))?;
    let far = |j: usize| (at(j) - at(thumb)).length();
    (ends().filter(|&j| j != thumb)).min_by(|&a, &b| far(a).total_cmp(&far(b)))
}

/// Where the tip of the finger is in the rest pose that touches as `with`.
fn tip(limbs: &Limbs, skeleton: &Skeleton, i: usize, with: Option<Tip>) -> Vec3 {
    let at = |j: u16| skeleton.rest(j).translation;
    let last = if matches!(with, Some(Tip::Over | Tip::Under)) {
        let below = |&j: &u16| {
            let next = skeleton.joints().iter().position(|k| k.parent == Some(j));
            next.map(|k| k as u16)
        };
        let chain = std::iter::successors(Some(limbs.fingers[i]), below);
        chain.last().unwrap_or(limbs.fingers[i])
    } else {
        index(limbs, skeleton, i).map_or(limbs.fingers[i], |j| j as u16)
    };
    let before = skeleton.joints()[usize::from(last)].parent.unwrap_or(last);
    at(last) + (at(last) - at(before)) * 0.8
}

/// Closes the fingers of hand `i` by `curl`, all but the one that ends in `points`; `palm` is where that looks, as the hand sees it. Those
/// that hook are side by side.
fn close(
    limbs: &Limbs,
    skeleton: &Skeleton,
    pose: &mut [Xform],
    (i, points): (usize, Option<usize>),
    palm: Vec3,
    (curl, hooks): (f32, bool),
    weight: f32,
) {
    let hand = limbs.arms[i][2];
    let rest = skeleton.rest(hand);
    let way = (skeleton.rest(limbs.fingers[i]).translation - rest.translation).normalized();
    let axis = way.cross(rest.rotation.rotate(palm)).normalized();
    // the fingers, parents first: all that hangs on the hand, up to its last joints
    let first = usize::from(hand) + 1;
    let joints = skeleton.joints();
    let points = points.and_then(|j| finger(skeleton, hand, j));
    for j in first..joints.len() {
        let Some(own) = finger(skeleton, hand, j) else {
            continue;
        };
        let curl = if Some(own) == points { 0.0 } else { curl };
        let Some(next) = (j + 1..joints.len()).find(|&k| joints[k].parent == Some(j as u16)) else {
            // the last of its finger has nowhere to point; it turns on with the one before
            turn(pose, skeleton, j, axis, CLOSED[0] * curl, weight);
            continue;
        };
        let at = |j: usize| skeleton.rest(j as u16).translation;
        let along = (at(next) - at(j)).normalized().dot(way);
        let closed = CLOSED[usize::from(along < 0.75)];
        turn(pose, skeleton, j, axis, closed * curl, weight);
        if hooks && joints[j].parent == Some(hand) && along >= 0.75 {
            let rest = skeleton.rest(j as u16).rotation;
            let beside = arc((at(next) - at(j)).normalized(), way);
            let own = rest.conjugate() * beside * rest;
            let mut to = pose[j];
            to.rotation = (to.rotation * own).normalize();
            pose[j] = pose[j].mix(to, weight);
        }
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
        let on = |joint, at, out| Goal::Body {
            joint,
            at,
            out,
            with: Touch::Palm,
        };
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
                    squats: false,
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
