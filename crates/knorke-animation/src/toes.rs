//! Toes that give way to what is below them.
//!
//! For the picture only, like [`Swing`](crate::Swing).

use knorke_math::{Quat, Vec3, det};

use crate::{Around, Limbs, Skeleton, Xform};

/// How far toes bend against the foot, up and down, in radians.
const BENDS: [f32; 2] = [1.2, 0.6];
/// How long they are, as a share of the way from the ankle to the ball.
const LONG: f32 = 0.5;

/// Bends the toes of `pose` (relative to the parents) out of the floor and the blocks `around` a
/// figure at `place`: on tiptoe they stay flat below the ball. `joints` is room to work in.
/// Returns the soles, left before right: below the ankle and below the ball, the latter as the
/// toes were, or a foot would seem to move with them.
///
/// # Panics
/// If `pose` has not one entry per joint, or `limbs` names one that is not there.
pub fn give_toes(
    limbs: &Limbs,
    skeleton: &Skeleton,
    pose: &mut [Xform],
    place: Xform,
    around: &Around<'_>,
    joints: &mut Vec<Xform>,
) -> [[Vec3; 2]; 2] {
    skeleton.placed(pose, place, joints);
    let soles = [0, 1].map(|i| {
        [limbs.legs[i][2], limbs.toes[i]].map(|joint| {
            let rest = skeleton.rest(joint);
            let down = Vec3::new(0.0, -rest.translation.y, 0.0);
            joints[usize::from(joint)].apply(rest.rotation.inv_rotate(down))
        })
    });
    for (toes, [_, _, foot]) in limbs.toes.into_iter().zip(limbs.legs) {
        let rest = skeleton.rest(toes);
        let long = LONG * (rest.translation - skeleton.rest(foot).translation).length();
        let round = det::max(rest.translation.y, 0.005);
        let at = joints[usize::from(toes)];
        let turn = at.rotation * rest.rotation.conjugate();
        let ahead = turn.rotate(Vec3::new(0.0, 0.0, 1.0));
        let up = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        let tip = at.translation + ahead * long;
        let tops = around.blocks.iter().filter_map(|b| b.out(tip, round));
        let tops = tops
            .filter(|(n, _)| n.y > 0.7)
            .map(|(n, deep)| tip.y + n.y * deep);
        let least = tops.fold(around.floor + round, det::max);
        // tipped over its toes a foot has them bent up, lying on its instep down
        let sense = if up.y < 0.0 { -1.0 } else { 1.0 };
        let high = (least - at.translation.y) / long;
        if ahead.y >= high {
            continue;
        }
        let up = up.y * sense;
        let whole = det::max((ahead.y * ahead.y + up * up).sqrt(), 1e-4);
        let sin = (high / whole).clamp(-1.0, 1.0);
        let by = det::atan2(sin, (1.0 - sin * sin).sqrt()) - det::atan2(ahead.y, up);
        let most = BENDS[usize::from(sense < 0.0)];
        let by = det::min(by, most) * sense * det::min(5.0 * up, 1.0);
        curl(skeleton, pose, toes, by);
    }
    soles
}

/// Bends the toes at that joint up by an angle in radians.
pub(crate) fn curl(skeleton: &Skeleton, pose: &mut [Xform], toes: u16, up: f32) {
    let rest = skeleton.rest(toes).rotation;
    let turn = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -up);
    let own = &mut pose[usize::from(toes)].rotation;
    *own = (*own * (rest.conjugate() * turn * rest)).normalize();
}
