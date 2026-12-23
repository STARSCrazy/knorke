//! The body and the camera for a [`Stroller`]: which motion of the libraries shows what it
//! does, and a camera that goes round it.

use knorke_animation::{Clip, Key, Limp, Mood, Skeleton, Stance, Xform};
use knorke_math::{Quat, Vec2, Vec3, Vec3Ext, det};
use knorke_range::arena;
use knorke_range::play::Play;
use knorke_range::stroll::{Act, BLAST_TICKS, CRATES, Motion, Stroller};
use knorke_range::view::{Led, MOTIONS, Model, crate_block};
use knorke_scene3d::Camera;

use crate::motions::Library;
use crate::moves;

const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);
/// Seconds of a jump's run-up that are left out, or it answers late.
const RUN_UP: f32 = 0.2;
/// How far away the camera is and the height of what it looks at, above the feet.
const CAMERA: [f32; 2] = [3.4, 1.0];
/// How far beside it and how high above its feet that is for aiming.
const BESIDE: [f32; 2] = [0.5, 1.35];
/// Seconds the arm of a throw stays ahead.
pub(crate) const THROW: f32 = 0.35;
/// How far away it is when it looks at the face, and how high that is above the head's joint.
const NEAR: [f32; 2] = [0.85, 0.06];
/// How far away it is with a ball to press into the clothes, how high it looks, and how far
/// from the middle of the picture the ball gets before the camera turns with it.
const POKES: [f32; 2] = [2.1, 0.95];
const EDGE: Vec2 = Vec2::new(0.4, 0.42);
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
        Motion::Climb => ("Idle_Loop", 0.2),
        Motion::Thrown => ("Hit_Knockback", 0.06),
        Motion::Lie => ("LayToIdle", 0.25),
        Motion::GetUp | Motion::Rise => ("Idle_Loop", 0.3),
        Motion::Shoved => ("Idle_Loop", 0.1),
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
    /// Looks at the face from near by.
    pub(crate) near: bool,
    /// Where in the picture the mouse holds a ball to press into the clothes, as the tangents
    /// of the angles from its middle, to the right and up.
    pub(crate) poke: Option<Vec2>,
    /// It shall stand on its hands, and how many seconds into the way up it is.
    pub(crate) flips: bool,
    flipped: f32,
    /// Looks past its right shoulder, for aiming.
    pub(crate) beside: bool,
    /// What it holds: the middle and half the width.
    pub(crate) holds: Option<(Vec3, f32)>,
    /// How far its hands are there, 0 to 1, and where they were last.
    grip: (f32, [Vec3; 2]),
    /// Seconds until the arm of a throw is back.
    pub(crate) threw: f32,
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
            if motion == Motion::Jump {
                clip = without_start(&clip, &skeleton, RUN_UP);
            }
            figure.more.push(clip);
        }
        Ok(Self {
            rates,
            yaw: 0.0,
            pitch: -0.12,
            height: 0.0,
            near: false,
            poke: None,
            flips: false,
            flipped: 0.0,
            beside: false,
            holds: None,
            grip: (0.0, [Vec3::default(); 2]),
            threw: 0.0,
        })
    }

    /// With the camera where `other` has it.
    pub(crate) fn looking_like(self, other: &Self) -> Self {
        Self {
            rates: self.rates,
            ..*other
        }
    }

    /// Turns the camera to the right and up, or moves the ball.
    pub(crate) fn turn(&mut self, mut right: f32, mut up: f32) {
        if let Some(at) = &mut self.poke {
            let to = *at + Vec2::new(right, up);
            *at = Vec2::new(to.x.clamp(-EDGE.x, EDGE.x), to.y.clamp(-EDGE.y, EDGE.y));
            (right, up) = (to.x - at.x, to.y - at.y);
        }
        self.yaw += right;
        self.pitch = (self.pitch + up).clamp(-1.2, 0.5);
    }

    /// Looks at the face of `f`, a little from the side; from above if it lies.
    pub(crate) fn face(&mut self, f: &Stroller) {
        let lies = f.act() == Act::Blast;
        (self.yaw, self.pitch) = (0.4 - f.yaw, if lies { -0.8 } else { -0.05 });
    }

    /// The way from the figure to what the middle of the picture shows.
    pub(crate) fn aim(&self, play: &Play, camera: &Camera) -> Vec3 {
        let (sy, cy) = det::sin_cos(self.yaw);
        let (sp, cp) = det::sin_cos(self.pitch);
        play.aim(camera.position, Vec3::new(sy * cp, sp, -cy * cp))
    }

    /// Where the ball of `poke` comes from and its way.
    pub(crate) fn ray(&self, camera: &Camera) -> Option<[Vec3; 2]> {
        let at = self.poke?;
        let (sy, cy) = det::sin_cos(self.yaw);
        let (sp, cp) = det::sin_cos(self.pitch);
        let ahead = Vec3::new(sy * cp, sp, -cy * cp);
        let right = Vec3::new(cy, 0.0, sy);
        let way = ahead + right * at.x + right.cross(ahead) * at.y;
        Some([camera.position, way.normalized()])
    }

    /// `ahead` and `right` as the camera sees them, as a direction in the yard.
    pub(crate) fn way(&self, ahead: f32, right: f32) -> Vec2 {
        let (s, c) = det::sin_cos(self.yaw);
        Vec2::new(s, -c) * ahead + Vec2::new(c, s) * right
    }

    /// The figure between its last two ticks for the picture, `seconds` after the one before,
    /// in which its `head` was there.
    pub(crate) fn led(
        &mut self,
        [a, b]: [&Stroller; 2],
        alpha: f32,
        seconds: f32,
        head: Option<Vec3>,
        sight: &dyn Fn(Vec3, Vec3, f32) -> f32,
    ) -> Led {
        let pos = a.pos + (b.pos - a.pos) * alpha;
        let turn = |yaw| Quat::from_axis_angle(UP, yaw);
        let at = |f: &Stroller| Xform::new(f.pos, turn(f.yaw));
        let place = at(a).mix(at(b), alpha);
        let motion = b.motion();
        let i = motion as usize;
        let rate = match motion {
            Motion::Lie => 0.0,
            _ if self.rates[i] > 0.0 => b.speed.length() * self.rates[i],
            _ => 1.0,
        };
        self.height += (pos.y - self.height) * (1.0 - det::exp(-8.0 * seconds));
        let (sy, cy) = det::sin_cos(self.yaw);
        let (sp, cp) = det::sin_cos(self.pitch);
        let ahead = Vec3::new(sy * cp, sp, -cy * cp);
        let (middle, back) = match head.filter(|_| self.near) {
            Some(head) => (head + UP * NEAR[1], NEAR[0]),
            None if self.poke.is_some() => {
                (Vec3::new(pos.x, self.height + POKES[1], pos.z), POKES[0])
            }
            None if self.beside => {
                let side = Vec3::new(cy, 0.0, sy) * BESIDE[0];
                let middle = Vec3::new(pos.x, self.height + BESIDE[1], pos.z);
                let free = sight(middle, side.normalized(), BESIDE[0]);
                (middle + side * (free / BESIDE[0]), CAMERA[0])
            }
            None => (Vec3::new(pos.x, self.height + CAMERA[1], pos.z), CAMERA[0]),
        };
        // as far back as nothing is between it and the figure
        let far = sight(middle, ahead * -1.0, back);
        Led {
            place,
            clip: (MOTIONS.len() + i) as u32,
            rate,
            fade: shown(motion).1,
            stance: stance([a, b], place, alpha).or_else(|| self.flip(b, seconds)),
            mood: mood(b),
            reach: self.reach(b, place, seconds),
            aims: self.beside && !self.near && self.poke.is_none(),
            limp: b.limp().map(|hold| Limp {
                push: push(b),
                hold,
            }),
            camera: Camera {
                position: middle - ahead * far,
                yaw: self.yaw,
                pitch: self.pitch,
                fov_y: 55.0,
                ..Camera::default()
            },
        }
    }

    /// Up on its hands, or down again: at once if `f` does something else.
    fn flip(&mut self, f: &Stroller, seconds: f32) -> Option<(Stance, f32)> {
        self.flips &= f.motion() == Motion::Idle;
        let keys = moves::handstand();
        let by = if self.flips { seconds } else { -1.2 * seconds };
        self.flipped = (self.flipped + by).clamp(0.0, keys[keys.len() - 1].0);
        let weight = det::min(self.flipped / 0.3, 1.0);
        (self.flipped > 0.0).then(|| (Stance::at(&keys, self.flipped), weight))
    }

    /// Where its hands go: to both sides of what it holds, or one ahead in a throw.
    fn reach(&mut self, f: &Stroller, place: Xform, seconds: f32) -> Option<[(Vec3, f32); 2]> {
        let own = |p: Vec3| place.rotation.inv_rotate(p - place.translation);
        let able = matches!(f.act(), Act::Stand | Act::Fly);
        let holds = self.holds.filter(|_| able);
        if let Some((at, wide)) = holds {
            // a little nearer than its middle; the wrist is a hand's length before the palm
            let at = own(at) - Vec3::new(0.0, 0.0, det::min(0.6 * wide, 0.2) + 0.06);
            let side = Vec3::new(det::min(wide, 0.34) + 0.02, 0.0, 0.0);
            self.grip.1 = [at + side, at - side];
        }
        let to = if holds.is_some() { 1.0 } else { 0.0 };
        self.grip.0 += (to - self.grip.0) * (1.0 - det::exp(-12.0 * seconds));
        self.threw = det::max(self.threw - seconds, 0.0);
        let throw = det::sin(core::f32::consts::PI * self.threw / THROW);
        let (hold, [left, right]) = self.grip;
        if hold < 0.01 && throw <= 0.0 {
            return None;
        }
        let ahead = Vec3::new(-0.12, 1.45, 0.6);
        let right = right + (ahead - right) * if hold > 0.01 { throw } else { 1.0 };
        Some([(left, hold), (right, det::max(hold, throw))])
    }
}

/// How far back a camera sees between the crates of the yard.
pub(crate) fn yard_sight(middle: Vec3, back: Vec3, most: f32) -> f32 {
    let free = |far: f32| {
        let p = middle + back * far;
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
    let far = steps.take_while(|&far| far <= most && free(far)).last();
    far.unwrap_or(0.1)
}

/// The posture of a figure that climbs or gets up, seen from its `place`, and how much of it.
fn stance([a, b]: [&Stroller; 2], place: Xform, alpha: f32) -> Option<(Stance, f32)> {
    let fade = |t: f32| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let between = |a: Option<f32>, b: f32| a.map_or(b, |a| a + (b - a) * alpha);
    if let Some((from, rise, t)) = b.climb() {
        let t = between(a.climb().map(|c| c.2), t);
        let keys = moves::climb(rise);
        let end = keys[keys.len() - 1].0;
        let by = place.rotation.inv_rotate(from - place.translation);
        let weight = fade(t * end / 0.2) * fade((1.0 - t) * end / 0.25);
        return Some((Stance::at(&keys, t * end).moved(by), weight));
    }
    let (t, front) = b.gets_up()?;
    let t = between(a.gets_up().map(|g| g.0), t);
    let keys = if front {
        moves::from_front()
    } else {
        moves::from_back()
    };
    let end = keys[keys.len() - 1].0;
    Some((Stance::at(&keys, t * end), fade((1.0 - t) * end / 0.3)))
}

/// What it says to what happened in this tick; only its lips move, there is no sound.
pub(crate) fn exclaims([a, b]: [&Stroller; 2]) -> Option<&'static str> {
    match (a.act(), b.act()) {
        (Act::Climb, Act::Stand) => Some("Geschafft!"),
        (Act::Blast, Act::Stand) => Some("Das war knapp."),
        (Act::Blast, Act::Blast) if b.since == BLAST_TICKS[0] => Some("Aua!"),
        _ => None,
    }
}

/// What happens to it shows on its face.
fn mood(f: &Stroller) -> Option<Mood> {
    let [_, up, stands] = BLAST_TICKS;
    match f.act() {
        Act::Blast => Some(match f.motion() {
            _ if f.since < 25 => Mood::Fear,
            Motion::GetUp if f.since > (up + stands) / 2 => Mood::Sad,
            Motion::Rise if f.since > (up + stands) / 2 => Mood::Angry,
            _ => Mood::Pain,
        }),
        // it has to pull itself up
        Act::Climb => (f.climb()?.1 > 0.6).then_some(Mood::Angry),
        Act::Fly => (f.rise < -3.5).then_some(Mood::Fear),
        // up there
        Act::Stand => (f.pos.y > 0.3 && f.since < 100).then_some(Mood::Happy),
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
