//! The structs and constants of `include/Chiaro/Chiaro.h` that the implemented functions read
//! or write, laid out as in C (`#[repr(C)]`, checked by the `layout` test). Field docs are in
//! the header; only what differs from it is said here.
//!
//! Origin: chiaro @ e8a149a, `include/Chiaro/Chiaro.h` (zlib license, notice in the header
//! copy). Altered: the subset of the structs, written as Rust.

use core::ffi::c_int;
use sdl3_sys::gpu::{SDL_GPUTexture, SDL_GPUTextureFormat};
use sdl3_sys::render::SDL_Texture;

/// `CHI_MAJOR/MINOR/MICRO_VERSION` 0.5.3 as `SDL_VERSIONNUM`: the header the table belongs to.
pub const VERSION: c_int = 5003;
/// The oldest ABI revision of 0.5 whose struct layouts this library shares (Chiaro's
/// `kOldestCompatibleMicro`): 0.5.2 and 0.5.3 only appended table entries.
pub const OLDEST_MICRO: c_int = 1;

/// `CHI_HEIGHT_AUTO`.
pub const HEIGHT_AUTO: f32 = -1.0;

/// `CHI_LIGHT_*` flag bits.
pub mod light_flags {
    /// `CHI_LIGHT_NO_SHADOWS`.
    pub const NO_SHADOWS: u32 = 1;
    /// `CHI_LIGHT_DISABLED`.
    pub const DISABLED: u32 = 2;
    /// `CHI_LIGHT_TWO_SIDED`.
    pub const TWO_SIDED: u32 = 4;
    /// `CHI_LIGHT_SOFT_NEAR_FIELD`.
    pub const SOFT_NEAR_FIELD: u32 = 8;
    /// `CHI_LIGHT_SHADOWS_DYNAMIC_ONLY`.
    pub const SHADOWS_DYNAMIC_ONLY: u32 = 16;
    /// `CHI_LIGHT_SHADOWS_STATIC_ONLY`.
    pub const SHADOWS_STATIC_ONLY: u32 = 32;
    /// `CHI_LIGHT_INSIDE_OBSTACLE`.
    pub const INSIDE_OBSTACLE: u32 = 64;
    /// Every known bit.
    pub const ALL: u32 = 127;
}

/// `CHI_OBSTACLE_*` flag bits.
pub mod obstacle_flags {
    /// `CHI_OBSTACLE_DYNAMIC`.
    pub const DYNAMIC: u32 = 1;
    /// `CHI_OBSTACLE_DISABLED`.
    pub const DISABLED: u32 = 2;
    /// `CHI_OBSTACLE_FOOTPRINT_SHADOW` (shapes only).
    pub const FOOTPRINT_SHADOW: u32 = 4;
    /// `CHI_OBSTACLE_COMPARE_CELLS` (`SetTileGrid` only).
    pub const COMPARE_CELLS: u32 = 8;
    /// Every known bit.
    pub const ALL: u32 = 15;
}

/// `CHI_Color`: linear RGB.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiColor {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
}

/// `CHI_Vec3`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiVec3 {
    /// x.
    pub x: f32,
    /// y.
    pub y: f32,
    /// z (height).
    pub z: f32,
}

/// `CHI_Texture`: a GPU texture or (from `FromRenderer`) a renderer texture, resolved in
/// `Render`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChiTexture {
    /// The GPU texture, NULL for none.
    pub texture: *mut SDL_GPUTexture,
    /// The renderer texture, NULL for none.
    pub renderer_texture: *mut SDL_Texture,
    /// Format of `texture`.
    pub format: SDL_GPUTextureFormat,
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
}

impl Default for ChiTexture {
    fn default() -> Self {
        Self {
            texture: core::ptr::null_mut(),
            renderer_texture: core::ptr::null_mut(),
            format: SDL_GPUTextureFormat::INVALID,
            width: 0,
            height: 0,
        }
    }
}

impl ChiTexture {
    /// Neither a GPU nor a renderer texture.
    pub fn is_empty(&self) -> bool {
        self.texture.is_null() && self.renderer_texture.is_null()
    }
}

/// `CHI_Projection`: scene pixels per world unit along each axis.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiProjection {
    /// Scene pixel of the world origin.
    pub origin: [f32; 2],
    /// Image of world +x.
    pub x_axis: [f32; 2],
    /// Image of world +y.
    pub y_axis: [f32; 2],
    /// Image of one unit of height.
    pub z_axis: [f32; 2],
}

/// `CHI_SceneBuffers`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ChiSceneBuffers {
    /// Unlit overlay (HUD).
    pub overlay: ChiTexture,
    /// Sprite shadow casters.
    pub occlusion: ChiTexture,
    /// Height and normal.
    pub surface: ChiTexture,
    /// Detail normal and material.
    pub material: ChiTexture,
    /// Glow.
    pub glow: ChiTexture,
    /// Medium.
    pub medium: ChiTexture,
}

/// `CHI_Frame`. `layers` must be NULL here (layers are not implemented).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChiFrame {
    /// The scene.
    pub scene: ChiTexture,
    /// Where the result goes.
    pub target: ChiTexture,
    /// `CHI_Layers *`; must be NULL.
    pub layers: *mut core::ffi::c_void,
    /// Optional buffers.
    pub buffers: ChiSceneBuffers,
    /// NULL is the identity.
    pub projection: *const ChiProjection,
    /// Seconds.
    pub time: f64,
    /// Needs `layers`; must be 0.
    pub skip_layers: u32,
}

/// `CHI_LightID`, `CHI_ObstacleID`, `CHI_ProfileID`, `CHI_AnimationID`, `CHI_MaskID`: 0 is
/// none.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChiId {
    /// The id.
    pub id: u32,
}

/// `CHI_LightDesc`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiLightDesc {
    /// `CHI_LightType`: point 0, spot 1, directional 2, line 3, rect 4.
    pub kind: u32,
    /// `CHI_LIGHT_*` bits.
    pub flags: u32,
    /// World x.
    pub x: f32,
    /// World y.
    pub y: f32,
    /// Height; `CHI_HEIGHT_AUTO` (-1) derives it.
    pub height: f32,
    /// Linear colour.
    pub color: ChiColor,
    /// Intensity.
    pub intensity: f32,
    /// Specular factor.
    pub specular: f32,
    /// Haze factor.
    pub haze: f32,
    /// Reach.
    pub radius: f32,
    /// Falloff exponent.
    pub falloff: f32,
    /// Size of the source (sun and moon: angular radius in degrees).
    pub source_size: f32,
    /// Flicker strength.
    pub flicker: f32,
    /// Flicker speed.
    pub flicker_speed: f32,
    /// Spot, directional and rect direction.
    pub direction: ChiVec3,
    /// Spot inner angle.
    pub inner_angle: f32,
    /// Spot outer angle.
    pub outer_angle: f32,
    /// Line and rect axis.
    pub axis: ChiVec3,
    /// Rect half width.
    pub half_width: f32,
    /// Profile, 0 none.
    pub profile: ChiId,
    /// Profile rotation.
    pub profile_rotation: f32,
    /// Animation, 0 none.
    pub animation: ChiId,
    /// Animation offset.
    pub animation_offset: f32,
    /// Mask, 0 none (masks are not implemented: only 0 is accepted).
    pub mask: ChiId,
    /// `CHI_MaskMode`.
    pub mask_mode: u32,
    /// Mask angle.
    pub mask_angle: f32,
    /// Mask rotation.
    pub mask_rotation: f32,
    /// Mask centre.
    pub mask_center: ChiVec3,
    /// Mask u axis.
    pub mask_u: ChiVec3,
    /// Mask v axis.
    pub mask_v: ChiVec3,
}

/// `CHI_ShapeDesc`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChiShapeDesc {
    /// `CHI_ShapeType`: polygon 0, circle 1, box 2.
    pub kind: u32,
    /// `CHI_OBSTACLE_*` bits.
    pub flags: u32,
    /// World x.
    pub x: f32,
    /// World y.
    pub y: f32,
    /// Degrees, counter-clockwise.
    pub rotation: f32,
    /// Top; 0 infinitely tall.
    pub height: f32,
    /// Bottom.
    pub base_height: f32,
    /// Opacity.
    pub opacity: f32,
    /// Polygon: `vertex_count` (x, y) pairs.
    pub vertices: *const f32,
    /// Polygon corners.
    pub vertex_count: u32,
    /// Circle radius.
    pub radius: f32,
    /// Box width.
    pub width: f32,
    /// Box depth.
    pub depth: f32,
}

/// `CHI_TileGridDesc`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ChiTileGridDesc {
    /// `CHI_OBSTACLE_*` bits.
    pub flags: u32,
    /// World x of cell (0, 0)'s corner.
    pub x: f32,
    /// World y of cell (0, 0)'s corner.
    pub y: f32,
    /// Degrees, counter-clockwise.
    pub rotation: f32,
    /// Top; 0 infinitely tall.
    pub height: f32,
    /// Bottom.
    pub base_height: f32,
    /// Opacity.
    pub opacity: f32,
    /// Columns.
    pub columns: u32,
    /// Rows.
    pub rows: u32,
    /// Size of one cell.
    pub cell_size: [f32; 2],
    /// Height of one level.
    pub level_height: f32,
    /// Width of the edge strips.
    pub edge_width: f32,
    /// `columns * rows` bytes, required.
    pub solid: *const u8,
    /// Optional, as `solid`.
    pub base_levels: *const u8,
    /// Optional, as `solid`.
    pub cell_opacity: *const u8,
    /// Optional, as `solid`.
    pub edges: *const u8,
}

/// `CHI_ProfileShape`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiProfileShape {
    /// Degrees.
    pub peak_angle: f32,
    /// Degrees.
    pub peak_angle_c90: f32,
    /// Degrees.
    pub spread_angle: f32,
    /// `[0, 1]`.
    pub nadir: f32,
    /// Degrees.
    pub cutoff_angle: f32,
    /// Degrees.
    pub cutoff_fade_angle: f32,
    /// Per quadrant.
    pub gain: [f32; 4],
}

/// `CHI_AnimationDesc`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiAnimationDesc {
    /// Seconds.
    pub start: f64,
    /// `CHI_AnimationType`: pulse 0, flash 1, beacon 2, fire 3, envelope 4.
    pub kind: u32,
    /// Seconds.
    pub period: f32,
    /// Intensity at `w = 0`.
    pub minimum: f32,
    /// Colour at `w = 0`.
    pub low_color: [f32; 3],
    /// Flash share.
    pub duty: f32,
    /// Flashes.
    pub count: u32,
    /// Seconds.
    pub attack: f32,
    /// Seconds.
    pub hold: f32,
    /// Seconds.
    pub decay: f32,
}

/// `CHI_FrameStats`. What Knorke does not count stays 0 (see the README).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiFrameStats {
    /// Not measured (modules read no clock): 0.
    pub cpu_record_ms: f32,
    /// Not counted: 0.
    pub passes: u32,
    /// Draw calls of the light pass.
    pub draw_calls: u32,
    /// Targets (re)allocated by the last render.
    pub target_allocations: u32,
    /// GPU objects of this context alive now.
    pub live_gpu_objects: u32,
    /// Point, spot, line and rect lights drawn.
    pub lights_drawn: u32,
    /// Visible lights drawn with a shadow.
    pub shadow_lights: u32,
    /// Not counted: 0.
    pub occluder_uploads: u32,
    /// Not counted: 0.
    pub shadow_field_texels: u32,
    /// Not counted: 0.
    pub bloom_levels: u32,
    /// Visible point and spot lights at height 0 with normals.
    pub flat_lights: u32,
    /// `CHI_MaterialMode`: none 0, exact 1, direction 2.
    pub material_mode: u32,
    /// Not counted: 0.
    pub auto_height_lights: u32,
    /// Not counted: 0.
    pub auto_height_scale: f32,
    /// `CHI_WARN_*` bits of the last render.
    pub warnings: u32,
    /// Lights too high to reach any pixel.
    pub unreachable_lights: u32,
    /// Not counted: 0.
    pub thin_obstacles: u32,
    /// One-sided rect lights facing away.
    pub facing_away_lights: u32,
    /// Not counted: 0.
    pub shadow_fields: u32,
    /// Not counted: 0.
    pub medium_lights: u32,
    /// Not counted: 0.
    pub shaft_maps: u32,
}

/// `CHI_QualitySettings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiQualitySettings {
    /// `CHI_Quality`: exact 0, high 1, medium 2, low 3, custom 4.
    pub preset: u32,
    /// `(0, 1]`.
    pub light_resolution: f32,
    /// `(0, 1]`.
    pub shadow_resolution: f32,
    /// `(0, 1]`.
    pub medium_resolution: f32,
    /// `CHI_Filter`: nearest 0, linear 1.
    pub medium_filter: u32,
}

/// `CHI_OutputSettings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiOutputSettings {
    /// `CHI_ScaleMode`: stretch 0, fit 1, integer 2.
    pub scale_mode: u32,
    /// `CHI_Filter`.
    pub filter: u32,
    /// `CHI_ColorSpace`: sRGB 0, linear 1.
    pub scene_color_space: u32,
    /// sRGB display values.
    pub letterbox: ChiColor,
    /// Stops.
    pub exposure_ev: f32,
    /// `CHI_Tonemap`: none 0, soft 1, ACES 2.
    pub tonemap: u32,
    /// Knee of the soft curve.
    pub tonemap_knee: f32,
    /// `[0, 4]`.
    pub saturation: f32,
    /// `[0, 4]`.
    pub contrast: f32,
    /// Linear multiplier.
    pub tint: ChiColor,
    /// Strength.
    pub vignette: f32,
    /// Start.
    pub vignette_radius: f32,
    /// Width.
    pub vignette_softness: f32,
    /// Colour.
    pub vignette_color: ChiColor,
    /// `CHI_OUTPUT_DITHER` (1).
    pub flags: u32,
}

/// `CHI_MaterialSettings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiMaterialSettings {
    /// Highlight factor.
    pub specular_scale: f32,
    /// `[0, 1]`.
    pub wetness: f32,
    /// 0 derived.
    pub wet_stretch: f32,
    /// 0 derived.
    pub wet_breakup: f32,
    /// 0 derived.
    pub wet_ripple_size: f32,
}

/// `CHI_GlowSettings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiGlowSettings {
    /// HDR factor.
    pub scale: f32,
    /// `CHI_GlowColor`: buffer 0, scene 1.
    pub color: u32,
}

/// `CHI_BloomSettings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiBloomSettings {
    /// 0 off.
    pub enabled: u32,
    /// HDR threshold.
    pub threshold: f32,
    /// Soft share.
    pub knee: f32,
    /// Strength.
    pub intensity: f32,
    /// Scene pixels.
    pub radius: f32,
}

/// `CHI_HazeSettings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiHazeSettings {
    /// `CHI_HAZE_NO_SHAFTS` (1).
    pub flags: u32,
    /// Extinction per world unit.
    pub density: f32,
    /// 0 derived.
    pub height_falloff: f32,
    /// Albedo.
    pub color: ChiColor,
    /// Henyey-Greenstein g.
    pub anisotropy: f32,
}

/// `CHI_Settings`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChiSettings {
    /// Ambient light.
    pub ambient: ChiColor,
    /// Quality.
    pub quality: ChiQualitySettings,
    /// Output.
    pub output: ChiOutputSettings,
    /// `CHI_SurfaceSettings::height_step`.
    pub surface_height_step: f32,
    /// Material.
    pub material: ChiMaterialSettings,
    /// Glow.
    pub glow: ChiGlowSettings,
    /// Bloom.
    pub bloom: ChiBloomSettings,
    /// Haze.
    pub haze: ChiHazeSettings,
    /// 0 derived.
    pub medium_height_step: f32,
    /// `CHI_DEBUG_*` bits.
    pub debug_checks: u32,
}

/// `CHI_Material` (only as the return type of a stub).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ChiMaterial {
    /// `[0, 1]`.
    pub specular: f32,
    /// `[0, 1]`.
    pub gloss: f32,
    /// `CHI_MATERIAL_*`.
    pub flags: u32,
}

/// `SDL_FColor` (only as the return type of a stub).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FColor {
    /// Channels.
    pub rgba: [f32; 4],
}

/// `CHI_MediumDesc` (only as the return type of a stub).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ChiMediumDesc {
    /// Albedo.
    pub color: ChiColor,
    /// Extinction.
    pub extinction: f32,
    /// Henyey-Greenstein g.
    pub anisotropy: f32,
}

/// `CHI_CrtSettings` (only as the return type of a stub).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ChiCrtSettings {
    /// Flags.
    pub flags: u32,
    /// Seven floats.
    pub values: [f32; 7],
}
