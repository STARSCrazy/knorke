//! What the GPU tests share: a small scene rendered through the C table (as Syndicate calls
//! it) and the same scene rendered with knorke-integration directly.
#![allow(dead_code)]

use core::ptr::null_mut;

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER,
};
use knorke_gpu::test_support::{read_texture, sampled_rgba8, texture};
use knorke_gpu::{CommandBuffer, Device, Gpu, LiveCounter, Texture};
use knorke_light2d::ChiContext;
use knorke_light2d::ffi::{
    ChiColor, ChiFrame, ChiFrameStats, ChiSceneBuffers, ChiSettings, ChiTexture, VERSION,
};
use knorke_light2d::{CHI_GetApi, ChiApi};

/// Scene size.
pub const W: u32 = 96;
/// Scene size.
pub const H: u32 = 64;

/// The table, as `CHI_LoadLibrary` would hand it out.
pub fn api() -> &'static ChiApi {
    // SAFETY: CHI_GetApi returns NULL or a pointer to the static table.
    unsafe { CHI_GetApi(VERSION).as_ref() }.expect("CHI_GetApi")
}

/// The scene colour: a mid grey with a darker stripe, so light and shadow both show.
pub fn scene_pixels() -> Vec<u8> {
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    for _y in 0..H {
        for x in 0..W {
            let v = if (40..44).contains(&x) { 60 } else { 160 };
            px.extend_from_slice(&[v, v, v, 255]);
        }
    }
    px
}

/// A render target of the scene's size.
pub fn target<'d>(gpu: Gpu<'d>) -> Texture<'d> {
    sized_target(gpu, (W, H))
}

/// A render target of `size`.
pub fn sized_target<'d>(gpu: Gpu<'d>, size: (u32, u32)) -> Texture<'d> {
    texture(
        gpu,
        size,
        SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET | SDL_GPU_TEXTUREUSAGE_SAMPLER,
        None,
    )
}

/// `t` as a `CHI_Texture` through `FromGPU`.
pub fn chi_texture(api: &ChiApi, t: &Texture<'_>) -> ChiTexture {
    let r = t.texture_ref();
    // SAFETY: plain values.
    unsafe { (api.FromGPU)(r.as_ptr(), r.format(), r.width(), r.height()) }
}

/// The SDL error text.
pub fn sdl_error() -> String {
    // SAFETY: SDL_GetError returns a NUL-terminated string.
    unsafe { core::ffi::CStr::from_ptr(knorke_gpu::sys::error::SDL_GetError()) }
        .to_string_lossy()
        .into_owned()
}

/// Settings for the tests: defaults with a dim ambient, so the lights show.
pub fn settings(api: &ChiApi, ctx: *mut ChiContext) -> ChiSettings {
    let mut s = ChiSettings::default();
    // SAFETY: a live context, writable struct.
    assert!(unsafe { (api.GetSettings)(ctx, &mut s) }, "{}", sdl_error());
    s.ambient = ChiColor {
        r: 0.05,
        g: 0.05,
        b: 0.05,
    };
    s
}

/// A context on `device`; `scene` sets lights and obstacles, `frame` changes the frame (e.g.
/// streaming textures uploaded on `cmd`). Renders once into a fresh target and returns its
/// bytes and the frame statistics.
pub fn render_c(
    device: &Device,
    scene: impl FnOnce(&ChiApi, *mut ChiContext),
    frame: impl FnOnce(&ChiApi, *mut ChiContext, &mut CommandBuffer<'_>, &mut ChiFrame),
) -> (Vec<u8>, ChiFrameStats) {
    render_sized(device, (W, H), scene, frame)
}

/// [`render_c`] on a scene of `size` (the stripe pattern repeats every `W` pixels).
pub fn render_sized(
    device: &Device,
    size: (u32, u32),
    scene: impl FnOnce(&ChiApi, *mut ChiContext),
    frame: impl FnOnce(&ChiApi, *mut ChiContext, &mut CommandBuffer<'_>, &mut ChiFrame),
) -> (Vec<u8>, ChiFrameStats) {
    render_with(api(), device, size, scene, frame)
}

/// [`render_sized`] through another library's table (`chiaro_api`).
pub fn render_with(
    api: &ChiApi,
    device: &Device,
    (w, h): (u32, u32),
    scene: impl FnOnce(&ChiApi, *mut ChiContext),
    frame: impl FnOnce(&ChiApi, *mut ChiContext, &mut CommandBuffer<'_>, &mut ChiFrame),
) -> (Vec<u8>, ChiFrameStats) {
    let live = LiveCounter::default();
    let gpu = Gpu::new(device, &live);
    // SAFETY: a live device that outlives the context.
    let ctx = unsafe { (api.CreateContext)(device.as_ptr(), VERSION) };
    assert!(!ctx.is_null(), "CreateContext: {}", sdl_error());
    let s = settings(api, ctx);
    // SAFETY: live context, initialised settings.
    assert!(unsafe { (api.SetSettings)(ctx, &s) }, "{}", sdl_error());
    scene(api, ctx);
    let pattern = scene_pixels();
    let pixels: Vec<u8> = (0..h)
        .flat_map(|_| (0..w).flat_map(|x| pattern[(x % W * 4) as usize..][..4].to_vec()))
        .collect();
    let scene_tex = sampled_rgba8(gpu, w, h, &pixels);
    let out = sized_target(gpu, (w, h));
    let mut f = ChiFrame {
        scene: chi_texture(api, &scene_tex),
        target: chi_texture(api, &out),
        layers: null_mut(),
        buffers: ChiSceneBuffers::default(),
        projection: core::ptr::null(),
        time: 0.0,
        skip_layers: 0,
    };
    let mut cmd = CommandBuffer::acquire(device).expect("acquire");
    frame(api, ctx, &mut cmd, &mut f);
    // SAFETY: live context and command buffer, initialised frame.
    let ok = unsafe { (api.Render)(ctx, cmd.as_ptr(), &f) };
    assert!(ok, "Render: {}", sdl_error());
    cmd.submit_and_wait().expect("submit");
    let mut stats = ChiFrameStats::default();
    // SAFETY: live context, writable struct.
    assert!(unsafe { (api.GetFrameStats)(ctx, &mut stats) });
    let bytes = read_texture(gpu, out.texture_ref());
    // SAFETY: from CreateContext, destroyed once.
    unsafe { (api.DestroyContext)(ctx) };
    (bytes, stats)
}

/// The table of the Chiaro.dll at `KNORKE_CHIARO_DLL` (0.5.3, the same `CHI_Api`), or `None`
/// without the variable. Only with a shared SDL (`sdl-build-shared`): Chiaro.dll imports
/// SDL3.dll and must share the device with the test. The library stays loaded.
pub fn chiaro_api() -> Option<&'static ChiApi> {
    let path = std::env::var("KNORKE_CHIARO_DLL").ok()?;
    let path = std::ffi::CString::new(path).expect("path");
    type GetApi = unsafe extern "C" fn(i32) -> *const ChiApi;
    // SAFETY: NUL-terminated strings; the symbol is CHI_GetApi of chiaro 0.5.3 with that
    // signature; the table is static in the library, which is never unloaded.
    unsafe {
        let lib = knorke_gpu::sys::loadso::SDL_LoadObject(path.as_ptr());
        assert!(!lib.is_null(), "SDL_LoadObject: {}", sdl_error());
        let f = knorke_gpu::sys::loadso::SDL_LoadFunction(lib, c"CHI_GetApi".as_ptr());
        let get = core::mem::transmute::<unsafe extern "C" fn(), GetApi>(f.expect("CHI_GetApi"));
        let api = get(VERSION).as_ref();
        assert!(
            api.is_some(),
            "Chiaro CHI_GetApi({VERSION}): {}",
            sdl_error()
        );
        api
    }
}

/// Byte offset of pixel `(x, y)` in RGBA8 bytes.
pub fn pixel(x: u32, y: u32) -> usize {
    ((y * W + x) * 4) as usize
}

/// The red channel of pixel `(x, y)`.
pub fn red(bytes: &[u8], x: u32, y: u32) -> u8 {
    bytes[pixel(x, y)]
}
