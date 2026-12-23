//! The yard with crates for the figure of `knorke-figure` to walk, jump and climb on: for
//! trying out bodies, motions and clothes.

use knorke_collision::GridWorld;
use knorke_math::{Vec2, Vec3, det};
use knorke_replay::Simulation;
use knorke_types::{Reader, SnapshotBuf, SnapshotError, Tick, restore};

use crate::{slide, walls};

pub use knorke_figure::stroll::*;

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

/// Before the crates, looking at them.
pub(crate) fn at_the_start() -> Stroller {
    Stroller::at(Vec3::new(0.0, 0.0, 16.0), core::f32::consts::PI)
}

/// The figure in the yard.
#[derive(Clone, Debug)]
pub struct Stroll {
    /// The figure; read it freely, change it only through wishes.
    pub figure: Stroller,
    /// Fixed, so not in the snapshot.
    yard: Yard,
}

impl Stroll {
    /// The figure before the crates.
    pub fn new() -> Self {
        Self {
            figure: at_the_start(),
            yard: Yard { walls: walls() },
        }
    }
}

impl Default for Stroll {
    fn default() -> Self {
        Self::new()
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
