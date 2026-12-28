//! The air over the world ([`Air`]): why the sky is blue at noon, red at dusk and white where one
//! looks through much of it. What the renderer draws and what a host lights its scene with come
//! from the same numbers ([`AirTables`]), so light and sky agree.
//!
//! The model is the one of Hillaire, "A Scalable and Production Ready Sky and Atmosphere Rendering
//! Technique" (EGSR 2020): molecules, dust and ozone around a round earth, light that is
//! scattered once summed up along the ray, light that is scattered more often from a small table.
//! Colours are linear; 1 is a white surface square in the sun above the air. World y is metres
//! above the sea.
use knorke_math::{Srgba8, Vec3, Vec3Ext, det};
use std::f32::consts::PI;

/// Radius of the earth and of the air around it, in kilometres, as all lengths in here.
const GROUND: f32 = 6360.0;
const TOP: f32 = 6460.0;
/// Light scattered by molecules and lost to ozone per kilometre, red to blue.
const RAYLEIGH: [f32; 3] = [5.802e-3, 13.558e-3, 33.1e-3];
const OZONE: [f32; 3] = [0.650e-3, 1.881e-3, 0.085e-3];
/// Light dust scatters and what it takes away, on a clear day.
const DUST: [f32; 2] = [3.996e-3, 8.396e-3];
/// How much dust sends on ahead (`g` of Henyey and Greenstein).
const AHEAD: f32 = 0.8;
/// Steps along a ray through the sky.
const STEPS: usize = 32;
/// Half the width of the sun, in radians.
const SUN: f32 = 0.004_7;

/// Columns and rows of the table of the light that gets through, and of the light that is
/// scattered more than once.
pub const THROUGH: [usize; 2] = [96, 24];
/// See [`THROUGH`].
pub const AGAIN: [usize; 2] = [32, 12];

/// Sky, sun and distance as the air makes them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// Towards the sun, also when it is below the horizon; `None` = as the scene's sun shines.
    /// Set it when that light is the moon, or is kept off the horizon.
    pub to_sun: Option<Vec3>,
    /// How bright the sky is beside the sunlight: 1 as in nature, where a blue sky is a tenth as
    /// bright as white in the sun and a picture without exposure of its own looks dark.
    pub strength: f32,
    /// Dust and droplets: 1 = a clear day, 10 = a hazy one with a white horizon.
    pub haze: f32,
    /// The colour of the land below the horizon where nothing is drawn; alpha is ignored.
    pub ground: Srgba8,
}

impl Default for Air {
    /// A clear day.
    fn default() -> Self {
        Self {
            to_sun: None,
            strength: 4.0,
            haze: 1.0,
            ground: Srgba8::rgb(120, 115, 100),
        }
    }
}

/// Clouds with a body, which one can fly through: heaps in a layer between two heights, lit by the
/// sun and the sky. They drift as [`Sky::drift`](crate::Sky::drift) says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clouds {
    /// Height of their flat undersides, in metres.
    pub from: f32,
    /// Height the largest reach.
    pub to: f32,
    /// Share of the sky under them, about 0 (none) to 1 (all).
    pub cover: f32,
    /// How wide a heap is, in metres.
    pub size: f32,
    /// Share of the light lost per metre in the thick of one; the more, the harder its rims.
    pub density: f32,
}

impl Default for Clouds {
    /// Heaps on a fair day.
    fn default() -> Self {
        Self {
            from: 1200.0,
            to: 3000.0,
            cover: 0.45,
            size: 1200.0,
            density: 0.03,
        }
    }
}

/// What a scene under a sky is lit by ([`AirTables::light`]), linear.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AirLight {
    /// Share of the sunlight that gets down, per channel: the colour of the sun.
    pub sun: [f32; 3],
    /// The sky straight up.
    pub zenith: [f32; 3],
    /// The mean of the sky all around, a little above the horizon.
    pub horizon: [f32; 3],
    /// What the land sends back up.
    pub ground: [f32; 3],
}

/// `color` as a colour of full brightness and the factor on it, as [`Sun`](crate::Sun) and the
/// ambient light take it.
pub fn bright(color: [f32; 3]) -> (Srgba8, f32) {
    let most = color.iter().fold(0.0, |m, &c| det::max(m, c));
    if !(most > 0.0) {
        return (Srgba8::BLACK, 0.0);
    }
    let [r, g, b] = color.map(|c| c / most);
    (
        knorke_math::LinearRgba { r, g, b, a: 1.0 }.to_srgba8(),
        most,
    )
}

/// Molecules, dust and ozone `h` kilometres up, 1 = as at the sea (of ozone: where most is).
fn density(h: f32) -> [f32; 3] {
    let thin = |scale: f32| det::exp(-h / scale);
    let ozone = 1.0 - (h - 25.0).abs() / 15.0;
    [thin(8.0), thin(1.2), det::max(ozone, 0.0)]
}

/// The height after `t` kilometres from height `h` on along a ray whose sine over the level is
/// `up`; exact where `sqrt(x² + y²) - GROUND` has no digits left.
fn height(h: f32, up: f32, t: f32) -> f32 {
    let a = h * (2.0 * GROUND + h) + 2.0 * (GROUND + h) * t * up + t * t;
    a / (det::max(GROUND * GROUND + a, 0.0).sqrt() + GROUND)
}

/// Sine of the horizon seen from height `h`: below 0.
fn horizon(h: f32) -> f32 {
    -(h * (2.0 * GROUND + h)).sqrt() / (GROUND + h)
}

/// Kilometres to the end of the air or the ground, and whether it is the ground.
fn reach(h: f32, up: f32) -> (f32, bool) {
    let r = GROUND + h;
    let b = r * up;
    if up < horizon(h) {
        let below = h * (2.0 * GROUND + h);
        return (-b - det::max(b * b - below, 0.0).sqrt(), true);
    }
    let above = (TOP - GROUND - h) * (TOP + r);
    (-b + det::max(b * b + above, 0.0).sqrt(), false)
}

/// The tables of an [`Air`]: a few milliseconds to make, so keep them while the air stays as it
/// is. The sun may move freely.
#[derive(Clone, Debug)]
pub struct AirTables {
    air: Air,
    /// Share of the light that gets in from above the air, by height and direction.
    pub through: Vec<[f32; 4]>,
    /// Light scattered more than once, by the sun's height and one's own.
    pub again: Vec<[f32; 4]>,
}

impl AirTables {
    /// The tables of `air`.
    pub fn new(air: &Air) -> Self {
        let mut tables = Self {
            air: *air,
            through: Vec::with_capacity(THROUGH[0] * THROUGH[1]),
            again: Vec::with_capacity(AGAIN[0] * AGAIN[1]),
        };
        for y in 0..THROUGH[1] {
            for x in 0..THROUGH[0] {
                let share = [x, y].map(|v| v as f32);
                let (h, up) = through_ray(
                    share[0] / (THROUGH[0] - 1) as f32,
                    share[1] / (THROUGH[1] - 1) as f32,
                );
                let [r, g, b] = tables.travel(h, up);
                tables.through.push([r, g, b, 1.0]);
            }
        }
        for y in 0..AGAIN[1] {
            for x in 0..AGAIN[0] {
                let sun = 2.0 * x as f32 / (AGAIN[0] - 1) as f32 - 1.0;
                let share = y as f32 / (AGAIN[1] - 1) as f32;
                let [r, g, b] = tables.bounce(share * share * (TOP - GROUND), sun);
                tables.again.push([r, g, b, 1.0]);
            }
        }
        tables
    }

    /// Whether they are the tables of `air`, whatever its sun and brightness.
    pub fn is_of(&self, air: &Air) -> bool {
        (self.air.haze, self.air.ground) == (air.haze, air.ground)
    }

    /// Takes over `air`; the tables are made anew only if they are not its own.
    pub fn set(&mut self, air: &Air) {
        if !self.is_of(air) {
            *self = Self::new(air);
        }
        self.air = *air;
    }

    /// Light lost per kilometre at height `h`, and what molecules and dust scatter of it.
    fn matter(&self, h: f32) -> ([f32; 3], [f32; 3], f32) {
        let [thin, dust, ozone] = density(h);
        let dust = dust * det::max(self.air.haze, 0.0);
        let scattered = RAYLEIGH.map(|r| r * thin);
        let lost = |k: usize| scattered[k] + DUST[1] * dust + OZONE[k] * ozone;
        ([lost(0), lost(1), lost(2)], scattered, DUST[0] * dust)
    }

    /// Share of the light that comes through all the air above.
    fn travel(&self, h: f32, up: f32) -> [f32; 3] {
        let (far, _) = reach(h, up);
        let mut sum = [0.0; 3];
        for k in 0..STEPS {
            // short steps below, where the air is thick
            let at = |k: f32| far * (k / STEPS as f32) * (k / STEPS as f32);
            let (from, to) = (at(k as f32), at(k as f32 + 1.0));
            let (lost, ..) = self.matter(height(h, up, 0.5 * (from + to)));
            sum = core::array::from_fn(|c| sum[c] + lost[c] * (to - from));
        }
        sum.map(|s| det::exp(-s))
    }

    /// The sunlight at height `h` under a sun whose sine over the level is `up`, 0 behind the
    /// earth.
    fn sunlight(&self, h: f32, up: f32) -> [f32; 3] {
        let edge = horizon(h);
        let risen = ((up - edge) / (2.0 * SUN) + 0.5).clamp(0.0, 1.0);
        if risen <= 0.0 {
            return [0.0; 3];
        }
        let [u, v] = through_at(h, det::max(up, edge));
        sample(&self.through, THROUGH, u, v).map(|c| c * risen)
    }

    /// Share of the sunlight that gets to `y` metres above the sea under a sun at the unit vector
    /// `to_sun`; high up some still does after it has set.
    pub fn sun(&self, y: f32, to_sun: Vec3) -> [f32; 3] {
        self.sunlight(det::max(y, 1.0) * 1e-3, to_sun.y)
    }

    /// Light scattered more than once, per unit of what scatters.
    fn often(&self, h: f32, sun: f32) -> [f32; 3] {
        let v = (h / (TOP - GROUND)).clamp(0.0, 1.0).sqrt();
        sample(&self.again, AGAIN, 0.5 + 0.5 * sun, v)
    }

    /// One texel of `again`: what comes from all around by a second scattering, and with it by
    /// all further ones, each of which keeps the same share.
    fn bounce(&self, h: f32, sun: f32) -> [f32; 3] {
        // the nodes and weights of Gauss for six heights
        const NODES: [(f32, f32); 3] = [
            (0.238_619_2, 0.467_913_93),
            (0.661_209_4, 0.360_761_57),
            (0.932_469_5, 0.171_324_49),
        ];
        const AROUND: usize = 4;
        const STEPS: usize = 16;
        let sun = Vec3::new((1.0 - sun * sun).sqrt(), sun, 0.0);
        let albedo = linear(self.air.ground);
        let (mut light, mut kept) = ([0.0; 3], [0.0; 3]);
        for (node, weight) in NODES.into_iter().flat_map(|(n, w)| [(n, w), (-n, w)]) {
            let level = (1.0 - node * node).sqrt();
            for k in 0..AROUND {
                // the other half mirrors this one
                let (_, c) = det::sin_cos(PI * (k as f32 + 0.5) / AROUND as f32);
                // the mean over the sphere
                let share = 0.5 * weight / AROUND as f32;
                let toward = c * level * sun.x + node * sun.y;
                let (far, ground) = reach(h, node);
                let mut left = [share; 3];
                for s in 0..STEPS {
                    let at = |k: f32| far * (k / STEPS as f32) * (k / STEPS as f32);
                    let (from, to) = (at(s as f32), at(s as f32 + 1.0));
                    let t = 0.5 * (from + to);
                    let here = height(h, node, t);
                    let up = sine(h, here, sun.y, toward, t);
                    let (lost, thin, dust) = self.matter(here);
                    let lit = self.sunlight(here, up);
                    for i in 0..3 {
                        let passed = det::exp(-lost[i] * (to - from));
                        let share = (thin[i] + dust) / lost[i] * (1.0 - passed) * left[i];
                        // from everywhere alike; the sun gives pi, see the module's units
                        light[i] += share * lit[i] * 0.25;
                        kept[i] += share;
                        left[i] *= passed;
                    }
                }
                if ground {
                    let up = sine(h, 0.0, sun.y, toward, far);
                    let lit = self.sunlight(0.0, up);
                    for i in 0..3 {
                        light[i] += left[i] * lit[i] * albedo[i] * det::max(up, 0.0);
                    }
                }
            }
        }
        core::array::from_fn(|i| light[i] / (1.0 - kept[i]))
    }

    /// The colour of the sky from `y` metres above the sea towards the unit vector `n`, under a
    /// sun at `to_sun`; below the horizon that of the land. Without the disc of the sun.
    pub fn toward(&self, y: f32, n: Vec3, to_sun: Vec3) -> [f32; 3] {
        let h = det::max(y, 1.0) * 1e-3;
        let sun = to_sun.normalized();
        let toward = n.dot(sun);
        let (far, ground) = reach(h, n.y);
        let thin_phase = 3.0 / 16.0 * (1.0 + toward * toward);
        let g = AHEAD;
        let a = 1.0 + g * g - 2.0 * g * toward;
        let dust_phase = 0.25 * (1.0 - g * g) / (a * a.sqrt());
        let (mut seen, mut left) = ([0.0; 3], [1.0; 3]);
        for k in 0..STEPS {
            let at = |k: f32| far * (k / STEPS as f32) * (k / STEPS as f32);
            let (from, to) = (at(k as f32), at(k as f32 + 1.0));
            let t = 0.5 * (from + to);
            let here = height(h, n.y, t);
            let up = sine(h, here, sun.y, toward, t);
            let (lost, thin, dust) = self.matter(here);
            let (lit, often) = (self.sunlight(here, up), self.often(here, up));
            for i in 0..3 {
                let source = lit[i] * (thin[i] * thin_phase + dust * dust_phase)
                    + often[i] * (thin[i] + dust);
                let passed = det::exp(-lost[i] * (to - from));
                seen[i] += left[i] * source / lost[i] * (1.0 - passed);
                left[i] *= passed;
            }
        }
        let mut color = seen.map(|c| c * self.air.strength);
        if ground {
            let up = sine(h, 0.0, sun.y, toward, far);
            let (lit, albedo) = (self.sunlight(0.0, up), linear(self.air.ground));
            for i in 0..3 {
                color[i] += left[i] * lit[i] * albedo[i] * det::max(up, 0.0);
            }
        }
        color
    }

    /// What lights a scene `y` metres above the sea under a sun at `to_sun`: the colours for its
    /// sun, its ambient light or its environment. All go to black in the night.
    pub fn light(&self, y: f32, to_sun: Vec3) -> AirLight {
        let to = to_sun.normalized();
        let sun = self.sun(y, to);
        // away from a sun straight above its image has no direction
        let level = Vec3::new(to.x + 1e-6, 0.0, to.z).normalized();
        let side = Vec3::new(-level.z, 0.0, level.x);
        let mut horizon = [0.0; 3];
        for n in [level, side, -level, -side] {
            let c = self.toward(y, (n + Vec3::new(0.0, 0.08, 0.0)).normalized(), to);
            horizon = core::array::from_fn(|i| horizon[i] + 0.25 * c[i]);
        }
        let zenith = self.toward(y, Vec3::new(0.0, 1.0, 0.0), to);
        let albedo = linear(self.air.ground);
        let ground = core::array::from_fn(|i| {
            albedo[i] * (sun[i] * det::max(to.y, 0.0) + 0.5 * (zenith[i] + horizon[i]))
        });
        AirLight {
            sun,
            zenith,
            horizon,
            ground,
        }
    }
}

/// Sine of the sun over the level at a point `t` kilometres along a ray from height `h`, that lies
/// `here` high; `sun` is that sine at the start, `toward` the cosine between ray and sun.
fn sine(h: f32, here: f32, sun: f32, toward: f32, t: f32) -> f32 {
    ((GROUND + h) * sun + t * toward) / (GROUND + here)
}

fn linear(c: Srgba8) -> [f32; 3] {
    let c = c.to_linear();
    [c.r, c.g, c.b]
}

/// Longest level way through the air.
fn longest() -> f32 {
    ((TOP - GROUND) * (TOP + GROUND)).sqrt()
}

/// Height and sine of the ray whose light lies at (`u`, `v`) of `through`: evenly spread over
/// how long the ray is, as Bruneton and Neyret ("Precomputed Atmospheric Scattering", 2008) do.
fn through_ray(u: f32, v: f32) -> (f32, f32) {
    let below = v * longest();
    let h = below * below / ((GROUND * GROUND + below * below).sqrt() + GROUND);
    let r = GROUND + h;
    let least = TOP - r;
    let d = least + u * (below + longest() - least);
    let up = if d > 0.0 {
        ((TOP - r) * (TOP + r) - d * d) / (2.0 * r * d)
    } else {
        1.0
    };
    (h, up.clamp(-1.0, 1.0))
}

/// Where the light along a ray lies in `through`, the way back of [`through_ray`].
fn through_at(h: f32, up: f32) -> [f32; 2] {
    let below = (h * (2.0 * GROUND + h)).sqrt();
    let least = TOP - GROUND - h;
    let (d, _) = reach(h, up);
    [
        ((d - least) / (below + longest() - least)).clamp(0.0, 1.0),
        (below / longest()).clamp(0.0, 1.0),
    ]
}

/// `table` of `size` at (`u`, `v`) from its first to its last entry, mixed between four.
fn sample(table: &[[f32; 4]], [w, h]: [usize; 2], u: f32, v: f32) -> [f32; 3] {
    let cell = |at: f32, n: usize| {
        let x = at * (n - 1) as f32;
        let i = (x as usize).min(n - 2);
        (i, x - i as f32)
    };
    let ((x, fx), (y, fy)) = (cell(u, w), cell(v, h));
    let at = |x: usize, y: usize, c: usize| table[y * w + x][c];
    core::array::from_fn(|c| {
        let row = |y| at(x, y, c) + (at(x + 1, y, c) - at(x, y, c)) * fx;
        row(y) + (row(y + 1) - row(y)) * fy
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    fn sun(degrees: f32) -> Vec3 {
        let (s, c) = det::sin_cos(degrees * TAU / 360.0);
        Vec3::new(c, s, 0.0)
    }

    #[test]
    fn noon_is_blue_dusk_is_red_and_night_is_dark() {
        let t = AirTables::new(&Air::default());
        let show = |l: &AirLight| format!("{l:.3?}");
        let noon = t.light(2.0, sun(50.0));
        assert!(noon.zenith[2] > 2.0 * noon.zenith[0], "{}", show(&noon));
        assert!(
            noon.zenith[2] > 0.15 && noon.zenith[2] < 0.5,
            "{}",
            show(&noon)
        );
        let grey = |c: [f32; 3]| c[2] / c[0];
        assert!(
            grey(noon.horizon) < 0.6 * grey(noon.zenith),
            "{}",
            show(&noon)
        );
        assert!(noon.sun[0] > 0.85 && noon.sun[2] > 0.6, "{}", show(&noon));

        let dusk = t.light(2.0, sun(1.0));
        assert!(dusk.sun[0] > 5.0 * dusk.sun[2], "{}", show(&dusk));
        let low = Vec3::new(1.0, 0.05, 0.0).normalized();
        let red = t.toward(2.0, low, sun(1.0));
        assert!(red[0] > 1.5 * red[2], "{red:?}");
        assert!(dusk.zenith[2] > dusk.zenith[0], "{}", show(&dusk));

        let after = t.light(2.0, sun(-5.0));
        assert_eq!(after.sun, [0.0; 3]);
        assert!(after.zenith[2] > 1e-4, "twilight: {}", show(&after));
        let night = t.light(2.0, sun(-25.0));
        assert!(night.zenith[2] < 1e-5, "{}", show(&night));
    }

    #[test]
    fn haze_whitens_the_horizon() {
        let at = |haze| {
            let t = AirTables::new(&Air {
                haze,
                ..Air::default()
            });
            t.light(2.0, sun(40.0)).horizon
        };
        let (clear, hazy) = (at(1.0), at(8.0));
        assert!(
            hazy[2] / hazy[0] < clear[2] / clear[0],
            "{clear:?} {hazy:?}"
        );
    }

    /// The table gives what the sum along the ray does, and the ways into it and out of it fit.
    #[test]
    fn the_table_of_light_that_gets_through_is_fine_enough() {
        let t = AirTables::new(&Air::default());
        for h in [0.001, 0.5, 3.0, 20.0] {
            for degrees in [-0.0_f32, 1.0, 3.0, 10.0, 30.0, 90.0] {
                let up = det::sin(degrees * TAU / 360.0);
                let [u, v] = through_at(h, up);
                let (h2, up2) = through_ray(u, v);
                assert!((h - h2).abs() < 0.02 && (up - up2).abs() < 2e-3);
                let (table, sum) = (sample(&t.through, THROUGH, u, v), t.travel(h, up));
                for i in 0..3 {
                    let off = (table[i] - sum[i]).abs();
                    assert!(off < 0.012, "{h} {degrees}: {table:?} {sum:?}");
                }
            }
        }
    }

    #[test]
    fn a_colour_and_its_factor_make_the_light_again() {
        let (color, factor) = bright([0.2, 0.4, 0.8]);
        let c = crate::color_scaled(color, factor);
        assert!(
            (c[0] - 0.2).abs() < 0.01 && (c[2] - 0.8).abs() < 0.01,
            "{c:?}"
        );
        assert_eq!(bright([0.0; 3]).1, 0.0);
    }
}
