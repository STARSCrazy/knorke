//! `CHI_Api`: the function table of `Chiaro.h` 0.5.3, every entry in Chiaro's order, and
//! `CHI_GetApi`. Entries this library does not implement are stubs: they set the SDL error and
//! return 0 (false, NULL, a zero id) or a zeroed struct.
//!
//! A stub takes no parameters. That is sound for the C calling conventions in use (x64
//! Windows, System V, AArch64): the caller passes and cleans up the arguments and the callee
//! does not read them. A stub that returns a struct has that struct's size and class, so the
//! hidden return pointer of larger structs lines up.

use core::ffi::{c_int, c_void};

use knorke_gpu::sys::gpu::{
    SDL_GPUCommandBuffer, SDL_GPUDevice, SDL_GPUTexture, SDL_GPUTextureFormat,
};
use knorke_gpu::sys::render::SDL_Texture;
use knorke_math::{At, Projection, Srgba8, Vec2};

use crate::context::{self, ChiContext, check_version};
use crate::ffi::{
    ChiAnimationDesc, ChiColor, ChiCrtSettings, ChiFrame, ChiFrameStats, ChiId, ChiLightDesc,
    ChiMaterial, ChiMediumDesc, ChiProfileShape, ChiProjection, ChiSettings, ChiShapeDesc,
    ChiTexture, ChiTileGridDesc, ChiVec3, FColor, VERSION,
};
use crate::textures::{self, ChiStreamingTexture};
use crate::{fail, scene};

fn unsupported() {
    fail("this CHI_ function is not implemented by knorke_light2d (see its README)");
}

/// The stub of entries returning nothing, `bool`, an integer, a pointer or an id.
unsafe extern "C" fn stub() -> usize {
    unsupported();
    0
}

macro_rules! struct_stubs {
    ($($name:ident -> $ty:ty;)*) => {$(
        unsafe extern "C" fn $name() -> $ty {
            unsupported();
            <$ty>::default()
        }
    )*};
}

struct_stubs! {
    stub_texture -> ChiTexture;
    stub_material -> ChiMaterial;
    stub_fcolor -> FColor;
    stub_medium -> ChiMediumDesc;
    stub_crt -> ChiCrtSettings;
}

type Stub = unsafe extern "C" fn() -> usize;
type StubTexture = unsafe extern "C" fn() -> ChiTexture;

macro_rules! table {
    ($($name:ident: $ty:ty = $value:expr,)*) => {
        /// `CHI_Api`, field for field (names as in `Chiaro.h`).
        #[repr(C)]
        #[allow(non_snake_case, missing_docs)]
        pub struct ChiApi {
            /// `CHI_VERSION` of the library: 0.5.3.
            pub version: c_int,
            $(pub $name: $ty,)*
        }

        static API: ChiApi = ChiApi {
            version: VERSION,
            $($name: $value,)*
        };

        /// Entries after `version`.
        #[cfg(test)]
        const ENTRIES: usize = [$(stringify!($name)),*].len();
    };
}

table! {
    GetVersion: extern "C" fn() -> c_int = CHI_GetVersion,
    RGB: unsafe extern "C" fn(u32) -> ChiColor = rgb,
    Kelvin: unsafe extern "C" fn(f32, f32) -> ChiColor = kelvin,
    FromRenderer: unsafe extern "C" fn(*mut SDL_Texture) -> ChiTexture = textures::from_renderer,
    FromGPU: unsafe extern "C" fn(*mut SDL_GPUTexture, SDL_GPUTextureFormat, u32, u32) -> ChiTexture = textures::from_gpu,
    FromSwapchain: StubTexture = stub_texture,
    CreateContext: unsafe extern "C" fn(*mut SDL_GPUDevice, c_int) -> *mut ChiContext = context::create_context,
    DestroyContext: unsafe extern "C" fn(*mut ChiContext) = context::destroy_context,
    GetDefaultSettings: unsafe extern "C" fn(*mut ChiSettings) = context::get_default_settings,
    GetSettings: unsafe extern "C" fn(*const ChiContext, *mut ChiSettings) -> bool = context::get_settings,
    SetSettings: unsafe extern "C" fn(*mut ChiContext, *const ChiSettings) -> bool = context::set_settings,
    SetAmbient: Stub = stub,
    SetExposure: Stub = stub,
    SetQuality: Stub = stub,
    SetTonemap: Stub = stub,
    SetBloom: Stub = stub,
    SetHeightStep: Stub = stub,
    SetWetness: Stub = stub,
    SetDebugChecks: Stub = stub,
    SetSpecularScale: Stub = stub,
    SetGlowScale: Stub = stub,
    SetScaling: Stub = stub,
    SetLightResolution: Stub = stub,
    Render: unsafe extern "C" fn(*mut ChiContext, *mut SDL_GPUCommandBuffer, *const ChiFrame) -> bool = context::render,
    RenderToWindow: Stub = stub,
    GetFrameStats: unsafe extern "C" fn(*const ChiContext, *mut ChiFrameStats) -> bool = context::get_frame_stats,
    InitShapeDesc: unsafe extern "C" fn(*mut ChiShapeDesc, u32) = scene::init_shape_desc,
    InitTileGridDesc: unsafe extern "C" fn(*mut ChiTileGridDesc) = scene::init_tile_grid_desc,
    BoxShape: unsafe extern "C" fn(*mut ChiShapeDesc, f32, f32, f32, f32, f32) -> *mut ChiShapeDesc = scene::box_shape,
    CircleShape: unsafe extern "C" fn(*mut ChiShapeDesc, f32, f32, f32, f32) -> *mut ChiShapeDesc = scene::circle_shape,
    PoleShape: Stub = stub,
    PolygonShape: Stub = stub,
    InitLightDesc: unsafe extern "C" fn(*mut ChiLightDesc, u32) = scene::init_light_desc,
    PointLight: unsafe extern "C" fn(*mut ChiLightDesc, f32, f32, f32, ChiColor, f32) -> *mut ChiLightDesc = scene::point_light,
    SpotLight: unsafe extern "C" fn(*mut ChiLightDesc, f32, f32, f32, ChiVec3, f32, f32, ChiColor, f32) -> *mut ChiLightDesc = scene::spot_light,
    LineLight: unsafe extern "C" fn(*mut ChiLightDesc, ChiVec3, ChiVec3, f32, ChiColor, f32) -> *mut ChiLightDesc = scene::line_light,
    RectLight: unsafe extern "C" fn(*mut ChiLightDesc, ChiVec3, ChiVec3, ChiVec3, f32, f32, ChiColor, f32) -> *mut ChiLightDesc = scene::rect_light,
    SunLight: unsafe extern "C" fn(*mut ChiLightDesc, f32, f32, ChiColor, f32) -> *mut ChiLightDesc = scene::sun_light,
    MoonLight: unsafe extern "C" fn(*mut ChiLightDesc, f32, f32, f32) -> *mut ChiLightDesc = scene::moon_light,
    CreateLight: unsafe extern "C" fn(*mut ChiContext, *const ChiLightDesc) -> ChiId = scene::create_light,
    SetLight: unsafe extern "C" fn(*mut ChiContext, ChiId, *const ChiLightDesc) -> bool = scene::set_light,
    GetLight: Stub = stub,
    MoveLight: Stub = stub,
    DestroyLight: unsafe extern "C" fn(*mut ChiContext, ChiId) -> bool = scene::destroy_light,
    InitProfileShape: unsafe extern "C" fn(*mut ChiProfileShape, u32) = scene::init_profile_shape,
    CreateProfile: unsafe extern "C" fn(*mut ChiContext, *const ChiProfileShape) -> ChiId = scene::create_profile,
    CreateProfileFromIES: Stub = stub,
    CreateProfileFromEULUMDAT: Stub = stub,
    DestroyProfile: Stub = stub,
    SampleProfile: Stub = stub,
    InitAnimationDesc: unsafe extern "C" fn(*mut ChiAnimationDesc, u32) = scene::init_animation_desc,
    CreateAnimation: unsafe extern "C" fn(*mut ChiContext, *const ChiAnimationDesc) -> ChiId = scene::create_animation,
    SetAnimation: Stub = stub,
    GetAnimation: Stub = stub,
    DestroyAnimation: Stub = stub,
    SampleLightAnimation: Stub = stub,
    OrthoProjection: unsafe extern "C" fn(f32, f32, f32, u32, u32) -> ChiProjection = ortho_projection,
    IsoProjection: unsafe extern "C" fn(f32, f32, f32, f32, u32, u32) -> ChiProjection = iso_projection,
    CreateStreamingTexture: unsafe extern "C" fn(*mut ChiContext, u32, u32) -> *mut ChiStreamingTexture = textures::create_streaming_texture,
    UploadStreamingTexture: unsafe extern "C" fn(*mut ChiStreamingTexture, *mut SDL_GPUCommandBuffer, *const c_void, c_int) -> bool = textures::upload_streaming_texture,
    FromStream: unsafe extern "C" fn(*const ChiStreamingTexture) -> ChiTexture = textures::from_stream,
    DestroyStreamingTexture: unsafe extern "C" fn(*mut ChiStreamingTexture) = textures::destroy_streaming_texture,
    CreateRendererLayers: Stub = stub,
    CreateGPULayers: Stub = stub,
    DestroyLayers: Stub = stub,
    ResizeLayers: Stub = stub,
    BeginLayers: Stub = stub,
    EndLayers: Stub = stub,
    SetLayerTarget: Stub = stub,
    GetLayerRendererTexture: Stub = stub,
    GetLayerTexture: StubTexture = stub_texture,
    GetLayerColorTargets: Stub = stub,
    CreateShape: unsafe extern "C" fn(*mut ChiContext, *const ChiShapeDesc) -> ChiId = scene::create_shape,
    CreateTileGrid: unsafe extern "C" fn(*mut ChiContext, *const ChiTileGridDesc) -> ChiId = scene::create_tile_grid,
    SetShape: unsafe extern "C" fn(*mut ChiContext, ChiId, *const ChiShapeDesc) -> bool = scene::set_shape,
    SetTileGrid: unsafe extern "C" fn(*mut ChiContext, ChiId, *const ChiTileGridDesc) -> bool = scene::set_tile_grid,
    SetTileCells: Stub = stub,
    MoveObstacle: Stub = stub,
    DestroyObstacle: unsafe extern "C" fn(*mut ChiContext, ChiId) -> bool = scene::destroy_obstacle,
    CreateLights: Stub = stub,
    SetLights: Stub = stub,
    MoveLights: Stub = stub,
    DestroyLights: Stub = stub,
    SetFrameLights: unsafe extern "C" fn(*mut ChiContext, *const ChiLightDesc, u32) -> bool = scene::set_frame_lights,
    CreateShapes: Stub = stub,
    SetShapes: Stub = stub,
    CreateTileGrids: Stub = stub,
    SetTileGrids: Stub = stub,
    MoveObstacles: Stub = stub,
    DestroyObstacles: Stub = stub,
    EncodeNormal: unsafe extern "C" fn(*const f32, *mut u8) = scene::encode_normal,
    DecodeNormal: unsafe extern "C" fn(u8, u8, *mut f32) = scene::decode_normal,
    GetMaterialPreset: unsafe extern "C" fn() -> ChiMaterial = stub_material,
    MaterialPixel: Stub = stub,
    SurfacePixel: Stub = stub,
    MaterialColor: unsafe extern "C" fn() -> FColor = stub_fcolor,
    SurfaceColor: unsafe extern "C" fn() -> FColor = stub_fcolor,
    InitNormalMapOptions: Stub = stub,
    ConvertNormalMap: Stub = stub,
    InitSpriteDesc: Stub = stub,
    CreateSprite: Stub = stub,
    DestroySprite: Stub = stub,
    DrawSprite: Stub = stub,
    DrawSprites: Stub = stub,
    GetSpriteTexture: StubTexture = stub_texture,
    SetLayerProjection: Stub = stub,
    DrawSurfaceBox: Stub = stub,
    DrawSurfaceBoxes: Stub = stub,
    DrawSurfaceWall: Stub = stub,
    DrawSurfaceFloor: Stub = stub,
    DrawSurfaceQuad: Stub = stub,
    BuildSurfaceGeometry: Stub = stub,
    EncodeSurfaceSprite: Stub = stub,
    SetHaze: Stub = stub,
    Medium: unsafe extern "C" fn() -> ChiMediumDesc = stub_medium,
    SetMedium: Stub = stub,
    GetMedium: Stub = stub,
    EncodeMediumPixel: Stub = stub,
    MediumBlendMode: Stub = stub,
    DrawMedium: Stub = stub,
    DrawMediums: Stub = stub,
    SetSaturation: unsafe extern "C" fn(*mut ChiContext, f32) -> bool = CHI_SetSaturation,
    SetContrast: Stub = stub,
    SetTint: Stub = stub,
    SetVignette: Stub = stub,
    MediumCloud: Stub = stub,
    SetOutputFlags: Stub = stub,
    InitMaskShape: Stub = stub,
    CreateMask: Stub = stub,
    CreateMaskFromPixels: Stub = stub,
    DestroyMask: Stub = stub,
    SampleMask: Stub = stub,
    InitAmbientZoneDesc: Stub = stub,
    AmbientBox: Stub = stub,
    AmbientCircle: Stub = stub,
    AmbientPolygon: Stub = stub,
    CreateAmbientZone: Stub = stub,
    SetAmbientZone: Stub = stub,
    DestroyAmbientZone: Stub = stub,
    CreateAmbientZones: Stub = stub,
    SetAmbientZones: Stub = stub,
    DestroyAmbientZones: Stub = stub,
    SampleAmbient: Stub = stub,
    InitPatternDesc: Stub = stub,
    CreatePatterns: Stub = stub,
    DestroyPatterns: Stub = stub,
    SamplePattern: Stub = stub,
    SetObstaclePattern: Stub = stub,
    SetObstaclePatterns: Stub = stub,
    SetTilePatternTable: Stub = stub,
    SetTilePatternCells: Stub = stub,
    InitCrtSettings: Stub = stub,
    Crt: unsafe extern "C" fn() -> ChiCrtSettings = stub_crt,
    SetCrt: Stub = stub,
    GetCrt: Stub = stub,
    SetCrtCurvature: Stub = stub,
    InitShockwaveDesc: Stub = stub,
    ExplosionShockwave: Stub = stub,
    Shockwave: Stub = stub,
    SetFrameShockwaves: Stub = stub,
    SetTileCellLevels: Stub = stub,
}

/// `CHI_GetApi`: the table, or NULL (with the SDL error) for a header of another version.
#[unsafe(no_mangle)]
pub extern "C" fn CHI_GetApi(header_version: c_int) -> *const ChiApi {
    if check_version(header_version) {
        &API
    } else {
        core::ptr::null()
    }
}

/// `CHI_GetVersion`: 0.5.3.
#[unsafe(no_mangle)]
pub extern "C" fn CHI_GetVersion() -> c_int {
    VERSION
}

/// `CHI_SetSaturation`, exported by name: Syndicate looks it up to enable its colour grading.
///
/// # Safety
/// `context` is NULL or a live context (contract point 1 of the crate docs).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CHI_SetSaturation(context: *mut ChiContext, saturation: f32) -> bool {
    // SAFETY: the caller's contract.
    unsafe { context::set_saturation(context, saturation) }
}

unsafe extern "C" fn rgb(srgb: u32) -> ChiColor {
    let c = Srgba8::from_rgb_u32(srgb).to_linear();
    ChiColor {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

unsafe extern "C" fn kelvin(kelvin: f32, scale: f32) -> ChiColor {
    let c = knorke_post::color::kelvin(kelvin, scale);
    ChiColor {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

fn chi_projection(p: Projection) -> ChiProjection {
    let a = |v: Vec2| [v.x, v.y];
    ChiProjection {
        origin: a(p.origin.raw()),
        x_axis: a(p.x_axis),
        y_axis: a(p.y_axis),
        z_axis: a(p.z_axis),
    }
}

unsafe extern "C" fn ortho_projection(x: f32, y: f32, zoom: f32, w: u32, h: u32) -> ChiProjection {
    chi_projection(Projection::ortho(At::new(Vec2::new(x, y)), zoom, w, h))
}

unsafe extern "C" fn iso_projection(
    x: f32,
    y: f32,
    zoom: f32,
    height_scale: f32,
    w: u32,
    h: u32,
) -> ChiProjection {
    chi_projection(Projection::iso(
        At::new(Vec2::new(x, y)),
        zoom,
        height_scale,
        w,
        h,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_chiaros_size() {
        // 0.5.3: `int version` and 161 function pointers.
        assert_eq!(ENTRIES, 161);
        let pointer = size_of::<usize>();
        assert_eq!(size_of::<ChiApi>(), pointer + 161 * pointer);
    }

    #[test]
    fn get_api_checks_the_version() {
        assert!(!CHI_GetApi(VERSION).is_null());
        assert!(!CHI_GetApi(5001).is_null());
        assert!(CHI_GetApi(5004).is_null());
        assert!(CHI_GetApi(5000).is_null());
        assert!(CHI_GetApi(6003).is_null());
    }
}
