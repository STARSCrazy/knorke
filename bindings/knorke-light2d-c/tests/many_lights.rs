//! Syndicate's m1 matrix (report on DLL v1): one floodlight alone matched Chiaro, all ~130
//! lights together stayed far darker (on D3D12: `d3d12_lights_as_vulkan`). Light only adds up: with every light the ground under a
//! floodlight must be at least as bright as with that floodlight alone. 8 high pool lights and
//! 150 small kerb lights, all with shadows, over a ground of solid cells at z 256, Syndicate's iso
//! projection. Skipped without a GPU unless `KNORKE_REQUIRE_GPU=1`.
#![cfg(feature = "sdl")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use knorke_gpu::test_support::{any_device, on_each_backend, sampled_rgba8};
use knorke_gpu::{Device, Gpu, LiveCounter};
use knorke_light2d::ChiApi;
use knorke_light2d::ffi::{
    ChiColor, ChiLightDesc, ChiProfileShape, ChiProjection, ChiTileGridDesc, ChiVec3, light_flags,
};
use support::{chi_texture, render_with, sdl_error};

const SIZE: (u32, u32) = (960, 720);
const GROUND: f32 = 256.0;
/// World point at the scene centre.
const CENTRE: [f32; 2] = [20352.0, 9600.0];

fn projection() -> ChiProjection {
    let u = 8.0;
    let [x, y] = CENTRE;
    ChiProjection {
        origin: [
            SIZE.0 as f32 / 2.0 - (x - y) / u,
            SIZE.1 as f32 / 2.0 - (x + y) * 0.5 / u + GROUND / u,
        ],
        x_axis: [1.0 / u, 0.5 / u],
        y_axis: [-1.0 / u, 0.5 / u],
        z_axis: [0.0, -1.0 / u],
    }
}

/// Syndicate-like lights: index 0 the floodlight over the centre, 1..8 more floodlights, then
/// the kerb lights.
fn lights(kerb_height: f32) -> Vec<ChiLightDesc> {
    let api = support::api();
    let [cx, cy] = CENTRE;
    let pool = ChiColor {
        r: 0.52,
        g: 0.44,
        b: 0.24,
    };
    let kerb = ChiColor {
        r: 0.22,
        g: 0.23,
        b: 0.27,
    };
    let mut all = Vec::new();
    // SAFETY: writable descs.
    unsafe {
        for i in 0..8 {
            let mut d = ChiLightDesc::default();
            let (dx, dy) = ((i % 4) as f32 * 600.0, (i / 4) as f32 * 600.0);
            (api.PointLight)(&mut d, cx + dx, cy + dy, 1740.0, pool, 2.4);
            d.height = 1144.0;
            all.push(d);
        }
        for i in 0..150 {
            let mut d = ChiLightDesc::default();
            let (gx, gy) = ((i % 15) as f32 - 7.0, (i / 15) as f32 - 4.5);
            (api.PointLight)(
                &mut d,
                cx + gx * 256.0 + 128.0,
                cy + gy * 256.0 + 128.0,
                272.0,
                kerb,
                2.4,
            );
            d.height = kerb_height;
            all.push(d);
        }
    }
    all
}

/// The picture with `lights` as frame lights.
fn render(lights: &[ChiLightDesc], preset: u32) -> Vec<u8> {
    // Any backend: `SDL_GPU_DRIVER=direct3d12` runs the DXIL packs as Syndicate does.
    let device = any_device().expect("checked by the caller");
    render_on(support::api(), &device, lights, preset, &Extra::default())
}

/// What Syndicate's frame has beyond lights and ground, for [`against_chiaro`].
#[derive(Clone, Copy, Default)]
struct Extra {
    /// Every light gets this profile preset, pointing down (`chiaro_sdl.c` `create_profiles`).
    profile: Option<u32>,
    /// Material buffer: (material byte, alpha) in every pixel, flat detail normal.
    material: Option<(u8, u8)>,
    /// Syndicate's material settings: specular scale 0.5, this wetness.
    wetness: f32,
    bloom: bool,
    /// A sun as Syndicate's sky (`set_sky`): persistent, from (200°, 40°), soft.
    sun: bool,
    /// Output exposure in stops, and Syndicate's grading (saturation, contrast, tint, vignette).
    exposure: f32,
    grade: bool,
    /// Haze density (Syndicate: level value / 1e6), as Syndicate's rain fog (`game/haze.c`).
    haze: f32,
    /// Glow buffer of a mid grey everywhere, glow scale 8 (`CHIARO_EMISSIVE_SCALE`).
    glow: bool,
    /// Every other column of the surface buffer faces +x (a wall), not up.
    walls: bool,
}

/// The picture with `lights` as frame lights on `device`, through `api`.
fn render_on(
    api: &ChiApi,
    device: &Device,
    lights: &[ChiLightDesc],
    preset: u32,
    extra: &Extra,
) -> Vec<u8> {
    let live = LiveCounter::default();
    let gpu = Gpu::new(device, &live);
    let (w, h) = SIZE;
    let level = (GROUND / 8.0) as u8;
    let surface_px: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            if extra.walls && i % 2 == 1 {
                [level, 255, 128, 255]
            } else {
                [level, 128, 128, 255]
            }
        })
        .collect();
    let glow = extra
        .glow
        .then(|| sampled_rgba8(gpu, w, h, &vec![40; (w * h * 4) as usize]));
    let surface = sampled_rgba8(gpu, w, h, &surface_px);
    let material = extra.material.map(|(m, a)| {
        let px: Vec<u8> = (0..w * h).flat_map(|_| [128, 128, m, a]).collect();
        sampled_rgba8(gpu, w, h, &px)
    });
    let p = projection();
    let (bytes, stats) = render_with(
        api,
        device,
        SIZE,
        |api, ctx| {
            let mut s = support::settings(api, ctx);
            s.surface_height_step = 8.0;
            s.quality.preset = preset;
            // As Syndicate: CHI_TONEMAP_SOFT with the default knee.
            s.output.tonemap = 1;
            s.ambient = ChiColor {
                r: 0.0,
                g: 0.0,
                b: 0.0,
            };
            s.material.specular_scale = 0.5;
            s.material.wetness = extra.wetness;
            s.bloom.enabled = u32::from(extra.bloom);
            s.glow.scale = 8.0;
            s.output.exposure_ev = extra.exposure;
            if extra.grade {
                s.output.saturation = 0.8;
                s.output.contrast = 1.15;
                s.output.tint = ChiColor {
                    r: 0.95,
                    g: 1.0,
                    b: 1.1,
                };
                s.output.vignette = 0.3;
            }
            if extra.haze > 0.0 {
                s.haze.density = extra.haze;
                s.haze.color = ChiColor {
                    r: 214.0 / 256.0,
                    g: 224.0 / 256.0,
                    b: 240.0 / 256.0,
                };
                s.haze.anisotropy = 0.4;
            }
            if extra.sun {
                let mut d = ChiLightDesc::default();
                // SAFETY: writable desc; live context.
                let id = unsafe {
                    (api.SunLight)(
                        &mut d,
                        200.0,
                        40.0,
                        ChiColor {
                            r: 0.5,
                            g: 0.55,
                            b: 0.7,
                        },
                        0.3,
                    );
                    d.source_size = 2.0;
                    d.haze = 0.0;
                    (api.CreateLight)(ctx, &d)
                };
                assert_ne!(id.id, 0, "{}", sdl_error());
            }
            let mut lights = lights.to_vec();
            if let Some(preset) = extra.profile {
                // SAFETY: all-zero is a valid shape; InitProfileShape fills it. Live context.
                let id = unsafe {
                    let mut shape: ChiProfileShape = core::mem::zeroed();
                    (api.InitProfileShape)(&mut shape, preset);
                    (api.CreateProfile)(ctx, &shape)
                };
                assert_ne!(id.id, 0, "{}", sdl_error());
                for d in &mut lights {
                    d.profile = id;
                    d.direction = ChiVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: -1.0,
                    };
                }
            }
            // The ground as solid cells two levels of 128 high, as Syndicate's map.
            let solid = vec![(GROUND / 128.0) as u8; 96 * 96];
            // SAFETY: all-zero is a valid desc (NULL channels); InitTileGridDesc fills it. Live
            // context; `solid` outlives the call.
            unsafe {
                assert!((api.SetSettings)(ctx, &s), "{}", sdl_error());
                let mut g: ChiTileGridDesc = core::mem::zeroed();
                (api.InitTileGridDesc)(&mut g);
                g.x = CENTRE[0] - 48.0 * 128.0;
                g.y = CENTRE[1] - 48.0 * 128.0;
                g.columns = 96;
                g.rows = 96;
                g.cell_size = [128.0, 128.0];
                g.level_height = 128.0;
                g.solid = solid.as_ptr();
                assert_ne!((api.CreateTileGrid)(ctx, &g).id, 0, "{}", sdl_error());
                let n = lights.len() as u32;
                assert!(
                    (api.SetFrameLights)(ctx, lights.as_ptr(), n),
                    "{}",
                    sdl_error()
                );
            }
        },
        |api, _, _, f| {
            f.projection = &p;
            f.buffers.surface = chi_texture(api, &surface);
            if let Some(m) = &material {
                f.buffers.material = chi_texture(api, m);
            }
            if let Some(g) = &glow {
                f.buffers.glow = chi_texture(api, g);
            }
        },
    );
    eprintln!(
        "{} lights: drawn {}, shadowed {}, warnings {:#x}, passes {}, draw calls {}",
        lights.len(),
        stats.lights_drawn,
        stats.shadow_lights,
        stats.warnings,
        stats.passes,
        stats.draw_calls
    );
    bytes
}

fn centre_red(bytes: &[u8]) -> u8 {
    let (w, h) = SIZE;
    bytes[((h / 2 * w + w / 2) * 4) as usize]
}

fn mean(bytes: &[u8]) -> f64 {
    bytes.iter().map(|&b| f64::from(b)).sum::<f64>() / bytes.len() as f64
}

/// Syndicate's bounce fill for a lamp (`chiaro_sdl.c`): same place, 1.5 times the reach, 0.4
/// of the intensity, falloff 1, no highlight or haze, soft static shadows.
fn fill(lamp: &ChiLightDesc) -> ChiLightDesc {
    let api = support::api();
    let mut f = ChiLightDesc::default();
    // SAFETY: writable desc.
    unsafe {
        (api.PointLight)(
            &mut f,
            lamp.x,
            lamp.y,
            lamp.radius * 1.5,
            lamp.color,
            lamp.intensity * 0.4,
        )
    };
    f.height = lamp.height;
    f.falloff = 1.0;
    f.specular = 0.0;
    f.haze = 0.0;
    f.source_size = 96.0;
    f.flags |= light_flags::SHADOWS_STATIC_ONLY;
    f
}

/// Syndicate's m1 mix: 8 floodlights, 60 large fills (8 on the floodlights, 52 spread over
/// the area), 80 small lights; every light overlaps dozens of others.
fn syndicate_mix() -> Vec<ChiLightDesc> {
    let base = lights(GROUND + 64.0);
    let floods = &base[..8];
    let mut all = floods.to_vec();
    for lamp in floods {
        all.push(fill(lamp));
    }
    for i in 0..52 {
        let mut lamp = floods[0];
        lamp.x = CENTRE[0] + ((i % 13) as f32 - 6.0) * 400.0;
        lamp.y = CENTRE[1] + ((i / 13) as f32 - 1.5) * 500.0;
        all.push(fill(&lamp));
    }
    all.extend_from_slice(&base[8..88]);
    all
}

#[test]
fn syndicate_mix_adds_up() {
    if any_device().is_none() {
        return;
    }
    let all = syndicate_mix();
    let alone = render(&all[..1], 0);
    let floods = render(&all[..8], 0);
    let with_fills = render(&all[..68], 0);
    let every = render(&all, 0);
    eprintln!(
        "mix {}: centre {} / {} / {} / {}; mean {:.1} / {:.1} / {:.1} / {:.1}",
        all.len(),
        centre_red(&alone),
        centre_red(&floods),
        centre_red(&with_fills),
        centre_red(&every),
        mean(&alone),
        mean(&floods),
        mean(&with_fills),
        mean(&every)
    );
    assert!(centre_red(&floods) >= centre_red(&alone));
    assert!(
        centre_red(&with_fills) > centre_red(&floods),
        "the fills add light"
    );
    assert!(
        mean(&with_fills) > mean(&floods) + 5.0,
        "the fills add light"
    );
    assert!(centre_red(&every) >= centre_red(&with_fills));
}

#[test]
fn many_lights_add_up() {
    if any_device().is_none() {
        return;
    }
    // Syndicate's kerb strips hang at 64 under ground at 128: below the surface.
    // Syndicate renders at CHI_QUALITY_EXACT (0); the default is HIGH (1).
    for (kerb_height, preset) in [(GROUND + 64.0, 1), (64.0, 1), (GROUND + 64.0, 0)] {
        let all = lights(kerb_height);
        let alone = render(&all[..1], preset);
        let floods = render(&all[..8], preset);
        let every = render(&all, preset);
        eprintln!(
            "centre: floodlight alone {}, 8 floodlights {}, all {}; mean {:.1} / {:.1} / {:.1}",
            centre_red(&alone),
            centre_red(&floods),
            centre_red(&every),
            mean(&alone),
            mean(&floods),
            mean(&every)
        );
        assert!(centre_red(&alone) > 30, "the floodlight lights its ground");
        assert!(centre_red(&floods) >= centre_red(&alone), "8 floodlights");
        assert!(centre_red(&every) >= centre_red(&floods), "all lights");
        assert!(mean(&every) >= mean(&floods) && mean(&floods) >= mean(&alone));
    }
}

/// Syndicate on D3D12 (report on DLL v1, m1): every instance of a draw read the first light.
/// SDL3 binds storage buffers on D3D12 as raw views, which `StructuredBuffer` loads do not
/// address (`storage.hlsli`); the same scene must light the same on Vulkan and D3D12, bit for bit
/// (RX 6700 XT, 2026-12-01: worst byte difference 0 at 2, 8 and 148 lights; before the fix 77 at
/// 2 lights).
#[test]
fn d3d12_lights_as_vulkan() {
    let all = syndicate_mix();
    for n in [2, 8, all.len()] {
        // The library brings its own packs.
        let pictures = on_each_backend(|gpu, _| {
            render_on(
                support::api(),
                gpu.device(),
                &all[..n],
                0,
                &Extra::default(),
            )
        });
        let Some((vulkan, others)) = pictures.split_first() else {
            return;
        };
        for other in others {
            let worst = vulkan.iter().zip(other).map(|(a, b)| a.abs_diff(*b)).max();
            eprintln!(
                "{n} lights: mean vulkan {:.2} d3d12 {:.2}, worst byte difference {worst:?}",
                mean(vulkan),
                mean(other)
            );
            assert_eq!(worst, Some(0), "{n} lights differ between backends");
        }
    }
}

/// Syndicate's report on DLL v1: on Vulkan Knorke's m1 is about 35 % darker than Chiaro's, a
/// single floodlight adds 60–70 % of Chiaro's light. Renders the same lights through Chiaro.dll
/// (`KNORKE_CHIARO_DLL`, needs `sdl-build-shared`) and prints both. A measurement, no verdict.
#[cfg(feature = "sdl-build-shared")]
#[test]
fn against_chiaro() {
    let Some(chiaro) = support::chiaro_api() else {
        eprintln!("skipped: KNORKE_CHIARO_DLL not set");
        return;
    };
    let Some(device) = any_device() else {
        return;
    };
    eprintln!("tables: knorke {:p}, chiaro {:p}", support::api(), chiaro);
    let base = lights(GROUND + 64.0);
    let flood = base[0];
    let mut soft = flood;
    soft.source_size = 24.0;
    let mut shiny = flood;
    shiny.specular = 1.0;
    let mut kerb = base[8];
    kerb.x = CENTRE[0];
    kerb.y = CENTRE[1];
    let mix = syndicate_mix();
    let none = Extra::default();
    let wet = Extra {
        material: Some((0x4F, 200)),
        wetness: 0.65,
        ..none
    };
    for (name, list, extra) in [
        ("flood", vec![flood], none),
        ("flood size 24", vec![soft], none),
        ("flood specular 1", vec![shiny], none),
        ("fill", vec![fill(&flood)], none),
        ("kerb", vec![kerb], none),
        ("mix", mix.clone(), none),
        (
            "flood downlight",
            vec![flood],
            Extra {
                profile: Some(0),
                ..none
            },
        ),
        (
            "flood hat",
            vec![flood],
            Extra {
                profile: Some(1),
                ..none
            },
        ),
        (
            "flood street",
            vec![flood],
            Extra {
                profile: Some(2),
                ..none
            },
        ),
        ("flood wet", vec![flood], wet),
        (
            "flood dry material",
            vec![flood],
            Extra {
                material: Some((0x4F, 255)),
                ..none
            },
        ),
        (
            "flood bloom",
            vec![flood],
            Extra {
                bloom: true,
                ..none
            },
        ),
        ("flood sun", vec![flood], Extra { sun: true, ..none }),
        (
            "flood exposure",
            vec![flood],
            Extra {
                exposure: 0.4,
                ..none
            },
        ),
        (
            "flood grade",
            vec![flood],
            Extra {
                grade: true,
                ..none
            },
        ),
        (
            "flood haze",
            vec![flood],
            Extra {
                haze: 0.0001,
                ..none
            },
        ),
        (
            "mix haze",
            mix.clone(),
            Extra {
                haze: 0.0001,
                ..none
            },
        ),
        (
            "mix thick haze",
            mix.clone(),
            Extra {
                haze: 0.00015,
                ..none
            },
        ),
        ("flood glow", vec![flood], Extra { glow: true, ..none }),
        (
            "flood walls",
            vec![flood],
            Extra {
                walls: true,
                ..none
            },
        ),
        (
            "mix street wet bloom",
            mix.clone(),
            Extra {
                profile: Some(2),
                bloom: true,
                ..wet
            },
        ),
    ] {
        let k = render_on(support::api(), &device, &list, 0, &extra);
        let c = render_on(chiaro, &device, &list, 0, &extra);
        let worst = k
            .iter()
            .zip(&c)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        eprintln!(
            "{name}: centre knorke {} chiaro {}; mean knorke {:.2} chiaro {:.2}; worst {worst}",
            centre_red(&k),
            centre_red(&c),
            mean(&k),
            mean(&c)
        );
    }
}
