//! The sea ([`Sea`]) and the sky over it ([`Sky`]), which only the GPU renderer knows.
//!
//! Out at sea the surface is the sum of [`WAVES`] waves in five sizes, drawn each frame into tiles
//! that repeat (`scene3d_sea_waves.frag`): directions and heights are drawn once from a wind's
//! spectrum, each wave runs at the speed water gives its length. Before a [`Shore`] come breakers
//! (`scene3d_sea.hlsli`): crests that slow down over the rising ground, stand up, fall over and run
//! up the sand as a thin sheet.
use knorke_math::{Srgba8, Vec2};
use knorke_types::{splitmix64, unit_f32};

use crate::view::ViewUniform;

/// Sizes of tiles, and waves in each.
pub(crate) const TILES: usize = 5;
pub(crate) const WAVES: usize = 40;
/// Width of the tiles in metres: no multiples of each other, so the sum does not repeat to the eye.
/// A tile holds waves from half its width down to a ninth.
const WIDTHS: [f32; TILES] = [320.0, 71.0, 15.9, 3.57, 0.79];
/// Most and fewest waves of a length across a tile.
const ACROSS: (f32, f32) = (2.0, 9.0);
const GRAVITY: f32 = 9.81;
/// How often the crests of [`Shore`] come before their numbers start over (`kAgain` in the shader).
const AGAIN: f64 = 1024.0;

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
        let along = q.y * self.out.x - q.x * self.out.y;
        // `ShoreAt` of scene3d_sea.hlsli
        q.dot(self.out) + 0.7 * (along / 7.0).sin() + 2.2 * (along / 31.0 + 1.0).sin()
    }

    /// Height of the ground over the resting water at `at`. The host's ground has to be this
    /// under water and as far up as the water runs.
    pub fn ground(&self, at: Vec2) -> f32 {
        -self.slope * self.off(at)
    }
}

/// Water to the horizon, with waves. It is drawn after the opaque picture, which shows through it
/// where it is shallow; needs `Options3d::lighting`.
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
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            clouds: 0.4,
            drift: Vec2::new(6.0, 2.0),
            sun: 1.0,
        }
    }
}

/// Uniform of the sea programs (`SeaFrame` of `scene3d_sea.hlsli`).
pub type SeaUniform = [[f32; 4]; 12];
/// The waves of a frame: how often each fits across its tile (x, z), height in metres, phase.
pub(crate) type Waves = [[f32; 4]; TILES * WAVES];

/// The waves of a wind: fixed, but for the phase of a time.
#[derive(Clone, Debug)]
pub(crate) struct Spectrum {
    of: (f32, Vec2),
    waves: Waves,
    /// Per tile the mean square of the slope.
    pub(crate) steep: [f32; TILES],
}

impl Spectrum {
    pub(crate) fn new(wind: f32, to: Vec2) -> Self {
        let mut waves = [[0.0; 4]; TILES * WAVES];
        let mut steep = [0.0; TILES];
        let mut seed = 0x5ea_u64;
        let mut random = || {
            seed = splitmix64(seed);
            unit_f32(seed)
        };
        let ahead = to.y.atan2(to.x);
        // the longest waves such a wind raises run about as fast as it blows
        let peak = GRAVITY / (1.3 * wind.max(0.5)).powi(2);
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
                let count = ACROSS.0 * (ACROSS.1 / ACROSS.0).powf(share);
                let spread = 0.75 + 0.18 * tile as f32;
                let way = ahead + spread * (random() + random() + random() - 1.5) * 1.4;
                let n = [
                    (count * way.cos()).round() as i32,
                    (count * way.sin()).round() as i32,
                ];
                let long = n[0].pow(2) + n[1].pow(2);
                let k = std::f32::consts::TAU * (long as f32).sqrt() / WIDTHS[tile];
                // the slopes Cox and Munk measured, evenly over all lengths down from the peak
                let mean = (0.003 + 0.00512 * wind) / (8.0 / 1.5);
                let slope = mean * (-1.25 * (peak / k).powi(2)).exp();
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

    pub(crate) fn is_of(&self, sea: &Sea) -> bool {
        self.of == (sea.wind, sea.to)
    }

    /// The waves at `time` seconds, their phase in radians.
    pub(crate) fn at(&self, time: f64) -> Waves {
        let mut waves = self.waves;
        for (i, w) in waves.iter_mut().enumerate() {
            let k = std::f32::consts::TAU * w[0].hypot(w[1]) / WIDTHS[i / WAVES];
            // capillary waves: the skin of the water pulls the short ones along
            let speed = f64::from(GRAVITY * k + 7.4e-5 * k.powi(3)).sqrt();
            let turns = f64::from(w[3]) - speed * time / std::f64::consts::TAU;
            w[3] = (turns.rem_euclid(1.0) * std::f64::consts::TAU) as f32;
        }
        waves
    }
}

/// The uniform of `sea` and `sky` for a frame with the view uniform `view` at `time` seconds;
/// `background` is the frame's (linear, tinted).
pub(crate) fn sea_uniform(
    sea: &Sea,
    sky: &Sky,
    steep: &[f32; TILES],
    view: &ViewUniform,
    background: [f32; 3],
    time: f64,
) -> SeaUniform {
    let shore = sea.shore.unwrap_or(Shore {
        at: Vec2::ZERO,
        out: Vec2::new(0.0, 1.0),
        slope: 0.0,
        breakers: 0.0,
        seconds: 1.0,
        runs: 0.0,
    });
    let deep = sea.color.to_linear();
    // the ways the picture looks around, for the fan of the mesh
    let [cx, cy, focal, _] = view[4];
    let size = [view[5][0], view[5][1]];
    let ahead = view[3];
    let middle = ahead[2].atan2(ahead[0]);
    let mut wide = 0.0_f32;
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (sx, sy) = ((x * size[0] - cx) / focal, (cy - y * size[1]) / focal);
        let d = |i: usize| ahead[i] + view[1][i] * sx + view[2][i] * sy;
        let off = d(2).atan2(d(0)) - middle;
        wide = wide.max(off.sin().atan2(off.cos()).abs());
    }
    // looking down it sees all around
    let steep_view = ahead[1].abs() + (0.5 * size[1] / focal).atan().sin();
    if steep_view > 0.85 {
        wide = std::f32::consts::PI;
    }
    let seconds = shore.seconds.max(0.5);
    let since = (time.rem_euclid(AGAIN * f64::from(seconds))) as f32;
    let drift = |v: f32| (f64::from(v) * time).rem_euclid(3.0e5) as f32;
    [
        [sea.level, since, shore.slope, seconds],
        [shore.at.x, shore.at.y, shore.out.x, shore.out.y],
        [
            shore.breakers,
            shore.runs,
            middle,
            (1.06 * wide + 0.03).min(std::f32::consts::PI),
        ],
        [sea.absorbs[0], sea.absorbs[1], sea.absorbs[2], 0.0],
        [deep.r, deep.g, deep.b, 0.0],
        [WIDTHS[0], WIDTHS[1], WIDTHS[2], WIDTHS[3]],
        [steep[0], steep[1], steep[2], steep[3]],
        [WIDTHS[4], steep[4], time.rem_euclid(4096.0) as f32, 0.0],
        [background[0], background[1], background[2], sky.sun],
        [sky.clouds, drift(sky.drift.x), drift(sky.drift.y), 0.0],
        view[5],
        view[4],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stronger_wind_makes_higher_and_steeper_waves() {
        let high = |wind| {
            let s = Spectrum::new(wind, Vec2::new(0.0, 1.0));
            let sum: f32 = s.waves.iter().map(|w| 0.5 * w[2] * w[2]).sum();
            (4.0 * sum.sqrt(), s.steep.iter().sum::<f32>())
        };
        let (calm, fresh) = (high(3.0), high(9.0));
        assert!(calm.0 < 0.5 && fresh.0 > 2.0 * calm.0, "{calm:?} {fresh:?}");
        assert!(fresh.0 < 4.0 && calm.1 < fresh.1, "{calm:?} {fresh:?}");
    }

    #[test]
    fn waves_fit_their_tile_and_long_ones_run_faster() {
        let s = Spectrum::new(6.0, Vec2::new(0.0, 1.0));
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
}
