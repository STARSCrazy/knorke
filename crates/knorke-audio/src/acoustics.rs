//! Ray-traced acoustics on a grid: what the walls of a map do to a sound (Plan 17.6).
//!
//! Two questions, both answered from rays through the cells of a [`GridFrame`]:
//!
//! - [`walls`]: how much wall lies between a source and the listener, as the wall count that
//!   [`Command::Occlude`](crate::Command::Occlude) and [`Play::walls`](crate::Play::walls) take.
//!   Every wall cell on the straight line counts with its [`Material::pass`]; a way round the
//!   wall over up to [`Rays::bounces`] reflections counts instead when it is cheaper ("the line
//!   goes through, the echoes go round").
//! - [`room`]: the [`Room`] echo at the listener. [`Rays::count`] rays leave the listener in all
//!   directions and bounce off walls; every bounce point that sees the listener sends an echo
//!   back. Echoes closer than [`Rays::merge_ms`] are merged, the strongest [`Rays::keep`] remain
//!   and become the room's left, right and late tap.
//!
//! Model after an indie devlog on ray-traced audio (YouTube `J7v9CdburZk`): 48 rays, 3 bounces,
//! merge within 3 ms, keep 6. Below 40 rays the result jumps between neighbouring positions.
//!
//! Everything runs in tile space (cell `(0, 0)` spans `0..1`); distances are converted to
//! metres with [`Rays::cell_m`]. Non-square cells stretch the ray fan, which the coarse
//! result does not notice. Pure functions: no state, so nothing to snapshot; no allocation;
//! all math deterministic. Call them when the listener or a source moves to another cell, not
//! per frame.

use crate::{Listener, Room};
use knorke_math::{At, GridFrame, IVec2, Tile, Vec2, World2, det};

/// What a wall cell is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Wall count of one cell when sound goes straight through it (stone = 1).
    pub pass: f32,
    /// Share of the sound a bounce off this material keeps, `0..=1`.
    pub reflect: f32,
}

impl Material {
    /// Masonry: the reference wall.
    pub const STONE: Self = Self {
        pass: 1.0,
        reflect: 0.6,
    };
    /// Concrete: lets less through, reflects more.
    pub const CONCRETE: Self = Self {
        pass: 1.4,
        reflect: 0.7,
    };
    /// Wood: thin and soft.
    pub const WOOD: Self = Self {
        pass: 0.5,
        reflect: 0.35,
    };
    /// Metal plate: lets a fair share through and rings back almost everything.
    pub const METAL: Self = Self {
        pass: 0.6,
        reflect: 0.9,
    };
    /// Glass: thin, hard.
    pub const GLASS: Self = Self {
        pass: 0.3,
        reflect: 0.8,
    };
}

/// The map as the rays see it: the material of a cell, `None` for air.
pub trait Walls {
    /// Material of `cell`, `None` if sound passes freely.
    fn material(&self, cell: At<Tile, IVec2>) -> Option<Material>;
}

impl<F: Fn(At<Tile, IVec2>) -> Option<Material>> Walls for F {
    fn material(&self, cell: At<Tile, IVec2>) -> Option<Material> {
        self(cell)
    }
}

/// How many rays and how far.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rays {
    /// Rays in the fan, at most [`MAX_RAYS`].
    pub count: u16,
    /// Reflections per ray, at most [`MAX_BOUNCES`].
    pub bounces: u8,
    /// Cells a ray travels between two bounces before it counts as lost in the open.
    pub reach: f32,
    /// Metres per cell, for echo delays.
    pub cell_m: f32,
    /// Echoes closer than this in time become one.
    pub merge_ms: f32,
    /// Echoes kept after merging, at most [`MAX_KEEP`].
    pub keep: u8,
}

impl Default for Rays {
    fn default() -> Self {
        Self {
            count: 48,
            bounces: 3,
            reach: 24.0,
            cell_m: 3.0,
            merge_ms: 3.0,
            keep: 6,
        }
    }
}

/// Largest [`Rays::count`].
pub const MAX_RAYS: usize = 64;
/// Largest [`Rays::bounces`].
pub const MAX_BOUNCES: usize = 4;
/// Largest [`Rays::keep`].
pub const MAX_KEEP: usize = 8;

/// Speed of sound in air, metres per second.
const SOUND_M_S: f32 = 343.0;
/// Extra wall count of a bounce on top of what it loses (a detour is never free).
const BOUNCE_COST: f32 = 0.25;
/// Scales the returned share of the fan's sound to a [`Room::level`]: a closed stone room
/// returns about 1.2 over three bounces and lands at 0.5, well above the fixed
/// [`Room::STONE`], or the rooms would hardly differ from open air (heard 2026-12-19).
const ROOM_GAIN: f32 = 0.42;
/// Scales the returned share per bounce to [`Room::ring`]: stone 0.28, metal 0.57.
const RING_GAIN: f32 = 0.7;
/// Highest room level the rays may produce (a closed metal room).
const MAX_LEVEL: f32 = 1.0;
/// The echo line holds taps below 150 ms.
const MAX_TAP_MS: f32 = 149.0;
/// Step back off a wall face so the next walk starts in the air cell.
const NUDGE: f32 = 1e-4;

/// One echo arriving at the listener.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Echo {
    delay_ms: f32,
    /// Where it comes from: -1 left, 1 right.
    side: f32,
    gain: f32,
}

/// Wall count between `source` and `listener`: the straight line or the cheapest way round.
pub fn walls(
    map: &impl Walls,
    frame: &GridFrame,
    source: At<World2, Vec2>,
    listener: At<World2, Vec2>,
    rays: &Rays,
) -> f32 {
    let (from, to) = (frame.tile(source).value, frame.tile(listener).value);
    let mut direct = 0.0;
    segment(from, to, |cell| {
        if let Some(m) = map.material(At::new(cell)) {
            direct += m.pass;
        }
        false
    });
    if direct == 0.0 {
        return 0.0;
    }
    let mut best = direct;
    fan(map, from, to, rays, |_, cost, _| {
        best = det::min(best, cost)
    });
    best
}

/// The echo the walls around `listener` give: its room.
pub fn room(map: &impl Walls, frame: &GridFrame, listener: &Listener, rays: &Rays) -> Room {
    let at = frame.tile(listener.at).value;
    let mut echoes = [Echo::default(); MAX_RAYS * MAX_BOUNCES];
    let mut n = 0;
    fan(map, at, at, rays, |point, _, (path, gain)| {
        let rel = frame.world(At::new(point)).value - listener.at.value;
        let side = rel.dot(listener.right) / det::max(rel.length(), 1e-6);
        echoes[n] = Echo {
            delay_ms: path * rays.cell_m / SOUND_M_S * 1000.0,
            side,
            gain,
        };
        n += 1;
    });
    to_room(merge(&mut echoes[..n], rays), rays)
}

/// Casts the ray fan from `from`; for every bounce point that sees `to` calls
/// `hit(point, wall_count, (path_in_cells, gain))`. The gain is the ray's share of the fan
/// times what its bounces kept; distance is left to the delay, since the echo line has no
/// per-tap level.
fn fan(
    map: &impl Walls,
    from: Vec2,
    to: Vec2,
    rays: &Rays,
    mut hit: impl FnMut(Vec2, f32, (f32, f32)),
) {
    let count = usize::from(rays.count).min(MAX_RAYS);
    let bounces = usize::from(rays.bounces).min(MAX_BOUNCES);
    for i in 0..count {
        let angle = (i as f32 + 0.5) * core::f32::consts::TAU / count as f32;
        let (s, c) = det::sin_cos(angle);
        let (mut p, mut d) = (from, Vec2::new(c, s));
        let (mut travelled, mut energy, mut cost) = (0.0, 1.0, 0.0);
        for _ in 0..bounces {
            let Some(((_, m), t, axis)) = march(p, d, rays.reach, |c| map.material(At::new(c)))
            else {
                break;
            };
            travelled += t;
            energy *= m.reflect;
            cost += 1.0 - m.reflect + BOUNCE_COST;
            p += d * (t - NUDGE);
            if axis == 0 {
                d.x = -d.x;
            } else {
                d.y = -d.y;
            }
            if sees(map, p, to) {
                let path = travelled + (to - p).length();
                hit(p, cost, (path, energy / count as f32));
            }
        }
    }
}

/// Whether no wall cell lies between `a` and `b`.
fn sees(map: &impl Walls, a: Vec2, b: Vec2) -> bool {
    !segment(a, b, |cell| map.material(At::new(cell)).is_some())
}

/// Visits the cells the line from `a` to `b` enters, without `b`'s own cell; stops and returns
/// `true` once `visit` does.
fn segment(a: Vec2, b: Vec2, mut visit: impl FnMut(IVec2) -> bool) -> bool {
    let len = (b - a).length();
    if len < 1e-6 {
        return false;
    }
    let end = cell_of(b);
    march(a, (b - a) / len, len, |c| {
        (c != end && visit(c)).then_some(())
    })
    .is_some()
}

/// Walks from `p` along unit `d` up to `t_max` cells (Amanatides–Woo) and returns the first
/// entered cell where `stop` gives a value, with the distance to its face and the axis crossed
/// (0 = x, 1 = y).
fn march<T>(
    p: Vec2,
    d: Vec2,
    t_max: f32,
    mut stop: impl FnMut(IVec2) -> Option<T>,
) -> Option<((IVec2, T), f32, u8)> {
    let mut cell = cell_of(p);
    let step = |v: f32| i32::from(v > 0.0) - i32::from(v < 0.0);
    let (sx, sy) = (step(d.x), step(d.y));
    // Distance to the first face per axis and between faces; infinite on a still axis.
    let first = |c: i32, s: i32, pos: f32, dv: f32| {
        if s == 0 {
            f32::INFINITY
        } else {
            ((c + i32::from(s > 0)) as f32 - pos) / dv
        }
    };
    let (mut tx, mut ty) = (first(cell.x, sx, p.x, d.x), first(cell.y, sy, p.y, d.y));
    let (dx, dy) = (1.0 / d.x.abs(), 1.0 / d.y.abs());
    loop {
        let (t, axis) = if tx < ty { (tx, 0) } else { (ty, 1) };
        if t >= t_max {
            return None;
        }
        if axis == 0 {
            cell.x += sx;
            tx += dx;
        } else {
            cell.y += sy;
            ty += dy;
        }
        if let Some(v) = stop(cell) {
            return Some(((cell, v), det::max(t, 0.0), axis));
        }
    }
}

fn cell_of(p: Vec2) -> IVec2 {
    IVec2::new(p.x.floor() as i32, p.y.floor() as i32)
}

/// Sorts by delay, merges echoes from the same side within `merge_ms` of their group's first
/// and returns the groups, strongest first. Sides stay apart, or a room's left and right wall
/// would melt into one echo from the front.
fn merge<'a>(echoes: &'a mut [Echo], rays: &Rays) -> &'a [Echo] {
    echoes.sort_unstable_by(|a, b| a.delay_ms.total_cmp(&b.delay_ms));
    let mut n = 0;
    let mut last: [Option<usize>; 2] = [None; 2];
    for i in 0..echoes.len() {
        let e = echoes[i];
        let side = usize::from(e.side < 0.0);
        match last[side] {
            Some(g) if e.delay_ms - echoes[g].delay_ms < rays.merge_ms => {
                let g = &mut echoes[g];
                let sum = g.gain + e.gain;
                g.side = (g.side * g.gain + e.side * e.gain) / det::max(sum, 1e-9);
                g.gain = sum;
            }
            _ => {
                echoes[n] = e;
                last[side] = Some(n);
                n += 1;
            }
        }
    }
    let merged = &mut echoes[..n];
    merged.sort_unstable_by(|a, b| b.gain.total_cmp(&a.gain));
    merged
}

/// Left tap = strongest echo from the left, right tap = strongest from the right, late tap =
/// the last of the strongest `keep`; level from the share of sound that came back at all.
fn to_room(merged: &[Echo], rays: &Rays) -> Room {
    let Some(&first) = merged.first() else {
        return Room::NONE;
    };
    let side = |left: bool| {
        *merged
            .iter()
            .find(|e| (e.side < 0.0) == left)
            .unwrap_or(&first)
    };
    let kept = &merged[..usize::from(rays.keep).clamp(1, MAX_KEEP).min(merged.len())];
    let late = kept.iter().fold(0.0, |m, e| det::max(m, e.delay_ms));
    let ms = |d: f32| det::min(d, MAX_TAP_MS).round() as u16;
    let sum: f32 = merged.iter().map(|e| e.gain).sum();
    Room {
        level: det::min(sum * ROOM_GAIN, MAX_LEVEL),
        taps_ms: [ms(side(true).delay_ms), ms(side(false).delay_ms), ms(late)],
        // What came back per bounce: metal rings long, wood hardly.
        ring: RING_GAIN * sum / f32::from(rays.bounces.max(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A map from text rows: `#` stone, `m` metal, `w` wood, anything else air; outside is air.
    struct Map(&'static [&'static str]);

    impl Walls for Map {
        fn material(&self, cell: At<Tile, IVec2>) -> Option<Material> {
            let IVec2 { x, y } = cell.value;
            let row = self.0.get(usize::try_from(y).ok()?)?;
            match row.as_bytes().get(usize::try_from(x).ok()?)? {
                b'#' => Some(Material::STONE),
                b'm' => Some(Material::METAL),
                b'w' => Some(Material::WOOD),
                _ => None,
            }
        }
    }

    fn at(x: f32, y: f32) -> At<World2, Vec2> {
        At::new(Vec2::new(x, y))
    }

    fn listener(x: f32, y: f32) -> Listener {
        Listener {
            at: at(x, y),
            ..Listener::default()
        }
    }

    const F: GridFrame = GridFrame::UNIT;

    #[test]
    fn straight_line_counts_each_wall_cell_by_material() {
        let one = Map(&["..#..", "..#..", "..#.."]);
        let two = Map(&["..##..", "..##..", "..##.."]);
        let metal = Map(&["..m..", "..m..", "..m.."]);
        let r = Rays {
            bounces: 0,
            ..Rays::default()
        };
        let w = |m: &Map, x| walls(m, &F, at(0.5, 1.5), at(x, 1.5), &r);
        assert_eq!(w(&one, 4.5), 1.0);
        assert_eq!(w(&two, 5.5), 2.0);
        assert_eq!(w(&metal, 4.5), 0.6);
        assert_eq!(w(&one, 1.5), 0.0, "same side");
    }

    #[test]
    fn sound_goes_round_a_wall_it_cannot_pass() {
        // A thick stone block between source and listener, open above and below.
        let map = Map(&[
            "##########",
            "#........#",
            "#...###..#",
            "#...###..#",
            "#...###..#",
            "#........#",
            "##########",
        ]);
        let r = Rays::default();
        let round = walls(&map, &F, at(2.5, 3.5), at(7.5, 3.5), &r);
        let direct = walls(
            &map,
            &F,
            at(2.5, 3.5),
            at(7.5, 3.5),
            &Rays { bounces: 0, ..r },
        );
        assert_eq!(direct, 3.0);
        assert!(
            round < 1.5,
            "two bounces round the block must beat three stones: {round}"
        );
    }

    #[test]
    fn open_field_has_no_echo_and_closed_rooms_do() {
        let open = Map(&[]);
        assert_eq!(
            room(&open, &F, &listener(5.0, 5.0), &Rays::default()),
            Room::NONE
        );

        let small = Map(&["#####", "#...#", "#...#", "#...#", "#####"]);
        let hall = Map(&[
            "##########",
            "#........#",
            "#........#",
            "#........#",
            "#........#",
            "#........#",
            "#........#",
            "#........#",
            "#........#",
            "##########",
        ]);
        let s = room(&small, &F, &listener(2.5, 2.5), &Rays::default());
        let h = room(&hall, &F, &listener(5.0, 5.0), &Rays::default());
        assert!(s.level > 0.0 && h.level > 0.0, "{s:?} {h:?}");
        assert!(
            h.taps_ms[2] > s.taps_ms[2],
            "the hall answers later: {s:?} {h:?}"
        );
        assert!(h.taps_ms.iter().all(|&t| t > 0 && t < 150), "{h:?}");
    }

    #[test]
    fn metal_rings_louder_than_wood() {
        let metal = Map(&["mmmmm", "m...m", "m...m", "m...m", "mmmmm"]);
        let wood = Map(&["wwwww", "w...w", "w...w", "w...w", "wwwww"]);
        let r = Rays::default();
        let m = room(&metal, &F, &listener(2.5, 2.5), &r);
        let w = room(&wood, &F, &listener(2.5, 2.5), &r);
        assert!(m.level > w.level, "{m:?} {w:?}");
    }

    #[test]
    fn left_wall_close_gives_the_earlier_left_tap() {
        // Listener near the left wall of a wide room, facing +y with right = +x.
        let map = Map(&[
            "############",
            "#..........#",
            "#..........#",
            "#..........#",
            "#..........#",
            "############",
        ]);
        let room = room(&map, &F, &listener(1.6, 3.0), &Rays::default());
        assert!(room.taps_ms[0] < room.taps_ms[1], "{room:?}");
    }

    #[test]
    fn same_input_same_room() {
        let map = Map(&["#####", "#...#", "#..m#", "#...#", "#####"]);
        let a = room(&map, &F, &listener(2.3, 2.7), &Rays::default());
        let b = room(&map, &F, &listener(2.3, 2.7), &Rays::default());
        assert_eq!(a, b);
    }
}
