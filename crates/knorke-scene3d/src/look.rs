//! Sky gradient and colour grade: two optional steps of the final pass, shared by the CPU
//! renderer (`knorke-render`) and the GPU renderer (`knorke-render3d`, which mirrors the
//! formulas in its shaders). Both are off by default, and off leaves every pixel bit for bit as
//! before.

use knorke_math::{LUMA_709, Srgba8, Vec3};

/// Look of the final pass (`set_sky_gradient`, `set_grade`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    /// Linear zenith colour (0..255 scale) and the sine of the elevation where it is reached.
    pub sky: Option<([f32; 3], f32)>,
    /// Linear factor per channel and saturation (0 = grey, 1 = unchanged).
    pub grade: Option<([f32; 3], f32)>,
}

/// Linear value (0..255 scale) of an sRGB colour, alpha ignored: the CPU's decode table.
fn lin255(c: Srgba8) -> [f32; 3] {
    let l = c.to_linear();
    [l.r * 255.0, l.g * 255.0, l.b * 255.0]
}

impl Look {
    /// Background colour for a ray with direction `ray` (unit): `horizon` at and below the
    /// horizon, the zenith colour from the gradient height up, smoothstep between (linear light).
    #[inline(always)]
    pub fn sky(&self, horizon: [f32; 3], ray: Vec3) -> [f32; 3] {
        let Some((zenith, top)) = self.sky else {
            return horizon;
        };
        let t = (ray.y / top).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        std::array::from_fn(|k| horizon[k] + (zenith[k] - horizon[k]) * t)
    }

    /// Colour grade of a finished linear colour: saturation around the Rec. 709 luma, then the
    /// factor. Linear in `c`, so grading each blended layer equals grading their blend.
    #[inline(always)]
    pub fn grade(&self, c: [f32; 3]) -> [f32; 3] {
        let Some((f, sat)) = self.grade else {
            return c;
        };
        let y = c[0] * LUMA_709[0] + c[1] * LUMA_709[1] + c[2] * LUMA_709[2];
        std::array::from_fn(|k| (y + (c[k] - y) * sat) * f[k])
    }

    /// Sky gradient: where nothing was drawn, the background colour holds at the horizon and
    /// below and turns into `zenith` up to `height` degrees above the horizon (smoothstep in
    /// linear light). `height` <= 0 or not finite = off (flat background, the default).
    pub fn set_sky_gradient(&mut self, zenith: Srgba8, height: f32) {
        self.sky = (height > 0.0 && height.is_finite()).then(|| {
            // Floor keeps a denormal height from dividing 0 by 0 at the horizon (NaN = black).
            let top = (height.min(90.0) * (core::f32::consts::PI / 180.0))
                .sin()
                .max(1e-6);
            (lin255(zenith), top)
        });
    }

    /// Colour grade of every pixel before the palette: saturation (0 = grey, 1 = unchanged,
    /// above 1 = stronger), then `tint` (linear) times `strength` (below 1 = darker). White,
    /// strength 1 and saturation 1 = off (the default); non-finite values also turn it off.
    pub fn set_grade(&mut self, tint: Srgba8, strength: f32, saturation: f32) {
        let off =
            (tint.r, tint.g, tint.b) == (255, 255, 255) && strength == 1.0 && saturation == 1.0;
        self.grade = (!off && strength.is_finite() && saturation.is_finite()).then(|| {
            let l = lin255(tint);
            (
                l.map(|v| v / 255.0 * strength.max(0.0)),
                saturation.max(0.0),
            )
        });
    }
}
