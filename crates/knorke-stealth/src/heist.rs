//! Blackout mission rules. Scene geometry is fixed; everything that can change is saved
//! in the heist section, which exists only in scenes with a heist component.

use super::*;
use knorke_math::Ray2;
use knorke_types::HandleMap;

/// One optional mission per yard.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Heist {
    /// Where the intruder picks up the core.
    pub core: [i32; 2],
    /// Where the intruder escapes with it.
    pub exit: [i32; 2],
}

impl Component for Heist {
    const ID: &'static str = "knorke.stealth.heist/1";
}

/// Progress of the raid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Reach the core.
    Infiltrate,
    /// Return to the exit with the core.
    Extract,
    /// The core was extracted.
    Escaped,
    /// The intruder ran out of integrity.
    Failed,
}

impl Phase {
    /// Whether this run has ended.
    pub fn finished(self) -> bool {
        matches!(self, Self::Escaped | Self::Failed)
    }
}

/// A sentry's current combat action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sentry {
    /// Can walk and start an attack.
    #[default]
    Ready,
    /// The marked cell and the tick when it will be struck.
    Windup(Cell, Tick),
    /// Standing still until the given tick.
    Recovery(Tick),
    /// Disabled by a pulse until the given tick.
    Stunned(Tick),
}

/// One-shot feedback, consumed by the window and audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Beat {
    /// A dash started.
    Dash,
    /// A pulse went off.
    Pulse,
    /// A marked attack resolved.
    Strike,
    /// The intruder took damage.
    Damage,
    /// The core was taken and the alarm sounded.
    Core,
    /// The intruder reached the exit with the core.
    Escape,
}

by_tag! {
    Phase, SnapshotError::Invalid("knorke.stealth: heist phase") => {
        0 => Infiltrate, 1 => Extract, 2 => Escaped, 3 => Failed,
    };
    Sentry, SnapshotError::Invalid("knorke.stealth: sentry action") => {
        0 => Ready, 1 => Windup(cell, tick), 2 => Recovery(tick), 3 => Stunned(tick),
    };
    Beat, SnapshotError::Invalid("knorke.stealth: heist beat") => {
        0 => Dash, 1 => Pulse, 2 => Strike, 3 => Damage, 4 => Core, 5 => Escape,
    };
}

/// Length of an attack's warning, in ticks.
pub const WINDUP: u64 = 3;
/// Dash recharge in ticks.
pub const DASH_RECHARGE: u64 = 7;
/// Pulse recharge in ticks.
pub const PULSE_RECHARGE: u64 = 20;
const MAX_INTEGRITY: u8 = 3;
const STUN_TIME: u64 = 9;
const RECOVERY: u64 = 6;

/// The live mission, present only in yards with a heist component.
pub struct Raid {
    /// Fixed pickup cell.
    pub core: Cell,
    /// Fixed extraction cell.
    pub exit: Cell,
    /// Mission progress.
    pub phase: Phase,
    /// Remaining hits the intruder can take.
    pub integrity: u8,
    /// Next tick a dash can start on.
    pub dash_ready: Tick,
    /// Next tick a pulse can start on.
    pub pulse_ready: Tick,
    /// Each sentry's current combat action.
    pub sentries: HandleMap<GuardState, Sentry>,
    facing: Dir,
    protected_until: Tick,
}

impl Raid {
    pub(super) fn new(spec: Heist, guards: &Slots<GuardState>) -> Self {
        let mut sentries = HandleMap::with_index_bound(guards.index_bound());
        for (h, _) in guards.iter() {
            sentries.insert(h, Sentry::Ready);
        }
        Self {
            core: cell(spec.core),
            exit: cell(spec.exit),
            phase: Phase::Infiltrate,
            integrity: MAX_INTEGRITY,
            dash_ready: Tick::ZERO,
            pulse_ready: Tick::ZERO,
            sentries,
            facing: Dir::East,
            protected_until: Tick::ZERO,
        }
    }
}

impl Snapshot for Raid {
    const ID: &'static str = "knorke.stealth.heist";
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.phase);
        w.put(&self.integrity);
        w.put(&self.dash_ready);
        w.put(&self.pulse_ready);
        w.put(&self.facing);
        w.put(&self.protected_until);
        w.put(&self.sentries);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.phase = r.get()?;
        self.integrity = r.get()?;
        self.dash_ready = r.get()?;
        self.pulse_ready = r.get()?;
        self.facing = r.get()?;
        self.protected_until = r.get()?;
        self.sentries.get_into(r)?;
        if self.integrity > MAX_INTEGRITY || (self.integrity == 0) != (self.phase == Phase::Failed)
        {
            return Err(SnapshotError::Invalid("knorke.stealth: heist integrity"));
        }
        Ok(())
    }
}

fn emit(actors: &mut Actors, tick: Tick, beat: Beat, at: Cell) {
    actors.events.push(tick, Event::Heist { beat, at });
}

fn distance2(a: Cell, b: Cell) -> i32 {
    (a.x - b.x).pow(2) + (a.y - b.y).pow(2)
}

pub(super) fn clear(collide: &GridWorld, from: Cell, to: Cell) -> bool {
    let start = world_centre(from);
    let ray = Ray2::new(start, world_centre(to) - start);
    collide.raycast(&ray, 1.0, &WALL_FILTER).is_none()
}

fn occupied(actors: &Actors, at: Cell) -> bool {
    actors.guards.iter().any(|(_, g)| g.cell == at)
}

pub(super) fn player(world: &mut World, tick: Tick, commands: &[Command]) {
    let Some(raid) = &mut world.raid else { return };
    let mut dash = false;
    let mut pulse = false;
    let from = world.actors.intruder;
    for &command in commands {
        let goal = match command {
            Command::Goto(goal) => goal,
            Command::Step(dir) => {
                raid.facing = dir;
                dir.from(from)
            }
            Command::Dash => {
                dash = true;
                continue;
            }
            Command::Pulse => {
                pulse = true;
                continue;
            }
        };
        if goal.level == 0 && world.grid.open(goal.x, goal.y) {
            world.actors.goal = goal;
        }
    }
    let mut at = from;
    if dash && tick >= raid.dash_ready {
        for _ in 0..3 {
            let next = raid.facing.from(at);
            if !world.grid.open(next.x, next.y) || occupied(&world.actors, next) {
                break;
            }
            at = next;
            // Going through a mission marker counts just like stepping onto it.
            if at == raid.core && raid.phase == Phase::Infiltrate
                || at == raid.exit && raid.phase == Phase::Extract
            {
                break;
            }
        }
        if at != from {
            raid.dash_ready = tick.after(DASH_RECHARGE);
            raid.protected_until = tick.after(2);
            emit(&mut world.actors, tick, Beat::Dash, from);
            world.actors.goal = at;
        }
    }
    if at == from {
        let next = world.next_cell(from, world.actors.goal);
        if !occupied(&world.actors, next) {
            at = next;
        }
    }
    world.actors.intruder = at;

    let raid = world.raid.as_mut().expect("a heist is running");
    if at == raid.core && raid.phase == Phase::Infiltrate {
        raid.phase = Phase::Extract;
        emit(&mut world.actors, tick, Beat::Core, at);
        for (_, g) in world.actors.guards.iter_mut() {
            g.clue = Some((at, tick));
        }
    } else if at == raid.exit && raid.phase == Phase::Extract {
        raid.phase = Phase::Escaped;
        emit(&mut world.actors, tick, Beat::Escape, at);
        return;
    }

    if pulse && tick >= raid.pulse_ready {
        raid.pulse_ready = tick.after(PULSE_RECHARGE);
        emit(&mut world.actors, tick, Beat::Pulse, at);
        for (h, g) in world.actors.guards.iter_mut() {
            let range = distance2(at, g.cell);
            if range <= 9
                && clear(&world.collide, at, g.cell)
                && let Some(sentry) = raid.sentries.get_mut(h)
            {
                *sentry = Sentry::Stunned(tick.after(STUN_TIME));
            } else if range <= 49 {
                g.clue = Some((at, tick));
            }
        }
    }
}

pub(super) fn guards_fight(world: &mut World, tick: Tick) {
    let Some(raid) = &mut world.raid else { return };
    let intruder = world.actors.intruder;
    let mut damage = false;
    for (h, g) in world.actors.guards.iter_mut() {
        let Some(sentry) = raid.sentries.get_mut(h) else {
            continue;
        };
        match *sentry {
            Sentry::Stunned(end) | Sentry::Recovery(end) if tick >= end => {
                *sentry = Sentry::Ready;
            }
            Sentry::Windup(target, end) if tick >= end => {
                *sentry = Sentry::Recovery(tick.after(RECOVERY));
                world.actors.events.push(
                    tick,
                    Event::Heist {
                        beat: Beat::Strike,
                        at: target,
                    },
                );
                damage |= target == intruder && tick >= raid.protected_until;
                continue;
            }
            _ => {}
        }
        if *sentry == Sentry::Ready
            && distance2(g.cell, intruder) <= 4
            && (g.sm.state() == CHASE || distance2(g.cell, intruder) <= 1)
            && clear(&world.collide, g.cell, intruder)
        {
            g.facing = heading(Metric::Chebyshev, g.cell.pos(), intruder.pos()) * 32;
            *sentry = Sentry::Windup(intruder, tick.after(WINDUP));
        }
    }
    if damage {
        raid.integrity -= 1;
        raid.protected_until = tick.after(5);
        emit(&mut world.actors, tick, Beat::Damage, intruder);
        if raid.integrity == 0 {
            raid.phase = Phase::Failed;
        }
    }
}

pub(super) fn active(raid: &Raid, h: GuardId) -> bool {
    !matches!(raid.sentries.get(h), Some(Sentry::Stunned(_)))
}

pub(super) fn can_walk(raid: &Raid, h: GuardId, tick: Tick) -> bool {
    // Closing on the intruder takes longer than one of the intruder's steps.
    tick.0.is_multiple_of(2) && raid.sentries.get(h) == Some(&Sentry::Ready)
}

pub(super) fn guard_can_enter(world: &World, at: Cell) -> bool {
    at != world.actors.intruder && !occupied(&world.actors, at)
}
