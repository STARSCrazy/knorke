//! Motions made for one skeleton on another.

use knorke_math::{Quat, Vec3, Vec3Ext};

use crate::{Clip, Key, Skeleton, Track, Xform};

/// Key frames a second of a retargeted clip.
const RATE: f32 = 30.0;

/// How the rest poses of a pair of joints are matched: one skeleton may rest with its arms
/// out, the other with them down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    /// Both stand alike already, though the joints may sit elsewhere: trunk, head and feet.
    Same,
    /// As the joint above it: the last joint of a finger.
    Parent,
    /// The limb points from the joint at this one (theirs, ours): arms and legs.
    Tip([u16; 2]),
    /// As [`Aim::Tip`], and turned about the limb so that the line between two more joints
    /// matches: a hand, by its first and last finger.
    Palm {
        /// What it points at (theirs, ours).
        tip: [u16; 2],
        /// The two ends of the line across (each theirs, ours).
        across: [[u16; 2]; 2],
    },
}

/// Two joints that do the same in two skeletons.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    /// The joint of the skeleton the clip was made for.
    pub from: u16,
    /// The joint of the skeleton that is to move.
    pub to: u16,
    /// How their rest poses are matched.
    pub aim: Aim,
}

/// The shortest turn from the direction `a` to `b`.
pub(crate) fn arc(a: Vec3, b: Vec3) -> Quat {
    let (a, b) = (a.normalized(), b.normalized());
    let axis = a.cross(b);
    // opposite: no shortest one, and no two rest poses differ that much
    Quat::from_xyzw(axis.x, axis.y, axis.z, 1.0 + a.dot(b)).normalize()
}

/// `clip`, made for `from`, for `to`: the first of `pairs` carries the body, the others only
/// turn, parents first. Joints of `to` without a pair keep their rest pose. Both skeletons
/// look the same way and have up along +y; `scale` is how much longer our legs are.
///
/// `feet` are pairs (theirs, ours) of joints near the sole. The body is raised or lowered so
/// that the lowest of ours is as far off the ground as theirs, though the legs are not alike.
///
/// This allocates; do it when loading.
///
/// # Panics
/// If `pairs` is empty or names a joint a skeleton does not have.
pub fn retarget(
    clip: &Clip,
    from: &Skeleton,
    to: &Skeleton,
    pairs: &[Pair],
    feet: &[[u16; 2]],
    scale: f32,
) -> Clip {
    let line = |[a, b]: [[u16; 2]; 2]| {
        [
            from.rest(b[0]).translation - from.rest(a[0]).translation,
            to.rest(b[1]).translation - to.rest(a[1]).translation,
        ]
    };
    // per pair the turn from our rest pose to theirs, and per joint of ours its pair
    let mut turns: Vec<Quat> = Vec::with_capacity(pairs.len());
    let mut pair_of = vec![None; to.joints().len()];
    for (i, p) in pairs.iter().enumerate() {
        let here = [p.from, p.to];
        turns.push(match p.aim {
            Aim::Same => Quat::IDENTITY,
            Aim::Parent => {
                let mut above = to.joints()[usize::from(p.to)].parent;
                while let Some(j) = above.filter(|&j| pair_of[usize::from(j)].is_none()) {
                    above = to.joints()[usize::from(j)].parent;
                }
                above
                    .and_then(|j| pair_of[usize::from(j)])
                    .map_or(Quat::IDENTITY, |i: usize| turns[i])
            }
            Aim::Tip(tip) => {
                let [theirs, ours] = line([here, tip]);
                arc(ours, theirs)
            }
            Aim::Palm { tip, across } => {
                let [theirs, ours] = line([here, tip]);
                let point = arc(ours, theirs);
                let axis = theirs.normalized();
                let flat = |v: Vec3| v - axis * v.dot(axis);
                let [side, ours] = line(across);
                arc(flat(point.rotate(ours)), flat(side)) * point
            }
        });
        pair_of[usize::from(p.to)] = Some(i);
    }
    let carrier = pairs[0];
    let mut tracks: Vec<Track> = pairs
        .iter()
        .map(|p| Track {
            joint: p.to,
            keys: Vec::new(),
        })
        .collect();
    let (mut theirs, mut ours, mut local) = (Vec::new(), Vec::new(), Vec::new());
    let count = (clip.duration * RATE).ceil() as u32;
    for k in 0..=count {
        let time = clip.duration * k as f32 / count.max(1) as f32;
        from.rest_pose(&mut theirs);
        clip.sample(time, &mut theirs);
        from.to_model(&mut theirs);
        to.rest_pose(&mut local);
        ours.clear();
        for (i, joint) in to.joints().iter().enumerate() {
            let parent = joint
                .parent
                .map_or(Xform::IDENTITY, |p| ours[usize::from(p)]);
            if let Some(pair) = pair_of[i] {
                let p = pairs[pair];
                let (now, rest) = (theirs[usize::from(p.from)], from.rest(p.from));
                let turned = now.rotation * rest.rotation.conjugate();
                let world = turned * turns[pair] * to.rest(p.to).rotation;
                local[i].rotation = (parent.rotation.conjugate() * world).normalize();
                if p.to == carrier.to {
                    let moved = (now.translation - rest.translation) * scale;
                    let at = to.rest(p.to).translation + moved;
                    local[i].translation = parent.inverse().apply(at);
                }
            }
            ours.push(parent.then(local[i]));
        }
        // how far the lowest foot is above where it stands at rest
        let lift = |pose: &[Xform], skeleton: &Skeleton, side: usize| {
            feet.iter()
                .map(|f| {
                    pose[usize::from(f[side])].translation.y - skeleton.rest(f[side]).translation.y
                })
                .reduce(knorke_math::det::min)
                .unwrap_or(0.0)
        };
        let up = lift(&theirs, from, 0) * scale - lift(&ours, to, 1);
        let i = usize::from(carrier.to);
        let above = to.joints()[i].parent;
        let turn = above.map_or(Quat::IDENTITY, |p| ours[usize::from(p)].rotation);
        local[i].translation += turn.inv_rotate(Vec3::new(0.0, up, 0.0));
        for t in &mut tracks {
            t.keys.push(Key {
                time,
                xform: local[usize::from(t.joint)],
            });
        }
    }
    Clip { tracks, ..*clip }
}

/// How fast a figure goes that walks or runs on the spot in `clip`: how fast the lowest of
/// `feet` slides back, in units a second. A host plays the clip faster or slower by this, so
/// that the feet stay where they step. 0 without feet or without length.
pub fn pace(clip: &Clip, skeleton: &Skeleton, feet: &[u16]) -> f32 {
    let count = (clip.duration * RATE * 2.0).ceil() as u32;
    let mut pose = Vec::new();
    let mut before: Vec<Vec3> = Vec::new();
    let (mut way, mut steps) = (0.0, 0);
    for k in 0..=count {
        skeleton.rest_pose(&mut pose);
        // not the very end: a looped clip starts over there
        clip.sample(
            clip.duration * 0.9999 * k as f32 / count.max(1) as f32,
            &mut pose,
        );
        skeleton.to_model(&mut pose);
        let now: Vec<Vec3> = feet
            .iter()
            .map(|&f| pose[usize::from(f)].translation)
            .collect();
        let high = |i: usize| now[i].y - skeleton.rest(feet[i]).translation.y;
        let lowest = (0..now.len()).min_by(|&a, &b| high(a).total_cmp(&high(b)));
        if let (Some(i), false) = (lowest, before.is_empty()) {
            let step = now[i] - before[i];
            way += Vec3::new(step.x, 0.0, step.z).length();
            steps += 1;
        }
        before = now;
    }
    if steps == 0 || clip.duration <= 0.0 {
        0.0
    } else {
        way / clip.duration
    }
}
