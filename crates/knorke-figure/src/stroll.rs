//! A figure to steer: walks, runs, ducks, jumps, climbs, swims and is thrown over by a blast.
//!
//! [`Stroller`] is the simulation: one [`Wish`] per tick in, [`Stroller::motion`] says what
//! the body does, the game's [`Ground`] what it stands on and bumps into. World space of
//! `knorke-scene3d`; yaw 0 looks along +z, as a figure is modelled.

use knorke_math::{Vec2, Vec3, det};
use knorke_types::{Reader, Snapshot, SnapshotError, Writer, by_fields, splitmix64, unit_f32};

/// Ticks a second the figure is made for.
pub const TICKS_PER_SECOND: u64 = 60;
const TICKS: f32 = TICKS_PER_SECOND as f32;
const DT: f32 = 1.0 / TICKS;
const TAU: f32 = core::f32::consts::TAU;
/// From this height on a blow hits the head. The picture has its own, for this builds without it.
const HEAD_HIGH: f32 = 1.42;
#[cfg(feature = "body")]
const _: () = assert!(HEAD_HIGH == knorke_animation::HEAD_HIGH);

/// Units a second when ducked, walking and running.
pub const SPEEDS: [f32; 3] = [1.0, 1.5, 4.2];
/// Up to which heights a crate is a step, a high step with a hand on the knee and is climbed
/// with both hands on its edge, and the ticks each takes.
pub const CLIMBS: [(f32, u32); 3] = [(0.55, 66), (0.85, 93), (f32::INFINITY, 135)];
/// How far before a crate a climb starts, and how far ahead from there it ends.
pub const CLIMB_FROM: f32 = 0.55;
/// See [`CLIMB_FROM`].
pub const CLIMB: f32 = 0.95;
/// Ticks a blast throws the figure, and until it gets up and stands again.
pub const BLAST_TICKS: [u32; 3] = [50, 135, 311];
/// Ticks before it gets up in which the lying body gathers itself, and before it stands in
/// which it is all in its motion again.
pub(crate) const GATHER: u32 = 45;
const STAND: u32 = 20;

/// Half its width.
pub const RADIUS: f32 = 0.3;
/// What pulls it down, unless its [`Ground`] says otherwise.
pub const GRAVITY: f32 = 9.81;
/// Speed upwards of a jump: half a metre high.
const JUMP: f32 = 3.2;
/// An edge this low is a step.
pub const STEP: f32 = 0.2;
/// The highest crate it climbs.
pub const REACH: f32 = 1.3;
/// Units a second a figure on the floor and one in the air change their speed by, per second.
const GRIP: [f32; 2] = [14.0, 3.0];
/// Units a second it gives up per second before an obstacle, and how far before it stands.
const BRAKE: f32 = 10.0;
const GAP: f32 = 0.2;
/// Radians a second it turns.
const TURN: f32 = 9.0;
/// Where this little of its hold is left, whoever runs on slips: it goes as fast as this.
/// Without pressing on it slides across on its feet.
pub const SLIPS: (f32, f32) = (0.3, 2.5);
/// Ticks a landing shows.
const LAND_TICKS: u32 = 60;
/// Ticks on its knees until it stands again.
pub const KNEEL_TICKS: u32 = 186;
/// Speeds a blow gives the body from which on it needs a step, goes to its knees if it takes the
/// breath, and falls if it takes the legs away.
///
/// A body leans over like a pendulum turned up: at speed v its weight gets v·√(l/g) ≈ 0.32 v
/// ahead of the feet (Hof, "The condition for dynamic stability", 2005). A foot is good for a
/// tenth of a metre, two quick steps for about 0.6. The rest is chosen, not measured.
pub const BLOWS: [f32; 3] = [0.35, 1.4, 1.9];
/// From this speed on no step helps. Up to there it staggers, and what its feet can reach decides.
const HOPELESS: f32 = 2.6;
/// How fast it tips over once its weight is off its feet: the root of gravity by the height of its
/// middle (the pendulum of [`BLOWS`]), per second.
const TIPS: f32 = 3.2;
/// How far off the middle of its feet it can still hold its weight without a step.
const SOLE: f32 = 0.1;
/// Ticks until it notices that it tips over, and ticks a quick step takes.
const NOTICES: u32 = 5;
pub(crate) const STRIDE_TICKS: u32 = 11;
/// How far such a step gets, at worst and at best, and how far beside its aim it may land.
const STRIDES: [f32; 2] = [0.55, 0.95];
const MISSES: f32 = 0.09;
/// Its weight this far off its feet, some 37 degrees, it does not catch itself any more; nor
/// after so many steps.
const LOST: f32 = 0.58;
const MOST_STRIDES: u32 = 7;
/// Slower than that it goes down to its knees and does not fall flat.
const SINKS: f32 = 1.5;
/// What throws the body over its feet when it falls after all, on top of the speed it has.
const TRIPS: f32 = 0.5;
/// Half as far as its feet are apart.
const HIP: f32 = 0.11;
/// Ticks from when it has caught itself until it stands as before.
pub(crate) const CALM_TICKS: u32 = 24;
/// How much worse than from behind at the chest it is from the front, for steps back are
/// short; against the legs; at the head; and on one leg, running or in the air.
const WORSE: [f32; 4] = [1.2, 1.6, 1.2, 1.25];
/// Below this height a blow takes the legs away, and up to where it takes the breath.
const LOW: f32 = 0.6;
const BELLY: f32 = 1.15;
/// The height of its middle: hit below, it falls the other way than it is thrown.
const MIDDLE: f32 = 0.87;
/// The fastest it is thrown.
const FASTEST: f32 = 6.0;
/// Units a second it loses per second on its feet, on its knees and sliding on the floor.
const HALTS: [f32; 3] = [2.0, 2.2, 5.0];
/// Height above its feet at which a push throws the body over the feet.
pub const TOPPLES: f32 = 1.06;
/// What a shove from behind and a blast give it: ahead and up.
const SHOVE: [f32; 2] = [1.46, 0.0];
const THROWN: [f32; 2] = [-3.6, 1.5];

/// Units a second when swimming, and with [`Wish::run`].
pub const SWIMS: [f32; 2] = [0.8, 1.3];
/// Water this deep makes it swim, and this shallow stand up again; between them it goes on
/// with what it does, or each wave would change it.
const DEEP: [f32; 2] = [1.4, 1.2];
/// How far below the surface its feet would be if it stood, treading water and swimming on:
/// upright the water reaches its chin, stretched out its back.
const FLOATS: [f32; 2] = [1.42, 1.04];
/// Units a second a swimmer changes its speed by, per second.
const PADDLES: f32 = 2.2;
/// Units a second it dives, comes up by itself, and comes up with [`Wish::jump`].
const DIVES: [f32; 3] = [1.0, 0.7, 1.6];
/// Water over the floor a diver needs.
const ROOM: f32 = 0.45;
/// Drag of a standing person in a flow, measured on three (Endoh and Takahashi, "Numerically
/// Modeling Personnel Danger on a Promenade Breakwater due to Overtopping Waves", 1994), and
/// how much of the weight their shoes held.
const DRAG: f32 = 1.1;
const SHOES: f32 = 0.37;
/// The one they threw over with 14 kgf at 1.65 m/s: kilograms, and how wide the legs up to
/// where and the trunk above up to where are, so that half a metre of water gives that force.
const MASS: f32 = 65.0;
const LEGS: [f32; 2] = [0.18, 0.8];
const TRUNK: [f32; 2] = [0.35, 1.65];
/// The same heights on its knees.
const KNEES: [f32; 2] = [0.4, 1.2];
/// How far from its weight the edge is that it tips over. Fitted to where people of 57 to 68
/// kilograms lost their hold (Karvonen et al. 2000, Jonkman and Penning-Rowsell 2008, table 2
/// of Arrighi et al., "Hydrodynamics of pedestrians' instability in floodwaters", 2017).
const FEET: f32 = 0.09;
/// How much of the flow's force is left for one that ducks under it. Chosen, not measured.
const UNDER: f32 = 0.35;
/// How much of a roller's speed takes a swimmer along: some of the body hangs below it.
const ROLLS: f32 = 0.6;
/// Kilograms per cubic metre of sea water.
const SEA: f32 = 1025.0;
/// Seconds of air it has, at rest and moving: the means of 50 untrained people (Sadler et al.,
/// "Safety proposals for freediving time limits", 2020), and seconds it takes to get it back.
const AIR: [f32; 3] = [57.0, 46.0, 60.0];
/// How far it dives until its mouth is under water.
const MOUTH: f32 = 0.3;
/// It does not dive again before it has this much of it back.
const BREATH: f32 = 0.15;
/// How stiffly water holds it up and how much it brakes, up and down.
const BUOYS: [f32; 2] = [30.0, 9.0];
/// How much slower it wades up to its chest, and how much of the water's flow takes it along
/// there; swimming goes with all of it.
const WADES: [f32; 2] = [0.6, 0.35];

/// What the player wants for one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    /// Where to, as (x, z) in the world; 1 long is full speed.
    pub go: Vec2,
    /// Keep looking that way, as (x, z), and walk ahead, back and sideways slowly; 0 long: look
    /// where it goes.
    pub face: Vec2,
    /// Run.
    pub run: bool,
    /// Duck; swimming: dive.
    pub duck: bool,
    /// Jump, or climb what is ahead; diving: come up faster.
    pub jump: bool,
    /// An explosion right ahead.
    pub blast: bool,
    /// A shove from behind.
    pub shove: bool,
}

/// What a figure is in the middle of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Act {
    /// On its feet.
    #[default]
    Stand,
    /// In the air.
    Fly,
    /// Up a crate.
    Climb,
    /// Knocked over, lying and getting up.
    Blast,
    /// Tips over and steps after its weight, until it has caught itself or falls.
    Stagger,
    /// Knocked down to its knees, and up again.
    Kneel,
    /// In water too deep to stand.
    Swim,
}

/// Something that hits a figure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    /// The speed it gives the whole body: its momentum by the mass of both.
    pub push: Vec3,
    /// Where, as seen from between the feet; the axes are the world's.
    pub at: Vec3,
}

/// What the body shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Motion {
    Idle,
    Walk,
    /// Walking without turning that way.
    Back,
    Left,
    Right,
    Run,
    DuckIdle,
    DuckWalk,
    Jump,
    Fall,
    Land,
    Climb,
    Thrown,
    Lie,
    GetUp,
    /// Falling on its front, then up from there.
    Shoved,
    Rise,
    /// On its knees.
    Kneel,
    /// Treading water.
    Float,
    Swim,
}

impl Motion {
    /// All of them, in the order of their numbers.
    pub const ALL: [Self; 20] = [
        Self::Idle,
        Self::Walk,
        Self::Back,
        Self::Left,
        Self::Right,
        Self::Run,
        Self::DuckIdle,
        Self::DuckWalk,
        Self::Jump,
        Self::Fall,
        Self::Land,
        Self::Climb,
        Self::Thrown,
        Self::Lie,
        Self::GetUp,
        Self::Shoved,
        Self::Rise,
        Self::Kneel,
        Self::Float,
        Self::Swim,
    ];
}

/// The figure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stroller {
    /// Where its feet are.
    pub pos: Vec3,
    /// The way it looks.
    pub yaw: f32,
    /// Units a second, as (x, z).
    pub speed: Vec2,
    /// Units a second upwards.
    pub rise: f32,
    /// Ducked.
    pub ducked: bool,
    /// Keeps looking one way, see [`Wish::face`].
    faces: bool,
    /// 0 to 6, see [`Stroller::act`].
    act: u8,
    /// Ticks in this act.
    pub since: u32,
    /// Where a climb starts and ends.
    from: Vec3,
    to: Vec3,
    /// Came down from a jump and not from an edge or a climb.
    landed: bool,
    /// Falls on its front, not on its back.
    ahead: bool,
    /// What hit it last.
    pub hit: Hit,
    /// How many times it was hit.
    pub hits: u32,
    /// How far it has dived.
    pub sunk: f32,
    /// Units a second the water shoves it along, as (x, z).
    pub shoved: Vec2,
    /// The speed the water has given it so far that its feet could not hold, as (x, z).
    pressed: Vec2,
    /// How much of its air it has used, 0 to 1.
    pub spent: f32,
    reel: Reel,
}

/// The feet of one that staggers, as (x, z) in the world.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Reel {
    /// Left and right.
    pub feet: [Vec2; 2],
    /// The middle of what carries it.
    pub under: Vec2,
    /// The foot that steps or has stepped last, where from, and for how many ticks; 0: both are
    /// on the ground.
    foot: u8,
    from: Vec2,
    swing: u32,
    /// Steps so far.
    steps: u32,
    /// Ticks since it has caught itself.
    pub calm: u32,
}

impl Reel {
    /// The foot in the air and how far on its way it is, 0 to 1.
    #[cfg(feature = "body")]
    pub(crate) fn lifts(&self) -> (usize, f32) {
        let part = self.swing as f32 / STRIDE_TICKS as f32;
        (usize::from(self.foot), part)
    }
}

by_fields! {
    Stroller { pos, yaw, speed, rise, ducked, faces, act, since, from, to, landed, ahead, hit, hits, sunk, shoved, pressed, spent, reel };
    Reel { feet, under, foot, from, swing, steps, calm };
    Hit { push, at };
    Wish { go, face, run, duck, jump, blast, shove };
}

/// The way `yaw` looks, as (x, z).
pub fn heading(yaw: f32) -> Vec2 {
    let (s, c) = det::sin_cos(yaw);
    Vec2::new(s, c)
}

/// How far one leans back for a `load` in kilograms times how far before the feet it is, in
/// radians: a trunk of 40 kilograms has its middle 0.3 above the hips. The other half the hips and
/// ankles do, which does not show.
pub fn leans_back(load: f32) -> f32 {
    det::min(0.5 * load / (40.0 * 0.3), 0.3)
}

impl Stroller {
    /// Standing at `pos`, looking along `yaw`.
    pub fn at(pos: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            yaw,
            ..Self::default()
        }
    }

    /// What it is in the middle of.
    pub fn act(&self) -> Act {
        match self.act {
            1 => Act::Fly,
            2 => Act::Climb,
            3 => Act::Blast,
            4 => Act::Stagger,
            5 => Act::Kneel,
            6 => Act::Swim,
            _ => Act::Stand,
        }
    }

    fn begin(&mut self, act: Act) {
        (self.act, self.since) = (act as u8, 0);
    }

    /// Where the climb it is in began, how high it goes and how far it is, 0 to 1.
    pub fn climb(&self) -> Option<(Vec3, f32, f32)> {
        let rise = self.to.y - self.from.y;
        let part = || self.since as f32 / self.climb_ticks() as f32;
        (self.act() == Act::Climb).then(|| (self.from, rise, part()))
    }

    fn climb_ticks(&self) -> u32 {
        let rise = self.to.y - self.from.y;
        let kind = CLIMBS.iter().find(|c| rise < c.0);
        kind.unwrap_or(&CLIMBS[2]).1
    }

    /// How far it is on its way up from the floor, 0 to 1, and whether from its front; from
    /// when its body gathers itself.
    pub fn gets_up(&self) -> Option<(f32, bool)> {
        let [_, up, stands] = BLAST_TICKS;
        (self.act() == Act::Blast && self.since >= up - GATHER).then(|| {
            let part = self.since.saturating_sub(up) as f32 / (stands - up) as f32;
            (part, self.ahead)
        })
    }

    /// How far it has gathered itself for that, 0 to 1.
    #[cfg(feature = "body")]
    pub(crate) fn gathers(&self) -> f32 {
        let since = (self.since + GATHER).saturating_sub(BLAST_TICKS[1]);
        det::min(since as f32 / GATHER as f32, 1.0)
    }

    /// From its fall until it stands: how far it is on its way back into its motion, 0 to 1.
    pub fn limp(&self) -> Option<f32> {
        let [_, up, stands] = BLAST_TICKS;
        let part = |from: u32, long: u32| {
            det::min(self.since.saturating_sub(from) as f32 / long as f32, 1.0)
        };
        // most of the way at first; the rest once it is on its feet, for on its way up it still
        // has to keep out of what stands there
        (self.act() == Act::Blast)
            .then(|| 0.8 * part(up - GATHER, GATHER) + 0.2 * part(stands - STAND, STAND))
    }

    /// How far it is on its way down to its knees and up, 0 to 1.
    pub fn kneels(&self) -> Option<f32> {
        (self.act() == Act::Kneel).then(|| self.since as f32 / KNEEL_TICKS as f32)
    }

    /// Its feet while it staggers.
    #[cfg(feature = "body")]
    pub(crate) fn reels(&self) -> Option<Reel> {
        (self.act() == Act::Stagger).then_some(self.reel)
    }

    /// How fast it gets on, in the current too.
    fn way(&self) -> Vec2 {
        self.speed + self.shoved
    }

    /// See [`Stroller::speed`]; with what the water adds, for the pace of its feet.
    pub fn pace(&self) -> f32 {
        if self.act() == Act::Swim {
            return self.speed.length();
        }
        self.way().length()
    }

    /// The motion for going on without turning that way.
    fn steps(&self) -> Motion {
        let way = self.way();
        let speed = way.length();
        let ahead = heading(self.yaw);
        // as seen from above, its left is on this side of the way it looks
        let left = Vec2::new(ahead.y, -ahead.x).dot(way);
        match (ahead.dot(way), left) {
            (ahead, _) if ahead > 0.6 * speed => Motion::Walk,
            (ahead, _) if ahead < -0.6 * speed => Motion::Back,
            (_, left) if left > 0.0 => Motion::Left,
            _ => Motion::Right,
        }
    }

    /// What the body shows.
    pub fn motion(&self) -> Motion {
        let speed = self.pace();
        // the current moves its feet, wherever it looks
        let shoved = self.shoved.length() > 0.15;
        match self.act() {
            Act::Fly if self.landed => Motion::Jump,
            Act::Fly => Motion::Fall,
            Act::Climb => Motion::Climb,
            Act::Blast if self.ahead => match self.since {
                t if t < BLAST_TICKS[1] => Motion::Shoved,
                _ => Motion::Rise,
            },
            Act::Blast if self.since < BLAST_TICKS[0] => Motion::Thrown,
            Act::Blast if self.since < BLAST_TICKS[1] => Motion::Lie,
            Act::Blast => Motion::GetUp,
            Act::Kneel => Motion::Kneel,
            Act::Swim if speed > 0.2 || self.sunk > 0.25 => Motion::Swim,
            Act::Swim => Motion::Float,
            // its feet are where they step to, see `Stroller::reels`
            Act::Stagger if !shoved => Motion::Idle,
            Act::Stagger => self.steps(),
            Act::Stand => match (self.ducked, speed > 0.15) {
                (true, false) => Motion::DuckIdle,
                (true, true) => Motion::DuckWalk,
                (false, false) if self.landed && self.since < LAND_TICKS => Motion::Land,
                (false, false) => Motion::Idle,
                (false, true) if speed > 0.5 * (SPEEDS[1] + SPEEDS[2]) => Motion::Run,
                (false, true) if self.faces || shoved => self.steps(),
                (false, true) => Motion::Walk,
            },
        }
    }
}

/// The water at a place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Water {
    /// Height of its surface, waves and all.
    pub level: f32,
    /// Units a second it flows in the mean from the ground up, as (x, z). Enough of it knocks
    /// over who stands.
    pub flow: Vec2,
    /// How much faster its top goes, such as the roller of a breaker: it takes along who swims.
    pub rolls: Vec2,
}

/// What a [`Stroller`] walks on and bumps into.
pub trait Ground {
    /// What pulls it down.
    fn gravity(&self) -> f32 {
        GRAVITY
    }

    /// How well its feet hold at `pos`: 1 on a floor, near 0 on ice.
    fn grip(&self, _pos: Vec3) -> f32 {
        1.0
    }

    /// Height of what carries feet at `pos`.
    fn height(&self, pos: Vec3) -> f32;

    /// Where it ends up, as (x, z), when it moves from `pos` by `step`.
    fn slide(&self, pos: Vec3, step: Vec2) -> Vec2;

    /// What is in its way within `far` from `pos` along `way` (1 long): how far off, and the way
    /// out of it, as (x, z) and 1 long.
    fn ahead(&self, _pos: Vec3, _way: Vec2, _far: f32) -> Option<(f32, Vec2)> {
        None
    }

    /// The water at `pos`, if there is any.
    fn water(&self, _pos: Vec3) -> Option<Water> {
        None
    }

    /// The climb onto what is right ahead: where it starts and ends.
    fn climb(&self, pos: Vec3, yaw: f32) -> Option<(Vec3, Vec3)>;
}

/// `go` no longer than 1.
fn clipped(go: Vec2) -> Vec2 {
    let far = go.length();
    if far.is_finite() {
        go * (1.0 / det::max(far, 1.0))
    } else {
        Vec2::ZERO
    }
}

impl Stroller {
    /// Does what `w` wants for one tick.
    pub fn apply(&mut self, w: &Wish, ground: &impl Ground) {
        let f = &mut *self;
        f.since += 1;
        let water = ground.water(f.pos).filter(|w| w.level.is_finite());
        let deep = water.map_or(0.0, |w| det::max(w.level - ground.height(f.pos), 0.0));
        f.floats(water, deep);
        if let Some(water) = water {
            f.braves(water, deep);
        }
        if (w.blast || w.shove) && matches!(f.act(), Act::Stand | Act::Fly) {
            let [ahead, up] = if w.blast { THROWN } else { SHOVE };
            let way = heading(f.yaw) * ahead;
            f.throw(Hit {
                push: Vec3::new(way.x, up, way.y),
                at: Vec3::new(0.0, TOPPLES, 0.0),
            });
        }
        match f.act() {
            Act::Climb => {
                let ticks = f.climb_ticks();
                let t = f.since as f32 / ticks as f32;
                let path = f.from + (f.to - f.from) * t;
                // the first steps bring it to where the motion starts
                f.pos += (path - f.pos) * det::min(0.2 + 2.0 * t, 1.0);
                if f.since >= ticks {
                    f.pos = f.to;
                    f.landed = false;
                    f.begin(Act::Stand);
                }
            }
            Act::Blast => {
                // nobody stays lying under water
                let [thrown, up, _] = BLAST_TICKS;
                if deep > 0.5 && f.since > thrown && f.since + 3 < up - GATHER {
                    f.since += 2;
                }
                // through the air first, then over the floor: its middle comes down half a metre
                let up = f.hit.push.y;
                let flies = (up + (up * up + GRAVITY).sqrt()) / GRAVITY;
                if f.since as f32 * DT > flies {
                    f.halt(HALTS[2] * ground.grip(f.pos));
                }
                // One knocked over sideways gets up the way it lies: with its head behind it on
                // its back, ahead on its front.
                if f.since > BLAST_TICKS[0] {
                    let over = if f.ahead == (f.hit.at.y > MIDDLE) {
                        1.0
                    } else {
                        -1.0
                    };
                    f.turn(Vec2::new(f.hit.push.x, f.hit.push.z) * over);
                }
                // as long as it slides it does not get up
                if f.since == BLAST_TICKS[1] - GATHER && f.speed.length() > 0.3 {
                    f.since -= 1;
                }
                if f.since >= BLAST_TICKS[2] {
                    f.landed = false;
                    f.begin(Act::Stand);
                }
                f.drift(ground);
            }
            Act::Stagger => {
                f.stagger(ground.grip(f.pos).clamp(0.2, 1.0));
                if f.shoved != Vec2::ZERO {
                    // water slows down what tips over in it
                    f.halt(HALTS[0]);
                }
                f.drift(ground);
            }
            Act::Kneel => {
                f.halt(HALTS[1] * ground.grip(f.pos));
                if f.since >= KNEEL_TICKS {
                    f.landed = false;
                    f.begin(Act::Stand);
                }
                f.drift(ground);
            }
            Act::Swim => {
                let go = clipped(w.go);
                f.speed = f.nearer(go * SWIMS[usize::from(w.run)], PADDLES);
                if go.length() > 0.1 {
                    f.turn(go);
                }
                let [down, up, faster] = DIVES;
                let out = f.spent >= 1.0;
                let dives = w.duck && !out && (f.sunk > MOUTH || f.spent < 1.0 - BREATH);
                f.sunk += DT
                    * match (dives, w.jump || out) {
                        (true, _) => down,
                        (_, true) => -faster,
                        _ => -up,
                    };
                f.sunk = f
                    .sunk
                    .clamp(0.0, det::max(deep - FLOATS[1] + 1.0 - ROOM, 0.0));
                f.drift(ground);
            }
            act @ (Act::Stand | Act::Fly) => {
                let stands = act == Act::Stand;
                let go = clipped(w.go);
                if stands {
                    f.ducked = w.duck;
                }
                f.faces = w.face.length() > 0.1;
                let look = if f.faces { w.face } else { go };
                let speed = SPEEDS[if f.ducked || f.faces {
                    0
                } else {
                    1 + usize::from(w.run)
                }];
                let wades = det::min(deep / DEEP[0], 1.0);
                let mut goal = go * speed * (1.0 - WADES[0] * wades);
                // it slows down before what it cannot push away: a body leans ahead of its feet and
                // a knee swings ahead of the body
                let fast = goal.length();
                let far = GAP + fast * fast / (2.0 * BRAKE);
                let goes = stands && fast > 1e-3;
                let way = goal * (1.0 / det::max(fast, 1e-3));
                if let Some((off, out)) = goes.then(|| ground.ahead(f.pos, way, far)).flatten() {
                    let most = (2.0 * BRAKE * det::max(off - GAP, 0.0)).sqrt();
                    // along a wall it goes on
                    goal += out * det::max(-goal.dot(out) - most, 0.0);
                }
                let hold = if stands { ground.grip(f.pos) } else { 1.0 };
                if hold < SLIPS.0 && fast > SLIPS.1 && f.speed.length() > SLIPS.1 {
                    // the feet go ahead and it falls on its back
                    f.throw(Hit {
                        push: Vec3::new(f.speed.x, 0.0, f.speed.y),
                        at: Vec3::new(0.0, 0.1, 0.0),
                    });
                    return;
                }
                f.speed = f.nearer(goal, GRIP[usize::from(!stands)] * hold);
                if look.length() > 0.1 {
                    f.turn(look);
                }
                if stands && w.jump {
                    if let Some((from, to)) = ground.climb(f.pos, f.yaw) {
                        (f.from, f.to, f.speed, f.ducked) = (from, to, Vec2::ZERO, false);
                        let ahead = to - from;
                        f.yaw = det::atan2(ahead.x, ahead.z);
                        f.begin(Act::Climb);
                        return;
                    }
                    (f.rise, f.landed, f.ducked) = (JUMP, true, false);
                    f.begin(Act::Fly);
                }
                f.drift(ground);
            }
        }
        f.shoved = Vec2::ZERO;
        if let Some(water) = water {
            f.carried(water, deep, ground);
        }
        let moves = f.speed.length() > 0.2;
        f.spent += if f.submerged(deep) {
            DT / AIR[usize::from(moves)]
        } else {
            -DT / AIR[2]
        };
        f.spent = f.spent.clamp(0.0, 1.0);
    }

    /// Its speed after a tick of changing towards `goal` by at most `most` a second.
    fn nearer(&self, goal: Vec2, most: f32) -> Vec2 {
        let change = goal - self.speed;
        let (most, much) = (most * DT, change.length());
        self.speed
            + if much > most {
                change * (most / much)
            } else {
                change
            }
    }

    /// Starts to swim where the water gets too deep, and stands up where it no longer is.
    fn floats(&mut self, water: Option<Water>, deep: f32) {
        let under = water.map_or(0.0, |w| w.level - self.pos.y);
        match self.act() {
            // from a jump it dives in first
            Act::Stand | Act::Fly | Act::Stagger if deep > DEEP[0] && under > FLOATS[1] => {
                (self.ducked, self.sunk) = (false, 0.0);
                self.begin(Act::Swim);
            }
            Act::Swim if deep < DEEP[1] => {
                (self.landed, self.rise, self.sunk) = (false, 0.0, 0.0);
                self.begin(Act::Stand);
            }
            _ => {}
        }
    }

    /// Whether its head is in water `deep` over the ground.
    fn submerged(&self, deep: f32) -> bool {
        let mouth = match self.act() {
            Act::Swim => return self.sunk > MOUTH,
            Act::Blast => 0.4,
            Act::Kneel => 0.95,
            _ if self.ducked => 0.9,
            _ => 1.5,
        };
        deep > mouth
    }

    /// Water flows against it as it stands: what its feet do not hold of that force gives it
    /// speed, and when that is too much for them it is a blow.
    fn braves(&mut self, water: Water, deep: f32) {
        // over one who ducks right under it the wave goes away
        let over = self.ducked && self.submerged(deep);
        if over || !matches!(self.act(), Act::Stand | Act::Stagger | Act::Kneel) {
            self.pressed = Vec2::ZERO;
            return;
        }
        // who steps goes along with it
        let steps = self.act() != Act::Stand;
        let flow = water.flow - if steps { self.speed } else { Vec2::ZERO };
        let fast = flow.length();
        if !(fast.is_finite() && deep > 0.0) {
            return;
        }
        // on its knees it is lower, and the water carries more of it
        let [hip, top] = if self.act() == Act::Kneel {
            KNEES
        } else {
            [LEGS[1], TRUNK[1]]
        };
        let area = |high: f32| LEGS[0] * det::min(high, hip) + TRUNK[0] * det::max(high - hip, 0.0);
        let deep = det::min(deep, top);
        let dry = 1.0 - area(deep) / area(top);
        let lee = if self.ducked { UNDER } else { 1.0 };
        // Where only the top flows it presses more than the mean does, for the force goes with the
        // square: a share f as fast as the wave c has the mean f c, but the mean square f c c.
        let even = fast * fast;
        let top = det::max(flow.dot(water.rolls), 0.0);
        let force = 0.5 * SEA * DRAG * area(deep) * (even + top) * lee;
        let middle = deep * (0.5 + 0.3 * top / det::max(even + top, 1e-6));
        self.leans(flow * (force / det::max(fast, 1e-6)), middle, dry);
    }

    /// A jet or a strong wind presses on it with `force` newtons at `high` over its feet. Call it
    /// once a tick, also with no force: then it finds its balance again.
    pub fn press(&mut self, force: Vec2, high: f32) {
        if !matches!(self.act(), Act::Stand | Act::Stagger | Act::Kneel) {
            self.pressed = Vec2::ZERO;
        } else if force.length().is_finite() {
            self.leans(force, high.clamp(0.1, 1.7), 1.0);
        }
    }

    /// `force` pushes it at the height `middle`; `dry` of its weight is on its feet.
    fn leans(&mut self, force: Vec2, middle: f32, dry: f32) {
        let tips = FEET / middle;
        let holds = det::min(tips, SHOES) * MASS * GRAVITY * dry;
        let much = force.length();
        let gains = (much - holds) / MASS;
        if gains <= 0.0 {
            let left = self.pressed.length();
            let less = det::max(left - HALTS[0] * DT, 0.0);
            self.pressed *= less / det::max(left, 1e-6);
            return;
        }
        self.pressed += force * (gains * DT / much);
        // steps catch a body the worse the less of its weight is on them: the edge of what they
        // can goes with the root of gravity (Hof, see `BLOWS`)
        let steady = det::max(dry, 0.05).sqrt();
        // on its knees it leans into it, until it goes over
        let kneels = self.act() == Act::Kneel;
        if self.pressed.length() < BLOWS[if kneels { 2 } else { 0 }] * steady {
            return;
        }
        // where its feet slip it falls against the push, else over them
        let high = if tips > SHOES { middle } else { TOPPLES };
        let push = Vec3::new(self.pressed.x, 0.0, self.pressed.y);
        self.pressed = Vec2::ZERO;
        self.struck(
            Hit {
                push,
                at: Vec3::new(0.0, high, 0.0),
            },
            steady,
        );
    }

    /// The water takes it along, and lifts it if it swims.
    fn carried(&mut self, water: Water, deep: f32, ground: &impl Ground) {
        let swims = self.act() == Act::Swim;
        let share = match self.act() {
            // below the waves it is calmer
            Act::Swim => 1.0 - 0.8 * det::min(self.sunk, 1.0),
            Act::Blast => 0.8 * det::min(deep, 1.0),
            Act::Climb => 0.0,
            // up to the ankles it only tickles
            _ if self.pos.y < water.level => {
                WADES[1] * ((deep - 0.15) / (DEEP[0] - 0.15)).clamp(0.0, 1.0)
            }
            _ => 0.0,
        };
        let top = if swims {
            ROLLS * det::max(1.0 - self.sunk, 0.0)
        } else {
            0.0
        };
        let by = (water.flow * share + water.rolls * top) * DT;
        if by.length() > 0.0 && by.length().is_finite() {
            let at = ground.slide(self.pos, by);
            let by = Vec2::new(at.x - self.pos.x, at.y - self.pos.z);
            self.shoved = by * TICKS;
            (self.pos.x, self.pos.z) = (at.x, at.y);
            // the feet go along, or it would tip over by being carried
            let Reel {
                feet, under, from, ..
            } = &mut self.reel;
            for at in feet.iter_mut().chain([under, from]) {
                *at += by;
            }
        }
        if swims {
            let flat = det::max(self.speed.length() / SWIMS[0], 2.0 * self.sunk);
            let flat = det::min(flat, 1.0);
            let sinks = FLOATS[0] + (FLOATS[1] - FLOATS[0]) * flat;
            let [holds, brakes] = BUOYS;
            let up = water.level - sinks - self.sunk - self.pos.y;
            self.rise += (up * holds - self.rise * brakes) * DT;
            self.pos.y += self.rise * DT;
            // stretched out its belly is a good way above where its feet would be
            let floor = ground.height(self.pos) - flat * (1.0 - ROOM);
            if self.pos.y < floor {
                (self.pos.y, self.rise) = (floor, 0.0);
            }
        }
    }

    /// Goes on at its speed, and up and down.
    fn drift(&mut self, ground: &impl Ground) {
        let at = ground.slide(self.pos, self.speed * DT);
        let way = Vec2::new(at.x - self.pos.x, at.y - self.pos.z) * TICKS;
        (self.pos.x, self.pos.z) = (at.x, at.y);
        // what is in the way takes the speed
        if way.length() < self.speed.length() {
            self.speed = way;
        }
        if self.act() != Act::Swim {
            self.fall(ground);
        }
    }

    /// Turns a little towards `look`.
    fn turn(&mut self, look: Vec2) {
        let mut turn = det::atan2(look.x, look.y) - self.yaw;
        turn -= (turn / TAU).round() * TAU;
        self.yaw += turn.clamp(-TURN * DT, TURN * DT);
        self.yaw -= (self.yaw / TAU).round() * TAU;
    }

    /// Slows down by `much` a second.
    fn halt(&mut self, much: f32) {
        let fast = self.speed.length();
        self.speed *= det::max(fast - much * DT, 0.0) / det::max(fast, 1e-6);
    }

    /// Something hits it. By how fast that makes it and where, it only flinches, keeps itself up
    /// with quick steps, goes to its knees or falls. One blow after the other adds up.
    pub fn hit(&mut self, hit: Hit) {
        self.struck(hit, 1.0);
    }

    /// The same for one whose feet have only `steady` of their hold.
    fn struck(&mut self, hit: Hit, steady: f32) {
        let Hit { push, at } = hit;
        let push_level = Vec2::new(push.x, push.z);
        let act = self.act();
        if !(push.length() + at.length()).is_finite() || act == Act::Blast {
            return;
        }
        if act == Act::Swim {
            // there is nothing to fall on
            (self.hit, self.hits) = (hit, self.hits.wrapping_add(1));
            self.speed += push_level * det::min(FASTEST / det::max(push_level.length(), 1e-6), 1.0);
            return;
        }
        let unsteady = matches!(act, Act::Stagger | Act::Kneel);
        let way = push_level + if unsteady { self.speed } else { Vec2::ZERO };
        let fast = way.length();
        let ahead = heading(self.yaw).dot(way) / det::max(fast, 1e-6);
        let [back, low, head, running] = WORSE;
        let mut worse = 1.0 + (back - 1.0) * det::max(-ahead, 0.0);
        if at.y < LOW {
            worse *= low;
        } else if at.y > HEAD_HIGH {
            worse *= head;
        }
        if act == Act::Fly || act == Act::Climb || self.speed.length() > 2.0 {
            worse *= running;
        }
        let felt = fast * worse;
        let [steps, knees, falls] = BLOWS.map(|b| b * steady);
        // with its legs under it, it has a chance
        let falls = if at.y < LOW || act == Act::Kneel {
            falls
        } else {
            HOPELESS * steady
        };
        let on_feet = matches!(act, Act::Stand | Act::Stagger | Act::Kneel);
        if felt >= falls || !on_feet && felt >= steady {
            self.throw(hit);
            return;
        }
        (self.hit, self.hits) = (hit, self.hits.wrapping_add(1));
        if !on_feet || felt < steps || act == Act::Kneel {
            return;
        }
        self.speed += push_level;
        self.ducked = false;
        if felt >= knees && (LOW..BELLY).contains(&at.y) {
            self.begin(Act::Kneel);
            return;
        }
        if act == Act::Stand {
            self.begin(Act::Stagger);
            let (at, side) = (Vec2::new(self.pos.x, self.pos.z), self.side());
            self.reel = Reel {
                feet: [at + side, at - side],
                under: at,
                ..Reel::default()
            };
        }
        self.reel.calm = 0;
        // what makes a blow worse tips it over farther
        let more = det::min((felt / steady - fast) / TIPS, 0.25);
        self.reel.under -= way * (more / det::max(fast, 1e-6));
    }

    /// From the middle to its left foot.
    fn side(&self) -> Vec2 {
        let ahead = heading(self.yaw);
        Vec2::new(ahead.y, -ahead.x) * HIP
    }

    /// One tick of tipping over and stepping after it. A body whose weight is `lean` off its feet
    /// and moves at `v` ends up over the point `lean + v / TIPS` from them (Hof, see [`BLOWS`]):
    /// a foot that gets there in time catches it. That point runs away the faster the farther
    /// it is off, so it takes luck after a hard blow, or several steps.
    fn stagger(&mut self, grip: f32) {
        let side = self.side();
        let mut reel = self.reel;
        let lean = Vec2::new(self.pos.x, self.pos.z) - reel.under;
        let heads = lean + self.speed * (1.0 / TIPS);
        let far = heads.length();
        let way = heads * (1.0 / det::max(far, 1e-6));
        // the feet press where it holds best
        let sole = way * det::min(far, SOLE * grip);
        self.speed += (lean - sole) * (TIPS * TIPS * DT);
        let i = usize::from(reel.foot);
        let sides = [side, side * -1.0];
        if reel.swing > 0 {
            // the same for every replay, and different for every step
            let bits = [self.hit.push.x, self.hit.push.z, self.hit.at.y].map(f32::to_bits);
            let seed = bits.into_iter().fold(
                u64::from(self.hits) << 32 | u64::from(reel.steps),
                |s, b| splitmix64(s ^ u64::from(b)),
            );
            let random = |k: u64| unit_f32(splitmix64(seed.wrapping_add(k)));
            let left = (STRIDE_TICKS - reel.swing) as f32 * DT;
            let lands = sole + (heads - sole) * det::exp(TIPS * left);
            let miss = Vec2::new(random(0) - 0.5, random(1) - 0.5) * (2.0 * MISSES);
            let step = lands + way * (0.5 * SOLE) + miss;
            let most = (STRIDES[0] + (STRIDES[1] - STRIDES[0]) * random(2)) * (0.5 + 0.5 * grip);
            let step = step * det::min(most / det::max(step.length(), 1e-6), 1.0);
            let t = reel.swing as f32 / STRIDE_TICKS as f32;
            let to = reel.under + step + sides[i];
            reel.feet[i] = reel.from + (to - reel.from) * (t * t * (3.0 - 2.0 * t));
            reel.swing += 1;
            if reel.swing > STRIDE_TICKS {
                reel.under += step;
                (reel.swing, reel.steps) = (0, reel.steps + 1);
            }
        } else if far > SOLE * grip && self.since >= NOTICES {
            // first the foot on the side it tips to, then one after the other
            reel.foot = if reel.steps > 0 {
                1 - reel.foot
            } else {
                u8::from(side.dot(way) < 0.0)
            };
            reel.from = reel.feet[usize::from(reel.foot)];
            (reel.swing, reel.calm) = (1, 0);
        } else if far <= SOLE * grip {
            // caught: the feet come together below it
            reel.calm += 1;
            let left = det::max(CALM_TICKS as f32 - reel.calm as f32, 0.0) + 1.0;
            for (foot, side) in reel.feet.iter_mut().zip(sides) {
                *foot += (reel.under + side - *foot) * (1.0 / left);
            }
        }
        self.reel = reel;
        if lean.length() > LOST || reel.steps >= MOST_STRIDES {
            let (fast, way) = (self.speed.length(), Vec3::new(way.x, 0.0, way.y));
            if fast < SINKS && heading(self.yaw).dot(self.speed) > 0.5 * fast {
                self.begin(Act::Kneel);
                return;
            }
            let speed = self.speed;
            self.throw(Hit {
                push: way * TRIPS,
                at: Vec3::new(0.0, TOPPLES, 0.0),
            });
            self.speed = speed;
        } else if reel.calm >= CALM_TICKS {
            self.landed = false;
            self.begin(Act::Stand);
        }
    }

    /// Something throws it over, however hard.
    pub fn throw(&mut self, hit: Hit) {
        if matches!(self.act(), Act::Blast | Act::Swim) {
            return;
        }
        if let Some((_, _, part)) = self.climb() {
            // back down, or onto what it climbs
            let at = if part < 0.5 { self.from } else { self.to };
            (self.pos.x, self.pos.z) = (at.x, at.z);
        }
        self.begin(Act::Blast);
        (self.hit, self.hits) = (hit, self.hits.wrapping_add(1));
        let way = Vec2::new(hit.push.x, hit.push.z);
        self.speed = way * det::min(FASTEST / det::max(way.length(), 1e-6), 1.0);
        self.ahead = (heading(self.yaw).dot(way) > 0.0) == (hit.at.y > MIDDLE);
        (self.rise, self.ducked) = (0.0, false);
    }

    /// Throws it up at `rise` units a second, if it is on its feet or in the air.
    pub fn launch(&mut self, rise: f32) {
        match self.act() {
            Act::Stand => {
                self.begin(Act::Fly);
                (self.landed, self.ducked) = (true, false);
            }
            Act::Fly => {}
            _ => return,
        }
        self.rise = rise;
    }

    /// Up and down.
    fn fall(&mut self, on: &impl Ground) {
        let f = &mut *self;
        let ground = on.height(f.pos);
        let flies = f.act() == Act::Fly;
        if !flies && f.pos.y - ground <= STEP {
            // up and down a step
            f.pos.y += (ground - f.pos.y) * 0.35;
            f.rise = 0.0;
            return;
        }
        if f.act() == Act::Stand {
            f.landed = false;
            f.begin(Act::Fly);
        }
        f.rise -= on.gravity() * DT;
        f.pos.y += f.rise * DT;
        if f.pos.y <= ground && f.rise <= 0.0 {
            f.pos.y = ground;
            f.rise = 0.0;
            if flies {
                f.landed = true;
                f.begin(Act::Stand);
            }
        }
    }
}

impl Snapshot for Stroller {
    const ID: &'static str = "knorke.figure.stroller";
    const VERSION: u16 = 9;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(self);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let f: Self = r.get()?;
        let numbers = [
            f.pos.x,
            f.pos.y,
            f.pos.z,
            f.yaw,
            f.speed.x,
            f.speed.y,
            f.rise,
            f.hit.push.length(),
            f.hit.at.length(),
            f.sunk,
            f.shoved.length(),
            f.pressed.length(),
            f.spent,
            f.reel.feet[0].length(),
            f.reel.feet[1].length(),
            f.reel.under.length(),
            f.reel.from.length(),
        ];
        let steps = f.reel.foot < 2 && f.reel.swing <= STRIDE_TICKS;
        if f.act > 6 || !steps || !numbers.iter().all(|n| n.is_finite()) {
            return Err(SnapshotError::Invalid(
                "knorke.figure: the figure is nowhere",
            ));
        }
        *self = f;
        Ok(())
    }
}
