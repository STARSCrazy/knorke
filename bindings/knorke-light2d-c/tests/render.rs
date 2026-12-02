//! GPU tests on any backend (`SDL_GPU_DRIVER` picks one): scenes through the C table, compared with the same scene rendered by
//! knorke-integration directly (the binding must add nothing) and with committed goldens.
//! Skipped without a GPU unless `KNORKE_REQUIRE_GPU=1`.
#![cfg(feature = "sdl")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use knorke_gpu::test_support::{any_device, expect_parity, read_texture, sampled_rgba8};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter, device_formats, preferred_format};
use knorke_integration::light2d::{Light2dFrame, Light2dRenderer, Light2dSettings};
use knorke_light2d::ffi::{ChiColor, ChiLightDesc};
use knorke_math::{At, LinearRgba, Projection, Vec2};
use light2d::scene::light::{LightDesc, LightType};
use light2d::stages::pass_plan::SceneStores;
use light2d::{AnimationStore, LightStore, MaskStore, ObstacleStore, StoreResources};
use support::{H, W, api, red, render_c, scene_pixels, sdl_error, target};

const WARM: ChiColor = ChiColor {
    r: 1.0,
    g: 0.8,
    b: 0.6,
};

fn point(x: f32, y: f32) -> ChiLightDesc {
    let mut d = ChiLightDesc::default();
    // SAFETY: a writable desc.
    unsafe { (api().PointLight)(&mut d, x, y, 40.0, WARM, 3.0) };
    d
}

/// The point light of stage 1 through the table equals knorke-integration's picture of the
/// same scene byte for byte, and is brighter at the lamp than at the edge.
#[test]
fn point_light_through_the_table_equals_the_direct_path() {
    let Some(device) = any_device() else {
        return;
    };
    let (c_bytes, stats) = render_c(
        &device,
        |api, ctx| {
            // SAFETY: live context, initialised desc.
            let id = unsafe { (api.CreateLight)(ctx, &point(48.0, 32.0)) };
            assert_ne!(id.id, 0, "CreateLight: {}", sdl_error());
        },
        |_, _, _, _| {},
    );
    assert_eq!(stats.lights_drawn, 1);
    assert!(red(&c_bytes, 48, 32) > red(&c_bytes, 2, 2) + 50);

    // The same frame with knorke-integration: the default settings with the dim ambient, the
    // light of CHI_PointLight (height auto).
    let live = LiveCounter::default();
    let gpu = Gpu::new(&device, &live);
    // The device's own format: SPIR-V on Vulkan, DXIL on D3D12.
    let format = preferred_format(device_formats(gpu)).unwrap();
    let packs = knorke_light2d::shaders::packs(format).unwrap();
    let mut renderer = Light2dRenderer::new(gpu, packs).unwrap();
    let mut settings = Light2dSettings::default();
    settings.light.ambient = LinearRgba::rgb(0.05, 0.05, 0.05);
    let (mut lights, obstacles) = (LightStore::new(), ObstacleStore::new());
    let (animations, masks) = (AnimationStore::new(), MaskStore::new());
    let mut d = LightDesc::new(LightType::Point);
    d.position = At::new(Vec2::new(48.0, 32.0));
    d.radius = 40.0;
    d.color = LinearRgba::rgb(WARM.r, WARM.g, WARM.b);
    d.intensity = 3.0;
    lights
        .create(&d, &StoreResources::new(&animations, &masks))
        .unwrap();
    let scene = sampled_rgba8(gpu, W, H, &scene_pixels());
    let out = target(gpu);
    let projection = Projection::default();
    let frame = Light2dFrame::new(scene.texture_ref(), out.texture_ref(), &projection);
    let stores = SceneStores::new(&lights, &obstacles);
    let mut cmd = CommandBuffer::acquire(&device).unwrap();
    let prepared = renderer.prepare(&frame, &stores, &settings).unwrap();
    renderer
        .record(&mut cmd, &frame, &settings, prepared)
        .unwrap();
    cmd.submit_and_wait().unwrap();
    let direct = read_texture(gpu, out.texture_ref());
    assert!(
        c_bytes == direct,
        "the table's picture differs from the direct path"
    );

    golden("point_light", &c_bytes);
}

/// Compares `bytes` with `tests/golden/<name>.rgba` (raw RGBA8, W x H) on a reference GPU;
/// `KNORKE_BLESS=1` writes it.
fn golden(name: &str, bytes: &[u8]) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(format!("{name}.rgba"));
    if std::env::var("KNORKE_BLESS").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        return;
    }
    let want = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (n, max) = knorke_gpu::test_support::byte_diff(bytes, &want);
    expect_parity(
        name,
        n == 0,
        format_args!("{n} bytes differ, largest by {max}"),
    );
}
