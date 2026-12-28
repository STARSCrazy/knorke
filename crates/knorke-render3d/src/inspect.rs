//! Views of a frame for finding mistakes in it (3D-3 C11): in place of the picture what one part
//! of it saw or cost, and the renderer's own maps to read back. The order is that of `kInspect*` in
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
    /// How many point lights reach a pixel, in range and in their cone, in shadow or not: what its
    /// light costs. Grey none, then green, yellow, orange and red for one to four, magenta from five
    /// on. Particles keep their colour.
    Lamps,
    /// The surface of the texture (`Surface`): green its roughness, blue how much of a metal it is,
    /// as glTF packs them; dark red where it has none. Particles keep their colour.
    Surfaces,
    /// The detail that virtual geometry shows: from blue, the coarsest its tree has, over green to
    /// red, the finest it has loaded; pages next to each other differ in brightness. All else is
    /// grey. Fading between two of them (`set_geometry_fade`) is off.
    Geometry,
    /// How often transparent draws shade a pixel, their holes too: each adds linear (1/4, 1/16,
    /// 1/64) to black, so four are full red, sixteen yellow and sixty-four white. The opaque draws
    /// are black and hide what is behind them.
    Overdraw,
}

impl Inspect {
    /// Every view.
    pub const ALL: [Self; 8] = [
        Self::Depth,
        Self::Normals,
        Self::Light,
        Self::TextureLevels,
        Self::Lamps,
        Self::Surfaces,
        Self::Geometry,
        Self::Overdraw,
    ];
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
