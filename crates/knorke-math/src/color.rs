use crate::srgb_table::{SRGB_ENCODE_THRESHOLDS, SRGB_TO_LINEAR};
use crate::{Vec3, Vec4};

/// Linear-light RGBA, premultiplication **not** implied. Layout: `[r, g, b, a]`, 16 bytes.
///
/// All lighting math happens in this space (ADR 0002 §5). Convert from/to [`Srgba8`] only
/// at the edges: texture import and final output.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LinearRgba {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Alpha (coverage), always linear.
    pub a: f32,
}

/// 8-bit sRGB-encoded RGBA with linear alpha, as stored in typical textures. Layout:
/// `[r, g, b, a]`, 4 bytes – matches `R8G8B8A8_UNORM_SRGB`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Srgba8 {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha.
    pub a: u8,
}

impl LinearRgba {
    /// Opaque black.
    pub const BLACK: Self = Self::new(0.0, 0.0, 0.0, 1.0);
    /// Opaque white.
    pub const WHITE: Self = Self::new(1.0, 1.0, 1.0, 1.0);
    /// Fully transparent.
    pub const TRANSPARENT: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    /// Creates a color from linear components.
    #[inline]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Opaque color (alpha 1) from linear components.
    #[inline]
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self::new(r, g, b, 1.0)
    }

    /// Opaque color (alpha 1) from a linear RGB [`Vec3`] (`x = r`, …).
    #[inline]
    pub const fn from_vec3(v: Vec3) -> Self {
        Self::rgb(v.x, v.y, v.z)
    }

    /// The RGB channels as a [`Vec3`]; alpha is dropped.
    #[inline]
    pub const fn rgb_vec3(self) -> Vec3 {
        Vec3::new(self.r, self.g, self.b)
    }

    /// The RGB channels as an array; alpha is dropped.
    #[inline]
    pub const fn rgb_array(self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }

    /// Same memory as a [`Vec4`] (`x = r`, …).
    #[inline]
    pub const fn to_vec4(self) -> Vec4 {
        Vec4::new(self.r, self.g, self.b, self.a)
    }

    /// Multiplies the color channels by alpha.
    #[inline]
    pub fn premultiplied(self) -> Self {
        Self::new(self.r * self.a, self.g * self.a, self.b * self.a, self.a)
    }

    /// Encodes to 8-bit sRGB (exact piecewise sRGB curve, rounded half up, clamped; NaN → 0).
    pub fn to_srgba8(self) -> Srgba8 {
        // Exact table lookup (8 comparisons), deterministic on every platform.
        fn enc(c: f32) -> u8 {
            SRGB_ENCODE_THRESHOLDS.partition_point(|&t| t <= c) as u8
        }
        Srgba8 {
            r: enc(self.r),
            g: enc(self.g),
            b: enc(self.b),
            a: (self.a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        }
    }
}

impl Srgba8 {
    /// Opaque black.
    pub const BLACK: Self = Self::rgb(0, 0, 0);
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(255, 255, 255);

    /// Creates a color from sRGB-encoded bytes.
    #[inline]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Opaque color from sRGB-encoded bytes.
    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Opaque color from packed `0xRRGGBB` (the top byte is ignored), as C interfaces and
    /// pixelraum pass it.
    #[inline]
    pub const fn from_rgb_u32(c: u32) -> Self {
        Self::rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
    }

    /// Packed `0xRRGGBB`; alpha is dropped.
    #[inline]
    pub const fn to_rgb_u32(self) -> u32 {
        (self.r as u32) << 16 | (self.g as u32) << 8 | self.b as u32
    }

    /// Decodes to linear light (exact piecewise sRGB curve).
    pub fn to_linear(self) -> LinearRgba {
        fn dec(c: u8) -> f32 {
            SRGB_TO_LINEAR[c as usize]
        }
        LinearRgba::new(dec(self.r), dec(self.g), dec(self.b), self.a as f32 / 255.0)
    }
}

/// Alpha in steps of 1/8 (rounded to the nearest step), clamped to 0..1; NaN counts as 0.
/// The renderer's blending and the lighting pass's stippled shadows share these steps, so a
/// stippled shadow covers the share its caster shows on screen.
#[inline]
pub fn step_alpha(a: f32) -> f32 {
    if a.is_nan() || a <= 0.0 {
        return 0.0;
    }
    // `a` is positive and not NaN here, so `min` has no platform-dependent case.
    #[allow(clippy::disallowed_methods)]
    let clamped = a.min(1.0);
    (clamped * 8.0).round() / 8.0
}

/// 4x4 Bayer matrix, values 0..15: the ordered dither of the renderer and the shadow stipple.
pub const BAYER4: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// Rec. 709 luminance weights of linear RGB (ADR 0030). `knorke-render` keeps Rec. 601 on
/// sRGB values where its pictures depend on it.
pub const LUMA_709: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// IEC 61966-2-1 sRGB decode of one channel in `[0, 1]` (exact curve through `det::pow`).
/// For bytes, [`Srgba8::to_linear`] reads an exact table instead.
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        crate::det::pow((c + 0.055) / 1.055, 2.4)
    }
}

/// IEC 61966-2-1 sRGB encode of one channel in `[0, 1]` (exact curve through `det::pow`).
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * crate::det::pow(c, 1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_rgb_round_trips() {
        let c = Srgba8::from_rgb_u32(0xff12_3456);
        assert_eq!(c, Srgba8::new(0x12, 0x34, 0x56, 255));
        assert_eq!(c.to_rgb_u32(), 0x12_3456);
        assert_eq!(Srgba8::new(1, 2, 3, 0).to_rgb_u32(), 0x01_0203);
    }

    #[test]
    fn srgb_round_trip_is_exact_for_all_bytes() {
        for v in 0..=255u8 {
            let c = Srgba8::new(v, v, v, v);
            assert_eq!(c.to_linear().to_srgba8(), c, "byte {v}");
        }
    }

    #[test]
    fn table_matches_curve_within_one_code() {
        fn enc_ref(c: f64) -> f64 {
            let c = c.clamp(0.0, 1.0);
            let s = if c <= 0.003_130_8 {
                c * 12.92
            } else {
                1.055 * libm::pow(c, 1.0 / 2.4) - 0.055
            };
            s * 255.0
        }
        for i in 0..=10_000 {
            let c = i as f32 / 10_000.0;
            let got = LinearRgba::new(c, c, c, 1.0).to_srgba8().r as f64;
            let exact = enc_ref(c as f64);
            assert!((got - exact).abs() <= 0.5 + 1e-4, "{c}: {got} vs {exact}");
        }
        assert_eq!(
            LinearRgba::new(f32::NAN, -1.0, 2.0, 0.5).to_srgba8(),
            Srgba8::new(0, 0, 255, 128)
        );
    }

    #[test]
    fn known_values() {
        let mid = Srgba8::new(188, 188, 188, 255).to_linear();
        assert!((mid.r - 0.502_886).abs() < 1e-5, "{}", mid.r);
        assert_eq!(
            LinearRgba::WHITE.to_srgba8(),
            Srgba8::new(255, 255, 255, 255)
        );
        assert_eq!(
            LinearRgba::new(0.5, 1.0, 0.0, 0.5).premultiplied(),
            LinearRgba::new(0.25, 0.5, 0.0, 0.5)
        );
    }
}
