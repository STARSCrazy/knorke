//! Dread ([`View::dread`](super::View::dread)): the yard as a place to be afraid in. Hardly any
//! light but failing lamps on the pillars, mist in patches that drift, pale colours, dark
//! corners and grain.

use knorke_math::{Aabb2, Srgba8, Vec2, Vec3};
use knorke_render3d::{Film, Mist, Options3d};
use knorke_scene3d::light::noise;
use knorke_scene3d::{PointLight, Scene3d};

/// Places that frighten who comes there. Gives [`View::dread`](super::View::dread), which grows
/// and goes slowly: at the edge of a place nothing jumps.
#[derive(Clone, Debug, Default)]
pub struct Haunts {
    /// The places as (x, z) and the dread in each; where they overlap the worst counts.
    pub places: Vec<(Aabb2, f32)>,
    /// The whole yard, as if a place of 1 covered it.
    pub everywhere: bool,
    now: f32,
}

impl Haunts {
    /// Seconds from no dread to all of it, and back.
    pub const SECONDS: f32 = 4.0;

    /// No dread yet.
    pub fn new(places: Vec<(Aabb2, f32)>) -> Self {
        Self {
            places,
            ..Self::default()
        }
    }

    /// The dread now, `seconds` after the last call, with the figure at `at` (x, z).
    pub fn follow(&mut self, at: Vec2, seconds: f32) -> f32 {
        let here = self.places.iter().filter(|(area, _)| area.contains(at));
        let all = if self.everywhere { 1.0 } else { 0.0 };
        let aim = here.fold(all, |worst, &(_, dread)| f32::max(worst, dread));
        let step = seconds / Self::SECONDS;
        self.now += (aim - self.now).clamp(-step, step);
        self.now
    }
}

/// How a lamp burns.
#[derive(Clone, Copy)]
pub(super) enum Burns {
    /// Mostly; now and then its contact is loose.
    Failing,
    /// Swells and fades like an alarm.
    Alarm,
}

impl Burns {
    #[cfg(feature = "sound")]
    pub(super) fn fails(self) -> bool {
        matches!(self, Self::Failing)
    }
}

/// Lamps before the pillars: where, colour, strength, reach and how each burns. The first one
/// casts shadows: each that does costs a map.
pub(super) const LAMPS: [(Vec3, u32, f32, f32, Burns); 5] = [
    (
        Vec3::new(1.5, 4.2, -21.9),
        0xd8_f0_dc,
        1.0,
        22.0,
        Burns::Failing,
    ),
    (
        Vec3::new(-10.5, 4.0, 21.9),
        0xff_c0_70,
        0.9,
        13.0,
        Burns::Failing,
    ),
    (
        Vec3::new(21.9, 3.6, -4.5),
        0xff_18_08,
        0.9,
        15.0,
        Burns::Alarm,
    ),
    (
        Vec3::new(-21.9, 3.6, 7.5),
        0xff_18_08,
        0.9,
        15.0,
        Burns::Alarm,
    ),
    (
        Vec3::new(21.9, 4.0, 13.5),
        0xd8_f0_dc,
        0.8,
        13.0,
        Burns::Failing,
    ),
];

/// How much of its light a lamp with a loose contact gives at `time`: at most three times a second
/// on and off, for faster flashes can harm people.
pub(super) fn loose(time: f64, seed: u32) -> f32 {
    if noise(time * 0.05, seed) < 0.6 {
        return 1.0 - 0.15 * noise(time, seed + 1);
    }
    let on = ((noise(time * 0.4, seed + 2) - 0.4) * 8.0).clamp(0.0, 1.0);
    0.04 + 0.8 * on
}

/// From `a` to `b`, both above 0, as the eye sees even steps in the dark.
fn dim(a: f32, b: f32, share: f32) -> f32 {
    a * (b / a).powf(share)
}

fn blend(a: Srgba8, b: u32, share: f32) -> Srgba8 {
    let b = Srgba8::from_rgb_u32(b);
    let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Srgba8::rgb(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b))
}

/// The lamps of a scene.
pub(super) struct Lamps([u32; LAMPS.len()]);

impl Lamps {
    pub(super) fn new(scene: &mut Scene3d) -> Self {
        Self(core::array::from_fn(|i| {
            scene.lights.create(Self::lamp(i, 0.0, 0.0))
        }))
    }

    /// How much of its light lamp `i` gives at `time`.
    pub(super) fn burns(i: usize, time: f64) -> f32 {
        match LAMPS[i].4 {
            Burns::Failing => loose(time, 10 * i as u32),
            Burns::Alarm => 0.55 + 0.45 * (time as f32 * 1.7 + i as f32).sin(),
        }
    }

    fn lamp(i: usize, dread: f32, time: f64) -> PointLight {
        let (pos, color, strength, radius, _) = LAMPS[i];
        PointLight {
            pos,
            color: Srgba8::from_rgb_u32(color),
            strength: strength * dread * Self::burns(i, time),
            radius,
            flicker: 0.0,
            seed: 0,
            shadows: i == 0,
            ..Default::default()
        }
    }

    /// Lights them; returns where each is, its colour and how brightly it burns.
    pub(super) fn light<'a>(
        &'a self,
        scene: &'a mut Scene3d,
        dread: f32,
        time: f64,
    ) -> impl Iterator<Item = (Vec3, Srgba8, f32)> + 'a {
        self.0.iter().enumerate().map(move |(i, id)| {
            let lamp = Self::lamp(i, dread, time);
            scene.lights.set(*id, lamp);
            (lamp.pos, lamp.color, lamp.strength / LAMPS[i].2)
        })
    }
}

/// Takes the light of the sky out of a frame and brings in mist and film, by `dread` from 0 to
/// 1. After the probe has taken its pictures, which know nothing of it.
pub(super) fn darken(dread: f32, options: &mut Options3d, scene: &mut Scene3d) {
    if dread <= 0.0 {
        return;
    }
    if let Some(e) = &mut options.environment {
        let left = dim(e.strength, 0.02, dread) / e.strength;
        e.strength *= left;
        if let Some(probe) = &mut options.probe {
            probe.strength *= left;
        }
    }
    if let Some(sun) = &mut scene.lights.sun {
        sun.strength = dim(sun.strength, 0.05, dread);
        sun.color = blend(sun.color, 0x90_b8_c0, dread);
    }
    let around = &mut scene.lights.ambient.1;
    *around = dim(*around, 0.02, dread);
    options.background = blend(options.background, 0x05_08_08, dread);
    if let Some((zenith, _)) = &mut options.look.sky {
        *zenith = zenith.map(|v| v * (1.0 - dread));
    }
    if let Some(m) = &mut options.mist {
        *m = Mist {
            density: dim(m.density, 0.075, dread),
            height: m.height + (3.0 - m.height) * dread,
            around: m.around + (1.2 - m.around) * dread,
            lamps: m.lamps + (2.0 - m.lamps) * dread,
            patches: 0.9 * dread,
            patch: 3.5,
            drift: Vec3::new(0.4, 0.03, 0.22),
            ..*m
        };
    }
    if let Some(e) = &mut options.exposure {
        // the eye does not get used to this dark
        e.factor.1 += (1.2 - e.factor.1) * dread;
    }
    options.look.set_grade(
        blend(Srgba8::WHITE, 0xe4_ff_f4, dread),
        1.0,
        1.0 - 0.45 * dread,
    );
    options.film = Some(Film {
        rim: 0.75 * dread,
        grain: 0.07 * dread,
        ..Film::default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_haunted_place_frightens_slowly_and_lets_go() {
        let area = |x: f32| Aabb2 {
            min: Vec2::new(x, 0.0),
            max: Vec2::new(x + 10.0, 10.0),
        };
        let mut haunts = Haunts::new(vec![(area(0.0), 1.0), (area(5.0), 0.5)]);
        let mut stay = |x: f32, everywhere: bool| {
            haunts.everywhere = everywhere;
            let before = haunts.follow(Vec2::new(x, 5.0), 0.0);
            let mut last = before;
            for _ in 0..60 * 5 {
                let now = haunts.follow(Vec2::new(x, 5.0), 1.0 / 60.0);
                assert!((now - last).abs() < 0.005, "{last} {now}");
                last = now;
            }
            last
        };
        assert_eq!(stay(-1.0, false), 0.0);
        // where two overlap, the worst
        assert_eq!(stay(7.0, false), 1.0);
        assert_eq!(stay(12.0, false), 0.5);
        assert_eq!(stay(-1.0, true), 1.0);
        assert_eq!(stay(-1.0, false), 0.0);
    }

    #[test]
    fn the_haunted_corner_has_a_lamp_and_is_not_where_one_starts() {
        let haunted = crate::play::HAUNTED;
        let start = crate::play::Play::new().figure.pos;
        assert!(!haunted.contains(Vec2::new(start.x, start.z)));
        assert!(
            (LAMPS.iter()).any(|(at, ..)| haunted.contains(Vec2::new(at.x, at.z))),
            "no lamp"
        );
    }

    #[test]
    fn a_loose_contact_never_flashes_fast() {
        for seed in 0..40 {
            // when it went on, in the last second
            let mut flashes: Vec<f64> = Vec::new();
            let (mut before, mut darkest) = (1.0, 1.0);
            for k in 0..60 * 120 {
                let time = f64::from(k) / 60.0;
                let now = loose(time, seed);
                assert!((0.0..=1.0).contains(&now));
                darkest = f32::min(darkest, now);
                if before < 0.4 && now >= 0.4 {
                    flashes.push(time);
                }
                before = now;
                flashes.retain(|t| time - t < 1.0);
                assert!(flashes.len() <= 3, "{seed}: {flashes:?}");
            }
            assert!(darkest < 0.1, "{seed} never goes out");
        }
    }
}
