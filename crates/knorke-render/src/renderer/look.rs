//! Sky gradient and colour grade: two optional steps of the per-pixel pass, shared with the GPU
//! renderer (`knorke_scene3d::look`). Both are off by default, and off leaves every pixel bit for
//! bit as before.

use super::RendererCore;
use knorke_math::Srgba8;
pub(super) use knorke_scene3d::look::Look;

impl RendererCore {
    /// Sky gradient: where nothing was drawn, the background colour (`Options::background`)
    /// holds at the horizon and below and turns into `zenith` up to `height` degrees above the
    /// horizon (smoothstep in linear light). Set the background to the fog colour for a hazy
    /// horizon that far surfaces fade into. Tint and backdrops apply on top as before.
    /// `height` <= 0 or not finite = off (flat background, the default).
    pub fn set_sky_gradient(&mut self, zenith: Srgba8, height: f32) {
        self.look.set_sky_gradient(zenith, height);
    }

    /// Colour grade of every pixel before the palette: saturation (0 = grey, 1 = unchanged,
    /// above 1 = stronger), then `tint` (linear) times `strength` (below 1 = darker). White,
    /// strength 1 and saturation 1 = off (the default); non-finite values also turn it off.
    pub fn set_grade(&mut self, tint: Srgba8, strength: f32, saturation: f32) {
        self.look.set_grade(tint, strength, saturation);
    }

    /// Sky gradient and colour grade as set, for a GPU renderer drawing the same frame.
    pub fn look(&self) -> Look {
        self.look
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
