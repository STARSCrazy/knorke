//! The look of a frame (3D-3 C5) as every colour program reads it (`scene3d_look.hlsli`):
//! distance fog, colour grade, sky gradient and sky tint, with the values the CPU renderer
//! takes (`Options::fog_*`, `knorke_scene3d::look::Look`, `Lights::sky_tint`).

use knorke_math::{LUMA_709, Srgba8};
use knorke_scene3d::look::Look;

/// Fragment uniform of the colour programs, `float4` rows: fog colour (linear, w = 1 fog on);
/// fog start, end, the light left at the end (clamped to 0..1) and the near plane (the view
/// depth of a fragment is near / depth); grade factor per channel and saturation; zenith colour
/// (linear) and the sine of the gradient height (0 = no gradient); sky tint (rgb); luma weights
/// of the grade (`LUMA_709`); switches as bits (grade on, sky tint on).
pub type LookUniform = [[f32; 4]; 7];

/// Distance fog: the CPU's `fog_start`, `fog_end`, `fog_min` and `fog_color`; off while the end
/// is not beyond the start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fog {
    /// Full light up to here (view depth).
    pub start: f32,
    /// `min` from here on.
    pub end: f32,
    /// Light that remains at the end and beyond (0..1).
    pub min: f32,
    /// Colour the distance fades to; alpha is ignored.
    pub color: Srgba8,
}

impl Default for Fog {
    /// Off, black: the CPU's defaults.
    fn default() -> Self {
        Self {
            start: 0.0,
            end: 0.0,
            min: 0.0,
            color: Srgba8::BLACK,
        }
    }
}

/// The uniform of a frame: `fog`, the grade and gradient of `look`, `sky_tint` (Some with
/// lighting, as the CPU tints only then) and the view's `near` plane.
pub fn look_uniform(fog: &Fog, look: &Look, sky_tint: Option<[f32; 3]>, near: f32) -> LookUniform {
    let on = |b: bool| if b { 1.0 } else { 0.0 };
    let c = fog.color.to_linear();
    let fog_on = fog.end > fog.start;
    let (factor, sat) = look.grade.unwrap_or(([1.0; 3], 1.0));
    // the CPU keeps the zenith on its 0..255 scale; the GPU's colours are 0..1
    let (zenith, top) = look
        .sky
        .map_or(([0.0; 3], 0.0), |(z, t)| (z.map(|v| v / 255.0), t));
    let tint = sky_tint.unwrap_or([1.0; 3]);
    let bits = |v: u32| f32::from_bits(v);
    [
        [c.r, c.g, c.b, on(fog_on)],
        [fog.start, fog.end, fog.min.clamp(0.0, 1.0), near],
        [factor[0], factor[1], factor[2], sat],
        [zenith[0], zenith[1], zenith[2], top],
        [tint[0], tint[1], tint[2], 0.0],
        [LUMA_709[0], LUMA_709[1], LUMA_709[2], 0.0],
        [
            bits(look.grade.is_some() as u32),
            bits(sky_tint.is_some() as u32),
            0.0,
            0.0,
        ],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_default_and_on_as_set() {
        let off = look_uniform(&Fog::default(), &Look::default(), None, 0.05);
        assert_eq!(off[0][3], 0.0, "no fog");
        assert_eq!(off[3][3], 0.0, "no gradient");
        assert_eq!((off[6][0].to_bits(), off[6][1].to_bits()), (0, 0));
        let mut look = Look::default();
        look.set_grade(Srgba8::WHITE, 0.5, 0.0);
        look.set_sky_gradient(Srgba8::WHITE, 30.0);
        let fog = Fog {
            start: 1.0,
            end: 5.0,
            min: 2.0,
            color: Srgba8::WHITE,
        };
        let u = look_uniform(&fog, &look, Some([0.5; 3]), 0.05);
        assert_eq!(u[0], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(u[1], [1.0, 5.0, 1.0, 0.05], "fog_min clamped");
        assert_eq!(u[2], [0.5, 0.5, 0.5, 0.0]);
        assert!((u[3][0] - 1.0).abs() < 1e-6 && (u[3][3] - 0.5).abs() < 1e-6);
        assert_eq!(u[4][..3], [0.5; 3]);
        assert_eq!((u[6][0].to_bits(), u[6][1].to_bits()), (1, 1));
    }
}
