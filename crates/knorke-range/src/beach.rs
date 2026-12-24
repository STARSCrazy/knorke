//! A sunny beach for the figure of `knorke-figure` to walk on: sand that falls evenly into the
//! sea in the north, dunes in the south. Shows what `knorke_render3d::Sea` can do.
//!
//! The sea is a picture only: it does not push the figure, and the waves are no part of the
//! simulation.

use knorke_math::{Vec2, Vec3, det};
use knorke_replay::Simulation;
use knorke_types::{Reader, SnapshotBuf, SnapshotError, Tick, restore};

use crate::stroll::{Ground, RADIUS, Stroller, Wish};

/// How far the sand falls per metre towards the sea.
pub const SLOPE: f32 = 0.06;
/// Metres from the waterline to where the dunes begin.
const DUNES: f32 = 20.0;
/// How far the figure gets: up the dunes, into the water, and to either side.
const REACH: [f32; 3] = [46.0, 13.0, 90.0];

/// What stands on the sand and the radius of what is in the way: palms, parasols.
pub const PALMS: [Vec2; 5] = [
    Vec2::new(-11.0, 21.0),
    Vec2::new(-14.5, 24.0),
    Vec2::new(12.5, 22.5),
    Vec2::new(24.0, 26.0),
    Vec2::new(-30.0, 25.0),
];
/// See [`PALMS`].
pub const PARASOLS: [Vec2; 2] = [Vec2::new(-5.0, 9.5), Vec2::new(8.0, 11.5)];
const TRUNKS: [f32; 2] = [0.22, 0.05];

/// Metres from the waterline out to sea at `at` (x, z); on land less than 0.
pub fn off(at: Vec2) -> f32 {
    // the wiggle of `knorke_render3d::Shore::off` for a shore through 0 that looks north
    -at.y + 0.7 * det::sin(at.x / 7.0) + 2.2 * det::sin(at.x / 31.0 + 1.0)
}

/// Height of the sand at `at` over the resting water.
pub fn height(at: Vec2) -> f32 {
    let up = -off(at);
    let rise = ((up - DUNES) / 24.0).clamp(0.0, 1.0);
    let rise = rise * rise * (3.0 - 2.0 * rise);
    let dunes = 2.6
        + 1.3 * det::sin(at.x / 11.0 + 0.6 * det::sin(at.y / 9.0))
        + 0.8 * det::sin(at.x / 5.3 + at.y / 7.0);
    SLOPE * det::min(up, DUNES + 10.0) + rise * dunes
}

#[derive(Clone, Copy, Debug)]
struct Sand;

impl Ground for Sand {
    fn height(&self, pos: Vec3) -> f32 {
        height(Vec2::new(pos.x, pos.z))
    }

    fn slide(&self, pos: Vec3, step: Vec2) -> Vec2 {
        let mut at = Vec2::new(pos.x, pos.z) + step;
        let trunks = |all: &'static [Vec2], r: f32| all.iter().map(move |&at| (at, r));
        for (trunk, r) in trunks(&PALMS, TRUNKS[0]).chain(trunks(&PARASOLS, TRUNKS[1])) {
            let away = at - trunk;
            let far = away.length();
            if far < r + RADIUS && far > 1e-4 {
                at = trunk + away * ((r + RADIUS) / far);
            }
        }
        let [up, out, side] = REACH;
        at.x = at.x.clamp(-side, side);
        let s = off(at);
        at.y += s - s.clamp(-up, out);
        at
    }

    fn climb(&self, _: Vec3, _: f32) -> Option<(Vec3, Vec3)> {
        None
    }
}

/// The figure on the beach.
#[derive(Clone, Debug)]
pub struct Beach {
    /// The figure; read it freely, change it only through wishes.
    pub figure: Stroller,
}

impl Beach {
    /// The figure on the dry sand, looking out to sea.
    pub fn new() -> Self {
        Self::at(Vec2::new(0.0, 9.0))
    }

    /// The figure at `at` (x, z).
    pub fn at(at: Vec2) -> Self {
        let pos = Vec3::new(at.x, height(at), at.y);
        Self {
            figure: Stroller::at(pos, core::f32::consts::PI),
        }
    }
}

impl Default for Beach {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulation for Beach {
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
            self.figure.apply(w, &Sand);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(beach: &mut Beach, go: Vec2, ticks: u64) {
        for t in 0..ticks {
            let wish = Wish {
                go,
                run: true,
                ..Wish::default()
            };
            beach.step(Tick(t), &[wish]);
        }
    }

    #[test]
    fn one_wades_in_but_not_out_to_sea_and_stays_on_the_sand() {
        let mut beach = Beach::new();
        walk(&mut beach, Vec2::new(0.0, -1.0), 1200);
        let at = beach.figure.pos;
        let here = Vec2::new(at.x, at.z);
        assert!((off(here) - REACH[1]).abs() < 0.1, "{at:?}");
        assert!((at.y - height(here)).abs() < 0.05 && at.y < -0.7);
        walk(&mut beach, Vec2::new(0.0, 1.0), 3000);
        let at = beach.figure.pos;
        assert!(at.y > 1.5 && at.z > 40.0, "{at:?}");
        assert!((at.y - height(Vec2::new(at.x, at.z))).abs() < 0.05);
    }

    #[test]
    fn a_palm_is_in_the_way() {
        let mut beach = Beach::at(PALMS[0] + Vec2::new(0.02, -4.0));
        let mut nearest = f32::MAX;
        for _ in 0..240 {
            walk(&mut beach, Vec2::new(0.0, 1.0), 1);
            let at = beach.figure.pos;
            nearest = det::min(nearest, (Vec2::new(at.x, at.z) - PALMS[0]).length());
        }
        assert!(nearest > TRUNKS[0] + RADIUS - 0.02, "{nearest}");
    }

    #[test]
    fn a_walk_repeats_from_a_snapshot() {
        let mut a = Beach::new();
        walk(&mut a, Vec2::new(0.3, -1.0), 90);
        let mut bytes = SnapshotBuf::new();
        a.save(&mut bytes);
        let mut b = Beach::new();
        b.restore(bytes.bytes()).unwrap();
        for x in [&mut a, &mut b] {
            walk(x, Vec2::new(1.0, 0.5), 90);
        }
        assert_eq!((a.figure.pos, a.figure.yaw), (b.figure.pos, b.figure.yaw));
    }
}
