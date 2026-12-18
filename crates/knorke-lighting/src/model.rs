//! Light model: shadow casters and the shadow caches, plus the bias formula. Sun, point lights,
//! falloff and flicker come from `knorke_scene3d::light`.
//!
//! Origin: pixelraum `src/light.rs` @ 81927d8 (same author, relicensed MIT -> MIT OR Apache-2.0,
//! ADR 0013).

use crate::math::Vec3;
use crate::shadow::ShadowMap;

// The sun, point lights and their formulas live in knorke-scene3d, shared with the GPU light (3D-3 E1).
pub use knorke_scene3d::light::{
    Lights, MAX_LIGHTS, PointLight, Sun, color_scaled, falloff, flickered_strength, frame_color,
    light_point, noise, pick_lights, point_base,
};

/// A world-space triangle that blocks light (recorded before view transform and clipping).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Caster {
    /// Corners in world space.
    pub tri: [Vec3; 3],
    /// Texture coordinates of the corners.
    pub uv: [[f32; 2]; 3],
    /// Texture id, or [`SOLID_CASTER`] for an untextured opaque blocker.
    pub texture: usize,
    /// Repeat the texture outside `[0, 1)` instead of clamping.
    pub wrap: bool,
    /// Draw alpha of a see-through caster; 1 = opaque. Below 1 the shadow is stippled.
    pub alpha: f32,
    /// Only the sun map draws it (roofs and ceiling caps that close a volume for the sun).
    pub sun_only: bool,
}

/// [`Caster::texture`] of untextured, fully opaque shadow-only blockers.
pub const SOLID_CASTER: usize = usize::MAX;

/// An upright quad that is turned around the vertical axis towards each light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BillboardCaster {
    /// Bottom centre in world space.
    pub base: Vec3,
    /// Width in world units.
    pub width: f32,
    /// Height in world units.
    pub height: f32,
    /// Texture id.
    pub texture: usize,
    /// Mirror the texture horizontally.
    pub flip: bool,
    /// Texture scroll offset (`None` = no scroll, clamped sampling as on screen).
    pub scroll: Option<[f32; 2]>,
    /// Draw alpha (see [`Caster::alpha`]).
    pub alpha: f32,
}

/// Shadow maps kept between frames, rebuilt only when `key` changes (see `KeyHash`).
#[derive(Clone, Debug)]
pub(crate) struct ShadowCache<M> {
    pub(crate) key: u64,
    /// Changes on every rebuild (`LightState::map_gen`); the light pass cache keys on it.
    pub(crate) generation: u64,
    pub(crate) maps: M,
}

/// A persistent point light with its cached cube shadow maps.
#[derive(Clone, Debug)]
pub(crate) struct LightSlot {
    pub(crate) light: PointLight,
    pub(crate) shadow: Option<ShadowCache<[ShadowMap; 6]>>,
}

/// Deterministic 64-bit hash over 32-bit words (FNV-1a style with a final mix); no RandomState.
pub(crate) struct KeyHash(u64);

impl KeyHash {
    pub(crate) fn new() -> KeyHash {
        KeyHash(0xcbf2_9ce4_8422_2325)
    }
    pub(crate) fn u32(&mut self, v: u32) {
        self.0 = (self.0 ^ v as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }
    pub(crate) fn u64(&mut self, v: u64) {
        self.u32(v as u32);
        self.u32((v >> 32) as u32);
    }
    pub(crate) fn f32(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
    pub(crate) fn vec3(&mut self, v: Vec3) {
        self.f32(v.x);
        self.f32(v.y);
        self.f32(v.z);
    }
    /// `opaque`: the caster's texture has no transparent texel (or it is untextured). Then its
    /// texture coordinates cannot change the shadow and are left out, so a scrolling opaque texture
    /// does not rebuild the maps every frame. Stippled casters (alpha < 1) keep them (texel alpha).
    pub(crate) fn caster(&mut self, c: &Caster, opaque: bool) {
        let uv = !(opaque && c.alpha >= 1.0);
        for k in 0..3 {
            self.vec3(c.tri[k]);
            if uv {
                self.f32(c.uv[k][0]);
                self.f32(c.uv[k][1]);
            }
        }
        self.u64(c.texture as u64);
        self.u32(c.wrap as u32);
        self.f32(c.alpha);
        self.u32(c.sun_only as u32);
    }
    /// `opaque` as for `caster`: the scroll offset only counts for textures with transparent texels.
    pub(crate) fn billboard(&mut self, b: &BillboardCaster, opaque: bool) {
        self.vec3(b.base);
        self.f32(b.width);
        self.f32(b.height);
        self.u64(b.texture as u64);
        self.u32(b.flip as u32);
        self.f32(b.alpha);
        if let (Some([du, dv]), false) = (b.scroll, opaque && b.alpha >= 1.0) {
            self.f32(du);
            self.f32(dv);
        }
    }
    pub(crate) fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h
    }
}

/// Shadow bias for a surface: constant part plus a slope part that grows as the light grazes it.
pub(crate) fn slope_bias(bias: f32, n_dot_l: f32) -> f32 {
    bias + 2.0 * bias * (1.0 - n_dot_l.clamp(0.0, 1.0))
}

pub(crate) use knorke_math::{BAYER4, step_alpha};
