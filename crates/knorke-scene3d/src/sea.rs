//! The sea ([`Sea`]) and the sky over it ([`Sky`]): what it is made of, for the renderer, and
//! where its surface is ([`Moment`]), for whatever swims in it.
//!
//! Out at sea the surface is the sum of [`WAVES`] waves in five sizes: directions and heights
//! are drawn once from a wind's spectrum ([`Swell`]), each wave runs at the speed water gives its
//! length. Before a [`Shore`] come breakers: crests that slow down over the rising ground, stand
//! up, fall over and run up the sand as a thin sheet.
//!
//! `knorke-render3d` draws it. The numbers here are the same on every platform, so a
//! simulation may use them.
use crate::air::{Air, Clouds};
use knorke_math::{Srgba8, Vec2, det};
use knorke_types::{splitmix64, unit_f32};

/// Sizes of tiles the waves repeat in, and waves in each.
pub const TILES: usize = 5;
/// See [`TILES`].
pub const WAVES: usize = 40;
/// Width of the tiles in metres: no multiples of each other, so the sum does not repeat to the eye.
/// A tile holds waves from half its width down to a ninth.
pub const WIDTHS: [f32; TILES] = [320.0, 71.0, 15.9, 3.57, 0.79];
/// Most and fewest waves of a length across a tile.
const ACROSS: (f32, f32) = (2.0, 9.0);
const GRAVITY: f32 = 9.81;
const TAU: f32 = core::f32::consts::TAU;
/// How often the crests of [`Shore`] come before their numbers start over.
pub const AGAIN: f64 = 1024.0;

/// A straight coast. The ground falls evenly into the water, with a slow wiggle along it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shore {
    /// A point of the line where the resting water ends (x, z).
    pub at: Vec2,
    /// Out to sea, one unit long.
    pub out: Vec2,
    /// How far the ground falls per metre out to sea (0.06 = a flat beach).
    pub slope: f32,
    /// Height of the breakers over deep water, in metres, and seconds from one to the next.
    pub breakers: f32,
    /// See `breakers`.
    pub seconds: f32,
    /// How far up the sand a middling one runs, in metres.
    pub runs: f32,
}

impl Shore {
    /// Metres from the waterline out to sea at `at` (x, z); on land less than 0.
    pub fn off(&self, at: Vec2) -> f32 {
        let q = at - self.at;
        let along = self.along(at);
        q.dot(self.out) + 0.7 * det::sin(along / 7.0) + 2.2 * det::sin(along / 31.0 + 1.0)
    }

    /// Metres along the coast from the point `at` of the shore.
    fn along(&self, at: Vec2) -> f32 {
        let q = at - self.at;
        q.y * self.out.x - q.x * self.out.y
    }

    /// Height of the ground over the resting water at `at`. The host's ground has to be this
    /// under water and as far up as the water runs.
    pub fn ground(&self, at: Vec2) -> f32 {
        -self.slope * self.off(at)
    }
}

/// Water to the horizon, with waves. It is drawn after the opaque picture, which shows through it
/// where it is shallow; needs `Options3d::lighting` of
/// `knorke-render3d`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sea {
    /// Height of the resting water (world y).
    pub level: f32,
    /// Speed of the wind in metres a second, and the way it blows (x, z): the waves it makes.
    pub wind: f32,
    /// See `wind`.
    pub to: Vec2,
    /// Where it meets land; `None` = open sea.
    pub shore: Option<Shore>,
    /// Share of red, green and blue light lost per metre of water.
    pub absorbs: [f32; 3],
    /// The colour of deep water in white light.
    pub color: Srgba8,
}

impl Default for Sea {
    /// Clear warm water in a light breeze, without a shore.
    fn default() -> Self {
        Self {
            level: 0.0,
            wind: 5.0,
            to: Vec2::new(0.0, 1.0),
            shore: None,
            absorbs: [0.38, 0.07, 0.05],
            color: Srgba8::rgb(4, 74, 104),
        }
    }
}

/// The disc of the sun with its glow and fair-weather clouds, over the background and its gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    /// Share of the sky under clouds, 0 to 1.
    pub clouds: f32,
    /// How fast they drift (x, z), in metres a second; they hang 1500 metres up.
    pub drift: Vec2,
    /// How bright the glow around the sun is; 0 = no sun to see.
    pub sun: f32,
    /// The sky itself as the air makes it, by the height of the sun, in place of background and
    /// gradient. Those and the backdrop's layers (stars) show only where it is dark. Distant things
    /// fade into it. `None` = the background's.
    pub air: Option<Air>,
    /// A picture all around in place of background, gradient and the air's sky; `None` = none.
    /// The probe takes it up, so it lights the scene.
    pub picture: Option<SkyPicture>,
    /// Clouds with a body, before the flat ones; `None` = none.
    pub thick: Option<Clouds>,
}

/// A picture of a whole sky, twice as wide as high: across all the ways of the compass, down
/// from straight up to straight down. A [`Backdrop`](crate::Backdrop) is the choice for pixel art,
/// for a part of the sky and for more than one layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyPicture {
    /// The texture, a photo ([`Texture::smoothed`](crate::Texture::smoothed)) or one of
    /// [`read_hdr`](crate::read_hdr).
    pub texture: i32,
    /// Where the middle of the picture lies: 0 = north (-z), radians clockwise seen from above.
    pub turn: f32,
    /// Factor on its light.
    pub brightness: f32,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            clouds: 0.4,
            drift: Vec2::new(6.0, 2.0),
            sun: 1.0,
            air: None,
            picture: None,
            thick: None,
        }
    }
}

impl Sky {
    /// Of the sky what lights a scene on its own: neither sun nor clouds. `None` = nothing.
    pub fn bare(self) -> Option<Self> {
        self.picture.map(|_| ()).or(self.air.map(|_| ()))?;
        Some(Self {
            clouds: 0.0,
            sun: 0.0,
            thick: None,
            ..self
        })
    }
}

/// The waves of a frame: how often each fits across its tile (x, z), height in metres, phase.
pub type Waves = [[f32; 4]; TILES * WAVES];

/// The waves of a wind: fixed, but for the phase of a time.
#[derive(Clone, Debug)]
pub struct Swell {
    of: (f32, Vec2),
    waves: Waves,
    /// Per tile the mean square of the slope.
    pub steep: [f32; TILES],
}

impl Swell {
    /// The waves a `wind` of so many metres a second raises that blows `to` (x, z).
    pub fn new(wind: f32, to: Vec2) -> Self {
        let mut waves = [[0.0; 4]; TILES * WAVES];
        let mut steep = [0.0; TILES];
        let mut seed = 0x5ea_u64;
        let mut random = || {
            seed = splitmix64(seed);
            unit_f32(seed)
        };
        let ahead = det::atan2(to.y, to.x);
        // the longest waves such a wind raises run about as fast as it blows
        let peak = GRAVITY / det::powi(1.3 * det::max(wind, 0.5), 2);
        for (tile, (waves, steep)) in waves
            .as_chunks_mut::<WAVES>()
            .0
            .iter_mut()
            .zip(&mut steep)
            .enumerate()
        {
            for (i, wave) in waves.iter_mut().enumerate() {
                // every length once, the ways spread around the wind's: short waves run any way
                let share = (i as f32 + random()) / WAVES as f32;
                let count = ACROSS.0 * det::pow(ACROSS.1 / ACROSS.0, share);
                let spread = 0.75 + 0.18 * tile as f32;
                let way = ahead + spread * (random() + random() + random() - 1.5) * 1.4;
                let n = [
                    (count * det::cos(way)).round() as i32,
                    (count * det::sin(way)).round() as i32,
                ];
                let long = n[0].pow(2) + n[1].pow(2);
                let k = std::f32::consts::TAU * (long as f32).sqrt() / WIDTHS[tile];
                // the slopes Cox and Munk measured, evenly over all lengths down from the peak
                let mean = (0.003 + 0.00512 * wind) / (8.0 / 1.5);
                let slope = mean * det::exp(-1.25 * det::powi(peak / k, 2));
                *steep += slope / WAVES as f32;
                let high = (2.0 * slope / WAVES as f32).sqrt() / k;
                *wave = [n[0] as f32, n[1] as f32, high, random()];
            }
        }
        Self {
            of: (wind, to),
            waves,
            steep,
        }
    }

    /// Whether these are the waves of `sea`.
    pub fn is_of(&self, sea: &Sea) -> bool {
        self.of == (sea.wind, sea.to)
    }

    /// The waves at `time` seconds, their phase in radians.
    pub fn at(&self, time: f64) -> Waves {
        let mut waves = self.waves;
        for (i, w) in waves.iter_mut().enumerate() {
            let k = std::f32::consts::TAU * det::hypot(w[0], w[1]) / WIDTHS[i / WAVES];
            // capillary waves: the skin of the water pulls the short ones along
            let speed = f64::from(GRAVITY * k + 7.4e-5 * det::powi(k, 3)).sqrt();
            let turns = f64::from(w[3]) - speed * time / std::f64::consts::TAU;
            w[3] = (turns.rem_euclid(1.0) * std::f64::consts::TAU) as f32;
        }
        waves
    }
}

/// The water at one place, see [`Moment::at`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spot {
    /// Height of its surface (world y), below the sand where none stands.
    pub level: f32,
    /// How deep the sheet is that a breaker sends up the sand here, in metres; 0 = none.
    pub sheet: f32,
    /// How fast it moves (x, z) in the mean from the ground up: to the shore under a crest, back
    /// between two.
    pub flow: Vec2,
    /// How much faster than that the roller of a breaker goes, on top.
    pub rolls: Vec2,
    /// How much a breaker tumbles here, 0 to 1.
    pub tumbles: f32,
}

/// A sea at one time.
#[derive(Clone, Debug)]
pub struct Moment {
    sea: Sea,
    waves: Waves,
    /// Breakers since they were last counted from the start.
    turns: f32,
}

/// `Hash` of `scene3d_sea.hlsli`, as are the next ones: the same numbers as the picture.
fn hash(x: f32, y: f32) -> f32 {
    let u = |v: f32| (v as i32).wrapping_add(32768) as u32;
    let h = u(x).wrapping_mul(1_597_334_677) ^ u(y).wrapping_mul(3_812_015_801);
    let h = h.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let h = ((h >> ((h >> 28) + 4)) ^ h).wrapping_mul(277_803_737);
    (((h >> 22) ^ h) & 0xff_ffff) as f32 / 16_777_216.0
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn smooth(from: f32, to: f32, x: f32) -> f32 {
    ease(((x - from) / (to - from)).clamp(0.0, 1.0))
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn along_line(x: f32, row: f32) -> f32 {
    let c = x.floor();
    mix(hash(c, row), hash(c + 1.0, row), ease(x - c))
}

fn noise(x: f32, y: f32) -> f32 {
    let (cx, cy) = (x.floor(), y.floor());
    let (fx, fy) = (ease(x - cx), ease(y - cy));
    let row = |y| mix(hash(cx, y), hash(cx + 1.0, y), fx);
    mix(row(cy), row(cy + 1.0), fy)
}

impl Moment {
    /// The same with the waves that [`Swell::at`] gave for that time.
    pub fn with(sea: &Sea, waves: &Waves, time: f64) -> Self {
        let every = f64::from(sea.shore.map_or(1.0, |s| det::max(s.seconds, 0.5)));
        Self {
            sea: *sea,
            waves: *waves,
            turns: (time.rem_euclid(AGAIN * every) / every) as f32,
        }
    }

    /// `sea` at `time` seconds, with the `swell` of its wind. Only this and [`Swell::at`] cost
    /// something; make it once a tick for all that swims.
    pub fn new(sea: &Sea, swell: &Swell, time: f64) -> Self {
        Self::with(sea, &swell.at(time), time)
    }

    /// The water at `at` (x, z).
    pub fn at(&self, at: Vec2) -> Spot {
        // the waves move the surface sideways too: which point of it came to lie here?
        let depth = |p| self.sea.shore.map_or(1.0e3, |s| s.slope * s.off(p));
        let (mut from, mut lift) = (at, 0.0);
        for _ in 0..3 {
            let moved = self.swell(from, depth(from));
            (from, lift) = (at - Vec2::new(moved[0], moved[2]), moved[1]);
        }
        let mut spot = self.breakers(from);
        spot.level += self.sea.level + lift;
        spot
    }

    /// How far the waves of the wind move the point `at` over water `depth` deep.
    fn swell(&self, at: Vec2, depth: f32) -> [f32; 3] {
        let mut sum = [0.0; 3];
        // the smallest are ripples
        let tiles = self.waves.as_chunks::<WAVES>().0.iter().zip(WIDTHS);
        for (waves, width) in tiles.take(TILES - 1) {
            // long ones feel the ground first
            let (d, a) = (det::max(depth, 0.0), 0.015 * width);
            let share = d * d / (d * d + a * a);
            if share < 0.01 {
                continue;
            }
            for &[x, z, high, phase] in waves {
                let turns = (x * at.x + z * at.y) / width;
                let (s, c) = det::sin_cos(TAU * (turns - turns.floor()) + phase);
                let by = share * high * s / (x * x + z * z).sqrt();
                sum = [sum[0] - x * by, sum[1] + share * high * c, sum[2] - z * by];
            }
        }
        sum
    }

    /// `Breakers` of `scene3d_sea.hlsli`.
    fn breakers(&self, at: Vec2) -> Spot {
        let mut spot = Spot::default();
        let Some(shore) = self.sea.shore else {
            return spot;
        };
        let every = det::max(shore.seconds, 0.5);
        let since = self.turns * every;
        let (s, along) = (shore.off(at), shore.along(at));
        let bent =
            0.35 * (along_line(along / 38.0, 7.0) - 0.5) + 0.12 * along_line(along / 9.0, 8.0);
        let turns = self.turns + bent;
        if s > 0.0 && s < 260.0 && shore.slope > 0.0 {
            let d = det::max(shore.slope * s, 0.02);
            let phase = turns + 2.0 * (s / (GRAVITY * shore.slope)).sqrt() / every;
            let n = (phase + 0.5).floor();
            let x = phase - n;
            let deep = shore.breakers
                * (0.45 + 1.1 * along_line(along / 27.0, n + 0.5))
                * (1.0 - smooth(90.0, 250.0, s));
            let high = deep * det::max(3.0 / d, 0.3).sqrt().sqrt();
            let ripe = high / (0.8 * d);
            let broken = smooth(0.9, 1.35, ripe);
            let high = det::min(high, 0.62 * d + 0.05);
            let fast = (GRAVITY * d).sqrt();
            let metres = det::max(fast * every, 1.0);
            let stands = smooth(0.35, 1.0, ripe);
            let long = if x < 0.0 {
                mix(0.13, 0.028, stands)
            } else {
                mix(0.13, 0.17, stands)
            };
            let e = det::exp(det::min(x.abs() / long, 20.0));
            let c = 0.5 * (e + 1.0 / e);
            let crest = 1.0 / (c * c);
            let edge = 1.0 - 4.0 * x * x;
            let rises = high * (crest - 0.16) * edge;
            let (lx, ly, t) = (along, x * metres, since);
            let lumps = noise(0.9 * lx + 9.0 * n, 1.3 * ly + 0.8 * t) * 0.55
                + noise(2.3 * lx + 5.0 * n, 2.9 * ly - 1.7 * t) * 0.3
                + noise(5.7 * lx + 3.0 * n, 6.5 * ly + 2.9 * t) * 0.15;
            spot.level = rises + high * broken * edge * crest.sqrt() * (lumps - 0.5) * 1.1;
            spot.tumbles = broken * crest;
            // as much water goes along as the crest is higher than the mean: no more, no less
            let ahead = rises * fast / det::max(d + rises, 0.02);
            spot.flow = shore.out * -ahead;
            // where it tumbles all of that is the top, which is as fast as the wave
            spot.rolls = shore.out * (-(fast - ahead) * spot.tumbles);
        }
        if s < 12.0 {
            let up = -s;
            for k in 0..3 {
                let n = turns.floor() - k as f32;
                let q = (turns - n) / 1.35;
                if q >= 1.0 {
                    continue;
                }
                let most = shore.runs
                    * (0.45
                        + 0.75 * along_line(along / 11.0, n)
                        + 0.35 * along_line(along / 2.7 + 90.0, n)
                        + 0.08 * along_line(along / 0.6, n));
                let far = most * 4.0 * q * (1.0 - q);
                let left = 1.0 - q;
                let share = (1.0 - up / det::max(far, 1e-3)).clamp(0.0, 1.0);
                let sheet = (0.05 + 0.07 * left)
                    * left
                    * share.sqrt()
                    * det::min(8.0 * q, 1.0)
                    * det::exp(-det::max(s, 0.0) / 4.0);
                spot.sheet = det::max(spot.sheet, sheet);
            }
        }
        spot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stronger_wind_makes_higher_and_steeper_waves() {
        let high = |wind| {
            let s = Swell::new(wind, Vec2::new(0.0, 1.0));
            let sum: f32 = s.waves.iter().map(|w| 0.5 * w[2] * w[2]).sum();
            (4.0 * sum.sqrt(), s.steep.iter().sum::<f32>())
        };
        let (calm, fresh) = (high(3.0), high(9.0));
        assert!(calm.0 < 0.5 && fresh.0 > 2.0 * calm.0, "{calm:?} {fresh:?}");
        assert!(fresh.0 < 4.0 && calm.1 < fresh.1, "{calm:?} {fresh:?}");
    }

    #[test]
    fn waves_fit_their_tile_and_long_ones_run_faster() {
        let s = Swell::new(6.0, Vec2::new(0.0, 1.0));
        for w in &s.waves {
            assert!(w[0].fract() == 0.0 && w[1].fract() == 0.0);
            assert!((1.0..=11.0).contains(&w[0].hypot(w[1])), "{w:?}");
        }
        let turned = |i: usize| (s.at(0.0)[i][3] - s.at(0.01)[i][3]).rem_euclid(6.2831855);
        // more turns a second, though less way per turn
        assert!(turned(0) < turned(3 * WAVES));
    }

    #[test]
    fn the_ground_falls_out_to_sea() {
        let shore = Shore {
            at: Vec2::new(3.0, -4.0),
            out: Vec2::new(0.0, -1.0),
            slope: 0.06,
            breakers: 0.6,
            seconds: 7.0,
            runs: 3.0,
        };
        let at = |z| shore.ground(Vec2::new(10.0, z));
        assert!(at(20.0) > 1.0 && at(-40.0) < -1.5);
        assert!((at(-20.0) - at(-10.0) + 0.6).abs() < 1e-4);
    }

    fn beach() -> Sea {
        Sea {
            shore: Some(Shore {
                at: Vec2::ZERO,
                out: Vec2::new(0.0, -1.0),
                slope: 0.06,
                breakers: 0.6,
                seconds: 6.5,
                runs: 2.6,
            }),
            ..Sea::default()
        }
    }

    #[test]
    fn breakers_come_in_and_run_up_the_sand() {
        let sea = beach();
        let swell = Swell::new(sea.wind, sea.to);
        let over = |z: f32, k: usize| {
            let m = Moment::new(&sea, &swell, 100.0 + 0.1 * k as f64);
            m.at(Vec2::new(2.0, z))
        };
        let range = |z: f32| {
            let all = (0..130).map(|k| over(z, k).level);
            all.fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        // in the surf a metre up and down, on the sand never more than its sheet
        let (low, high) = range(-20.0);
        assert!(high - low > 0.35 && high - low < 1.8, "{low} {high}");
        let sheet = |z: f32| (0..130).filter(|&k| over(z, k).sheet > 0.0).count();
        assert!(sheet(-1.0) > 60, "{}", sheet(-1.0));
        assert!((1..130).contains(&sheet(4.0)) && sheet(12.0) == 0);
        // under a crest the water goes ashore, and what is above the mean comes back below it
        let flows: Vec<_> = (0..130).map(|k| over(-20.0, k)).collect();
        let crest = flows.iter().max_by(|a, b| a.tumbles.total_cmp(&b.tumbles));
        assert!(crest.unwrap().flow.y > 0.5, "{crest:?}");
        assert!(flows.iter().any(|f| f.flow.y < -0.1));
    }

    #[test]
    fn the_open_sea_is_level_in_the_mean() {
        let sea = Sea {
            level: 3.0,
            ..Sea::default()
        };
        let m = Moment::new(&sea, &Swell::new(sea.wind, sea.to), 12.0);
        let all = (0..400).map(|i| m.at(Vec2::new(i as f32 * 3.1, i as f32 * -1.7)).level);
        let mean = all.clone().sum::<f32>() / 400.0;
        let high = all.fold(f32::MIN, f32::max);
        assert!((mean - 3.0).abs() < 0.1 && high > 3.05, "{mean} {high}");
    }
}
