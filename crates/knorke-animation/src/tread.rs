//! Feet that stand on what is there: stones, steps, slopes.
//!
//! Clips are made for a level floor. [`Tread`] takes each foot up or down to the ground below it
//! and turns the sole to it, brings the hips along so that both legs reach, bends the knees and
//! leans the trunk into a slope. On a level floor it changes nothing.
//!
//! For the picture only, like [`Swing`](crate::Swing).

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use crate::polish::bend;
use crate::swing::arc;
use crate::{Limbs, Skeleton, Xform};

/// The ground below one foot, in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Footing {
    /// Its height below the ankle and below the ball.
    pub high: [f32; 2],
    /// The way out of it, one unit long.
    pub out: Vec3,
}

/// How fast a foot comes up to higher and down to lower ground, how fast its sole turns to it,
/// how fast the hips follow and how fast the trunk leans, per second.
const RATES: [f32; 5] = [30.0, 14.0, 18.0, 12.0, 4.0];
/// The steepest a sole gets along and across the foot, in radians.
const STEEP: [f32; 2] = [0.55, 0.3];
/// The farthest the hips go up or down.
const MOST: f32 = 0.45;
/// How high above its place on the floor a foot is that keeps nothing of the turn of its sole.
const CLEAR: f32 = 0.14;
/// How much of a slope the trunk leans into, up and down.
const LEANS: [f32; 2] = [0.45, 0.2];
/// How much of its length a leg gets at most: a straight one snaps.
const REACH: f32 = 0.993;

/// How the feet of one figure stand.
#[derive(Clone, Debug, Default)]
pub struct Tread {
    /// Per foot the height of its ground, and the way out of that.
    feet: [(f32, Vec3); 2],
    /// The height the hips go by.
    base: f32,
    /// How steep it goes up.
    grade: f32,
    was: Vec3,
    /// It follows the ground, not only since this frame.
    on: bool,
    joints: Vec<Xform>,
}

/// The share of the way there in `seconds` at that rate.
fn share(rate: f32, seconds: f32) -> f32 {
    1.0 - det::exp(-rate * seconds)
}

impl Tread {
    /// Brings the feet of `pose` (relative to the parents) onto the `ground`, left before right.
    /// `place` is where the figure stands. Without ground, as in the air, it lets go.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint, or `limbs` names one that is not there.
    pub fn step(
        &mut self,
        limbs: &Limbs,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        seconds: f32,
        ground: Option<[Footing; 2]>,
    ) {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let floor = place.translation.y;
        let jumped = (place.translation - self.was).length() > 1.0;
        if !self.on || jumped {
            if ground.is_none() {
                return;
            }
            (self.feet, self.base, self.grade) = ([(floor, up); 2], floor, 0.0);
        }
        let way = place.translation - self.was;
        self.was = place.translation;
        self.on = true;

        self.joints.clear();
        for (x, joint) in pose.iter().zip(skeleton.joints()) {
            let parent = joint.parent.map_or(place, |p| self.joints[usize::from(p)]);
            self.joints.push(parent.then(*x));
        }
        let joints = &self.joints;
        let at = |j: u16| joints[usize::from(j)].translation;

        // where the ground wants each foot, and how much the foot carries
        let mut carries = [0.0; 2];
        let mut own = [0.0; 2];
        for i in 0..2 {
            let (ankle, ball) = (at(limbs.legs[i][2]), at(limbs.toes[i]));
            own[i] = ankle.y - floor;
            let lifted = det::min(
                own[i] - skeleton.rest(limbs.legs[i][2]).translation.y,
                ball.y - floor - skeleton.rest(limbs.toes[i]).translation.y,
            );
            carries[i] = 1.0 - (lifted / CLEAR).clamp(0.0, 0.98);
            let foot = Vec3::new(ball.x - ankle.x, 0.0, ball.z - ankle.z);
            let long = det::max(foot.length(), 0.05);
            let ahead = foot * (1.0 / long);
            let (high, out) = match ground {
                Some(ground) => {
                    let Footing { high, out } = ground[i];
                    let steep = det::atan2(high[1] - high[0], long).clamp(-STEEP[0], STEEP[0]);
                    let (s, c) = det::sin_cos(steep);
                    // over an edge it lies on the higher part
                    let high = det::max(high[0], high[1] - long * s / c);
                    let side = up.cross(ahead);
                    let tilt = (out.dot(side) / det::max(out.y, 0.2)).clamp(-STEEP[1], STEEP[1]);
                    (high, (up - ahead * (s / c) + side * tilt).normalized())
                }
                None => (floor, up),
            };
            let foot = &mut self.feet[i];
            let rate = RATES[usize::from(high < foot.0)];
            foot.0 += (high - foot.0) * share(rate, seconds);
            foot.1 = (foot.1 + (out - foot.1) * share(RATES[2], seconds)).normalized();
        }
        let whole = det::max(carries[0] + carries[1], 1e-3);
        let base = (self.feet[0].0 * carries[0] + self.feet[1].0 * carries[1]) / whole;
        let ankles = [0, 1].map(|i| {
            let ankle = at(limbs.legs[i][2]);
            // the ankle turns about the sole below it
            let sole = det::max(skeleton.rest(limbs.legs[i][2]).translation.y, 0.0);
            let off = (self.feet[i].1 - up) * (sole * carries[i]);
            Vec3::new(ankle.x, self.feet[i].0 + own[i], ankle.z) + off
        });
        // lower if a leg that carries were too short
        let mut drop = base - floor;
        for i in 0..2 {
            let [hip, knee, ankle] = limbs.legs[i].map(at);
            let long = REACH * ((knee - hip).length() + (ankle - knee).length());
            let off = ankles[i] - hip;
            let deep = det::max(long * long - off.x * off.x - off.z * off.z, 0.0).sqrt();
            // no lower than the clip itself has it stretched
            let deep = det::max(deep, hip.y - ankle.y);
            drop += det::min(off.y + deep - drop, 0.0) * carries[i];
        }
        let was = self.base;
        self.base += (floor + drop - self.base) * share(RATES[3], seconds);
        self.base = self.base.clamp(floor - MOST, floor + MOST);
        let level = Vec3::new(way.x, 0.0, way.z);
        let far = level.length();
        let goes = far > 0.3 * seconds;
        let grade = if goes { (self.base - was) / far } else { 0.0 };
        self.grade += (grade.clamp(-0.8, 0.8) - self.grade) * share(RATES[4], seconds);

        let flat = |v: f32| (v - floor).abs() < 1e-4;
        if self.feet.iter().all(|f| flat(f.0) && f.1.y > 0.999_99)
            && flat(self.base)
            && self.grade.abs() < 1e-3
        {
            self.on = ground.is_some();
            return;
        }

        let by = Vec3::new(0.0, self.base - floor, 0.0);
        for i in 0..2 {
            let mut leg = limbs.legs[i].map(|j| joints[usize::from(j)]);
            let above = skeleton.joints()[usize::from(limbs.legs[i][0])].parent;
            let above = above.map_or(place, |p| joints[usize::from(p)]).rotation;
            let toes = joints[usize::from(limbs.toes[i])].translation - leg[2].translation;
            let ahead = Vec3::new(toes.x, 0.0, toes.z).normalized();
            leg.iter_mut().for_each(|x| x.translation += by);
            let [thigh, shin] =
                bend(&leg, ankles[i], ahead * 0.03).unwrap_or([leg[0].rotation, leg[1].rotation]);
            let sole = arc(up, up + (self.feet[i].1 - up) * carries[i]) * leg[2].rotation;
            let [hip, knee, ankle] = limbs.legs[i].map(usize::from);
            pose[hip].rotation = (above.conjugate() * thigh).normalize();
            pose[knee].rotation = (thigh.conjugate() * shin).normalize();
            pose[ankle].rotation = (shin.conjugate() * sole).normalize();
        }
        let pelvis = usize::from(limbs.pelvis);
        let above = |j: usize| skeleton.joints()[j].parent;
        let parent = above(pelvis).map_or(place, |p| joints[usize::from(p)]);
        pose[pelvis].translation += parent.rotation.inv_rotate(by);

        // the lowest joint of the spine leans
        let lean = LEANS[usize::from(self.grade < 0.0)] * det::atan2(self.grade, 1.0);
        let mut spine = usize::from(limbs.chest);
        while let Some(p) = above(spine).filter(|p| usize::from(*p) != pelvis) {
            spine = usize::from(p);
        }
        if goes && lean.abs() > 1e-4 {
            let axis = up.cross(level * (1.0 / far));
            let turn = Quat::from_axis_angle(axis, lean);
            let parent = joints[pelvis].rotation;
            let own = parent * pose[spine].rotation;
            pose[spine].rotation = (parent.conjugate() * (turn * own)).normalize();
        }
    }
}
