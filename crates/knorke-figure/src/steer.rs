//! The body and the camera for a [`Stroller`]: which motion of the libraries shows what it
//! does, and a camera that goes round it.

use knorke_animation::{
    Blow, Clip, Footing, Goal, HEAD_HIGH, Key, Limp, Mood, Skeleton, Stance, Xform,
};
use knorke_math::{Quat, Vec2, Vec3, Vec3Ext, det};
use knorke_scene3d::Camera;
use knorke_types::Diagnostic;

use crate::model::{MOTIONS, Model};
use crate::motions::Library;
use crate::spots::{self, Moves, Places, Spot};
use crate::stroll::{
    Act, BLAST_TICKS, CALM_TICKS, GATHER, Motion, SWIMS, Stroller, TICKS_PER_SECOND,
};
use crate::{moves, wrong};

const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);
/// Seconds into a posture of [`moves::yoga`], and out of the last one.
const POSES: f32 = 1.6;
const STANDS: f32 = 0.8;
/// Seconds of a jump's run-up that are left out, or it answers late.
const RUN_UP: f32 = 0.2;
/// How far away the camera is and the height of what it looks at, above the feet.
const CAMERA: [f32; 2] = [3.4, 1.0];
/// How far beside it and how high above its feet that is for aiming.
const BESIDE: [f32; 2] = [0.5, 1.35];
/// How much higher it looks at one that swims.
const LIFTS: f32 = 0.65;
/// Seconds the arm of a throw stays ahead.
pub const THROW: f32 = 0.35;
/// How far away it is when it looks at the face, and how high that is above the head's joint.
const NEAR: [f32; 2] = [0.85, 0.06];
/// How far away it is with a ball to press into the clothes, how high it looks, and how far
/// from the middle of the picture the ball gets before the camera turns with it.
const POKES: [f32; 2] = [2.1, 0.95];
const EDGE: Vec2 = Vec2::new(0.4, 0.42);
/// Speed of the air from a blast at its start.
const GUST: f32 = 30.0;

/// The motion in which it ducks and covers its head ([`Steer::startle`]).
pub const COVER: &str = "flinch-cover";
/// What it does now and then when it stands about, and after how many seconds.
pub const BORED: [&str; 2] = ["wipe-sweat", "shield-eyes"];
const PATIENCE: f32 = 14.0;
/// Seconds a fright lasts for one that cannot crouch, and until it can have the next.
const FRIGHT: [f32; 2] = [1.3, 2.5];

/// The motion's name and the seconds it takes to fade into it.
fn shown(motion: Motion) -> (&'static str, f32) {
    match motion {
        Motion::Idle => ("idle-subtle", 0.25),
        Motion::Walk => ("walk-relaxed", 0.2),
        Motion::Back => ("walk-backwards", 0.2),
        Motion::Left => ("strafe-left", 0.2),
        Motion::Right => ("strafe-right", 0.2),
        Motion::Run => ("jog", 0.2),
        Motion::DuckIdle => ("crouch-idle", 0.25),
        Motion::DuckWalk => ("crouch-walk", 0.25),
        Motion::Jump => ("jump-start", 0.1),
        Motion::Fall => ("jump-air", 0.2),
        Motion::Land => ("jump-land", 0.08),
        Motion::Climb => ("idle-subtle", 0.2),
        Motion::Thrown => ("hit-knockback", 0.06),
        Motion::Lie => ("laytoidle", 0.25),
        Motion::GetUp | Motion::Rise => ("idle-subtle", 0.3),
        Motion::Kneel => ("idle-subtle", 0.15),
        Motion::Shoved => ("idle-subtle", 0.1),
        Motion::Float => ("swim-idle", 0.5),
        Motion::Swim => ("swim-fwd", 0.5),
    }
}

/// What one picture shows of a figure, and from where.
#[derive(Clone, Copy, Debug)]
pub struct Led {
    /// Where it is.
    pub place: Xform,
    /// The motion it shows: one of [`MOTIONS`], or on from there one of [`Model::more`].
    pub clip: u32,
    /// How much faster than made that plays.
    pub rate: f32,
    /// Seconds to fade into it.
    pub fade: f32,
    /// A posture in place of that motion and how much of it, 0 to 1; needs [`Model::limbs`].
    pub stance: Option<(Stance, f32)>,
    /// The ground below its feet where that is not a level floor ([`Steer::tread`]); needs
    /// [`Model::limbs`].
    pub footing: Option<[Footing; 2]>,
    /// Where it holds something, as places of its own (see [`Stance`]): left hand, right hand
    /// and how much of the way they go there, 0 to 1; needs [`Model::limbs`].
    pub reach: Option<[(Goal, f32); 2]>,
    /// A dot in the middle of the picture shows what it throws at.
    pub aims: bool,
    /// What its face shows; `None` leaves it to [`View::feel`] and what happens.
    pub mood: Option<Mood>,
    /// It falls by itself; needs [`Model::limbs`].
    pub limp: Option<Limp>,
    /// How far it leans back against what it carries, in radians.
    pub leans: f32,
    /// What has hit it since the last picture.
    pub blow: Option<Blow>,
    /// How much air it has left, 0 to 1.
    pub air: f32,
    /// Where the picture is taken from.
    pub camera: Camera,
}

/// How far the camera stays from the surface of the water, and seconds it takes through it.
const DIPS: [f32; 2] = [0.3, 0.7];

/// Turns and follows the figure.
pub struct Steer {
    /// Per motion how much faster the clip plays per unit a second of the figure; 0: as it is.
    rates: Vec<f32>,
    /// Where the camera looks, as the renderer has it.
    pub yaw: f32,
    /// And how far up it looks.
    pub pitch: f32,
    /// Height of the feet as the camera follows them.
    height: f32,
    /// How far a diver tips over ahead.
    lean: f32,
    /// How far the camera has gone under water, 0 to 1.
    dips: f32,
    /// Looks at the face from near by.
    pub near: bool,
    /// Where in the picture the mouse holds a ball to press into the clothes, as the tangents
    /// of the angles from its middle, to the right and up.
    pub poke: Option<Vec2>,
    /// It shall stand on its hands, and how many seconds into the way up it is.
    pub flips: bool,
    flipped: f32,
    /// Which posture of [`moves::yoga`] it shall take. It goes there in a while, and back when
    /// it moves.
    pub yoga: Option<usize>,
    /// The posture it goes to, seconds since it began to, from where, and where it is.
    poses: (Option<usize>, f32, [Stance; 2]),
    /// Looks past its right shoulder, for aiming.
    pub beside: bool,
    /// What it holds: the middle and half the width.
    pub holds: Option<(Vec3, f32)>,
    /// How little its feet hold, 0 to 1.
    pub slips: f32,
    /// It walks on something hardly wider than its feet.
    narrow: bool,
    /// How much it has to keep its balance, 0 to 1, and how far its arms have swayed for it.
    unsure: (f32, f32),
    /// How it lay in the last picture, for the way it gets up
    /// ([`Actor::lies`](crate::body::Actor::lies)); `None`: as [`moves`] has it.
    pub lies: Option<Stance>,
    /// How it lay when it began to get up.
    lay: Option<Stance>,
    /// What each hand has hold of, left before right: a [`Goal::Thing`] in the world. Counts more
    /// than [`Steer::holds`].
    pub grips: Option<[Option<Goal>; 2]>,
    /// What it carries, in kilograms times how far before its feet, and how far it leans back for
    /// that.
    pub load: f32,
    leans: f32,
    /// How far its hands are there, 0 to 1, and where they were last.
    grip: (f32, [Option<Goal>; 2]),
    /// Which spot of its body each hand shall touch, left before right.
    pub touches: [Option<Spot>; 2],
    /// What its hands do where they touch it.
    pub moves: [Moves; 2],
    /// How long it has.
    stroked: [(Moves, f32); 2],
    /// It goes through the [`EXERCISES`](spots::EXERCISES), and how many seconds into that it is.
    pub exercises: Option<f32>,
    /// Which one it is at or on its way to or from, and how far that is, 0 to 1.
    touching: [Option<(Spot, f32)>; 2],
    /// Where the spots are.
    places: Places,
    /// What is below its feet, and where these were.
    footing: Option<[Footing; 2]>,
    soles: Option<[[Vec3; 2]; 2]>,
    /// Seconds until the arm of a throw is back.
    pub threw: f32,
    /// How many blows it has shown, and the seconds since the last one.
    struck: (u32, f32),
    /// How it staggered last, how much of it showed, and the seconds since.
    reeled: (Stance, f32, f32),
    /// How long each gesture takes; endless if it goes round.
    gestures: Vec<f32>,
    /// The gestures that are [`COVER`] and [`BORED`], if the libraries have them.
    own: [Option<usize>; 3],
    /// How long it has stood about, how often that got too long, and the seconds since its last
    /// fright.
    stood: f32,
    bored: usize,
    fright: f32,
    /// Which gesture it makes while it stands, and since when.
    gesture: Option<(usize, f32)>,
}

impl Steer {
    /// Gives `figure` the motions of a [`Stroller`] from the `libraries`, and those named in
    /// `gestures` for [`Steer::gesture`], and [`COVER`] and [`BORED`] if they are there. The
    /// first library with a motion of that name counts.
    pub fn new(
        figure: &mut Model,
        libraries: &[Library<'_>],
        gestures: &[&str],
    ) -> Result<Self, Diagnostic> {
        let skeleton = Skeleton::new(figure.joints.clone())?;
        let places = spots::spots(figure, &skeleton);
        let mut rates = Vec::new();
        figure.more.clear();
        let there = |name: &str| libraries.iter().find_map(|l| l.clip(name));
        let find = |name: &str| {
            there(name).ok_or_else(|| wrong(format!("no motion `{name}` in the libraries")))
        };
        for motion in Motion::ALL {
            let mut clip = find(shown(motion).0)?;
            rates.push(match motion {
                Motion::Walk
                | Motion::Back
                | Motion::Left
                | Motion::Right
                | Motion::Run
                | Motion::DuckWalk => 1.0 / det::max(libraries[0].pace(&clip), 0.1),
                Motion::Swim => 1.0 / SWIMS[0],
                _ => 0.0,
            });
            if motion == Motion::Jump {
                clip = without_start(&clip, &skeleton, RUN_UP);
            }
            figure.more.push(clip);
        }
        let mut lengths = Vec::with_capacity(gestures.len());
        let mut add = |clip: Clip| {
            lengths.push(if clip.looped {
                f32::INFINITY
            } else {
                clip.duration
            });
            figure.more.push(clip);
            lengths.len() - 1
        };
        for name in gestures {
            add(find(name)?);
        }
        let own = [COVER, BORED[0], BORED[1]].map(|name| there(name).map(&mut add));
        Ok(Self {
            rates,
            gestures: lengths,
            own,
            touches: [None; 2],
            moves: [Moves::Stays; 2],
            stroked: [(Moves::Stays, 0.0); 2],
            exercises: None,
            touching: [None; 2],
            places,
            stood: 0.0,
            bored: 0,
            fright: f32::INFINITY,
            gesture: None,
            yaw: 0.0,
            pitch: -0.12,
            height: 0.0,
            lean: 0.0,
            dips: 0.0,
            near: false,
            poke: None,
            flips: false,
            flipped: 0.0,
            yoga: None,
            poses: Default::default(),
            beside: false,
            holds: None,
            slips: 0.0,
            narrow: false,
            unsure: (0.0, 0.0),
            lies: None,
            lay: None,
            grips: None,
            load: 0.0,
            leans: 0.0,
            grip: (0.0, [None; 2]),
            footing: None,
            soles: None,
            threw: 0.0,
            struck: (0, f32::INFINITY),
            reeled: (Stance::default(), 0.0, f32::INFINITY),
        })
    }

    /// With the camera where `other` has it.
    pub fn looking_like(self, other: &Self) -> Self {
        Self {
            rates: self.rates,
            gestures: self.gestures,
            own: self.own,
            places: self.places,
            gesture: None,
            ..*other
        }
    }

    /// Makes the gesture of that number until it is over or the figure does something else.
    pub fn gesture(&mut self, number: usize) {
        self.gesture = (number < self.gestures.len()).then_some((number, 0.0));
    }

    /// Looks what is below the `soles` of the last picture
    /// ([`Figure::soles`](crate::body::Figure::soles)), before [`Steer::led`]. `ground` gives its
    /// height at a point and the way out of it, for what is there up to half a unit higher or lower.
    pub fn tread(
        &mut self,
        f: &Stroller,
        soles: Option<[[Vec3; 2]; 2]>,
        ground: &dyn Fn(Vec3) -> Option<(f32, Vec3)>,
    ) {
        let was = core::mem::replace(&mut self.soles, soles);
        (self.footing, self.narrow) = (None, false);
        let stands = matches!(f.act(), Act::Stand | Act::Stagger | Act::Kneel);
        let (Some(soles), Some(was)) = (soles.filter(|_| stands), was) else {
            return;
        };
        let under = |at: Vec3| ground(Vec3::new(at.x, f.pos.y, at.z)).unwrap_or((f.pos.y, UP));
        let (s, c) = det::sin_cos(f.yaw);
        self.narrow = [0.35, -0.35].iter().all(|side| {
            let beside = f.pos + Vec3::new(c, 0.0, -s) * *side;
            ground(beside).is_none_or(|(high, _)| high < f.pos.y - 0.12)
        });
        self.footing = Some([0, 1].map(|i| {
            let [heel, ball] = soles[i].map(under);
            // a foot on its way comes up before the edge
            let by = soles[i][1] - was[i][1];
            let by = Vec3::new(by.x, 0.0, by.z);
            let near = if by.length() < 0.5 {
                by * 4.0
            } else {
                by * 0.0
            };
            let ahead = under(soles[i][1] + near).0;
            let rises = det::max(ahead - ball.0, 0.0);
            Footing {
                high: [heel.0 + rises, ball.0 + rises],
                out: if heel.0 > ball.0 + 0.05 {
                    heel.1
                } else {
                    ball.1
                },
            }
        }));
    }

    /// Something goes off near by: it ducks and covers its head, or only that if it goes. Call it
    /// as long as that is so.
    pub fn startle(&mut self) {
        if self.fright > FRIGHT[1] {
            self.fright = 0.0;
        }
    }

    /// Which gesture it makes by itself.
    fn itself(&mut self, seconds: f32) -> Option<usize> {
        if self.fright == 0.0 {
            self.stood = 0.0;
            return self.own[0];
        }
        let touches = self.touches != [None; 2];
        let busy = self.gesture.is_some()
            || self.exercises.is_some()
            || self.holds.is_some()
            || self.flipped > 0.0
            || touches;
        self.stood = if busy { 0.0 } else { self.stood + seconds };
        if self.stood < PATIENCE {
            return None;
        }
        (self.stood, self.bored) = (0.0, self.bored + 1);
        self.own[2 - self.bored % 2]
    }

    /// Turns the camera to the right and up, or moves the ball.
    pub fn turn(&mut self, mut right: f32, mut up: f32) {
        if let Some(at) = &mut self.poke {
            let to = *at + Vec2::new(right, up);
            *at = Vec2::new(to.x.clamp(-EDGE.x, EDGE.x), to.y.clamp(-EDGE.y, EDGE.y));
            (right, up) = (to.x - at.x, to.y - at.y);
        }
        self.yaw += right;
        self.pitch = (self.pitch + up).clamp(-1.2, 0.5);
    }

    /// Looks at the face of `f`, a little from the side; from above if it lies.
    pub fn face(&mut self, f: &Stroller) {
        let lies = f.act() == Act::Blast;
        (self.yaw, self.pitch) = (0.4 - f.yaw, if lies { -0.8 } else { -0.05 });
    }

    /// The height of an eye that wants to be at `high` over water with its surface at `level`: it
    /// stays well over the waves, or well below them with a diver, and glides from one to the
    /// other.
    pub fn dip(&mut self, f: &Stroller, high: f32, level: f32, seconds: f32) -> f32 {
        // not to and fro for one who swims just there
        let dives = f.sunk > if self.dips > 0.5 { 0.35 } else { 0.6 };
        let step = if dives { seconds } else { -seconds } / DIPS[1];
        self.dips = (self.dips + step).clamp(0.0, 1.0);
        let t = self.dips * self.dips * (3.0 - 2.0 * self.dips);
        let over = det::max(high, level + DIPS[0]);
        over + (det::min(high, level - DIPS[0]) - over) * t
    }

    /// The way the camera looks.
    pub fn ahead(&self) -> Vec3 {
        let (sy, cy) = det::sin_cos(self.yaw);
        let (sp, cp) = det::sin_cos(self.pitch);
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    /// Where the ball of `poke` comes from and its way.
    pub fn ray(&self, camera: &Camera) -> Option<[Vec3; 2]> {
        let at = self.poke?;
        let ahead = self.ahead();
        let (s, c) = det::sin_cos(self.yaw);
        let right = Vec3::new(c, 0.0, s);
        let way = ahead + right * at.x + right.cross(ahead) * at.y;
        Some([camera.position, way.normalized()])
    }

    /// `ahead` and `right` as the camera sees them, as a direction in the yard.
    pub fn way(&self, ahead: f32, right: f32) -> Vec2 {
        let (s, c) = det::sin_cos(self.yaw);
        Vec2::new(s, -c) * ahead + Vec2::new(c, s) * right
    }

    /// The figure between its last two ticks for the picture, `seconds` after the one before,
    /// in which its `head` was there.
    pub fn led(
        &mut self,
        [a, b]: [&Stroller; 2],
        alpha: f32,
        seconds: f32,
        head: Option<Vec3>,
        sight: &dyn Fn(Vec3, Vec3, f32) -> f32,
    ) -> Led {
        let pos = a.pos + (b.pos - a.pos) * alpha;
        // a body that falls is not quite where the host has it
        let seen = match (head, b.limp()) {
            (Some(head), Some(hold)) => pos + (head - pos) * (0.7 * (1.0 - hold)),
            _ => pos,
        };
        let turn = |yaw| Quat::from_axis_angle(UP, yaw);
        let at = |f: &Stroller| Xform::new(f.pos, turn(f.yaw));
        let mut place = at(a).mix(at(b), alpha);
        // a diver goes head first, about the middle of the body
        let dives = b.act() == Act::Swim && b.sunk > 0.05;
        let lean = if dives {
            (-0.7 * b.rise).clamp(-0.6, 0.6)
        } else {
            0.0
        };
        self.lean += (lean - self.lean) * (1.0 - det::exp(-5.0 * seconds));
        if self.lean.abs() > 1e-3 {
            let tips = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), self.lean);
            let middle = place.apply(UP);
            place.rotation = place.rotation * tips;
            place.translation = middle - place.rotation.rotate(UP);
        }
        let motion = b.motion();
        let i = motion as usize;
        let rate = match motion {
            Motion::Lie => 0.0,
            // it never holds quite still in the water
            Motion::Swim => det::max(b.pace() * self.rates[i], 0.45),
            _ if self.rates[i] > 0.0 => b.pace() * self.rates[i],
            _ => 1.0,
        };
        // a swimmer is where its chest is, and the camera shall not look from under the water
        let up = if b.act() == Act::Swim { LIFTS } else { 0.0 };
        self.height += (pos.y + up - self.height) * (1.0 - det::exp(-8.0 * seconds));
        let ahead = self.ahead();
        let (middle, back) = match head.filter(|_| self.near) {
            Some(head) => (head + UP * NEAR[1], NEAR[0]),
            None if self.poke.is_some() => {
                (Vec3::new(seen.x, self.height + POKES[1], seen.z), POKES[0])
            }
            None if self.beside => {
                let (s, c) = det::sin_cos(self.yaw);
                let side = Vec3::new(c, 0.0, s) * BESIDE[0];
                let middle = Vec3::new(seen.x, self.height + BESIDE[1], seen.z);
                let free = sight(middle, side.normalized(), BESIDE[0]);
                (middle + side * (free / BESIDE[0]), CAMERA[0])
            }
            None => (
                Vec3::new(seen.x, self.height + CAMERA[1], seen.z),
                CAMERA[0],
            ),
        };
        // as far back as nothing is between it and the figure
        let far = sight(middle, ahead * -1.0, back);
        if motion != Motion::Idle {
            self.stood = 0.0;
        } else if let Some(number) = self.itself(seconds) {
            self.gesture = Some((number, 0.0));
        }
        self.fright += seconds;
        self.gesture = (self.gesture.filter(|_| motion == Motion::Idle))
            .map(|(number, since)| (number, since + seconds))
            .filter(|&(number, since)| since < self.gestures[number]);
        let clip = (self.gesture).map_or(i, |(number, _)| Motion::ALL.len() + number);
        // so that both together are over the feet
        let leans = leans(self.load);
        self.leans += (leans - self.leans) * (1.0 - det::exp(-5.0 * seconds));
        self.struck.1 += seconds;
        let struck = b.hits != self.struck.0 && b.hits != 0;
        if struck {
            self.struck = (b.hits, 0.0);
        }
        Led {
            place,
            clip: (MOTIONS.len() + clip) as u32,
            rate,
            fade: match self.gesture {
                Some((number, _)) if self.own[0] == Some(number) => 0.12,
                Some((number, _)) if self.own.contains(&Some(number)) => 0.5,
                _ => shown(motion).1,
            },
            stance: self.stance([a, b], place, alpha, seconds),
            mood: mood(b)
                .or((self.struck.1 < 0.8).then_some(Mood::Pain))
                .or((self.fright < FRIGHT[1]).then_some(Mood::Fear)),
            footing: self.footing.take(),
            reach: self.reach(b, place, seconds),
            aims: self.beside && !self.near && self.poke.is_none(),
            limp: b.limp().map(|hold| Limp {
                push: b.hit.push,
                high: b.hit.at.y,
                hold,
                awake: true,
            }),
            leans: if self.leans > 1e-3 { self.leans } else { 0.0 },
            blow: struck.then_some(Blow {
                push: b.hit.push,
                at: b.hit.at,
            }),
            air: 1.0 - b.spent,
            camera: Camera {
                position: middle - ahead * far,
                yaw: self.yaw,
                pitch: self.pitch,
                fov_y: 55.0,
                ..Camera::default()
            },
        }
    }

    /// Its posture where no clip knows what is there. A stagger goes over smoothly into what comes
    /// after it.
    fn stance(
        &mut self,
        f: [&Stroller; 2],
        place: Xform,
        alpha: f32,
        seconds: f32,
    ) -> Option<(Stance, f32)> {
        if let Some((stance, weight)) = reels(f, place, alpha) {
            self.reeled = (stance, weight, 0.0);
            return Some((stance, weight));
        }
        self.lay = f[1].gets_up().and_then(|_| self.lay.or(self.lies));
        let now = stance(f, place, alpha, self.lay).or_else(|| self.flip(f[1], seconds));
        self.reeled.2 += seconds;
        let (last, much, since) = self.reeled;
        let left = much * (1.0 - smooth(since / LETS_GO));
        if left <= 0.0 {
            return now;
        }
        Some(now.map_or((last, left), |(now, weight)| {
            let keys = [(0.0, last), (LETS_GO, now)];
            (Stance::at(&keys, since), det::max(weight, left))
        }))
    }

    /// Up on its hands, or down again: at once if `f` does something else.
    fn flip(&mut self, f: &Stroller, seconds: f32) -> Option<(Stance, f32)> {
        let still = f.motion() == Motion::Idle;
        let all = moves::yoga();
        self.yoga = self.yoga.filter(|&i| still && i < all.len());
        let (to, since, [from, now]) = &mut self.poses;
        if self.yoga != *to {
            // up from standing, or on from where it is
            if to.is_none() {
                *now = moves::handstand()[0].1;
            }
            (*to, *since, *from) = (self.yoga, 0.0, *now);
        }
        *since += seconds;
        if let Some(i) = *to {
            *now = Stance::at(&[(0.0, *from), (POSES, all[i].1)], *since);
            return Some((*now, 1.0));
        }
        if *since < STANDS && *now != Stance::default() {
            return Some((*now, 1.0 - *since / STANDS));
        }
        self.flips &= still;
        let keys = moves::handstand();
        let by = if self.flips { seconds } else { -1.2 * seconds };
        self.flipped = (self.flipped + by).clamp(0.0, keys[keys.len() - 1].0);
        let weight = det::min(self.flipped / 0.3, 1.0);
        (self.flipped > 0.0).then(|| (Stance::at(&keys, self.flipped), weight))
    }

    /// The hands after a blow, as soon as it can have noticed: to where it hurts. One that
    /// staggers needs them for its balance, unless it is hit at the head.
    fn guard(&self, f: &Stroller) -> Option<[(Vec3, f32); 2]> {
        let since = self.struck.1;
        let weight = smooth((since - 0.07) / 0.16) * smooth((1.0 - since) / 0.45);
        let high = f.hit.at.y;
        let staggers = f.act() == Act::Stagger;
        if weight <= 0.0 || !(staggers || f.act() == Act::Stand) || f.hit.push.length() < 0.15 {
            return None;
        }
        let ([x, y, z], much) = match high {
            h if h > HEAD_HIGH => ([0.13, 1.5, 0.27], 0.9),
            h if h > 0.8 && !staggers => ([0.1, 1.08, 0.2], 0.8),
            _ => return None,
        };
        Some([1.0, -1.0].map(|side| (Vec3::new(x * side, y, z), much * weight)))
    }

    /// The hands over the head after a fright, if no motion shows it.
    fn covers(&self, f: &Stroller) -> Option<[(Vec3, f32); 2]> {
        let since = self.fright;
        let weight = smooth(since / 0.2) * smooth((FRIGHT[0] - since) / 0.4);
        let able = f.act() == Act::Stand && !f.ducked && self.gesture.is_none();
        (weight > 0.0 && able)
            .then(|| [1.0, -1.0].map(|side| (Vec3::new(0.1 * side, 1.66, 0.12), weight)))
    }

    /// The arms out to its sides where its feet do not hold, on something narrow and after a blow
    /// that did not make it stagger.
    fn steady(&mut self, f: &Stroller, seconds: f32) -> Option<[(Vec3, f32); 2]> {
        let shaken = self.struck.1 < 0.6 && f.hit.push.length() > 0.15;
        let least = if self.narrow || shaken { 0.8 } else { 0.0 };
        let able = f.act() == Act::Stand && !f.ducked && self.gesture.is_none();
        let wants = if able {
            det::max(least, self.slips.clamp(0.0, 1.0))
        } else {
            0.0
        };
        let (unsure, sways) = &mut self.unsure;
        *unsure += (wants - *unsure) * (1.0 - det::exp(-6.0 * seconds));
        *sways += seconds * (1.5 + 2.0 * f.speed.length());
        let sway = 0.09 * det::sin(*sways) + 0.05 * det::sin(2.3 * *sways);
        (*unsure > 0.02).then(|| {
            [1.0, -1.0].map(|side| (Vec3::new(0.56 * side, 1.12 + sway * side, 0.1), *unsure))
        })
    }

    /// Where its hands go: to both sides of what it holds, or one ahead in a throw.
    fn reach(&mut self, f: &Stroller, place: Xform, seconds: f32) -> Option<[(Goal, f32); 2]> {
        let own = |p: Vec3| place.rotation.inv_rotate(p - place.translation);
        let able = matches!(f.act(), Act::Stand | Act::Fly);
        let holds = self.holds.filter(|_| able);
        let grips = self.grips.filter(|_| able);
        if let Some(grips) = grips {
            let turn = |v: Vec3| place.rotation.inv_rotate(v);
            self.grip.1 = grips.map(|grip| {
                grip.map(|goal| match goal {
                    Goal::Thing {
                        at,
                        out,
                        fingers,
                        curl,
                        squats,
                    } => Goal::Thing {
                        at: own(at),
                        out: turn(out),
                        fingers: turn(fingers),
                        curl,
                        squats,
                    },
                    goal => goal,
                })
            });
        } else if let Some((at, wide)) = holds {
            // a little nearer than its middle; the wrist is a hand's length before the palm
            let at = own(at) - Vec3::new(0.0, 0.0, det::min(0.6 * wide, 0.2) + 0.06);
            let side = Vec3::new(det::min(wide, 0.34) + 0.02, 0.0, 0.0);
            self.grip.1 = [at + side, at - side].map(|at| Some(Goal::Wrist(at)));
        }
        self.exercise(seconds);
        let steady = self.steady(f, seconds);
        // down to a thing on the floor takes longer than to a tool
        let by = match (grips, holds) {
            (Some(_), _) => 1.0 / 0.6,
            (_, Some(_)) => 1.0 / 0.25,
            _ => -1.0 / 0.4,
        };
        self.grip.0 = (self.grip.0 + by * seconds).clamp(0.0, 1.0);
        self.threw = det::max(self.threw - seconds, 0.0);
        let throw = det::sin(core::f32::consts::PI * self.threw / THROW);
        let (hold, [left, right]) = (smooth(self.grip.0), self.grip.1);
        if hold < 0.01 && throw <= 0.0 {
            let hands = self.guard(f).or_else(|| self.covers(f));
            let touch = self.touch(f, hands.is_none(), seconds);
            let wrists = |hands: [(Vec3, f32); 2]| hands.map(|(at, much)| (Goal::Wrist(at), much));
            return hands.map(wrists).or(touch).or(steady.map(wrists));
        }
        let ahead = Vec3::new(-0.12, 1.45, 0.6);
        self.touch(f, false, seconds);
        let hand = |goal: Option<Goal>| {
            (
                goal.unwrap_or(Goal::Wrist(ahead)),
                hold * f32::from(u8::from(goal.is_some())),
            )
        };
        let right = if throw > 0.0 {
            (Goal::Wrist(ahead), throw)
        } else {
            hand(right)
        };
        Some([hand(left), right])
    }

    /// Where that spot is on this figure for that hand, 0 left, 1 right; needs [`Model::limbs`].
    pub fn spot(&self, spot: Spot, hand: usize) -> Option<Goal> {
        let number = Spot::ALL.iter().position(|s| *s == spot)?;
        let (moves, since) = self.stroked[hand];
        let palm = &self.places.spots.get(number)?[hand];
        let tip = &self.places.traces[number][hand];
        let traces = moves == Moves::Traces && !tip.is_empty();
        let (first, strokes) = if traces { tip } else { palm }.split_first()?;
        if moves == Moves::Sweeps && spot == Moves::down(hand)[0] {
            let way = &self.places.sweeps[hand];
            let at = smooth(since / SWEEPS) * (way.len() - 1) as f32;
            let k = (at as usize).min(way.len() - 2);
            return Some(Goal::Between {
                from: way[k],
                to: way[k + 1],
                part: at - k as f32,
            });
        }
        if strokes.is_empty() || !(traces || moves == Moves::Strokes) || since <= 0.0 {
            return Some(*first);
        }
        // slowly out of the middle at first
        let near = smooth(since / 0.8);
        let at = since / STROKES * strokes.len() as f32;
        let k = at as usize;
        let [a, b] = [k, k + 1].map(|k| strokes[k % strokes.len()]);
        Some(mixed(*first, mixed(a, b, at - k as f32), near))
    }

    /// On with the exercises.
    fn exercise(&mut self, seconds: f32) {
        let Some(since) = self.exercises else {
            return;
        };
        let mut left = since;
        let now = spots::EXERCISES.iter().find(|e| {
            let [a, b] = e.moves.map(|m| LASTS[m as usize]);
            left -= det::max(a, b);
            left < 0.0
        });
        self.exercises = now.map(|_| since + seconds);
        (self.touches, self.moves) = now.map_or_else(Default::default, |e| (e.touches, e.moves));
    }

    /// Each hand on its way to the spot it shall touch, or back; at once back if it is not `free`.
    fn touch(&mut self, f: &Stroller, free: bool, seconds: f32) -> Option<[(Goal, f32); 2]> {
        let able = free && f.act() == Act::Stand && self.gesture.is_none() && self.flipped == 0.0;
        let hands = [0, 1].map(|i| {
            let wants = self.touches[i].filter(|_| able);
            let (spot, part) = self.touching[i].or(wants.map(|spot| (spot, 0.0)))?;
            // behind the back the way is twice as long
            let far = matches!(spot, Spot::Blades | Spot::Spine);
            let lasts = if far { 2.0 } else { 1.0 } * TOUCHES;
            let by = if wants == Some(spot) { 1.0 } else { -1.2 } * seconds / lasts;
            let part = (part + by).clamp(0.0, 1.0);
            self.touching[i] = (part > 0.0).then_some((spot, part));
            // it leaves from where it is
            let (moves, since) = &mut self.stroked[i];
            if part <= 0.0 || *since <= 0.0 {
                (*moves, *since) = (self.moves[i], 0.0);
            }
            if part >= 1.0 && *moves == self.moves[i] {
                *since += seconds;
            }
            Some((self.spot(spot, i)?, smooth(part)))
        });
        let none = (Goal::Wrist(Vec3::default()), 0.0);
        (hands != [None; 2]).then(|| hands.map(|h| h.unwrap_or(none)))
    }
}

/// `t` from 0 to 1 with a soft start and end.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much earlier the way up begins if it is known how it lies, in the seconds of its keys.
const GATHERS: f32 = GATHER as f32 / TICKS_PER_SECOND as f32;
/// Seconds a hand takes to a spot of the body.
const TOUCHES: f32 = 0.7;
/// How far one leans back for a `load` in kilograms times how far before the feet it is, in
/// radians: a trunk of 40 kilograms has its middle 0.3 above the hips. The other half the hips and
/// ankles do, which does not show.
pub fn leans(load: f32) -> f32 {
    det::min(0.5 * load / (40.0 * 0.3), 0.3)
}

/// Seconds one stroke takes, there and back.
const STROKES: f32 = 2.4;
/// Seconds a sweep takes.
const SWEEPS: f32 = 9.0;
/// Seconds an exercise takes, one with a stroke, with a sweep and with a trace; of two at once the
/// longer.
const LASTS: [f32; 4] = [1.8, 6.0, 11.0, 7.0];

/// The place between two on the same joint.
fn mixed(a: Goal, b: Goal, t: f32) -> Goal {
    let (
        Goal::Body {
            joint,
            at,
            out,
            with,
        },
        Goal::Body {
            at: to, out: turns, ..
        },
    ) = (a, b)
    else {
        return b;
    };
    Goal::Body {
        joint,
        at: at + (to - at) * t,
        out: (out + (turns - out) * t).normalized(),
        with,
    }
}
/// Seconds in which the posture of a stagger goes over into the next.
const LETS_GO: f32 = 0.2;

/// The posture of one that staggers, and how much of it.
fn reels([a, b]: [&Stroller; 2], place: Xform, alpha: f32) -> Option<(Stance, f32)> {
    let now = b.reels()?;
    let was = a.reels().unwrap_or(now);
    let mix = |a: Vec2, b: Vec2| a + (b - a) * alpha;
    let own = |p: Vec2| {
        let p = Vec3::new(p.x, place.translation.y, p.y);
        place.rotation.inv_rotate(p - place.translation)
    };
    let mut feet = [0, 1].map(|i| own(mix(was.feet[i], now.feet[i])));
    let (foot, part) = now.lifts();
    let up = det::sin(core::f32::consts::PI * part);
    feet[foot].y += 0.12 * up;
    let mut toes = [0.0; 2];
    toes[foot] = 0.5 * up;
    let under = own(mix(was.under, now.under));
    let lean = Vec2::new(-under.x, -under.z);
    let time = (b.since as f32 + alpha) / TICKS_PER_SECOND as f32;
    let calm = now.calm as f32 / CALM_TICKS as f32;
    let weight = smooth(time / 0.12) * smooth(1.6 * (1.0 - calm));
    Some((moves::reels(feet, toes, lean, time), weight))
}

/// The posture of a figure that climbs or gets up, seen from its `place`, and how much of it.
fn stance(
    [a, b]: [&Stroller; 2],
    place: Xform,
    alpha: f32,
    lay: Option<Stance>,
) -> Option<(Stance, f32)> {
    let between = |a: Option<f32>, b: f32| a.map_or(b, |a| a + (b - a) * alpha);
    if let Some((from, rise, t)) = b.climb() {
        let t = between(a.climb().map(|c| c.2), t);
        let keys = moves::climb(rise);
        let end = keys[keys.len() - 1].0;
        let by = place.rotation.inv_rotate(from - place.translation);
        let weight = smooth(t * end / 0.2) * smooth((1.0 - t) * end / 0.25);
        return Some((Stance::at(&keys, t * end).moved(by), weight));
    }
    if let Some(t) = b.kneels() {
        let t = between(a.kneels(), t);
        let keys = moves::knees();
        let end = keys[keys.len() - 1].0;
        let weight = smooth(t * end / 0.12) * smooth((1.0 - t) * end / 0.3);
        return Some((Stance::at(&keys, t * end), weight));
    }
    let (t, front) = b.gets_up()?;
    let t = between(a.gets_up().map(|g| g.0), t);
    let mut keys = if front {
        moves::from_front()
    } else {
        moves::from_back()
    };
    let end = keys[keys.len() - 1].0;
    let mut time = t * end;
    if let Some(lay) = lay {
        // from how it lies straight to its first support
        keys[0] = (-GATHERS, lay);
        time -= GATHERS * (1.0 - b.gathers());
    }
    Some((Stance::at(&keys, time), smooth((1.0 - t) * end / 0.3)))
}

/// What happens to it shows on its face.
fn mood(f: &Stroller) -> Option<Mood> {
    if f.spent > 0.75 {
        return Some(Mood::Fear);
    }
    let [_, up, stands] = BLAST_TICKS;
    match f.act() {
        Act::Blast => Some(match f.motion() {
            _ if f.since < 25 => Mood::Fear,
            Motion::GetUp if f.since > (up + stands) / 2 => Mood::Sad,
            Motion::Rise if f.since > (up + stands) / 2 => Mood::Angry,
            _ => Mood::Pain,
        }),
        Act::Stagger => Some(Mood::Fear),
        Act::Swim => None,
        Act::Kneel => Some(Mood::Pain),
        // it has to pull itself up
        Act::Climb => (f.climb()?.1 > 0.6).then_some(Mood::Angry),
        Act::Fly => (f.rise < -3.5).then_some(Mood::Fear),
        // up there
        Act::Stand => (f.pos.y > 0.3 && f.since < 100).then_some(Mood::Happy),
    }
}

/// Speed of the air from the blast that throws `f`.
pub fn gust(f: &Stroller) -> Vec3 {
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
