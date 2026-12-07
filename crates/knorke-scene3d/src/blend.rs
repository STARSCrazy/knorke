//! Blend modes of sprites, triangle lists, particles and backdrops.

/// Opaque (no blending).
pub const BLEND_NONE: i32 = 0;
/// Mix over what is behind: colour * a + behind * (1 - a). Lit like opaque surfaces.
pub const BLEND_ALPHA: i32 = 1;
/// Add colour * a to what is behind; ignores light (glows), fades with fog.
pub const BLEND_ADD: i32 = 2;
