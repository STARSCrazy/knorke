//! Backdrops: background layers behind all geometry (sky, mountain and forest bands, sun, moon).
//!
//! They are drawn only where no opaque geometry was drawn, back to front, before transparent
//! fragments are blended on top. They receive no light, cast no shadows, write no depth and are not
//! pickable. Directions use the camera axes (x east, y up, z south; azimuth 0 = north, positive turns
//! towards east).
//!
//! Band mapping (all angles in radians inside, degrees in the API). For the ray d through the pixel
//! centre (normalised):
//!   a = atan2(d.x, -d.z)                      azimuth of the ray
//!   e = asin(d.y)                             elevation of the ray
//!   u = (a - azimuth) / 2pi * repeats  (+ scroll u)
//!   v = 1 - (e - elevation) / height   (+ scroll v)
//! v = 0 is the top texel row (at elevation + height), v = 1 the bottom edge (at elevation). Outside
//! 0 <= v < 1 the band has a hole, unless CLAMP_TOP (v < 0 -> top row) or CLAMP_BOTTOM (v >= 1 ->
//! bottom row). The legacy sky (`Renderer::set_sky`) is the band elevation 0, height 90, both clamps,
//! alpha ignored, drawn behind every backdrop.

use crate::blend::BLEND_NONE;

/// A band around the horizon.
pub const BACKDROP_BAND: i32 = 0;
/// An upright image at one direction in the sky (sun, moon).
pub const BACKDROP_SPOT: i32 = 1;

/// Band: above its top edge show the top texel row instead of a hole.
pub const BACKDROP_CLAMP_TOP: u32 = 1;
/// Band: below its bottom edge show the bottom texel row instead of a hole.
pub const BACKDROP_CLAMP_BOTTOM: u32 = 2;
/// The sky tint (`set_sky_tint`) multiplies this layer (only with `Options::lighting`, like the sky).
pub const BACKDROP_TINT: u32 = 4;
/// Distance fog colours this layer as if it were infinitely far (`fog_min` of the fog colour mix).
pub const BACKDROP_FOG: u32 = 8;
/// Internal: texel alpha is ignored (legacy sky).
const PUBLIC_FLAGS: u32 = BACKDROP_CLAMP_TOP | BACKDROP_CLAMP_BOTTOM | BACKDROP_TINT | BACKDROP_FOG;

/// One background layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    /// BACKDROP_BAND or BACKDROP_SPOT.
    pub kind: i32,
    /// Texture id.
    pub texture: i32,
    /// Lower = further back; ties by id (lower id further back).
    pub order: i32,
    /// BACKDROP_* flags.
    pub flags: u32,
    /// Degrees. Band: azimuth where u = 0 lies. Spot: direction of the image centre.
    pub azimuth: f32,
    /// Degrees. Band: elevation of the bottom edge (0 = horizon, negative = below). Spot: elevation
    /// of the image centre.
    pub elevation: f32,
    /// Band: angular height in degrees (> 0).
    pub height: f32,
    /// Band: texture repeats per 360 degrees (<= 0 counts as 1).
    pub repeats: f32,
    /// Spot: wanted angular height of the image in degrees; it is drawn at the whole-number scale
    /// (texel = s x s pixels, s >= 1) nearest to that size at the current field of view. 0 = s = 1.
    pub size: f32,
    /// BLEND_NONE (texel alpha < 128 = hole), BLEND_ALPHA or BLEND_ADD (alpha * texel alpha, 1/8 steps).
    pub blend: i32,
    /// Opacity 0..1 for BLEND_ALPHA / BLEND_ADD.
    pub alpha: f32,
}

impl Default for Backdrop {
    fn default() -> Self {
        Backdrop {
            kind: BACKDROP_BAND,
            texture: -1,
            order: 0,
            flags: BACKDROP_TINT,
            azimuth: 0.0,
            elevation: 0.0,
            height: 90.0,
            repeats: 1.0,
            size: 0.0,
            blend: BLEND_NONE,
            alpha: 1.0,
        }
    }
}

impl Backdrop {
    /// Valid kind and finite numbers (texture checked by the renderer); band height > 0.
    pub fn is_valid(&self) -> bool {
        let fin = [
            self.azimuth,
            self.elevation,
            self.height,
            self.repeats,
            self.size,
            self.alpha,
        ]
        .iter()
        .all(|v| v.is_finite());
        fin && match self.kind {
            BACKDROP_BAND => self.height > 0.0,
            BACKDROP_SPOT => self.size >= 0.0,
            _ => false,
        }
    }

    /// The layer with only the public `BACKDROP_*` flags (the renderer keeps internal bits for
    /// its legacy sky).
    pub fn public(mut self) -> Backdrop {
        self.flags &= PUBLIC_FLAGS;
        self
    }
}
