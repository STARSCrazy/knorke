//! Views of a frame for finding mistakes in it (3D-3 C11): in place of the picture what one part
//! of it saw, and the renderer's own maps to read back. The order is that of `kInspect*` in
//! `scene3d_look.hlsli`, from 1.

/// Draws one part of the frame in place of the picture (`Options3d::inspect`). Only the opaque
/// draws show, on black, without fog, grade, palette, outlines and ambient occlusion, so a
/// pixel's value is what is written here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inspect {
    /// The view depth z as the linear grey 1 / (1 + z): white at the eye, black far away.
    Depth,
    /// The face normal n in world space, 0.5 n + 0.5 as the sRGB value, as a normal map. It is
    /// the front by the order of the corners, also where the picture shows the back.
    Normals,
    /// The light alone: every texture white, the shadows and mirror images on it. Particles
    /// keep their colour.
    Light,
    /// The texture level a pixel samples: grey the texture itself, then green, yellow, orange
    /// and red for each halving, magenta from the fifth. Particles keep their colour.
    TextureLevels,
}

impl Inspect {
    /// Every view.
    pub const ALL: [Self; 4] = [Self::Depth, Self::Normals, Self::Light, Self::TextureLevels];
}

/// A map the renderer draws for a frame, to read back after it (`Renderer3d::map`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Map {
    /// The sun's shadow map: one float a texel, the depth along the light.
    SunShadow,
    /// The point lights' shadow maps: one float a texel, the depth along each face's axis; a
    /// row per light, its faces +x -x +y -y +z -z side by side; lights with a cone have one map
    /// each and share rows.
    PointShadows,
    /// Ambient occlusion before its mean: two bytes a pixel, the share of the light shut off
    /// along the pixel's line and that line's weight.
    Occlusion,
}
