//! The town experiment (plan 17.19 P3): residents on a 64x64 grid walk home, work and tavern
//! by a clock (1 tick = 1 game minute). One `FlowField` per destination does all path search;
//! a roadblock rebuilds the fields, residents without a route wait and count as stuck.

use knorke_navigation::grid::{Cell, DenseGrid, GridGraph, GridRules, Moves, Preset};
use knorke_navigation::{
    Limits,
    flow::{FlowField, FlowStep},
};
use knorke_types::{StableHasher, Tick, splitmix64};
use std::hash::Hasher;

/// Grid side in tiles.
pub const SIDE: i32 = 64;
const BLOCK: i32 = 8;
const DAY: u64 = 1440;
const WORKS: usize = 3;
/// The street tile the scripted scenario blocks from 08:00 to 12:00.
pub const SCRIPT_TILE: (i32, i32) = (32, 20);

/// Seed of the resident assignment (the same in the native and the browser run).
pub const SEED: u64 = 2026;

/// Resident state, for counting and colour.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Standing at the door of the home.
    Home = 0,
    /// At the door of the workplace.
    Work = 1,
    /// At the door of the tavern.
    Tavern = 2,
    /// On the way.
    Walking = 3,
    /// No route to the goal; waits.
    Stuck = 4,
}

struct Resident {
    pos: Cell,
    home: usize,
    work: usize,
    state: State,
}

/// The town: map, doors (one flow field each) and residents.
pub struct Town {
    grid: DenseGrid,
    rules: GridRules,
    /// Doors: houses first, then the workplaces, the tavern last.
    doors: Vec<Cell>,
    houses: usize,
    flows: Vec<FlowField<Cell>>,
    residents: Vec<Resident>,
    tick: Tick,
    dirty: bool,
    script: bool,
    /// Positions folded in every half hour: the end state alone is blind to what happened on the way.
    trace: u64,
}

impl Town {
    /// A town with `n` residents; `seed` decides who lives and works where.
    pub fn new(n: usize, seed: u64, script: bool) -> Self {
        let mut grid = DenseGrid::new(SIDE, SIDE);
        let mut doors = Vec::new();
        let (mut houses, mut works, mut tavern) = (Vec::new(), Vec::new(), None);
        for by in 0..SIDE / BLOCK {
            for bx in 0..SIDE / BLOCK {
                let door = Cell::new(bx * BLOCK + 4, by * BLOCK, 0);
                match (bx, by) {
                    (4, 4) => tavern = Some(door),
                    (1, 1) | (6, 2) | (3, 6) => works.push(door),
                    _ if (bx + by) % 2 == 0 => houses.push(door),
                    _ => {}
                }
                for y in 1..BLOCK {
                    for x in 1..BLOCK {
                        grid.set(bx * BLOCK + x, by * BLOCK + y, DenseGrid::BLOCKED);
                    }
                }
            }
        }
        let n_houses = houses.len();
        doors.extend(houses);
        doors.extend(works);
        doors.extend(tavern);
        let mut rules = GridRules::preset(Preset::Tabletop);
        rules.moves = Moves::Four;
        let residents = (0..n as u64)
            .map(|i| {
                // modulo in u64: `as usize` would cut the hash to 32 bits on wasm32
                let home = (splitmix64(seed ^ (2 * i)) % n_houses as u64) as usize;
                Resident {
                    pos: doors[home],
                    home,
                    work: n_houses + (splitmix64(seed ^ (2 * i + 1)) % WORKS as u64) as usize,
                    state: State::Home,
                }
            })
            .collect();
        let flows = doors
            .iter()
            .map(|_| FlowField::with_capacity(4096))
            .collect();
        let mut town = Self {
            grid,
            rules,
            doors,
            houses: n_houses,
            flows,
            residents,
            tick: Tick::ZERO,
            dirty: true,
            script,
            trace: 0,
        };
        town.rebuild();
        town
    }

    fn rebuild(&mut self) {
        let mut graph = GridGraph::new(&mut self.grid, self.rules, None);
        for (flow, &door) in self.flows.iter_mut().zip(&self.doors) {
            flow.build(&mut graph, [door], Limits::default());
        }
        self.dirty = false;
    }

    /// Toggles the roadblock on street tile `x`, `y` (buildings cannot be blocked).
    pub fn toggle(&mut self, x: i32, y: i32) {
        if x % BLOCK != 0 && y % BLOCK != 0 || !self.grid.contains(x, y) {
            return;
        }
        let blocked = self.grid.get(x, y) == Some(DenseGrid::BLOCKED);
        self.grid
            .set(x, y, if blocked { 0 } else { DenseGrid::BLOCKED });
        self.dirty = true;
    }

    /// One game minute.
    pub fn tick(&mut self) {
        let minute = self.tick.0 % DAY;
        if self.script && (minute == 480 || minute == 720) {
            self.toggle(SCRIPT_TILE.0, SCRIPT_TILE.1);
        }
        if self.dirty {
            self.rebuild();
        }
        let mut graph = GridGraph::new(&mut self.grid, self.rules, None);
        let (houses, tavern) = (self.houses, self.doors.len() - 1);
        // rule: from 22:00 on a tile takes 2 ticks; the tavern is closed on day 2
        let slow = minute >= 1320 && self.tick.0 % 2 == 1;
        let closed = self.tick.0 / DAY == 1;
        for r in &mut self.residents {
            let goal = match minute {
                420..1020 => r.work,
                1020..1260 if !closed => tavern,
                _ => r.home,
            };
            r.state = match self.flows[goal].step(&mut graph, r.pos) {
                FlowStep::AtGoal => match goal {
                    g if g < houses => State::Home,
                    g if g == tavern => State::Tavern,
                    _ => State::Work,
                },
                FlowStep::Next(next) => {
                    if !slow {
                        r.pos = next;
                    }
                    State::Walking
                }
                FlowStep::NoRoute => State::Stuck,
            };
        }
        self.tick = Tick(self.tick.0 + 1);
        if self.tick.0.is_multiple_of(30) {
            self.trace = self.checksum();
        }
    }

    /// Residents per state (indexed by `State as usize`).
    pub fn counts(&self) -> [u32; 5] {
        let mut c = [0; 5];
        for r in &self.residents {
            c[r.state as usize] += 1;
        }
        c
    }

    /// Ticks run so far (game minutes).
    pub fn ticks(&self) -> u64 {
        self.tick.0
    }

    /// Checksum of the tick count, the half-hourly trace and all resident positions.
    pub fn checksum(&self) -> u64 {
        let mut h = StableHasher::default();
        h.write_u64(self.tick.0);
        h.write_u64(self.trace);
        for r in &self.residents {
            h.write_i32(r.pos.x);
            h.write_i32(r.pos.y);
        }
        h.finish()
    }

    /// Tile kinds for drawing, row-major: 0 street, 1 building, 2 house, 3 workplace, 4 tavern,
    /// 5 roadblock.
    pub fn map(&self) -> Vec<u8> {
        let mut m = vec![0u8; (SIDE * SIDE) as usize];
        for y in 0..SIDE {
            for x in 0..SIDE {
                let blocked = self.grid.get(x, y) == Some(DenseGrid::BLOCKED);
                let street = x % BLOCK == 0 || y % BLOCK == 0;
                m[(y * SIDE + x) as usize] = match (street, blocked) {
                    (true, true) => 5,
                    (false, _) => 1,
                    _ => 0,
                };
            }
        }
        for (i, d) in self.doors.iter().enumerate() {
            let kind = if i < self.houses {
                2
            } else if i + 1 == self.doors.len() {
                4
            } else {
                3
            };
            // paint the whole building block behind the door
            let (bx, by) = (d.x - 4, d.y);
            for y in 1..BLOCK {
                for x in 1..BLOCK {
                    if by + y < SIDE && bx + x < SIDE {
                        m[((by + y) * SIDE + bx + x) as usize] = kind;
                    }
                }
            }
        }
        m
    }

    /// Per resident `x, y, state` as bytes, for drawing.
    pub fn render(&self, out: &mut Vec<u8>) {
        out.clear();
        for r in &self.residents {
            out.extend([r.pos.x as u8, r.pos.y as u8, r.state as u8]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(n: usize, ticks: u64) -> (u64, [u32; 5]) {
        let mut t = Town::new(n, 7, true);
        for _ in 0..ticks {
            t.tick();
        }
        (t.checksum(), t.counts())
    }

    #[test]
    fn repeatable_and_everyone_gets_to_work() {
        assert_eq!(run(200, 600), run(200, 600));
        let (_, c) = run(200, 600); // 10:00: all at work
        assert_eq!(c, [0, 200, 0, 0, 0]);
    }

    #[test]
    fn tavern_is_closed_on_day_two() {
        let mut t = Town::new(200, 7, false);
        let mut tavern = [0u32; 2];
        for tick in 0..2 * DAY {
            t.tick();
            if tick % DAY == 1100 {
                tavern[(tick / DAY) as usize] = t.counts()[State::Tavern as usize];
            }
        }
        assert!(tavern[0] > 0 && tavern[1] == 0, "{tavern:?}");
    }

    #[test]
    fn a_blocked_door_strands_walkers() {
        let mut t = Town::new(200, 7, false);
        for _ in 0..400 {
            t.tick();
        }
        let door = t.doors[t.houses]; // first workplace
        t.toggle(door.x, door.y);
        for _ in 0..150 {
            t.tick(); // workers set off at 07:00, the door is shut
        }
        assert!(t.counts()[State::Stuck as usize] > 0);
    }
}
