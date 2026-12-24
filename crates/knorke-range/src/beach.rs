//! A sunny beach for the figure of `knorke-figure` to walk on: sand that falls evenly into the
//! sea in the north, dunes in the south. The waves of `knorke_scene3d::sea` push the figure
//! and carry it where it swims. They follow from the tick alone and are no part of the snapshot.

use knorke_math::{Srgba8, Vec2, Vec3, det};
use knorke_replay::Simulation;
use knorke_scene3d::sea::{Moment, Sea, Shore, Swell};
use knorke_types::{Reader, SnapshotBuf, SnapshotError, Tick, restore};

use crate::TICKS_PER_SECOND;
use crate::stroll::{Ground, RADIUS, Stroller, Water, Wish};

/// The sea before the beach.
pub const SEA: Sea = Sea {
    level: 0.0,
    wind: 5.0,
    to: Vec2::new(0.35, 0.94),
    shore: Some(SHORE),
    absorbs: [0.40, 0.075, 0.055],
    color: Srgba8::rgb(4, 82, 112),
};

/// Its waterline.
pub const SHORE: Shore = Shore {
    at: Vec2::ZERO,
    out: Vec2::new(0.0, -1.0),
    slope: SLOPE,
    breakers: 0.62,
    seconds: 6.5,
    runs: 2.6,
};

/// How far the sand falls per metre towards the sea.
pub const SLOPE: f32 = 0.06;
/// Metres from the waterline to where the dunes begin.
const DUNES: f32 = 20.0;
/// How far the figure gets: up the dunes, into the water, and to either side.
const REACH: [f32; 3] = [46.0, 70.0, 90.0];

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
    SHORE.off(at)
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

/// The sand and the sea in one tick.
struct Sand(Moment);

impl Ground for Sand {
    fn water(&self, pos: Vec3) -> Option<Water> {
        let at = Vec2::new(pos.x, pos.z);
        // farther up not even the last of a wave gets
        (off(at) > -12.0).then(|| {
            let spot = self.0.at(at);
            Water {
                level: spot.level,
                flow: spot.flow,
                rolls: spot.rolls,
            }
        })
    }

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
    /// The waves of its wind; always the same.
    swell: Swell,
}

impl Beach {
    /// The sea at `time` seconds, as the figure feels it.
    pub fn sea(&self, time: f64) -> Moment {
        Moment::new(&SEA, &self.swell, time)
    }

    /// The figure on the dry sand, looking out to sea.
    pub fn new() -> Self {
        Self::at(Vec2::new(0.0, 9.0))
    }

    /// The figure at `at` (x, z).
    pub fn at(at: Vec2) -> Self {
        let pos = Vec3::new(at.x, height(at), at.y);
        Self {
            figure: Stroller::at(pos, core::f32::consts::PI),
            swell: Swell::new(SEA.wind, SEA.to),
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

    fn step(&mut self, tick: Tick, wishes: &[Wish]) {
        let sand = Sand(self.sea(tick.0 as f64 / TICKS_PER_SECOND as f64));
        for w in wishes {
            self.figure.apply(w, &sand);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroll::Act;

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
    fn one_swims_out_with_the_waves_and_comes_back_to_the_dunes() {
        let mut beach = Beach::new();
        let sea = Vec2::new(0.0, -1.0);
        let (mut low, mut high, mut turns, mut was) = (f32::MAX, f32::MIN, 0, Act::Stand);
        for t in 0..6000 {
            let wish = Wish {
                go: sea,
                run: true,
                ..Wish::default()
            };
            beach.step(Tick(t), &[wish]);
            let f = beach.figure;
            turns += u32::from((f.act() == Act::Swim) != (was == Act::Swim));
            was = f.act();
            let at = Vec2::new(f.pos.x, f.pos.z);
            assert!(f.pos.y > height(at) - 0.1, "{t}: {f:?}");
            if t > 3000 {
                let up = f.pos.y;
                (low, high) = (det::min(low, up), det::max(high, up));
            }
        }
        // she lies on the water, not at the bottom, and it goes up and down with her
        assert_eq!(beach.figure.act(), Act::Swim);
        assert!(
            high - low > 0.15 && high < 0.0 && low > -2.0,
            "{low} to {high}"
        );
        assert!(turns <= 9, "{turns} times between wading and swimming");
        let at = beach.figure.pos;
        assert!(off(Vec2::new(at.x, at.z)) > 40.0, "{at:?}");
        walk(&mut beach, sea * -1.0, 9000);
        let at = beach.figure.pos;
        assert!(at.y > 1.5 && at.z > 40.0, "{at:?}");
        assert!((at.y - height(Vec2::new(at.x, at.z))).abs() < 0.05);
    }

    #[test]
    fn the_surf_knocks_over_who_stands_in_it() {
        // two minutes at each place: how often it falls, goes to its knees and only staggers
        let blows = |out: f32, duck: bool, yaw: f32| {
            let mut beach = Beach::at(Vec2::new(0.0, -out));
            let (mut count, mut was) = ([0; 3], Act::Stand);
            for t in 0..7200 {
                let wish = Wish {
                    duck,
                    ..Wish::default()
                };
                beach.step(Tick(t), &[wish]);
                let act = beach.figure.act();
                if act != was {
                    let kinds = [Act::Blast, Act::Kneel, Act::Stagger];
                    for (n, kind) in count.iter_mut().zip(kinds) {
                        *n += u32::from(act == kind);
                    }
                }
                was = act;
                // the waves carry it ashore; the test wants it where it was
                let at = Vec2::new(0.0, -out);
                if act == Act::Stand {
                    beach.figure.pos = Vec3::new(at.x, height(at), at.y);
                    beach.figure.yaw = yaw;
                }
            }
            count
        };
        let all = [2.0, 5.0, 8.0, 11.0, 14.0, 17.0].map(|out| {
            (
                blows(out, false, core::f32::consts::PI),
                blows(out, true, 0.0),
                blows(out, false, 0.0),
            )
        });
        let sum = |of: usize, act: usize| {
            let one = |a: &([u32; 3], [u32; 3], [u32; 3])| [a.0, a.1, a.2][of][act];
            all.iter().map(one).sum::<u32>()
        };
        // up to the shins it is no blow; farther out most waves make it stagger, the large ones
        // throw it over, and hardly ever who ducks
        assert_eq!(all[0], ([0; 3], [0; 3], [0; 3]), "{all:?}");
        assert!(sum(0, 2) > 40 && (4..30).contains(&sum(0, 0)), "{all:?}");
        assert!(4 * sum(1, 0) <= sum(0, 0), "{all:?}");
    }

    #[test]
    fn who_does_nothing_is_carried_by_the_waves() {
        let mut beach = Beach::at(Vec2::new(0.0, -28.0));
        let was = beach.figure.pos;
        walk(&mut beach, Vec2::ZERO, 1800);
        let f = beach.figure;
        assert!(
            f.speed == Vec2::ZERO && (f.pos - was).length() > 0.5,
            "{f:?}"
        );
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
        let mut a = Beach::at(Vec2::new(0.0, -20.0));
        walk(&mut a, Vec2::new(0.3, -1.0), 400);
        assert_eq!(a.figure.act(), Act::Swim);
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
