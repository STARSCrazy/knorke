//! The stealth yard, the first game on Knorke (ADR 0031): a yard with walls, guards and an
//! intruder, built from a scene and run by the runtime (ADR 0018). Profile `stealth`
//! ([`Stealth`]) for the agent plane; its picture behind the feature `view` ([`view`]); the
//! window program is the example `stealth_yard`.
//!
//! Authoring side: the component types [`Yard`], [`Guard`], [`Intruder`], [`Lamp`] and
//! [`Assets`] with
//! their rules ([`registry`]). Runtime side: [`build`] turns a valid scene into a [`Sim`],
//! a `Simulation` whose tick runs the table [`SYSTEMS`]: the intruder walks (navigation),
//! every guard looks (perception), decides (state machine) and walks (navigation). The only
//! input from outside is a [`Command`] ([`Command::Goto`], [`Command::Step`]); what happened goes into an `EventQueue`.
//!
//! The scene is read once, in [`build`]. A tick never touches it.

use knorke_ai::group::heading;
use knorke_ai::state::{StateMachine, Transition};
use knorke_collision::{Body, Filter, GridWorld, Query, Shape, WALLS, check_in_wall};
use knorke_math::{Circle, GridFrame, Vec2};
use knorke_observe::{Invariants, NoProbe, Probe, Scope};
use knorke_perception::{Attention, Budget as SightBudget, PerceptKind, World as SenseWorld};
use knorke_replay::{ReplayHeader, ReplayLog, Simulation};
use knorke_runtime::{System, run_systems};
use knorke_scene::{Component, Registry, Scene, component_path, has_errors};
use knorke_types::{
    Diagnostic, DiagnosticCode, EventQueue, Reader, Snapshot, SnapshotBuf, SnapshotError,
    SnapshotValue, Tick, Writer, by_tag, restore,
};
mod heist;
pub use heist::{Beat, DASH_RECHARGE, Heist, PULSE_RECHARGE, Phase, Raid, Sentry, WINDUP};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use knorke_game::Profile;
use knorke_integration::perception::{GridSight, cell_centre};
use knorke_integration::prelude::*;
use knorke_types::{EventCursor, Handle, Slots};
use serde_json::{Value, json};

#[cfg(feature = "view")]
// Display only (pulsing glow, rotated sprites): never feeds back into the simulation, so the
// platform-dependent `f32` trigonometry is allowed here (CLAUDE.md, mixed crates).
#[allow(clippy::disallowed_methods)]
pub mod view;

/// A scene needs exactly one yard.
pub const YARD_COUNT: DiagnosticCode = DiagnosticCode::new("knorke.stealth.yard_count");
/// A yard is 1 to [`MAX_SIDE`] cells wide and high.
pub const YARD_SIZE: DiagnosticCode = DiagnosticCode::new("knorke.stealth.yard_size");
/// A scene needs exactly one intruder.
pub const INTRUDER_COUNT: DiagnosticCode = DiagnosticCode::new("knorke.stealth.intruder_count");
/// A cell outside the yard.
pub const OFF_GRID: DiagnosticCode = DiagnosticCode::new("knorke.stealth.off_grid");
/// An actor placed inside a wall.
pub const IN_WALL: DiagnosticCode = DiagnosticCode::new("knorke.stealth.in_wall");
/// A lamp value out of range.
pub const LAMP_RANGE: DiagnosticCode = DiagnosticCode::new("knorke.stealth.lamp_range");
/// More than one heist, or a heist with coinciding pickup and exit cells.
pub const HEIST_LAYOUT: DiagnosticCode = DiagnosticCode::new("knorke.stealth.heist_layout");

/// The longest side of a yard, in cells.
pub const MAX_SIDE: i32 = 256;

/// State of a guard: at the post.
pub const POST: u32 = 0;
/// State of a guard: after the intruder.
pub const CHASE: u32 = 1;
/// State of a guard: walking back to the post.
pub const RETURN: u32 = 2;
/// State of a guard: next to the intruder, who stays where it is from now on.
pub const CAUGHT: u32 = 3;

const F_SEES: u64 = 1;
const F_LOST: u64 = 2;
const F_HOME: u64 = 4;
const F_REACH: u64 = 8;

/// Fine units per cell.
const CELL: i32 = 256;
/// Ticks an event stays readable.
const KEEP_EVENTS: u64 = 8;
const INTRUDER_ID: u32 = u32::MAX;

// ---- Authoring: components and rules ---------------------------------------------------

/// The ground: its size and the cells that block walking and sight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Yard {
    /// Cells along x.
    pub width: i32,
    /// Cells along y.
    pub height: i32,
    /// Wall cells as `[x, y]`.
    pub walls: Vec<[i32; 2]>,
}

impl Yard {
    fn contains(&self, c: [i32; 2]) -> bool {
        (0..self.width).contains(&c[0]) && (0..self.height).contains(&c[1])
    }
}

impl Component for Yard {
    const ID: &'static str = "knorke.stealth.yard/1";

    fn check(&self, path: &str, out: &mut Vec<Diagnostic>) {
        for (field, side) in [("width", self.width), ("height", self.height)] {
            if !(1..=MAX_SIDE).contains(&side) {
                let message = format!("{field} is {side}, allowed is 1 to {MAX_SIDE}");
                out.push(Diagnostic::error(YARD_SIZE, message).at(format!("{path}/{field}")));
            }
        }
        for (i, &wall) in self.walls.iter().enumerate() {
            if !self.contains(wall) {
                let message = format!("wall {wall:?} is outside the yard");
                out.push(Diagnostic::error(OFF_GRID, message).at(format!("{path}/walls/{i}")));
            }
        }
    }
}

/// A compass heading; `+y` is south.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Heading {
    /// `+x`.
    #[default]
    East,
    /// Between east and south.
    SouthEast,
    /// `+y`.
    South,
    /// Between south and west.
    SouthWest,
    /// `-x`.
    West,
    /// Between west and north.
    NorthWest,
    /// `-y`.
    North,
    /// Between north and east.
    NorthEast,
}

impl Heading {
    /// The heading as perception counts it: 0..=255, 0 = `+x`, 64 = `+y`.
    pub fn facing(self) -> u8 {
        self as u8 * 32
    }
}

fn give_up_default() -> u32 {
    4
}

/// A guard: stands at its post until it sees the intruder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    /// Its post as `[x, y]`.
    pub post: [i32; 2],
    /// Where it looks while at the post.
    #[serde(default)]
    pub facing: Heading,
    /// Ticks without a sighting before it gives up the chase.
    #[serde(default = "give_up_default")]
    pub give_up_after: u32,
}

impl Component for Guard {
    const ID: &'static str = "knorke.stealth.guard/1";
}

/// The intruder: walks where the host tells it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Intruder {
    /// Where it starts, as `[x, y]`.
    pub start: [i32; 2],
}

impl Component for Intruder {
    const ID: &'static str = "knorke.stealth.intruder/1";
}

/// A guard's lamp. Only drawn: guards see by their own senses, not by this light.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lamp {
    /// Reach in cells, above 0.
    pub radius: f32,
    /// Full light inside this angle from the heading, degrees.
    pub inner_angle: f32,
    /// No light outside this angle, degrees, above `inner_angle` and below 90.
    pub outer_angle: f32,
    /// Linear RGB, each 0 or more.
    pub color: [f32; 3],
    /// Multiplier, 0 or more.
    pub intensity: f32,
}

impl Component for Lamp {
    const ID: &'static str = "knorke.stealth.lamp/1";

    fn check(&self, path: &str, out: &mut Vec<Diagnostic>) {
        let mut need = |ok: bool, field: &str, rule: &str| {
            if !ok {
                out.push(Diagnostic::error(LAMP_RANGE, rule).at(format!("{path}/{field}")));
            }
        };
        need(
            self.radius > 0.0 && self.radius.is_finite(),
            "radius",
            "radius must be above 0",
        );
        need(
            self.inner_angle > 0.0 && self.inner_angle < self.outer_angle,
            "inner_angle",
            "inner_angle must be above 0 and below outer_angle",
        );
        need(
            self.outer_angle < 90.0,
            "outer_angle",
            "outer_angle must be below 90",
        );
        need(
            self.color.iter().all(|c| *c >= 0.0 && c.is_finite()),
            "color",
            "color channels must be 0 or more",
        );
        need(
            self.intensity >= 0.0 && self.intensity.is_finite(),
            "intensity",
            "intensity must be 0 or more",
        );
    }
}

/// Asset ids of the yard's pictures and sounds (ADR 0023): the scene names them, the game
/// loads them and hands finished data to picture and sound. The simulation never reads this.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Assets {
    /// Floor tiles, alternating like a chessboard: `[light, dark]`.
    pub floor: [String; 2],
    /// Wall tile.
    pub wall: String,
    /// Guard sprite.
    pub guard: String,
    /// Intruder sprite.
    pub intruder: String,
    /// Looping wind.
    pub wind: String,
    /// One step.
    pub step: String,
    /// A guard spots the intruder.
    pub alarm: String,
    /// A guard catches the intruder.
    pub catch: String,
    /// Bitmap font for the HUD: 16 × 6 cells from U+0020 (ADR 0025).
    pub font: String,
}

impl Component for Assets {
    const ID: &'static str = "knorke.stealth.assets/1";
}

/// One yard, one intruder, and every actor on a free cell of the yard.
fn placement(scene: &Scene, out: &mut Vec<Diagnostic>) {
    let yards: Vec<_> = scene.each::<Yard>().collect();
    if yards.len() != 1 {
        let message = format!("a scene needs exactly one yard, found {}", yards.len());
        out.push(Diagnostic::error(YARD_COUNT, message).at("entities"));
    }
    let intruders = scene.each::<Intruder>().count();
    if intruders != 1 {
        let message = format!("a scene needs exactly one intruder, found {intruders}");
        out.push(Diagnostic::error(INTRUDER_COUNT, message).at("entities"));
    }
    let Some((_, yard)) = yards.first() else {
        return;
    };
    let mut place = |entity: &str, component: &str, field: &str, cell: [i32; 2]| {
        let path = format!("{}/{field}", component_path(entity, component));
        if !yard.contains(cell) {
            let message = format!("{cell:?} is outside the yard");
            out.push(Diagnostic::error(OFF_GRID, message).at(path));
        } else if yard.walls.contains(&cell) {
            let message = format!("{cell:?} is inside a wall");
            out.push(Diagnostic::error(IN_WALL, message).at(path));
        }
    };
    for (name, guard) in scene.each::<Guard>() {
        place(name, Guard::ID, "post", guard.post);
    }
    for (name, intruder) in scene.each::<Intruder>() {
        place(name, Intruder::ID, "start", intruder.start);
    }
    for (index, (name, heist)) in scene.each::<Heist>().enumerate() {
        place(name, Heist::ID, "core", heist.core);
        place(name, Heist::ID, "exit", heist.exit);
        if index > 0 || heist.core == heist.exit {
            out.push(
                Diagnostic::error(
                    HEIST_LAYOUT,
                    "a yard has one heist with distinct core and exit",
                )
                .at(component_path(name, Heist::ID)),
            );
            break;
        }
    }
}

/// The component types and rules of this profile.
pub fn registry() -> Registry {
    let mut r = Registry::default();
    r.register::<Yard>()
        .register::<Guard>()
        .register::<Intruder>()
        .register::<Lamp>()
        .register::<Assets>()
        .register::<Heist>()
        .rule(placement);
    r
}

// ---- Runtime ---------------------------------------------------------------------------

/// Input from outside the simulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// The intruder walks to this cell, one cell per tick. Ignored for a cell it cannot
    /// stand on.
    Goto(Cell),
    /// The intruder steps to the neighbouring cell in this direction (a player's arrow key,
    /// ADR 0022). Ignored for a cell it cannot stand on.
    Step(Dir),
    /// Dash in the direction of the last step. Available in heist scenes.
    Dash,
    /// Emit a short-range stun pulse. Available in heist scenes.
    Pulse,
}

/// One of the four directions of a step; `+y` is south.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// `-y`.
    North,
    /// `+x`.
    East,
    /// `+y`.
    South,
    /// `-x`.
    West,
}

impl Dir {
    /// The neighbour of `c` in this direction.
    pub fn from(self, c: Cell) -> Cell {
        let (dx, dy) = match self {
            Dir::North => (0, -1),
            Dir::East => (1, 0),
            Dir::South => (0, 1),
            Dir::West => (-1, 0),
        };
        Cell::new(c.x + dx, c.y + dy, c.level)
    }
}

// New tags only append: tag 0 keeps the bytes of recorded `Goto` commands.
by_tag! {
    Command, SnapshotError::Invalid("knorke.stealth: command tag") => {
        0 => Goto(cell),
        1 => Step(dir),
        2 => Dash,
        3 => Pulse,
    };
    Dir, SnapshotError::Invalid("knorke.stealth: direction tag") => {
        0 => North,
        1 => East,
        2 => South,
        3 => West,
    };
}

/// A guard of a run: its handle in [`Actors::guards`]. Stays valid while the guard lives; a
/// removed guard's handle never reaches another one (ADR 0031).
pub type GuardId = Handle<GuardState>;

/// What happened in a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A guard recognised the intruder at this cell.
    Spotted {
        /// The guard.
        guard: GuardId,
        /// Where the intruder was.
        at: Cell,
    },
    /// A guard's state changed ([`POST`], [`CHASE`], [`RETURN`], [`CAUGHT`]).
    State {
        /// The guard.
        guard: GuardId,
        /// The state it left.
        from: u32,
        /// The state it entered.
        to: u32,
    },
    /// A discrete effect in a heist.
    Heist {
        /// What happened.
        beat: Beat,
        /// Where it happened.
        at: Cell,
    },
}

by_tag! { Event, SnapshotError::Invalid("knorke.stealth: event tag") => {
    0 => Spotted { guard, at },
    1 => State { guard, from, to },
    2 => Heist { beat, at },
} }

/// What the scene says about a guard. Fixed for a run, so not part of a snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct GuardSpec {
    /// Its entity name in the scene.
    pub name: String,
    post: Cell,
    post_facing: u8,
    give_up_after: u32,
}

/// One guard in the run. What the scene fixed lies in [`World::spec`] under `spec`.
#[derive(Clone, Debug)]
pub struct GuardState {
    /// Index of its [`GuardSpec`].
    pub spec: u32,
    /// Its cell.
    pub cell: Cell,
    /// Its heading (0..=255, 0 = +x, 64 = +y).
    pub facing: u8,
    /// Its state ([`POST`], [`CHASE`], [`RETURN`], [`CAUGHT`]).
    pub sm: StateMachine,
    aware: Awareness,
    attention: Attention,
    /// Where and when it last saw the intruder.
    clue: Option<(Cell, Tick)>,
}

impl SnapshotValue for GuardState {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.spec);
        w.put(&self.cell);
        w.put(&self.facing);
        w.put(&self.sm);
        w.put(&self.aware);
        w.put(&self.attention);
        w.put(&self.clue);
    }

    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(Self {
            spec: r.get()?,
            cell: r.get()?,
            facing: r.get()?,
            sm: r.get()?,
            aware: r.get()?,
            attention: r.get()?,
            clue: r.get()?,
        })
    }

    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.spec = r.get()?;
        self.cell = r.get()?;
        self.facing = r.get()?;
        self.sm.get_into(r)?;
        self.aware = r.get()?;
        self.attention = r.get()?;
        self.clue = r.get()?;
        Ok(())
    }
}

/// Everything a tick changes. One snapshot section; what the scene fixed (posts, names) is
/// not in it, so a snapshot fits only the scene it was made from.
pub struct Actors {
    /// The intruder's cell.
    pub intruder: Cell,
    goal: Cell,
    /// The guards (ADR 0031): created from the scene in the order of their entity names,
    /// removed at the sync point ([`World::remove_guard`]).
    pub guards: Slots<GuardState>,
    /// What happened, for the host.
    pub events: EventQueue<Event>,
}

impl Actors {
    /// Some guard has caught the intruder; the game is over until it is rebuilt.
    pub fn caught(&self) -> bool {
        self.guards.iter().any(|(_, g)| g.sm.state() == CAUGHT)
    }
}

impl Snapshot for Actors {
    const ID: &'static str = "knorke.stealth.actors";
    const VERSION: u16 = 2;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.intruder);
        w.put(&self.goal);
        w.put(&self.guards);
        w.put(&self.events);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.intruder = r.get()?;
        self.goal = r.get()?;
        self.guards.get_into(r)?;
        self.events.get_into(r)
    }
}

/// Layer bit of the actors' bodies in [`World::collision`].
pub const ACTORS: u32 = 2;
/// Radius of an actor's body, in cells.
const BODY_RADIUS: f32 = 0.4;
const WALL_FILTER: Filter = Filter {
    mask: WALLS,
    ignore: None,
};

/// The yard and who is in it.
pub struct World {
    /// The walls. Fixed by the scene, so not part of a snapshot.
    grid: DenseGrid,
    /// The same walls as collision queries, plus the actors as bodies (ADR 0026). Walls are
    /// fixed; bodies are rebuilt from the actors when asked for, so not part of a snapshot.
    collide: GridWorld,
    senses: SenseWorld,
    profile: SenseProfile,
    /// What the scene says about each guard, in the order of their entity names. Fixed.
    specs: Vec<GuardSpec>,
    /// The changing state.
    pub actors: Actors,
    /// The mission, when the scene defines one.
    pub raid: Option<Raid>,
    /// Shared by all walkers. Every search starts fresh; the snapshot keeps it anyway, so a
    /// restored run cannot depend on what an earlier search left behind.
    nav: Navigator,
    /// Scratch of the looking system, empty between ticks.
    percepts: Vec<Percept>,
}

fn cell(c: [i32; 2]) -> Cell {
    Cell::new(c[0], c[1], 0)
}

/// Perception and collision know a guard by a number: its slot index (ADR 0031).
fn id_of(guard: GuardId) -> u32 {
    guard.index()
}

impl World {
    /// Width and height of the yard in cells.
    pub fn size(&self) -> (i32, i32) {
        (self.grid.width(), self.grid.height())
    }

    /// `true` for a cell of the yard without a wall.
    pub fn open(&self, c: Cell) -> bool {
        c.level == 0 && self.grid.open(c.x, c.y)
    }

    /// What the scene says about `guard`; `None` for a removed guard.
    pub fn spec(&self, guard: GuardId) -> Option<&GuardSpec> {
        let g = self.actors.guards.get(guard)?;
        self.specs.get(g.spec as usize)
    }

    /// Removes `guard` from the run. Only at the sync point, from a game rule or a command
    /// (ADR 0031): never from inside a system. Its handle stays dead; the others keep theirs.
    pub fn remove_guard(&mut self, guard: GuardId) -> Option<GuardState> {
        let removed = self.actors.guards.remove(guard)?;
        if let Some(raid) = &mut self.raid {
            raid.sentries.remove(guard);
        }
        Some(removed)
    }

    /// The next cell on the way from `from` to `goal` (`from` when there is none, or when
    /// the step would touch a wall). Intruder and guards both walk through here, so both ask
    /// the same collision query (ADR 0026).
    fn next_cell(&mut self, from: Cell, goal: Cell) -> Cell {
        self.nav
            .find_path(&mut self.grid, from, &[goal], Budget::UNLIMITED);
        let to = self.nav.path().get(1).copied().unwrap_or(from);
        if to == from {
            return from;
        }
        let body = Shape::Circle(Circle::new(world_centre(from), BODY_RADIUS));
        let step = world_centre(to) - world_centre(from);
        match self.collide.shape_cast(&body, step, 1.0, &WALL_FILTER) {
            Some(_) => from,
            None => to,
        }
    }

    /// Walls and the actors as bodies (intruder [`Body`]`(u32::MAX)`, a guard as
    /// `Body(handle.index())`, layer [`ACTORS`]), for raycasts, overlaps and the invariant
    /// `knorke.collision.in_wall`. Rebuilt from the actors on each call; allocates nothing
    /// once the guards fit.
    pub fn collision(&mut self) -> &GridWorld {
        self.collide.clear_bodies();
        let a = &self.actors;
        let disc = |c: Cell| Shape::Circle(Circle::new(world_centre(c), BODY_RADIUS));
        self.collide
            .insert(Body(INTRUDER_ID), disc(a.intruder), ACTORS);
        for (h, g) in a.guards.iter() {
            self.collide.insert(Body(id_of(h)), disc(g.cell), ACTORS);
        }
        &self.collide
    }
}

/// Where the yard lies in the world (ADR 0032): one world unit per cell, cell `(0, 0)` at the
/// origin. Collision, light and picture all place cells through it.
pub const FRAME: GridFrame = GridFrame::UNIT;

/// World centre of a cell (collision, light, picture). Perception has its own integer fine
/// units ([`knorke_integration::perception::cell_centre`]).
pub fn world_centre(c: Cell) -> Vec2 {
    FRAME.center(c.tile()).raw()
}

fn walk_intruder(world: &mut World, _: Tick) {
    if world.actors.caught() {
        return;
    }
    let (from, goal) = (world.actors.intruder, world.actors.goal);
    world.actors.intruder = world.next_cell(from, goal);
}

fn guards_look(world: &mut World, tick: Tick) {
    let now = tick;
    let a = &mut world.actors;
    let target = Target {
        id: INTRUDER_ID,
        point: cell_centre(&world.senses, a.intruder),
        size: 256,
        conspicuity: 256,
        ..Target::default()
    };
    for (h, g) in a.guards.iter_mut() {
        if world
            .raid
            .as_ref()
            .is_some_and(|raid| !heist::active(raid, h))
        {
            continue;
        }
        let eye = Eye {
            id: id_of(h),
            point: cell_centre(&world.senses, g.cell),
            facing: g.facing,
            profile: &world.profile,
            stats: Stats::NORMAL,
            disguise: Default::default(),
        };
        world.percepts.clear();
        look(
            &world.senses,
            &mut GridSight::square(&world.grid),
            now,
            &eye,
            &[target],
            core::slice::from_mut(&mut g.aware),
            &mut g.attention,
            SightBudget {
                checks: 1,
                keep: 1,
                instant_cap: 0,
            },
            &mut world.percepts,
        );
        for p in &world.percepts {
            if p.event == PerceptKind::Recognized {
                a.events.push(
                    tick,
                    Event::Spotted {
                        guard: h,
                        at: a.intruder,
                    },
                );
            }
        }
        // Recognised and in view: the guard knows where the intruder is right now.
        if g.aware.stage() >= 2 && g.aware.in_view() {
            g.clue = Some((a.intruder, now));
        }
    }
    world.percepts.clear();
}

fn guards_decide(world: &mut World, tick: Tick) {
    let now = tick;
    let a = &mut world.actors;
    for (h, g) in a.guards.iter_mut() {
        let spec = &world.specs[g.spec as usize];
        let mut flags = 0;
        match g.clue {
            Some((_, at)) if at == now => flags |= F_SEES,
            Some((_, at)) if now.age(at) >= u64::from(spec.give_up_after) => flags |= F_LOST,
            _ => {}
        }
        if g.cell == spec.post {
            flags |= F_HOME;
        }
        // Next to the intruder the guard has it.
        if world.raid.is_none()
            && (a.intruder.x - g.cell.x).abs() <= 1
            && (a.intruder.y - g.cell.y).abs() <= 1
        {
            flags |= F_REACH;
        }
        if let Some(change) = g.sm.update(now, flags) {
            let (from, to) = (change.from, change.to);
            a.events.push(tick, Event::State { guard: h, from, to });
            if to == RETURN {
                g.clue = None;
            }
        }
    }
}

fn walk_guards(world: &mut World, tick: Tick) {
    if world
        .raid
        .as_ref()
        .is_some_and(|raid| raid.phase.finished())
    {
        return;
    }
    // Slot by slot: the walk needs `world` mutably, so no iterator is held across it.
    for slot in 0..world.actors.guards.index_bound() {
        let Some(h) = world.actors.guards.handle_at(slot) else {
            continue;
        };
        if world
            .raid
            .as_ref()
            .is_some_and(|raid| !heist::can_walk(raid, h, tick))
        {
            continue;
        }
        let Some(g) = world.actors.guards.get(h) else {
            continue;
        };
        let spec = &world.specs[g.spec as usize];
        let (state, from, post, post_facing) = (g.sm.state(), g.cell, spec.post, spec.post_facing);
        let goal = match (state, g.clue) {
            (CAUGHT, _) => continue,
            (CHASE, Some((seen, _))) => seen,
            _ => post,
        };
        let to = world.next_cell(from, goal);
        if world.raid.is_some() && to != from && !heist::guard_can_enter(world, to) {
            continue;
        }
        let Some(g) = world.actors.guards.get_mut(h) else {
            continue;
        };
        g.cell = to;
        if to != from {
            g.facing = heading(Metric::Chebyshev, from.pos(), to.pos()) * 32;
        } else if state == POST {
            g.facing = post_facing;
        }
    }
}

static WALK_INTRUDER: Scope = Scope::new("knorke.stealth", "walk_intruder");
static GUARDS_LOOK: Scope = Scope::new("knorke.stealth", "guards_look");
static GUARDS_DECIDE: Scope = Scope::new("knorke.stealth", "guards_decide");
static WALK_GUARDS: Scope = Scope::new("knorke.stealth", "walk_guards");

/// The schedule of one tick.
pub static SYSTEMS: [System<World>; 4] = [
    System {
        scope: &WALK_INTRUDER,
        run: walk_intruder,
    },
    System {
        scope: &GUARDS_LOOK,
        run: guards_look,
    },
    System {
        scope: &GUARDS_DECIDE,
        run: guards_decide,
    },
    System {
        scope: &WALK_GUARDS,
        run: walk_guards,
    },
];

static GUARDS_FIGHT: Scope = Scope::new("knorke.stealth", "guards_fight");
static RAID_SYSTEMS: [System<World>; 4] = [
    System {
        scope: &GUARDS_LOOK,
        run: guards_look,
    },
    System {
        scope: &GUARDS_DECIDE,
        run: guards_decide,
    },
    System {
        scope: &GUARDS_FIGHT,
        run: heist::guards_fight,
    },
    System {
        scope: &WALK_GUARDS,
        run: walk_guards,
    },
];

/// The simulation: the world plus the probe its systems report to ([`NoProbe`]: none).
pub struct Sim<P = NoProbe> {
    /// The world the systems work on.
    pub world: World,
    /// Sees every system of every tick.
    pub probe: P,
}

/// The head of a recording of a run on `scene` (ADR 0022 step 6, ADR 0031).
pub fn replay_header(scene: &Scene) -> ReplayHeader {
    knorke_game::replay_header::<Stealth>(scene)
}

/// Reads a recording and checks that it was made on `scene` ([`knorke_game::read_replay`]).
///
/// # Errors
/// `knorke.game.replay_file`, `knorke.game.replay_scene`.
pub fn read_replay(bytes: &[u8], scene: &Scene) -> Result<ReplayLog<Command>, Diagnostic> {
    knorke_game::read_replay::<Stealth>(bytes, scene)
}

/// Builds the start of a run from `scene`, with [`NoProbe`].
///
/// # Errors
/// What [`registry`] reports for the scene, if that includes an error.
pub fn build(scene: &Scene) -> Result<Sim, Vec<Diagnostic>> {
    build_with(scene, NoProbe)
}

/// [`build`] with a probe.
///
/// # Errors
/// As [`build`].
pub fn build_with<P>(scene: &Scene, probe: P) -> Result<Sim<P>, Vec<Diagnostic>> {
    let found = registry().validate(scene);
    if has_errors(&found) {
        return Err(found);
    }
    // Valid: exactly one of each, every cell on the grid.
    let (Some((_, yard)), Some((_, intruder))) =
        (scene.each::<Yard>().next(), scene.each::<Intruder>().next())
    else {
        return Err(found);
    };
    let mut grid = DenseGrid::new(yard.width, yard.height);
    let mut collide = GridWorld::new(yard.width, yard.height, FRAME);
    for wall in &yard.walls {
        grid.set(wall[0], wall[1], DenseGrid::BLOCKED);
        collide.set_wall(*wall, true);
    }
    let mut specs = Vec::new();
    let mut guards = Slots::new();
    for (name, guard) in scene.each::<Guard>() {
        let mut sm = StateMachine::new(4, POST).expect("four states");
        // Catching comes first: a caught intruder is still seen.
        for (from, to, when) in [
            (CHASE, CAUGHT, F_REACH),
            (POST, CHASE, F_SEES),
            (RETURN, CHASE, F_SEES),
            (CHASE, RETURN, F_LOST),
            (RETURN, POST, F_HOME),
        ] {
            sm.add_transition(Transition::new(from, to, when))
                .expect("states exist");
        }
        guards.insert(GuardState {
            spec: specs.len() as u32,
            cell: cell(guard.post),
            facing: guard.facing.facing(),
            sm,
            aware: Awareness::default(),
            attention: Attention::default(),
            clue: None,
        });
        specs.push(GuardSpec {
            name: name.to_owned(),
            post: cell(guard.post),
            post_facing: guard.facing.facing(),
            give_up_after: guard.give_up_after,
        });
    }
    let start = cell(intruder.start);
    let raid = scene
        .each::<Heist>()
        .next()
        .map(|(_, heist)| Raid::new(heist, &guards));
    Ok(Sim {
        world: World {
            grid,
            collide,
            senses: SenseWorld::square(CELL),
            profile: SenseProfile::guard(CELL),
            specs,
            actors: Actors {
                intruder: start,
                goal: start,
                guards,
                events: EventQueue::new(),
            },
            raid,
            nav: Navigator::new(
                Topology::Square(GridRules::preset(Preset::Octile)),
                (yard.width * yard.height) as usize,
            ),
            percepts: Vec::new(),
        },
        probe,
    })
}

impl<P: Probe> Simulation for Sim<P> {
    type Command = Command;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.world.actors);
        out.save(&self.world.nav);
        if let Some(raid) = &self.world.raid {
            out.save(raid);
        }
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.world.actors)?;
        restore(&mut r, &mut self.world.nav)?;
        if let Some(raid) = &mut self.world.raid {
            restore(&mut r, raid)?;
        }
        r.finish("knorke.stealth")?;
        let w = &self.world;
        let a = &w.actors;
        if let Some(raid) = &w.raid
            && (raid.sentries.len() != a.guards.len()
                || raid.sentries.iter().any(|(h, sentry)| {
                    a.guards.get(h).is_none()
                        || matches!(sentry, Sentry::Windup(at, _) if !w.open(*at))
                }))
        {
            return Err(SnapshotError::Invalid(
                "knorke.stealth: invalid sentry state",
            ));
        }
        // The systems index the specs with these.
        if a.guards
            .iter()
            .any(|(_, g)| g.spec as usize >= w.specs.len())
        {
            return Err(SnapshotError::Invalid(
                "knorke.stealth: guard of another scene",
            ));
        }
        // The walking systems hand these cells to the path search.
        let cells = [a.intruder, a.goal].into_iter();
        if cells
            .chain(a.guards.iter().map(|(_, g)| g.cell))
            .all(|c| w.open(c))
        {
            Ok(())
        } else {
            Err(SnapshotError::Invalid("knorke.stealth: actor off the yard"))
        }
    }

    fn step(&mut self, tick: Tick, commands: &[Command]) {
        // Sync point: outside input changes the world here and nowhere else.
        if let Some(raid) = &self.world.raid {
            self.world.actors.events.keep_ticks(tick, KEEP_EVENTS);
            if !raid.phase.finished() {
                heist::player(&mut self.world, tick, commands);
                if self
                    .world
                    .raid
                    .as_ref()
                    .is_some_and(|raid| !raid.phase.finished())
                {
                    run_systems(&mut self.world, tick, &RAID_SYSTEMS, &mut self.probe);
                }
            }
            return;
        }
        for &command in commands {
            let goal = match command {
                Command::Goto(goal) => goal,
                Command::Step(dir) => dir.from(self.world.actors.intruder),
                Command::Dash | Command::Pulse => continue,
            };
            if self.world.open(goal) {
                self.world.actors.goal = goal;
            }
        }
        self.world.actors.events.keep_ticks(tick, KEEP_EVENTS);
        run_systems(&mut self.world, tick, &SYSTEMS, &mut self.probe);
    }
}

// ---- Profile (ADR 0031) ------------------------------------------------------------------

/// The stealth yard as tools see it ([`knorke_game::Profile`]).
pub struct Stealth;

/// One order of an agent: the intruder walks to a cell (`{"tick": 3, "goto": [x, y]}` in an
/// order file).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Order {
    /// The cell `[x, y]` to walk to.
    pub goto: [i32; 2],
}

/// The name of a guard state for reports.
pub fn state_name(state: u32) -> &'static str {
    ["post", "chase", "return", "caught"]
        .get(state as usize)
        .copied()
        .unwrap_or("unknown")
}

impl Profile for Stealth {
    const NAME: &'static str = "stealth";
    type Sim = Sim;
    type Order = Order;

    fn registry() -> Registry {
        registry()
    }

    fn build(scene: &Scene) -> Result<Sim, Vec<Diagnostic>> {
        build(scene)
    }

    fn command(order: &Order) -> Command {
        Command::Goto(cell(order.goto))
    }

    fn report_events(sim: &Sim, cursor: &mut EventCursor, tick: u64, out: &mut Vec<Value>) {
        let world = &sim.world;
        let name = |g: GuardId| world.spec(g).map_or("removed", |s| s.name.as_str());
        let queue = &world.actors.events;
        for &e in queue.read(cursor).since().unwrap_or_default() {
            out.push(match e {
                Event::Spotted { guard, at } => json!({
                    "tick": tick, "kind": "spotted", "guard": name(guard), "at": [at.x, at.y],
                }),
                Event::State { guard, from, to } => json!({
                    "tick": tick, "kind": "state", "guard": name(guard),
                    "from": state_name(from), "to": state_name(to),
                }),
                Event::Heist { beat, at } => json!({
                    "tick": tick, "kind": beat, "at": [at.x, at.y],
                }),
            });
        }
    }

    fn report_state(sim: &Sim) -> Value {
        let world = &sim.world;
        let a = &world.actors;
        let guards: Vec<Value> = a
            .guards
            .iter()
            .map(|(h, g)| {
                let name = world.spec(h).map_or("", |s| s.name.as_str());
                let mut report = json!({ "name": name, "cell": [g.cell.x, g.cell.y], "state": state_name(g.sm.state()) });
                if let Some(raid) = &world.raid {
                    match raid.sentries.get(h) {
                        Some(Sentry::Windup(at, _)) => report["strike"] = json!([at.x, at.y]),
                        Some(Sentry::Stunned(_)) => report["stunned"] = json!(true),
                        _ => {}
                    }
                }
                report
            })
            .collect();
        let mut report = json!({ "intruder": [a.intruder.x, a.intruder.y], "guards": guards });
        if let Some(raid) = &world.raid {
            report["heist"] = json!({
                "phase": raid.phase, "integrity": raid.integrity,
                "core": [raid.core.x, raid.core.y], "exit": [raid.exit.x, raid.exit.y],
                "dash_ready_at": raid.dash_ready.0, "pulse_ready_at": raid.pulse_ready.0,
            });
        }
        report
    }

    /// Nothing sits inside a wall (`knorke.collision.in_wall`). The set is built per call: a
    /// headless run is not a hot path, and the profile stays stateless.
    fn check(sim: &mut Sim, tick: Tick, out: &mut Vec<Diagnostic>) {
        let mut invariants = Invariants::new();
        invariants.add(knorke_collision::IN_WALL, 1, |w, _, v| {
            check_in_wall(w, ACTORS, v)
        });
        invariants.run(sim.world.collision(), tick, out);
    }

    #[cfg(feature = "view")]
    fn render(
        sim: &Sim,
        scene: &Scene,
        shaders: &std::path::Path,
    ) -> Result<(Vec<u8>, u32, u32), Vec<Diagnostic>> {
        view::render_spirv(sim, scene, shaders)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const YARD: &str = include_str!("../scenes/guard_yard.json");

    /// `Profile::check` reports a body in a wall under the collision invariant's code.
    #[test]
    fn check_reports_the_intruder_in_a_wall() {
        let mut sim = build(&Scene::from_text(YARD).unwrap()).unwrap();
        let mut out = Vec::new();
        <Stealth as Profile>::check(&mut sim, Tick(0), &mut out);
        assert!(out.is_empty(), "{out:?}");
        sim.world.actors.intruder = Cell::new(8, 5, 0);
        <Stealth as Profile>::check(&mut sim, Tick(0), &mut out);
        assert_eq!(out[0].code, knorke_collision::IN_WALL, "{out:?}");
    }

    /// ADR 0031: a snapshot taken after a guard was removed restores into a run that still
    /// has all of them, and the handles of the others stay what they were.
    #[test]
    fn a_snapshot_with_fewer_guards_restores_with_the_same_handles() {
        // The yard plus a second guard ("guard_b", after "guard" in name order).
        let mut text: Value = serde_json::from_str(YARD).unwrap();
        let mut second = text["entities"]["guard"].clone();
        second["knorke.stealth.guard/1"]["post"] = json!([3, 7]);
        text["entities"]["guard_b"] = second;
        let scene = Scene::from_text(&text.to_string()).unwrap();
        let mut run = build(&scene).unwrap();
        let handles: Vec<GuardId> = run.world.actors.guards.iter().map(|(h, _)| h).collect();
        assert!(handles.len() >= 2, "the yard has guards to remove");
        for t in 0..5 {
            run.step(Tick(t), &[]);
        }
        let gone = handles[0];
        run.world.remove_guard(gone).unwrap();
        let mut saved = SnapshotBuf::new();
        run.save(&mut saved);

        let mut fresh = build(&scene).unwrap();
        fresh.restore(saved.bytes()).unwrap();
        let after: Vec<GuardId> = fresh.world.actors.guards.iter().map(|(h, _)| h).collect();
        assert_eq!(after, handles[1..]);
        assert!(fresh.world.spec(gone).is_none());
        // Both continue alike.
        for t in 5..20 {
            run.step(Tick(t), &[]);
            fresh.step(Tick(t), &[]);
        }
        let (mut a, mut b) = (SnapshotBuf::new(), SnapshotBuf::new());
        run.save(&mut a);
        fresh.save(&mut b);
        assert_eq!(a.bytes(), b.bytes());
    }
}
