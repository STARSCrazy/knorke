//! A figure to steer: walks, runs, ducks, jumps, climbs and is thrown over by a blast.
//!
//! [`Stroller`] is the simulation: one [`Wish`] per tick in, [`Stroller::motion`] says what
//! the body does, the game's [`Ground`] what it stands on and bumps into. World space of
//! `knorke-scene3d`; yaw 0 looks along +z, as a figure is modelled.

use knorke_math::{Vec2, Vec3, det};
use knorke_types::{Reader, Snapshot, SnapshotError, Writer, by_fields};

/// Ticks a second the figure is made for.
pub const TICKS_PER_SECOND: u64 = 60;
const TICKS: f32 = TICKS_PER_SECOND as f32;
const DT: f32 = 1.0 / TICKS;
const TAU: f32 = core::f32::consts::TAU;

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
/// Ticks a landing shows.
const LAND_TICKS: u32 = 60;
/// How far a blast throws it back and a shove ahead.
const THROWN: [f32; 2] = [-3.0, 0.8];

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
}

impl Motion {
    /// All of them, in the order of their numbers.
    pub const ALL: [Self; 17] = [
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
    Stroller { pos, yaw, speed, rise, ducked, faces, act, since, from, to, landed, ahead };
    Wish { go, face, run, duck, jump, blast, shove };
}

/// The way `yaw` looks, as (x, z).
pub fn heading(yaw: f32) -> Vec2 {
    let (s, c) = det::sin_cos(yaw);
    Vec2::new(s, c)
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
                (false, true) if self.faces => {
                    let ahead = heading(self.yaw);
                    // as seen from above, its left is on this side of the way it looks
                    let left = Vec2::new(ahead.y, -ahead.x).dot(self.speed);
                    match (ahead.dot(self.speed), left) {
                        (ahead, _) if ahead > 0.6 * speed => Motion::Walk,
                        (ahead, _) if ahead < -0.6 * speed => Motion::Back,
                        (_, left) if left > 0.0 => Motion::Left,
                        _ => Motion::Right,
                    }
                }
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

    /// What is in its way within `far` from `pos` along `way` (1 long): how far off, and the way
    /// out of it, as (x, z) and 1 long.
    fn ahead(&self, _pos: Vec3, _way: Vec2, _far: f32) -> Option<(f32, Vec2)> {
        None
    }

    /// The climb onto what is right ahead: where it starts and ends.
    fn climb(&self, pos: Vec3, yaw: f32) -> Option<(Vec3, Vec3)>;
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
                f.faces = w.face.length() > 0.1;
                let look = if f.faces { w.face } else { go };
                let speed = SPEEDS[if f.ducked || f.faces {
                    0
                } else {
                    1 + usize::from(w.run)
                }];
                let mut goal = go * speed;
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
                let change = goal - f.speed;
                let hold = if stands { ground.grip(f.pos) } else { 1.0 };
                let most = GRIP[usize::from(!stands)] * hold * DT;
                let much = change.length();
                f.speed += if much > most {
                    change * (most / much)
                } else {
                    change
                };
                if look.length() > 0.1 {
                    let mut turn = det::atan2(look.x, look.y) - f.yaw;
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

impl Snapshot for Stroller {
    const ID: &'static str = "knorke.figure.stroller";
    const VERSION: u16 = 4;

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
                "knorke.figure: the figure is nowhere",
            ));
        }
        *self = f;
        Ok(())
    }
}
