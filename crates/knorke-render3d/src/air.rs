//! Uniform and tables of the air (`knorke_scene3d::air`) as `scene3d_air.hlsli` reads them, and
//! the [`Environment`] under it.
use knorke_math::{LinearRgba, Vec2, Vec3};
use knorke_scene3d::air::{Air, AirLight, Clouds};

use crate::light::Environment;
use crate::view::ViewUniform;

/// Uniform of the programs that know the air, `float4` rows: towards the sun, strength (0 = none);
/// height of the eye in kilometres, haze, brightness of the sun's disc; the land's colour; the
/// colour of the sky straight up.
pub type AirUniform = [[f32; 4]; 4];

/// The uniform for an eye `eye` metres above the sea and a sun at the unit vector `to_sun`, but for
/// the zenith.
pub(crate) fn air_uniform(air: &Air, eye: f32, to_sun: Vec3, disc: f32) -> AirUniform {
    let land = air.ground.to_linear();
    [
        [to_sun.x, to_sun.y, to_sun.z, air.strength.max(1e-6)],
        [eye.max(1.0) * 1e-3, air.haze.max(0.0), disc, 0.0],
        [land.r, land.g, land.b, 0.0],
        [0.0; 4],
    ]
}

/// Uniform of the clouds (`scene3d_mist.hlsli`), `float4` rows, lengths in kilometres: projection
/// as the mist's; three unused and how far a ray looks for things (metres); width and height of the
/// target; from, to, cover and light lost per kilometre; 1 / size of the cube of noise and how far
/// it has drifted; towards the light; its colour; light from above; light from around.
pub type CloudUniform = [[f32; 4]; 9];

/// What lights the clouds: towards the light, its colour, the sky above, the sky around.
pub(crate) type CloudLight = (Vec3, [f32; 3], [f32; 3], [f32; 3]);

/// The uniform of `clouds` seen as in [`ViewUniform`] after `time` seconds in a wind of `drift`
/// metres a second.
pub(crate) fn cloud_uniform(
    clouds: &Clouds,
    drift: Vec2,
    view: &ViewUniform,
    time: f64,
    light: CloudLight,
) -> CloudUniform {
    // four heaps go into the cube, and five cubes into the pattern of where they are
    let cube = 4.0e-3 * clouds.size.max(1.0);
    let gone = |v: f32| (f64::from(v) * 1e-3 * time).rem_euclid(5.0 * f64::from(cube)) as f32;
    let (to, colour, above, around) = light;
    let row = |[r, g, b]: [f32; 3]| [r, g, b, 0.0];
    let from = 1e-3 * clouds.from.max(0.0);
    // a heap covers the ground with its widest part: the pattern takes less for the share wanted
    let cover = clouds.cover.clamp(0.0, 1.0);
    let cover = cover * (1.0 - 0.9 * cover * (1.0 - cover));
    [
        view[4],
        [0.0, 0.0, 0.0, 1.0e7],
        [view[5][0], view[5][1], 0.0, 0.0],
        [
            from,
            (1e-3 * clouds.to).max(from + 1e-3),
            cover,
            1e3 * clouds.density,
        ],
        [1.0 / cube, gone(drift.x), gone(drift.y), 0.0],
        [to.x, to.y, to.z, 0.0],
        row(colour),
        row(above),
        row(around),
    ]
}

/// Writes `table` as RGBA16F texels.
pub(crate) fn half_texels(table: &[[f32; 4]], out: &mut [u8]) {
    let halves = table.iter().flatten().map(|&v| half(v).to_le_bytes());
    for (to, from) in out.as_chunks_mut::<2>().0.iter_mut().zip(halves) {
        *to = from;
    }
}

/// `v` from 0 to 65504 rounded to the nearest IEEE half; what is too small for one is 0.
fn half(v: f32) -> u16 {
    if v < 6.2e-5 {
        return 0;
    }
    ((v.to_bits() + 0x1000 - 0x3800_0000) >> 13) as u16
}

impl Environment {
    /// The surroundings under a sky: `light` of the host's `AirTables`, so that the scene is lit by
    /// what it shows.
    pub fn under(light: &AirLight) -> Self {
        let colors = [light.zenith, light.horizon, light.ground];
        let strength = colors
            .as_flattened()
            .iter()
            .fold(1e-9_f32, |m, &c| m.max(c));
        let of = |c: [f32; 3]| {
            let [r, g, b] = c.map(|c| c / strength);
            LinearRgba { r, g, b, a: 1.0 }.to_srgba8()
        };
        Self {
            zenith: of(light.zenith),
            horizon: of(light.horizon),
            ground: of(light.ground),
            strength,
        }
    }
}
