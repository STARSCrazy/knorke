//! Sky gradient and colour grade: two optional steps of the per-pixel pass. Both are off by
//! default, and off leaves every pixel bit for bit as before.

use super::RendererCore;
use crate::math::Vec3;
use knorke_math::{LUMA_709, Srgba8};

/// Look of the final pass (`Renderer::set_sky_gradient`, `Renderer::set_grade`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Look {
    /// Linear zenith colour (0..255 scale) and the sine of the elevation where it is reached.
    pub(super) sky: Option<([f32; 3], f32)>,
    /// Linear factor per channel and saturation (0 = grey, 1 = unchanged).
    pub(super) grade: Option<([f32; 3], f32)>,
}

impl Look {
    /// Background colour for a ray with direction `ray` (unit): `horizon` at and below the
    /// horizon, the zenith colour from the gradient height up, smoothstep between (linear light).
    #[inline(always)]
    pub(super) fn sky(&self, horizon: [f32; 3], ray: Vec3) -> [f32; 3] {
        let Some((zenith, top)) = self.sky else {
            return horizon;
        };
        let t = (ray.y / top).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|k| horizon[k] + (zenith[k] - horizon[k]) * t)
    }

    /// Colour grade of a finished linear colour: saturation around the Rec. 709 luma, then the
    /// factor.
    #[inline(always)]
    pub(super) fn grade(&self, c: [f32; 3]) -> [f32; 3] {
        let Some((f, sat)) = self.grade else {
            return c;
        };
        let y = c[0] * LUMA_709[0] + c[1] * LUMA_709[1] + c[2] * LUMA_709[2];
        std::array::from_fn(|k| (y + (c[k] - y) * sat) * f[k])
    }
}

impl RendererCore {
    /// Sky gradient: where nothing was drawn, the background colour (`Options::background`)
    /// holds at the horizon and below and turns into `zenith` up to `height` degrees above the
    /// horizon (smoothstep in linear light). Set the background to the fog colour for a hazy
    /// horizon that far surfaces fade into. Tint and backdrops apply on top as before.
    /// `height` <= 0 or not finite = off (flat background, the default).
    pub fn set_sky_gradient(&mut self, zenith: Srgba8, height: f32) {
        self.look.sky = (height > 0.0 && height.is_finite()).then(|| {
            // Floor keeps a denormal height from dividing 0 by 0 at the horizon (NaN = black).
            let top = (height.min(90.0) * (core::f32::consts::PI / 180.0))
                .sin()
                .max(1e-6);
            (crate::srgb::lin_of(zenith), top)
        });
    }

    /// Colour grade of every pixel before the palette: saturation (0 = grey, 1 = unchanged,
    /// above 1 = stronger), then `tint` (linear) times `strength` (below 1 = darker). White,
    /// strength 1 and saturation 1 = off (the default); non-finite values also turn it off.
    pub fn set_grade(&mut self, tint: Srgba8, strength: f32, saturation: f32) {
        let off =
            (tint.r, tint.g, tint.b) == (255, 255, 255) && strength == 1.0 && saturation == 1.0;
        self.look.grade = (!off && strength.is_finite() && saturation.is_finite()).then(|| {
            let l = crate::srgb::lin_of(tint);
            (
                l.map(|v| v / 255.0 * strength.max(0.0)),
                saturation.max(0.0),
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Renderer;
    use crate::camera::Camera;

    fn frame(r: &mut Renderer) -> Vec<u8> {
        r.begin(&Camera::default());
        r.end();
        r.rgba().to_vec()
    }

    #[test]
    fn off_is_bit_identical_and_gradient_brightens_upwards() {
        let mut r = Renderer::new(8, 16).unwrap();
        r.options.background = Srgba8::rgb(200, 200, 210);
        let plain = frame(&mut r);
        r.set_sky_gradient(Srgba8::rgb(20, 40, 120), 0.0);
        r.set_grade(Srgba8::WHITE, 1.0, 1.0);
        assert_eq!(frame(&mut r), plain);

        r.set_sky_gradient(Srgba8::rgb(20, 40, 120), 20.0);
        let sky = frame(&mut r);
        let px = |y: usize| &sky[(y * 8 + 4) * 4..(y * 8 + 4) * 4 + 3];
        // top row towards the zenith colour, the row below the horizon keeps the background
        assert!(px(0)[0] < 100 && px(0)[2] > px(0)[0]);
        assert_eq!(px(15), &plain[(15 * 8 + 4) * 4..(15 * 8 + 4) * 4 + 3]);
    }

    #[test]
    fn grade_desaturates_and_tints() {
        let mut r = Renderer::new(4, 4).unwrap();
        r.options.background = Srgba8::rgb(200, 60, 60);
        r.set_grade(Srgba8::WHITE, 1.0, 0.0);
        let grey = frame(&mut r);
        assert!(grey[0] == grey[1] && grey[1] == grey[2]);
        r.set_grade(Srgba8::rgb(128, 128, 255), 0.5, 0.0);
        let night = frame(&mut r);
        assert!(night[2] > night[0] && night[2] < grey[2]);
    }
}
