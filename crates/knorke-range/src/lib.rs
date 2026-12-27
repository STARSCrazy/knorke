//! The shooting range (3D-5, ADR 0031): a first-person game in a walled yard. The player
//! walks with collision against walls and pillars ([`knorke_collision`]), looks around freely
//! and shoots the boards down; a shot that misses leaves a mark where it lands. The first
//! shot wakes the guards: they come for the player and shoot back.
//!
//! - [`arena`] is the yard as numbers, shared by the shots and the picture.
//! - [`Sim`] is the game: [`Command`]s in, one tick of 1/60 s each ([`TICKS_PER_SECOND`]).
//! - [`stroll`] is a figure to steer through the yard, for trying out motions and clothes.
//! - [`beach`] is a sunny beach for that figure, with a sea of `knorke-render3d` before it.
//! - [`play`] puts that figure among bodies, water and machines of `knorke-physics`.
//! - [`nerves`] lets it feel blows (`knorke-touch`).
//! - Feature `view` adds the picture on the GPU 3D renderer ([`view::View`]); the window
//!   program is the example `shooting_range`.
//!
//! Coordinate space: world space of `knorke-scene3d` (x east, y up, z south). Where the
//! player stands is a [`Vec2`] of (x, z). Yaw 0 looks north (-z), positive turns right;
//! positive pitch looks up, as the renderer's camera.
//!
//! Deterministic (ADR 0003, 0011): `knorke_math::det` only, time as [`Tick`]. The yard is
//! fixed, so it is not part of the snapshot.

pub mod arena;
pub mod beach;
pub mod hub;
pub mod nerves;
pub mod play;
pub mod stroll;
// The picture reads the game and never feeds it: it may use the platform's float functions.
#[cfg(feature = "view")]
#[allow(clippy::disallowed_methods)]
pub mod view;

use knorke_collision::{Body, Filter, GridWorld, Query, Shape};
use knorke_math::{Circle, GridFrame, Ray2, Vec2, Vec3, det};
use knorke_replay::Simulation;
use knorke_types::{
    Reader, Snapshot, SnapshotBuf, SnapshotError, Tick, Writer, by_fields, restore, splitmix64,
    unit_f32,
};

/// Ticks per second.
pub const TICKS_PER_SECOND: u64 = 60;
/// Height of the eye above the floor.
pub const EYE: f32 = 1.7;
/// Width of a board.
pub const BOARD_WIDTH: f32 = 0.9;
/// Height of a board.
pub const BOARD_HEIGHT: f32 = 1.9;
/// Ticks a hit board takes to fall.
pub const FALL_TICKS: u32 = 24;
/// The newest impacts the game keeps; older ones make room.
pub const IMPACTS: usize = 32;

const DT: f32 = 1.0 / TICKS_PER_SECOND as f32;
const SPEED: f32 = 6.0;
const BODY_RADIUS: f32 = 0.35;
/// Ticks between two shots.
const COOLDOWN: u32 = 9;
const REACH: f32 = 120.0;
/// Steepest look up or down.
const PITCH_LIMIT: f32 = 1.5;
/// Largest turn one command may ask for; more is a broken input, not a fast hand.
const TURN_LIMIT: f32 = 1.0;

/// Height of a guard.
pub const GUARD_HEIGHT: f32 = 1.8;
/// Hits a guard takes.
pub const GUARD_HEALTH: i8 = 2;
/// Hits the player takes.
pub const PLAYER_HEALTH: i8 = 5;
/// Where the guards start, as (x, z).
pub const GUARD_STARTS: [Vec2; 4] = [
    Vec2::new(-9.0, -22.0),
    Vec2::new(9.0, -22.0),
    Vec2::new(-18.0, -10.0),
    Vec2::new(18.0, -10.0),
];
const GUARD_RADIUS: f32 = 0.4;
const GUARD_SPEED: f32 = 2.6;
/// A guard this near notices the player without a shot.
const GUARD_SIGHT: f32 = 26.0;
/// A guard closes in to this distance, then stands and shoots.
const GUARD_KEEP: f32 = 8.0;
/// Farthest a guard shoots.
const GUARD_RANGE: f32 = 24.0;
/// Ticks between two shots of a guard.
const GUARD_COOLDOWN: u32 = 80;

/// A guard: hunts the player once awake.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guard {
    /// Position as (x, z).
    pub pos: Vec2,
    /// Hits left; 0 is dead.
    pub health: i8,
    /// Hunting the player.
    pub awake: bool,
    /// The tick it may shoot from; set on waking, so the first shot takes a while.
    pub ready: u32,
    /// The tick of its last shot plus one, 0 before the first.
    pub fired: u32,
    /// Whether that shot hit the player.
    pub struck: bool,
    /// The tick it was last hit plus one, 0 never.
    pub hit: u32,
}

/// A board to shoot down: where its foot stands (x, z) and the direction it faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Board {
    /// Middle of the foot.
    pub base: Vec2,
    /// Unit direction the front faces, as (x, z).
    pub facing: Vec2,
}

const fn board(x: f32, z: f32, fx: f32, fz: f32) -> Board {
    Board {
        base: Vec2::new(x, z),
        facing: Vec2::new(fx, fz),
    }
}

/// The boards of the yard, near to far from the start.
pub const BOARDS: [Board; 8] = [
    board(0.0, 6.0, 0.0, 1.0),
    board(-6.0, 9.0, 0.0, 1.0),
    board(6.0, 9.0, 0.0, 1.0),
    board(-12.0, -3.0, 0.6, 0.8),
    board(12.0, -3.0, -0.6, 0.8),
    board(-4.0, -13.0, 0.0, 1.0),
    board(4.0, -13.0, 0.0, 1.0),
    board(0.0, -21.0, 0.0, 1.0),
];

/// Where the player stands and looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Player {
    /// Position as (x, z).
    pub pos: Vec2,
    /// Turn in radians, 0 looks north.
    pub yaw: f32,
    /// Tilt in radians, positive looks up.
    pub pitch: f32,
}

impl Player {
    /// The direction the player looks.
    pub fn aim(&self) -> Vec3 {
        let (sy, cy) = det::sin_cos(self.yaw);
        let (sp, cp) = det::sin_cos(self.pitch);
        Vec3::new(sy * cp, sp, -cy * cp)
    }

    /// The eye in world space.
    pub fn eye(&self) -> Vec3 {
        Vec3::new(self.pos.x, EYE, self.pos.y)
    }
}

/// The input of one tick, as meaning (ADR 0010): the window program turns keys and mouse
/// into it, a test or an agent writes it directly.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Command {
    /// Forward (1), back (-1) or neither.
    pub walk: i8,
    /// Right (1), left (-1) or neither.
    pub strafe: i8,
    /// Turn to the right in radians.
    pub turn: f32,
    /// Tilt upwards in radians.
    pub tilt: f32,
    /// Pull the trigger.
    pub fire: bool,
    /// Stand the boards up again and wipe the marks.
    pub reset: bool,
}

/// Where a shot landed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Impact {
    /// The point hit.
    pub pos: Vec3,
    /// Out of the surface there.
    pub normal: Vec3,
    /// The tick of the shot.
    pub tick: u32,
    /// On the yard itself, where a mark stays; false on a board.
    pub mark: bool,
}

by_fields! {
    Player { pos, yaw, pitch };
    Command { walk, strafe, turn, tilt, fire, reset };
    Impact { pos, normal, tick, mark };
    Guard { pos, health, awake, ready, fired, struck, hit };
}

/// Everything that changes during a game.
#[derive(Clone, Debug, PartialEq)]
pub struct World {
    /// The player.
    pub player: Player,
    /// Per board: 0 while it stands, else the tick it was hit plus one.
    pub down: [u32; BOARDS.len()],
    /// Per board: the side it falls to, along its facing (1) or against it (-1).
    pub fell: [i8; BOARDS.len()],
    /// The newest impacts, at most [`IMPACTS`], in no particular order.
    pub impacts: Vec<Impact>,
    /// Shots fired since the last reset; also where the next impact goes.
    pub shots: u32,
    /// The tick of the last shot plus one, 0 before the first.
    pub fired: u32,
    /// The tick of the first shot of the round plus one, 0 before it.
    pub started: u32,
    /// Ticks from the first shot to the last board falling, 0 while boards stand.
    pub finished: u32,
    /// The guards.
    pub guards: [Guard; GUARD_STARTS.len()],
    /// Hits the player still takes; at 0 the game is over until a reset.
    pub health: i8,
    /// The tick the player was last hit plus one, 0 never.
    pub hurt: u32,
}

impl World {
    /// The start: at the south end of the yard, looking north at the boards.
    pub fn new() -> Self {
        Self {
            player: Player {
                pos: Vec2::new(0.0, 20.0),
                yaw: 0.0,
                pitch: 0.0,
            },
            down: [0; BOARDS.len()],
            fell: [0; BOARDS.len()],
            impacts: Vec::with_capacity(IMPACTS),
            shots: 0,
            fired: 0,
            started: 0,
            finished: 0,
            guards: GUARD_STARTS.map(|pos| Guard {
                pos,
                health: GUARD_HEALTH,
                ..Guard::default()
            }),
            health: PLAYER_HEALTH,
            hurt: 0,
        }
    }

    /// Guards still alive.
    pub fn alive(&self) -> usize {
        self.guards.iter().filter(|g| g.health > 0).count()
    }

    /// Boards still standing.
    pub fn standing(&self) -> usize {
        self.down.iter().filter(|&&d| d == 0).count()
    }

    fn reset(&mut self) {
        let player = self.player;
        let impacts = core::mem::take(&mut self.impacts);
        *self = Self::new();
        self.player = player;
        self.impacts = impacts;
        self.impacts.clear();
    }

    fn land(&mut self, impact: Impact) {
        if self.impacts.len() < IMPACTS {
            self.impacts.push(impact);
        } else {
            self.impacts[self.shots as usize % IMPACTS] = impact;
        }
    }

    fn shoot(&mut self, tick: u32) {
        let (from, dir) = (self.player.eye(), self.player.aim());
        // The nearest standing board on the ray, as (distance, board, facing · dir).
        let mut board: Option<(f32, usize, f32)> = None;
        for (i, b) in BOARDS.iter().enumerate() {
            let n = Vec3::new(b.facing.x, 0.0, b.facing.y);
            let foot = Vec3::new(b.base.x, 0.0, b.base.y);
            let towards = dir.dot(n);
            if self.down[i] != 0 || towards.abs() < 1e-6 {
                continue;
            }
            let t = (foot - from).dot(n) / towards;
            let p = from + dir * t;
            if t > 0.0
                && board.is_none_or(|(best, ..)| t < best)
                && (p - foot).dot(arena::tangent(n)).abs() <= 0.5 * BOARD_WIDTH
                && (0.0..=BOARD_HEIGHT).contains(&p.y)
            {
                board = Some((t, i, towards));
            }
        }
        // The nearest living guard on the ray: an upright cylinder.
        let mut guard: Option<(f32, usize)> = None;
        let flat = Vec2::new(dir.x, dir.z);
        let a = flat.length_squared();
        for (i, g) in self.guards.iter().enumerate() {
            let to = Vec2::new(from.x, from.z) - g.pos;
            let b = to.dot(flat);
            let disc = b * b - a * (to.length_squared() - GUARD_RADIUS * GUARD_RADIUS);
            if g.health <= 0 || a < 1e-9 || disc < 0.0 {
                continue;
            }
            let t = (-b - disc.sqrt()) / a;
            if t > 0.0
                && guard.is_none_or(|(best, _)| t < best)
                && (0.0..=GUARD_HEIGHT).contains(&(from.y + dir.y * t))
            {
                guard = Some((t, i));
            }
        }
        if let (Some((t, ..)), Some((nearer, _))) = (board, guard) {
            if nearer < t {
                board = None;
            } else {
                guard = None;
            }
        }
        let target = board.map(|b| b.0).or(guard.map(|g| g.0));
        let mut impact = Impact {
            tick,
            ..Impact::default()
        };
        if let Some(t) = arena::cast(from, dir, target.unwrap_or(REACH)) {
            impact.pos = from + dir * t;
            if impact.pos.y > arena::WALL_HEIGHT {
                return;
            }
            impact.normal = arena::normal(impact.pos);
            impact.mark = true;
        } else if let Some((t, i, towards)) = board {
            let b = BOARDS[i];
            // It falls away from the shooter.
            self.fell[i] = if towards < 0.0 { -1 } else { 1 };
            self.down[i] = tick + 1;
            impact.pos = from + dir * t;
            impact.normal = Vec3::new(b.facing.x, 0.0, b.facing.y) * -f32::from(self.fell[i]);
            if self.standing() == 0 {
                self.finished = tick + 2 - self.started;
            }
        } else if let Some((t, i)) = guard {
            let g = &mut self.guards[i];
            g.health -= 1;
            g.hit = tick + 1;
            impact.pos = from + dir * t;
            impact.normal = Vec3::new(-flat.x, 0.0, -flat.y) * (1.0 / a.sqrt());
        } else {
            return;
        }
        self.land(impact);
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

impl Snapshot for World {
    const ID: &'static str = "knorke.range.world";
    const VERSION: u16 = 2;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.player);
        w.put(&self.down);
        w.put(&self.fell);
        w.put(&self.impacts);
        w.put(&self.shots);
        w.put(&self.fired);
        w.put(&self.started);
        w.put(&self.finished);
        w.put(&self.guards);
        w.put(&self.health);
        w.put(&self.hurt);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.player = r.get()?;
        self.down = r.get()?;
        self.fell = r.get()?;
        r.get_into_vec(&mut self.impacts)?;
        self.shots = r.get()?;
        self.fired = r.get()?;
        self.started = r.get()?;
        self.finished = r.get()?;
        self.guards = r.get()?;
        self.health = r.get()?;
        self.hurt = r.get()?;
        let p = self.player;
        let finite = |v: Vec2| v.x.is_finite() && v.y.is_finite();
        if !(finite(p.pos)
            && p.yaw.is_finite()
            && p.pitch.is_finite()
            && self.guards.iter().all(|g| finite(g.pos)))
        {
            return Err(SnapshotError::Invalid(
                "knorke.range: a position is not finite",
            ));
        }
        if self.impacts.len() > IMPACTS {
            return Err(SnapshotError::Invalid("knorke.range: too many impacts"));
        }
        Ok(())
    }
}

/// The yard for walking: its edge and the pillars.
fn walls() -> GridWorld {
    // One-metre cells up to where a body still clears the reliefs; beyond the grid is wall.
    let edge = (arena::HALF - 0.5) as i32;
    let frame = GridFrame::square(Vec2::new(-edge as f32, -edge as f32), 1.0);
    let mut walls = GridWorld::new(2 * edge, 2 * edge, frame);
    for (i, center) in arena::pillars().enumerate() {
        let pillar = Circle {
            center,
            radius: arena::PILLAR_REACH,
        };
        walls.insert(Body(i as u32), Shape::Circle(pillar), 2);
    }
    walls
}

/// Where a body of `radius` at `pos` ends up when it moves by `step`, sliding along what
/// is in the way.
fn slide(walls: &GridWorld, mut pos: Vec2, mut step: Vec2, radius: f32) -> Vec2 {
    // Stop this far short of a surface, so the next cast does not start inside it.
    const SKIN: f32 = 0.002;
    // Slide at most twice: a wall, then the wall it meets in a corner.
    for _ in 0..3 {
        let len = step.length();
        if len < 1e-6 {
            break;
        }
        let dir = step * (1.0 / len);
        let body = Shape::Circle(Circle {
            center: pos,
            radius,
        });
        let Some(hit) = walls.shape_cast(&body, dir, len, &Filter::ALL) else {
            pos += step;
            break;
        };
        let reached = det::max(hit.t - SKIN, 0.0);
        pos += dir * reached;
        let rest = step - dir * reached;
        step = rest - hit.normal * det::min(rest.dot(hit.normal), 0.0);
    }
    pos
}

/// The game: the world and the yard's walls for walking.
#[derive(Clone, Debug)]
pub struct Sim {
    /// What changes; read it freely, change it only through commands.
    pub world: World,
    /// The yard for walking: its edge and the pillars. Fixed, so not in the snapshot.
    walls: GridWorld,
}

impl Sim {
    /// A new game.
    pub fn new() -> Self {
        Self {
            world: World::new(),
            walls: walls(),
        }
    }

    /// The guards' turn: notice the player, close in, shoot.
    fn guards(&mut self, tick: u32) {
        let player = self.world.player.pos;
        for i in 0..self.world.guards.len() {
            let mut g = self.world.guards[i];
            if g.health <= 0 || self.world.health <= 0 {
                continue;
            }
            let to = player - g.pos;
            let dist = to.length();
            let dir = to.normalize_or_zero();
            let sees = self
                .walls
                .raycast(&Ray2::new(g.pos, dir), dist, &Filter::ALL)
                .is_none();
            // Staggered by a few ticks each, so they do not fire as one.
            let wait = GUARD_COOLDOWN + 7 * i as u32;
            // A shot is heard everywhere in the yard; a hit wakes too.
            if !g.awake && (self.world.shots > 0 || g.hit != 0 || (sees && dist < GUARD_SIGHT)) {
                g.awake = true;
                g.ready = tick + wait;
            }
            if g.awake {
                if !sees {
                    // Around what hides the player, each guard to its own side: straight at
                    // a pillar it would stand still.
                    let side = dir.perp() * if i % 2 == 0 { 1.0 } else { -1.0 };
                    let way = (dir + side).normalize_or_zero();
                    g.pos = slide(&self.walls, g.pos, way * (GUARD_SPEED * DT), GUARD_RADIUS);
                } else if dist > GUARD_KEEP {
                    g.pos = slide(&self.walls, g.pos, dir * (GUARD_SPEED * DT), GUARD_RADIUS);
                }
                if sees && dist < GUARD_RANGE && tick >= g.ready {
                    // Likelier the nearer: 4 in 5 point blank, 1 in 6 at the edge of its range.
                    let chance = (0.8 - 0.65 * dist / GUARD_RANGE).clamp(0.15, 0.8);
                    let roll = unit_f32(splitmix64(u64::from(tick) << 8 | i as u64));
                    g.ready = tick + wait;
                    g.fired = tick + 1;
                    g.struck = roll < chance;
                    if g.struck {
                        self.world.health -= 1;
                        self.world.hurt = tick + 1;
                    }
                }
            }
            self.world.guards[i] = g;
        }
    }

    fn apply(&mut self, tick: u32, c: &Command) {
        if c.reset {
            self.world.reset();
        }
        if self.world.health <= 0 {
            return;
        }
        let sane = |v: f32| {
            if v.is_finite() {
                v.clamp(-TURN_LIMIT, TURN_LIMIT)
            } else {
                0.0
            }
        };
        let p = &mut self.world.player;
        p.yaw += sane(c.turn);
        // Kept within one turn, so the angle stays exact however long the game runs.
        if p.yaw > core::f32::consts::PI {
            p.yaw -= core::f32::consts::TAU;
        } else if p.yaw < -core::f32::consts::PI {
            p.yaw += core::f32::consts::TAU;
        }
        p.pitch = (p.pitch + sane(c.tilt)).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        let (sy, cy) = det::sin_cos(p.yaw);
        let wish = Vec2::new(sy, -cy) * f32::from(c.walk.signum())
            + Vec2::new(cy, sy) * f32::from(c.strafe.signum());
        let pos = p.pos;
        self.world.player.pos = slide(
            &self.walls,
            pos,
            wish.normalize_or_zero() * (SPEED * DT),
            BODY_RADIUS,
        );
        let w = &mut self.world;
        if c.fire && (w.fired == 0 || tick >= w.fired - 1 + COOLDOWN) {
            if w.started == 0 {
                w.started = tick + 1;
            }
            w.fired = tick + 1;
            w.shoot(tick);
            w.shots += 1;
        }
    }
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulation for Sim {
    type Command = Command;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.world);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.world)?;
        r.finish("knorke.range")
    }

    fn step(&mut self, tick: Tick, commands: &[Command]) {
        // Ticks beyond u32 are 2 years of play; the game's clocks wrap there.
        for c in commands {
            self.apply(tick.0 as u32, c);
        }
        self.guards(tick.0 as u32);
    }
}
