//! Uniform and tables of the air (`knorke_scene3d::air`) as `scene3d_air.hlsli` reads them, and
//! the [`Environment`] under it.
use knorke_math::{LinearRgba, Vec3};
use knorke_scene3d::air::{Air, AirLight};

use crate::light::Environment;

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
