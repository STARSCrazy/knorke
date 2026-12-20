//! Sprites and mesh vertices.

use knorke_math::{Vec3, Vec3Ext};

use crate::grid::{Part, Quad};
use crate::view::View;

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

impl Sprite {
    /// The sprite's face for `view`: a billboard turns to the camera, otherwise it faces `yaw`.
    /// Corners top-left, top-right, bottom-right, bottom-left; the texture is clamped.
    pub fn quad(&self, view: &View) -> Quad {
        let (right, normal) = if self.flags & SPRITE_BILLBOARD != 0 {
            (
                view.flat_right,
                Vec3::new(-view.forward.x, 0.0, -view.forward.z).normalized(),
            )
        } else {
            let (sy, cy) = self.yaw.sin_cos();
            // Facing direction for yaw 0 is +z (south): the sprite looks at a viewer standing south of it.
            (Vec3::new(cy, 0.0, sy), Vec3::new(-sy, 0.0, cy))
        };
        let hw = right * (self.width * 0.5);
        let base = self.position;
        let top = Vec3::new(0.0, self.height, 0.0);
        let (u0, u1) = if self.flags & SPRITE_FLIP_X != 0 {
            (1.0, 0.0)
        } else {
            (0.0, 1.0)
        };
        Quad {
            corners: [base - hw + top, base + hw + top, base + hw, base - hw],
            uv: [[u0, 0.0], [u1, 0.0], [u1, 1.0], [u0, 1.0]],
            texture: self.texture,
            light: self.light,
            normal,
            wrap: false,
            side: -1,
            alpha: 1.0,
            part: Part::WALL,
        }
    }
}

/// Mesh vertex.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
