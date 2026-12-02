//! The entries Syndicate uses, through the C table on any backend: light kinds, frame lights,
//! obstacles, profiles, animations, streaming and renderer textures, settings, stubs and NULL
//! handling. Pictures are compared with one another (with/without an obstacle, persistent vs.
//! frame light, sampled vs. streamed scene); the bit-exact tie to knorke-integration is in
//! `render.rs`. Skipped without a GPU unless `KNORKE_REQUIRE_GPU=1`.
#![cfg(feature = "sdl")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use core::ptr::{null, null_mut};

use knorke_gpu::sys::pixels::SDL_PIXELFORMAT_ABGR8888;
use knorke_gpu::sys::rect::SDL_FRect;
use knorke_gpu::sys::render::{
    SDL_CreateGPURenderer, SDL_CreateTexture, SDL_DestroyRenderer, SDL_RenderClear,
    SDL_RenderFillRect, SDL_SetRenderDrawColor, SDL_SetRenderTarget, SDL_TEXTUREACCESS_TARGET,
};
use knorke_gpu::test_support::any_device;
use knorke_light2d::ChiContext;
use knorke_light2d::ffi::{
    ChiAnimationDesc, ChiColor, ChiId, ChiLightDesc, ChiProfileShape, ChiSettings, ChiShapeDesc,
    ChiTileGridDesc, ChiVec3, VERSION,
};
use knorke_light2d::{ChiApi, ffi::ChiFrameStats};
use support::{H, W, api, red, render_c, scene_pixels, sdl_error};

const WHITE: ChiColor = ChiColor {
    r: 1.0,
    g: 1.0,
    b: 1.0,
};

fn point(x: f32, y: f32, radius: f32) -> ChiLightDesc {
    let mut d = ChiLightDesc::default();
    // SAFETY: a writable desc.
    unsafe { (api().PointLight)(&mut d, x, y, radius, WHITE, 3.0) };
    d
}

fn create_light(api: &ChiApi, ctx: *mut ChiContext, d: &ChiLightDesc) -> ChiId {
    // SAFETY: live context, initialised desc.
    let id = unsafe { (api.CreateLight)(ctx, d) };
    assert_ne!(id.id, 0, "CreateLight: {}", sdl_error());
    id
}

/// A scene with one light at the left and `obstacles` added by the closure.
fn lit(obstacles: impl FnOnce(&ChiApi, *mut ChiContext)) -> (Vec<u8>, ChiFrameStats) {
    let device = any_device().expect("checked by the caller");
    render_c(
        &device,
        |api, ctx| {
            create_light(api, ctx, &point(16.0, 32.0, 90.0));
            obstacles(api, ctx);
        },
        |_, _, _, _| {},
    )
}

fn gpu() -> bool {
    any_device().is_some()
}

#[test]
fn a_box_and_a_tile_grid_cast_shadows() {
    if !gpu() {
        return;
    }
    let (open, _) = lit(|_, _| {});
    let (boxed, stats) = lit(|api, ctx| {
        // SAFETY: all-zero is a valid desc (NULL vertices); BoxShape fills it.
        let mut s: ChiShapeDesc = unsafe { core::mem::zeroed() };
        // SAFETY: a writable desc; live context.
        unsafe {
            (api.BoxShape)(&mut s, 30.0, 32.0, 4.0, 20.0, 40.0);
            let id = (api.CreateShape)(ctx, &s);
            assert_ne!(id.id, 0, "CreateShape: {}", sdl_error());
            // Moving it away and back exercises SetShape.
            (api.BoxShape)(&mut s, 30.0, 32.0, 4.0, 20.0, 40.0);
            assert!((api.SetShape)(ctx, id, &s), "{}", sdl_error());
        }
    });
    assert!(stats.shadow_lights >= 1);
    // Behind the box (seen from the lamp) it is darker than without it; in front it is not.
    assert!(red(&boxed, 70, 32) + 20 < red(&open, 70, 32));
    assert_eq!(red(&boxed, 10, 32), red(&open, 10, 32));

    let solid = [1u8; 4 * 4];
    let (grid, _) = lit(|api, ctx| {
        // SAFETY: all-zero is a valid desc (NULL channels); InitTileGridDesc fills it.
        let mut g: ChiTileGridDesc = unsafe { core::mem::zeroed() };
        // SAFETY: a writable desc; `solid` outlives the calls; live context.
        unsafe {
            (api.InitTileGridDesc)(&mut g);
            g.x = 28.0;
            g.y = 26.0;
            g.columns = 4;
            g.rows = 4;
            g.cell_size = [3.0, 3.0];
            g.height = 40.0;
            g.solid = solid.as_ptr();
            let id = (api.CreateTileGrid)(ctx, &g);
            assert_ne!(id.id, 0, "CreateTileGrid: {}", sdl_error());
            assert!((api.SetTileGrid)(ctx, id, &g), "{}", sdl_error());
        }
    });
    assert!(red(&grid, 70, 32) + 20 < red(&open, 70, 32));
}

#[test]
fn a_frame_light_draws_like_a_persistent_one_for_one_frame() {
    let Some(device) = any_device() else {
        return;
    };
    let light = point(48.0, 32.0, 40.0);
    let (persistent, _) = render_c(
        &device,
        |api, ctx| {
            create_light(api, ctx, &light);
        },
        |_, _, _, _| {},
    );
    let (framed, stats) = render_c(
        &device,
        |api, ctx| {
            // SAFETY: live context, one initialised desc.
            assert!(
                // SAFETY: live context, one initialised desc.
                unsafe { (api.SetFrameLights)(ctx, &light, 1) },
                "{}",
                sdl_error()
            );
        },
        |_, _, _, _| {},
    );
    assert_eq!(stats.lights_drawn, 1);
    assert!(framed == persistent);
}

#[test]
fn every_light_kind_syndicate_uses_renders() {
    let Some(device) = any_device() else {
        return;
    };
    let (dark, _) = render_c(&device, |_, _| {}, |_, _, _, _| {});
    let v = |x, y, z| ChiVec3 { x, y, z };
    let (all, stats) = render_c(
        &device,
        |api, ctx| {
            let mut d = ChiLightDesc::default();
            // SAFETY: writable descs, live context.
            unsafe {
                (api.LineLight)(
                    &mut d,
                    v(10.0, 10.0, 8.0),
                    v(80.0, 10.0, 8.0),
                    20.0,
                    WHITE,
                    1.0,
                );
                create_light(api, ctx, &d);
                // A window facing the line light (-y), 20 long, 8 across.
                (api.RectLight)(
                    &mut d,
                    v(48.0, 50.0, 8.0),
                    v(0.0, -1.0, 0.0),
                    v(10.0, 0.0, 0.0),
                    4.0,
                    30.0,
                    WHITE,
                    1.0,
                );
                create_light(api, ctx, &d);
                (api.SunLight)(&mut d, 45.0, 40.0, WHITE, 0.5);
                create_light(api, ctx, &d);
                (api.MoonLight)(&mut d, 200.0, 30.0, 0.3);
                let moon = create_light(api, ctx, &d);
                // SetLight on a live id, then DestroyLight via the table.
                (api.MoonLight)(&mut d, 210.0, 30.0, 0.3);
                assert!((api.SetLight)(ctx, moon, &d), "{}", sdl_error());
                assert!((api.DestroyLight)(ctx, moon), "{}", sdl_error());
                assert!(!(api.SetLight)(ctx, moon, &d), "a destroyed id is refused");
            }
        },
        |_, _, _, _| {},
    );
    // Suns and moons are not counted (as in Chiaro).
    assert_eq!(stats.lights_drawn, 2);
    assert!(red(&all, 48, 10) > red(&dark, 48, 10) + 20);
}

#[test]
fn profiles_and_animations_attach_to_lights() {
    let Some(device) = any_device() else {
        return;
    };
    let (plain, _) = render_c(
        &device,
        |api, ctx| {
            create_light(api, ctx, &point(48.0, 32.0, 40.0));
        },
        |_, _, _, _| {},
    );
    let (shaped, stats) = render_c(
        &device,
        |api, ctx| {
            let mut shape = ChiProfileShape::default();
            let mut anim = ChiAnimationDesc::default();
            // SAFETY: writable descs, live context.
            unsafe {
                (api.InitProfileShape)(&mut shape, 1);
                let profile = (api.CreateProfile)(ctx, &shape);
                assert_ne!(profile.id, 0, "CreateProfile: {}", sdl_error());
                (api.InitAnimationDesc)(&mut anim, 0);
                anim.period = 1.0;
                anim.minimum = 0.2;
                let animation = (api.CreateAnimation)(ctx, &anim);
                assert_ne!(animation.id, 0, "CreateAnimation: {}", sdl_error());
                let mut d = point(48.0, 32.0, 40.0);
                d.profile = profile;
                d.animation = animation;
                create_light(api, ctx, &d);
            }
        },
        |_, _, _, f| f.time = 0.25,
    );
    assert_eq!(stats.lights_drawn, 1);
    assert!(shaped != plain, "profile and animation change the picture");
}

#[test]
fn a_streamed_and_a_renderer_scene_equal_the_sampled_one() {
    let Some(device) = any_device() else {
        return;
    };
    let light = |api: &ChiApi, ctx| {
        create_light(api, ctx, &point(48.0, 32.0, 40.0));
    };
    let (sampled, _) = render_c(&device, light, |_, _, _, _| {});

    let mut stream = null_mut();
    let (streamed, _) = render_c(&device, light, |api, ctx, cmd, f| {
        let pixels = scene_pixels();
        // SAFETY: live context and command buffer; `pixels` holds W * H rows of 4 * W bytes.
        unsafe {
            stream = (api.CreateStreamingTexture)(ctx, W, H);
            assert!(!stream.is_null(), "{}", sdl_error());
            let ok = (api.UploadStreamingTexture)(
                stream,
                cmd.as_ptr(),
                pixels.as_ptr().cast(),
                (W * 4) as i32,
            );
            assert!(ok, "{}", sdl_error());
            f.scene = (api.FromStream)(stream);
        }
    });
    assert!(streamed == sampled, "streamed scene");
    // The context is gone: the texture lost its GPU objects and is only freed.
    // SAFETY: from CreateStreamingTexture, destroyed once.
    unsafe { (api().DestroyStreamingTexture)(stream) };

    // SAFETY: a live device; offscreen renderer (no window), destroyed below.
    let renderer = unsafe { SDL_CreateGPURenderer(device.as_ptr(), null_mut()) };
    assert!(
        !renderer.is_null(),
        "SDL_CreateGPURenderer: {}",
        sdl_error()
    );
    // SAFETY: a live renderer; ABGR8888 is R, G, B, A in memory like `scene_pixels`.
    let tex = unsafe {
        let tex = SDL_CreateTexture(
            renderer,
            SDL_PIXELFORMAT_ABGR8888,
            SDL_TEXTUREACCESS_TARGET,
            W as i32,
            H as i32,
        );
        assert!(!tex.is_null(), "{}", sdl_error());
        SDL_SetRenderTarget(renderer, tex);
        SDL_SetRenderDrawColor(renderer, 160, 160, 160, 255);
        SDL_RenderClear(renderer);
        SDL_SetRenderDrawColor(renderer, 60, 60, 60, 255);
        let stripe = SDL_FRect {
            x: 40.0,
            y: 0.0,
            w: 4.0,
            h: H as f32,
        };
        SDL_RenderFillRect(renderer, &stripe);
        SDL_SetRenderTarget(renderer, null_mut());
        tex
    };
    let (from_renderer, _) = render_c(&device, light, |api, _, _, f| {
        // SAFETY: a live renderer texture.
        f.scene = unsafe { (api.FromRenderer)(tex) };
    });
    // SAFETY: created above; destroys its textures too.
    unsafe { SDL_DestroyRenderer(renderer) };
    assert!(from_renderer == sampled, "renderer scene");
}

#[test]
fn settings_round_trip_and_bad_values_are_refused() {
    let Some(device) = any_device() else {
        return;
    };
    let api = api();
    // SAFETY: a live device; the context is destroyed at the end.
    let ctx = unsafe { (api.CreateContext)(device.as_ptr(), VERSION) };
    assert!(!ctx.is_null(), "{}", sdl_error());
    let mut s = ChiSettings::default();
    let mut back = ChiSettings::default();
    // SAFETY: live context, writable/initialised structs.
    unsafe {
        (api.GetDefaultSettings)(&mut s);
        s.quality.preset = 2;
        s.output.saturation = 0.5;
        assert!((api.SetSettings)(ctx, &s), "{}", sdl_error());
        assert!((api.GetSettings)(ctx, &mut back));
        assert_eq!(back.quality.preset, 2);
        assert!((knorke_light2d::CHI_SetSaturation)(ctx, 0.7));
        assert!((api.GetSettings)(ctx, &mut back));
        assert_eq!(back.output.saturation, 0.7);
        s.output.tonemap = 9;
        assert!(!(api.SetSettings)(ctx, &s));
        assert!(
            sdl_error().contains("knorke.light2d_c.settings.enum"),
            "{}",
            sdl_error()
        );
        assert!(!(knorke_light2d::CHI_SetSaturation)(ctx, f32::NAN));
        (api.DestroyContext)(ctx);
    }
}

#[test]
fn null_arguments_and_stubs_fail_softly() {
    let api = api();
    let d = point(1.0, 1.0, 1.0);
    // SAFETY: NULL is part of the contract of each entry; stubs read no arguments.
    unsafe {
        assert_eq!((api.CreateLight)(null_mut(), &d).id, 0);
        assert!(!(api.Render)(null_mut(), null_mut(), null()));
        assert!(!(api.SetFrameLights)(null_mut(), &d, 1));
        assert!((api.CreateContext)(null_mut(), VERSION).is_null());
        (api.DestroyContext)(null_mut());
        (api.PointLight)(null_mut(), 0.0, 0.0, 1.0, WHITE, 1.0);
        let mut stats = ChiFrameStats::default();
        assert!(!(api.GetFrameStats)(null(), &mut stats));
        // A stub of each return kind.
        assert_eq!((api.SetAmbient)(), 0);
        assert!(sdl_error().contains("not implemented"), "{}", sdl_error());
        assert!((api.FromSwapchain)().texture.is_null());
        assert_eq!((api.Crt)().flags, 0);
    }
}

#[test]
fn colours_normals_and_projections() {
    let api = api();
    // SAFETY: plain values and local buffers of the documented sizes.
    unsafe {
        let c = (api.RGB)(0xFF8000);
        assert_eq!((c.r, c.b), (1.0, 0.0));
        assert!(c.g > 0.2 && c.g < 0.25, "sRGB 0x80 is linear ~0.216");
        let k = (api.Kelvin)(6500.0, 1.0);
        assert!(k.r > 0.9 && k.b > 0.9);
        let mut bytes = [0u8; 2];
        (api.EncodeNormal)(null(), bytes.as_mut_ptr());
        let mut n = [0.0f32; 3];
        (api.DecodeNormal)(bytes[0], bytes[1], n.as_mut_ptr());
        assert!(n[2] > 0.99, "NULL encodes straight up: {n:?}");
        let p = (api.OrthoProjection)(10.0, 20.0, 2.0, 320, 240);
        assert!(p.x_axis[0] != 0.0);
        let mut d = ChiLightDesc::default();
        (api.SpotLight)(
            &mut d,
            1.0,
            2.0,
            3.0,
            ChiVec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            30.0,
            50.0,
            WHITE,
            1.0,
        );
        assert_eq!((d.kind, d.outer_angle, d.inner_angle), (1, 30.0, 20.0));
    }
}
