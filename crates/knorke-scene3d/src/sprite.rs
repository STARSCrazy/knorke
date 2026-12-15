//! Sprites and mesh vertices.

use knorke_math::Vec3;

/// [`Sprite::flags`]: turn towards the camera.
pub const SPRITE_BILLBOARD: u32 = 1;
/// [`Sprite::flags`]: mirror horizontally.
pub const SPRITE_FLIP_X: u32 = 2;
/// [`Sprite::flags`]: the sprite casts no shadow.
pub const SPRITE_NO_SHADOW: u32 = 4;

/// A flat image standing in the world (Doom-style). Position is the bottom centre.
#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    /// Bottom centre in world space.
    pub position: Vec3,
    /// Width in world units.
    pub width: f32,
    /// Height in world units.
    pub height: f32,
    /// Texture id.
    pub texture: i32,
    /// `SPRITE_*` flags.
    pub flags: u32,
    /// Facing for non-billboard sprites (same convention as the camera yaw: 0 faces south, towards +z viewers).
    pub yaw: f32,
    /// Light level 0..1 (multiplies the light).
    pub light: f32,
    /// Reported by `Renderer::pick`.
    pub tag: u32,
    /// Opacity 0..1, used with `blend` BLEND_ALPHA or BLEND_ADD; ignored with BLEND_NONE.
    pub alpha: f32,
    /// BLEND_NONE (opaque, default), BLEND_ALPHA or BLEND_ADD. Transparent sprites cast no shadow
    /// and are not pickable.
    pub blend: i32,
}

/// Mesh vertex.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Vertex {
    /// Position x.
    pub x: f32,
    /// Position y.
    pub y: f32,
    /// Position z.
    pub z: f32,
    /// Texture coordinate u.
    pub u: f32,
    /// Texture coordinate v.
    pub v: f32,
}
