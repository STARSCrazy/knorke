//! Where water hit a figure and how it spreads, runs down and dries: wet places in the rest
//! pose, so they stay on the cloth however it moves. For the picture only.

use knorke_math::{Vec3, det};
use knorke_scene3d::{SOAKS, Soak};

/// Cubic metres of water a square metre of clothes holds.
const HOLDS: f32 = 0.0004;
/// A place grows to this radius; then the water runs down, at so many metres a second and so
/// far at most.
const WIDEST: f32 = 0.2;
const RUNS: (f32, f32) = (0.7, 1.3);
/// Less water than this only makes damp.
const SMALL: f32 = 0.03;
/// Seconds until soaked clothes are dry, as in [`trace`](crate::trace).
const DRIES: f32 = 75.0;
/// Hair begins at this height of the rest pose, and so many cubic metres soak it.
const HAIR: (f32, f32) = (1.5, 0.0004);

#[derive(Clone, Copy, Debug, Default)]
struct Place {
    soak: Soak,
    /// Water that has not spread yet.
    more: f32,
    /// 1 = just hit, 0 = dry.
    left: f32,
}

/// The wet places of one figure.
#[derive(Clone, Debug, Default)]
pub struct Soaked {
    places: Vec<Place>,
    shown: Vec<Soak>,
    hair: f32,
    /// All of the hair as one place.
    head: [Soak; 1],
}

impl Soaked {
    /// `water` cubic metres hit it at `at` in its rest pose
    /// ([`Figure::struck`](crate::body::Figure::struck)).
    pub fn hit(&mut self, at: Vec3, water: f32) {
        if at.y > HAIR.0 {
            self.hair = det::min(self.hair + water / HAIR.1, 1.0);
        }
        let far = |p: &Place| (p.soak.at - at).length();
        let full = self.places.len() == SOAKS;
        let near = (self.places.iter_mut()).min_by(|a, b| far(a).total_cmp(&far(b)));
        let own = near.filter(|p| full || far(p) < det::max(0.7 * p.soak.radius, SMALL));
        if let Some(p) = own {
            p.more = det::min(p.more + water, 0.004);
            p.left = 1.0;
            p.soak.at += (at - p.soak.at) * 0.03;
            return;
        }
        self.places.push(Place {
            soak: Soak {
                at,
                radius: 0.012,
                ..Soak::default()
            },
            more: water,
            left: 1.0,
        });
    }

    /// Lets the water spread, run down and dry for `seconds`.
    pub fn step(&mut self, seconds: f32) {
        const PI: f32 = core::f32::consts::PI;
        self.hair = det::max(self.hair - seconds / DRIES, 0.0);
        self.places.retain_mut(|p| {
            let s = &mut p.soak;
            if p.more > 0.0 {
                let area = PI * s.radius * s.radius + p.more / HOLDS;
                let radius = det::min((area / PI).sqrt(), WIDEST);
                // it creeps through the cloth, the faster the more there is
                let radius = det::min(radius, s.radius + 2.5 * seconds);
                p.more -= PI * (radius * radius - s.radius * s.radius) * HOLDS;
                s.radius = radius;
                if p.more > 0.0 && radius > 0.06 {
                    let runs = p.more / (2.0 * radius * HOLDS);
                    let runs = det::min(runs, RUNS.0 * seconds);
                    s.run += runs;
                    p.more -= runs * 2.0 * radius * HOLDS;
                }
                s.run = det::min(s.run, RUNS.1);
            }
            p.left -= seconds / DRIES;
            // cloth stays dark for long and then dries fast
            let dry = 1.0 - p.left;
            s.much = (1.0 - dry * dry) * det::min(0.6 + 0.4 * s.radius / (2.0 * SMALL), 1.0);
            p.left > 0.0
        });
        self.head = [Soak {
            at: Vec3::new(0.0, HAIR.0, 0.0),
            radius: 9.0,
            run: 0.0,
            much: self.hair,
        }];
        self.shown.clear();
        self.shown.extend(self.places.iter().map(|p| p.soak));
    }

    /// The places, at most [`SOAKS`], for [`Mesh::set_soaks`](knorke_scene3d::Mesh::set_soaks).
    pub fn places(&self) -> &[Soak] {
        &self.shown
    }

    /// The same for the hair, which is wet all over or not at all.
    pub fn head(&self) -> &[Soak] {
        if self.hair > 0.0 { &self.head } else { &[] }
    }

    /// How wet it is at `p` of the rest pose, 0 to 1.
    pub fn wets(&self, p: Vec3) -> f32 {
        self.shown.iter().map(|s| s.wets(p)).fold(0.0, det::max)
    }

    /// How wet the hair is, 0 to 1.
    pub fn hair(&self) -> f32 {
        self.hair
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_water_soaks_more_runs_down_and_dries() {
        let after = |flow: f32, seconds: u32| {
            let mut s = Soaked::default();
            for _ in 0..60 {
                s.hit(Vec3::new(0.0, 1.2, 0.1), flow / 60.0);
                s.step(1.0 / 60.0);
            }
            (0..60 * seconds).for_each(|_| s.step(1.0 / 60.0));
            s
        };
        let wet = |s: &Soaked, y: f32| {
            let p = Vec3::new(0.0, y, 0.1);
            s.places().iter().map(|s| s.wets(p)).fold(0.0, det::max)
        };
        let (toy, hose) = (after(6e-6, 0), after(0.3e-3, 0));
        // a second of the toy pistol makes a spot of a few centimetres
        assert!((0.04..0.09).contains(&toy.places()[0].radius));
        assert!(wet(&toy, 1.2) > 0.9 && wet(&toy, 1.0) == 0.0);
        assert!(wet(&hose, 0.8) > 0.9 && wet(&hose, 1.5) == 0.0);
        assert!(after(0.3e-3, 80).places().is_empty());
    }

    #[test]
    fn it_never_shows_more_places_than_there_may_be() {
        let mut s = Soaked::default();
        for k in 0..200 {
            let turn = k as f32 * 0.7;
            let at = Vec3::new(0.3 * det::sin(turn), 0.009 * k as f32, 0.3 * det::cos(turn));
            s.hit(at, 1e-5);
        }
        s.step(0.016);
        assert_eq!(s.places().len(), SOAKS);
        assert!(s.hair() > 0.0);
    }
}
