//! A figure to steer through the yard: walks, runs, ducks, jumps, climbs crates and is thrown
//! over by a blast. For trying out bodies, motions and clothes (example `stroll`).
//!
//! [`Stroll`] is the simulation: one [`Wish`] per tick in, [`Stroll::motion`] says what the
//! body does. World space of `knorke-scene3d`; yaw 0 looks along +z, as a figure is modelled.

use knorke_collision::GridWorld;
use knorke_math::{Vec2, Vec3, det};
use knorke_replay::Simulation;
use knorke_types::{
    Reader, Snapshot, SnapshotBuf, SnapshotError, Tick, Writer, by_fields, restore,
};

use crate::{DT, slide, walls};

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
const GATHER: u32 = 45;
const STAND: u32 = 20;

pub(crate) const RADIUS: f32 = 0.3;
pub(crate) const GRAVITY: f32 = 9.81;
/// Speed upwards of a jump: half a metre high.
const JUMP: f32 = 3.2;
/// An edge this low is a step.
pub(crate) const STEP: f32 = 0.2;
/// The highest crate it climbs.
pub(crate) const REACH: f32 = 1.3;
/// Units a second a figure on the floor and one in the air change their speed by, per second.
const GRIP: [f32; 2] = [14.0, 3.0];
/// Radians a second it turns.
const TURN: f32 = 9.0;
/// Ticks a landing shows.
const LAND_TICKS: u32 = 60;
/// How far a blast throws it back and a shove ahead.
const THROWN: [f32; 2] = [-3.0, 0.8];

/// A crate: its middle on the floor (x, z), half its width and depth, and its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crate {
    /// Middle.
    pub at: Vec2,
    /// Half its size along x and z.
    pub half: Vec2,
    /// Height above the floor.
    pub height: f32,
}

const fn crate_at(x: f32, z: f32, half: f32, height: f32) -> Crate {
    Crate {
        at: Vec2::new(x, z),
        half: Vec2::new(half, half),
        height,
    }
}

/// What stands in the yard: one to step up, one to climb and a higher one behind it.
pub const CRATES: [Crate; 5] = [
    crate_at(-3.0, 12.0, 0.8, 0.4),
    crate_at(0.0, 11.0, 1.0, 1.0),
    crate_at(0.0, 9.0, 1.0, 2.0),
    crate_at(4.0, 11.0, 0.9, 0.7),
    crate_at(5.8, 11.0, 0.9, 1.4),
];

/// What the player wants for one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    /// Where to, as (x, z) in the world; 1 long is full speed.
    pub go: Vec2,
    /// Run.
    pub run: bool,
    /// Duck.
    pub duck: bool,
    /// Jump, or climb what is ahead.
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
    /// Thrown over by a blast or a shove, lying and getting up.
    Blast,
}

/// What the body shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Motion {
    Idle,
    Walk,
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
}

impl Motion {
    /// All of them, in the order of their numbers.
    pub const ALL: [Self; 14] = [
        Self::Idle,
        Self::Walk,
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
    /// 0 to 3, see [`Stroller::act`].
    act: u8,
    /// Ticks in this act.
    pub since: u32,
    /// Where a climb starts and ends.
    from: Vec3,
    to: Vec3,
    /// Came down from a jump and not from an edge or a climb.
    landed: bool,
    /// Shoved from behind, not blown over from the front.
    ahead: bool,
}

by_fields! {
    Stroller { pos, yaw, speed, rise, ducked, act, since, from, to, landed, ahead };
    Wish { go, run, duck, jump, blast, shove };
}

pub(crate) fn heading(yaw: f32) -> Vec2 {
    let (s, c) = det::sin_cos(yaw);
    Vec2::new(s, c)
}

impl Stroller {
    /// What it is in the middle of.
    pub fn act(&self) -> Act {
        match self.act {
            1 => Act::Fly,
            2 => Act::Climb,
            3 => Act::Blast,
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

    /// What the body shows.
    pub fn motion(&self) -> Motion {
        let speed = self.speed.length();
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
            Act::Stand => match (self.ducked, speed > 0.15) {
                (true, false) => Motion::DuckIdle,
                (true, true) => Motion::DuckWalk,
                (false, false) if self.landed && self.since < LAND_TICKS => Motion::Land,
                (false, false) => Motion::Idle,
                (false, true) if speed > 0.5 * (SPEEDS[1] + SPEEDS[2]) => Motion::Run,
                (false, true) => Motion::Walk,
            },
        }
    }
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

    /// The climb onto what is right ahead: where it starts and ends.
    fn climb(&self, pos: Vec3, yaw: f32) -> Option<(Vec3, Vec3)>;
}

/// The yard with its [`CRATES`].
#[derive(Clone, Debug)]
struct Yard {
    walls: GridWorld,
}

impl Ground for Yard {
    fn height(&self, pos: Vec3) -> f32 {
        // the ball of a foot still holds when the middle is past the edge
        const HOLD: f32 = 0.1;
        CRATES
            .iter()
            .filter(|c| {
                let off = Vec2::new(pos.x, pos.z) - c.at;
                c.height <= pos.y + STEP
                    && off.x.abs() < c.half.x + HOLD
                    && off.y.abs() < c.half.y + HOLD
            })
            .fold(0.0, |h, c| det::max(h, c.height))
    }

    fn slide(&self, pos: Vec3, step: Vec2) -> Vec2 {
        let mut at = slide(&self.walls, Vec2::new(pos.x, pos.z), step, RADIUS);
        for c in CRATES.iter().filter(|c| c.height > pos.y + STEP) {
            let off = at - c.at;
            let near = Vec2::new(
                off.x.clamp(-c.half.x, c.half.x),
                off.y.clamp(-c.half.y, c.half.y),
            );
            let away = off - near;
            let far = away.length();
            if far >= RADIUS {
                continue;
            }
            at += if far > 1e-4 {
                away * (RADIUS / far - 1.0)
            } else {
                // inside: out by the nearest side
                let (x, z) = (c.half.x - off.x.abs(), c.half.y - off.y.abs());
                if x < z {
                    Vec2::new(off.x.signum() * (x + RADIUS), 0.0)
                } else {
                    Vec2::new(0.0, off.y.signum() * (z + RADIUS))
                }
            };
        }
        at
    }

    fn climb(&self, pos: Vec3, yaw: f32) -> Option<(Vec3, Vec3)> {
        let (at, look) = (Vec2::new(pos.x, pos.z), heading(yaw));
        let c = CRATES.iter().find(|c| {
            let off = at + look * (RADIUS + 0.45) - c.at;
            (STEP..REACH).contains(&(c.height - pos.y))
                && off.x.abs() < c.half.x
                && off.y.abs() < c.half.y
        })?;
        // straight at the side it stands before
        let off = at - c.at;
        let across = off.x.abs() - c.half.x > off.y.abs() - c.half.y;
        let (n, half, beside, wide) = if across {
            (Vec2::new(off.x.signum(), 0.0), c.half.x, off.y, c.half.y)
        } else {
            (Vec2::new(0.0, off.y.signum()), c.half.y, off.x, c.half.x)
        };
        let beside = beside.clamp(RADIUS - wide, wide - RADIUS);
        let foot = c.at
            + if across {
                Vec2::new(0.0, beside)
            } else {
                Vec2::new(beside, 0.0)
            };
        let from = foot + n * (half + CLIMB_FROM);
        let to = from - n * det::min(CLIMB, 2.0 * half + CLIMB_FROM - RADIUS);
        Some((
            Vec3::new(from.x, pos.y, from.y),
            Vec3::new(to.x, c.height, to.y),
        ))
    }
}

impl Stroller {
    /// Does what `w` wants for one tick.
    pub fn apply(&mut self, w: &Wish, ground: &impl Ground) {
        let f = &mut *self;
        f.since += 1;
        if (w.blast || w.shove) && matches!(f.act(), Act::Stand | Act::Fly) {
            f.begin(Act::Blast);
            (f.speed, f.rise, f.ducked) = (Vec2::ZERO, 0.0, false);
            f.ahead = !w.blast;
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
                let left = 1.0 - f.since as f32 / BLAST_TICKS[0] as f32;
                let far = THROWN[usize::from(f.ahead)];
                let way =
                    heading(f.yaw) * (2.0 * far / BLAST_TICKS[0] as f32 * det::max(left, 0.0));
                if f.since >= BLAST_TICKS[2] {
                    f.landed = false;
                    f.begin(Act::Stand);
                }
                f.go(ground, way);
                f.fall(ground);
            }
            act @ (Act::Stand | Act::Fly) => {
                let stands = act == Act::Stand;
                let far = w.go.length();
                let go = if far.is_finite() {
                    w.go * (1.0 / det::max(far, 1.0))
                } else {
                    Vec2::ZERO
                };
                if stands {
                    f.ducked = w.duck;
                }
                let speed = SPEEDS[if f.ducked { 0 } else { 1 + usize::from(w.run) }];
                let change = go * speed - f.speed;
                let hold = if stands { ground.grip(f.pos) } else { 1.0 };
                let most = GRIP[usize::from(!stands)] * hold * DT;
                let much = change.length();
                f.speed += if much > most {
                    change * (most / much)
                } else {
                    change
                };
                if go.length() > 0.1 {
                    let mut turn = det::atan2(go.x, go.y) - f.yaw;
                    turn -= (turn / TAU).round() * TAU;
                    f.yaw += turn.clamp(-TURN * DT, TURN * DT);
                    f.yaw -= (f.yaw / TAU).round() * TAU;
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
                let before = f.pos;
                f.go(ground, f.speed * DT);
                // what is in the way takes the speed
                let way = Vec2::new(f.pos.x - before.x, f.pos.z - before.z) * TICKS;
                if way.length() < f.speed.length() {
                    f.speed = way;
                }
                f.fall(ground);
            }
        }
    }

    fn go(&mut self, ground: &impl Ground, step: Vec2) {
        let at = ground.slide(self.pos, step);
        (self.pos.x, self.pos.z) = (at.x, at.y);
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

/// The figure in the yard.
#[derive(Clone, Debug)]
pub struct Stroll {
    /// The figure; read it freely, change it only through wishes.
    pub figure: Stroller,
    /// Fixed, so not in the snapshot.
    yard: Yard,
}

impl Stroller {
    /// Before the crates, looking at them.
    pub fn at_the_start() -> Self {
        Self {
            pos: Vec3::new(0.0, 0.0, 16.0),
            yaw: core::f32::consts::PI,
            ..Self::default()
        }
    }
}

impl Stroll {
    /// The figure before the crates.
    pub fn new() -> Self {
        Self {
            figure: Stroller::at_the_start(),
            yard: Yard { walls: walls() },
        }
    }
}

const TAU: f32 = core::f32::consts::TAU;
const TICKS: f32 = crate::TICKS_PER_SECOND as f32;

impl Default for Stroll {
    fn default() -> Self {
        Self::new()
    }
}

impl Snapshot for Stroller {
    const ID: &'static str = "knorke.range.stroller";
    const VERSION: u16 = 3;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(self);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let f: Self = r.get()?;
        let numbers = [
            f.pos.x, f.pos.y, f.pos.z, f.yaw, f.speed.x, f.speed.y, f.rise,
        ];
        if f.act > 3 || !numbers.iter().all(|n| n.is_finite()) {
            return Err(SnapshotError::Invalid(
                "knorke.range: the figure is nowhere",
            ));
        }
        *self = f;
        Ok(())
    }
}

impl Simulation for Stroll {
    type Command = Wish;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.figure);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.figure)?;
        r.finish("knorke.range")
    }

    fn step(&mut self, _: Tick, wishes: &[Wish]) {
        for w in wishes {
            self.figure.apply(w, &self.yard);
        }
    }
}
