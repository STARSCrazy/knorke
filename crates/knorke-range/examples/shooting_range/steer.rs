//! The body and the camera for a [`Stroller`]: which motion of the libraries shows what it
//! does, and a camera that goes round it.

use knorke_animation::{Clip, Key, Limp, Skeleton, Xform};
use knorke_math::{Quat, Vec2, Vec3, det};
use knorke_range::arena;
use knorke_range::stroll::{CLIMB_TICKS, CRATES, Motion, Stroller};
use knorke_range::view::{Led, MOTIONS, Model, crate_block};
use knorke_scene3d::Camera;

use crate::motions::Library;

const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);
/// Seconds of a jump's run-up that are left out, or it answers late.
const RUN_UP: f32 = 0.2;
/// Seconds into the kneeling motion at which it kneels.
const KNEELS: f32 = 1.5;
/// How far away the camera is and the height of what it looks at, above the feet.
const CAMERA: [f32; 2] = [3.4, 1.0];
/// Speed of the air from a blast at its start.
const GUST: f32 = 30.0;

/// The motion's name and the seconds it takes to fade into it.
fn shown(motion: Motion) -> (&'static str, f32) {
    match motion {
        Motion::Idle => ("Idle_Loop", 0.25),
        Motion::Walk => ("Walk_Loop", 0.2),
        Motion::Run => ("Jog_Fwd_Loop", 0.2),
        Motion::DuckIdle => ("Crouch_Idle_Loop", 0.25),
        Motion::DuckWalk => ("Crouch_Fwd_Loop", 0.25),
        Motion::Jump => ("Jump_Start", 0.1),
        Motion::Fall => ("Jump_Loop", 0.2),
        Motion::Land => ("Jump_Land", 0.08),
        Motion::Climb => ("ClimbUp_1m_RM", 0.12),
        Motion::Thrown => ("Hit_Knockback", 0.06),
        Motion::Lie => ("LayToIdle", 0.25),
        Motion::GetUp => ("LayToIdle", 0.05),
        Motion::Shoved => ("Idle_Loop", 0.1),
        Motion::Kneel => ("Fixing_Kneeling", 0.3),
        Motion::Rise => ("Idle_Loop", 1.0),
    }
}

/// Turns and follows the figure.
pub(crate) struct Steer {
    /// Per motion how much faster the clip plays per unit a second of the figure; 0: as it is.
    rates: Vec<f32>,
    /// Where the camera looks, as the renderer has it.
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    /// Height of the feet as the camera follows them.
    height: f32,
}

impl Steer {
    /// Gives `figure` the motions of a [`Stroller`] from the two libraries.
    pub(crate) fn new(figure: &mut Model, libraries: [&Library<'_>; 2]) -> Result<Self, String> {
        let skeleton = Skeleton::new(figure.joints.clone()).map_err(|d| d.message)?;
        let mut rates = Vec::new();
        figure.more.clear();
        for motion in Motion::ALL {
            let name = shown(motion).0;
            let mut clip = (libraries.iter().find_map(|l| l.clip(name)))
                .ok_or_else(|| format!("no motion `{name}` in the libraries"))?;
            rates.push(match motion {
                Motion::Walk | Motion::Run | Motion::DuckWalk => {
                    1.0 / det::max(libraries[0].pace(&clip), 0.1)
                }
                _ => 0.0,
            });
            match motion {
                Motion::Jump => clip = without_start(&clip, &skeleton, RUN_UP),
                Motion::Kneel => clip = without_start(&clip, &skeleton, KNEELS),
                Motion::Climb => stay(&mut clip, &skeleton),
                _ => {}
            }
            figure.more.push(clip);
        }
        Ok(Self {
            rates,
            yaw: 0.0,
            pitch: -0.12,
            height: 0.0,
        })
    }

    /// With the camera where `other` has it.
    pub(crate) fn looking_like(self, other: &Self) -> Self {
        Self {
            rates: self.rates,
            ..*other
        }
    }

    /// Turns the camera to the right and up.
    pub(crate) fn turn(&mut self, right: f32, up: f32) {
        self.yaw += right;
        self.pitch = (self.pitch + up).clamp(-1.2, 0.5);
    }

    /// `ahead` and `right` as the camera sees them, as a direction in the yard.
    pub(crate) fn way(&self, ahead: f32, right: f32) -> Vec2 {
        let (s, c) = det::sin_cos(self.yaw);
        Vec2::new(s, -c) * ahead + Vec2::new(c, s) * right
    }

    /// The figure between its last two ticks for the picture, `seconds` after the one before.
    pub(crate) fn led(&mut self, [a, b]: [&Stroller; 2], alpha: f32, seconds: f32) -> Led {
        let pos = a.pos + (b.pos - a.pos) * alpha;
        let turn = |yaw| Quat::from_axis_angle(UP, yaw);
        let at = |f: &Stroller| Xform::new(f.pos, turn(f.yaw));
        let place = at(a).mix(at(b), alpha);
        let motion = b.motion();
        let i = motion as usize;
        let rate = match motion {
            Motion::Lie | Motion::Kneel => 0.0,
            Motion::Climb => 40.0 / CLIMB_TICKS as f32,
            _ if self.rates[i] > 0.0 => b.speed.length() * self.rates[i],
            _ => 1.0,
        };
        self.height += (pos.y - self.height) * (1.0 - det::exp(-8.0 * seconds));
        let (sy, cy) = det::sin_cos(self.yaw);
        let (sp, cp) = det::sin_cos(self.pitch);
        let ahead = Vec3::new(sy * cp, sp, -cy * cp);
        let middle = Vec3::new(pos.x, self.height + CAMERA[1], pos.z);
        // as far back as nothing is between it and the figure
        let free = |far: f32| {
            let p = middle - ahead * far;
            let solid = |c| {
                let block = crate_block(c);
                let near = |v: f32, low: f32, high: f32| (low - 0.15..high + 0.15).contains(&v);
                near(p.x, block.low.x, block.high.x)
                    && near(p.y, block.low.y, block.high.y)
                    && near(p.z, block.low.z, block.high.z)
            };
            p.y > 0.15 && arena::clearance(p) > 0.1 && !CRATES.iter().any(solid)
        };
        let steps = (1..=34).map(|k| 0.1 * k as f32);
        let far = steps
            .take_while(|&far| far <= CAMERA[0] && free(far))
            .last();
        Led {
            place,
            clip: (MOTIONS.len() + i) as u32,
            rate,
            fade: shown(motion).1,
            limp: b.limp().map(|hold| Limp {
                push: push(b),
                hold,
            }),
            camera: Camera {
                position: middle - ahead * far.unwrap_or(0.1),
                yaw: self.yaw,
                pitch: self.pitch,
                fov_y: 55.0,
                ..Camera::default()
            },
        }
    }
}

/// Speed that knocks `f` over.
fn push(f: &Stroller) -> Vec3 {
    let (s, c) = det::sin_cos(f.yaw);
    let ahead = Vec3::new(s, 0.0, c);
    if f.motion() == Motion::Shoved {
        ahead * 2.6
    } else {
        ahead * -3.0 + UP * 1.8
    }
}

/// Speed of the air from the blast that throws `f`.
pub(crate) fn gust(f: &Stroller) -> Vec3 {
    if f.motion() != Motion::Thrown {
        return Vec3::default();
    }
    let (s, c) = det::sin_cos(f.yaw);
    Vec3::new(-s, 0.2, -c) * (GUST * det::exp(-0.1 * f.since as f32))
}

/// `clip` from `start` seconds on.
fn without_start(clip: &Clip, skeleton: &Skeleton, start: f32) -> Clip {
    let mut first = Vec::new();
    skeleton.rest_pose(&mut first);
    clip.sample(start, &mut first);
    let mut clip = clip.clone();
    clip.duration -= start;
    for track in &mut clip.tracks {
        track.keys.retain(|k| k.time > start);
        track.keys.iter_mut().for_each(|k| k.time -= start);
        let xform = first[usize::from(track.joint)];
        track.keys.insert(0, Key { time: 0.0, xform });
    }
    clip
}

/// Takes the way of `clip` out, which goes evenly from its start to its end: the figure is
/// moved along it instead.
fn stay(clip: &mut Clip, skeleton: &Skeleton) {
    // the body's joint comes first
    let Some(track) = clip.tracks.first_mut() else {
        return;
    };
    let [Some(a), Some(b)] = [track.keys.first(), track.keys.last()] else {
        return;
    };
    let way = b.xform.translation - a.xform.translation;
    // only up and ahead; what is left is the body's own sway
    let above = skeleton.joints()[usize::from(track.joint)].parent;
    let turn = above.map_or(Quat::IDENTITY, |j| skeleton.rest(j).rotation);
    let world = turn.rotate(way);
    let way = turn.inv_rotate(Vec3::new(0.0, world.y, world.z));
    for k in &mut track.keys {
        k.xform.translation -= way * (k.time / clip.duration);
    }
}
