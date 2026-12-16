//! The GPU 3D renderer (`knorke-render3d`) against the CPU renderer (`knorke-render`) without
//! light (3D-2): the same `Scene3d` and `DrawList`, drawn by both; the GPU's linear HDR picture is
//! read back and encoded to sRGB on the CPU, so the comparison measures the raster alone.
//!
//! C3 covers opaque grids and meshes (the image test scene without sky and sprites, with an
//! animated and a scrolling texture). Measured (RX 6700 XT, Vulkan, 2026-12-16): at most 0.33 %
//! of the pixels differ by more than 2, single pixels at texel edges where the GPU's
//! barycentrics round a texture coordinate to the neighbouring texel (dividing u/z by 1/z per
//! pixel as the CPU does changes nothing). The plan's start value of 0.3 % is therefore raised
//! to 0.5 % for now; C5 fixes `RASTER3D` from the golden scenes.
//!
//! C4 adds opaque sprites: the two figures of the image test scene (billboards, one mirrored,
//! holes where texel alpha < 128), one turned by its yaw with the animated texture, one with the
//! scrolling door texture. And backdrops: the legacy sky, an opaque band with holes, a scrolling
//! band blended by alpha, an opaque and an additive spot, seen from outside the grid (two more
//! cameras) and behind the geometry. And snow (the opaque particles; sparks, smoke and rain blend
//! and follow with C6), solid and textured, kept out of the grid's roofed cells.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]
#![allow(clippy::disallowed_methods)] // the high-res shots read the clock on purpose (host side)

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::CommandBuffer;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::test_support::{gpu_required, half_to_f32, on_each_backend, read_texture, texture};
use knorke_math::{Srgba8, det, linear_to_srgb};
use knorke_render::camera::View;
use knorke_render::particles::{EMIT_SNOW, Emitter};
use knorke_render::{
    BACKDROP_CLAMP_BOTTOM, BACKDROP_SPOT, BLEND_ADD, BLEND_ALPHA, BLEND_NONE, Backdrop, Camera,
    DrawItem, DrawList, Mesh, MeshDraw, RendererCore, SPRITE_BILLBOARD, SPRITE_FLIP_X, Scene3d,
    SceneGrid, Sprite, Vec3, Vertex,
};
use knorke_render3d::{Frame3d, Options3d, Renderer3d};

/// Provisional budget of `RASTER3D` (see above): tolerance 2, 0.5 % outliers.
const RASTER3D_START: ParityBudget = ParityBudget {
    tolerance: 2,
    max_outlier_ppm: 5000,
    hard_limit: 255,
};

const W: usize = common::W;
const H: usize = common::H;

/// The image test scene (`common::scene`) as a `Scene3d`: its textures and grid, the pyramid of
/// `common::render` as a mesh plus an open fan drawn from both sides, sprites, no sky. The
/// platform side animates, the door scrolls.
fn scene() -> (Scene3d, DrawList) {
    let s = common::scene(W, H);
    let mut scene = Scene3d::new();
    scene.textures = s.renderer.scene().textures.clone();
    let floor = 0;
    let anim = scene.textures.add_anim(&[s.stone, floor], 2.0);
    scene.textures.set_scroll(common::T_DOOR, 0.3, 0.1);
    let mut grid = s.grid.clone();
    grid.cell_mut(5, 1).unwrap().side_texture = anim;
    let g = scene.grids.insert(SceneGrid::new(grid));
    let t = &scene.textures;
    let b = &mut scene.backdrops;
    b.set_sky(t, common::T_WALL, 3.0);
    let layers = [
        Backdrop {
            texture: s.figure[0],
            elevation: -4.0,
            height: 18.0,
            repeats: 9.0,
            flags: BACKDROP_CLAMP_BOTTOM,
            ..Backdrop::default()
        },
        Backdrop {
            texture: common::T_DOOR,
            azimuth: 30.0,
            elevation: 12.0,
            height: 14.0,
            repeats: 5.0,
            blend: BLEND_ALPHA,
            alpha: 0.6,
            ..Backdrop::default()
        },
        Backdrop {
            kind: BACKDROP_SPOT,
            texture: s.figure[1],
            azimuth: 190.0,
            elevation: 20.0,
            size: 25.0,
            ..Backdrop::default()
        },
        Backdrop {
            kind: BACKDROP_SPOT,
            texture: s.stone,
            azimuth: 165.0,
            elevation: 14.0,
            size: 10.0,
            order: 1,
            blend: BLEND_ADD,
            alpha: 0.5,
            ..Backdrop::default()
        },
    ];
    for l in layers {
        b.create(t, l).expect("valid backdrop");
    }
    let snow = |position, texture, seed| Emitter {
        kind: EMIT_SNOW,
        position,
        box_size: Vec3::new(8.0, 3.0, 8.0),
        rate: 300.0,
        speed: 0.0,
        size: 0.06,
        color: Srgba8::rgb(0xe0, 0xe8, 0xff),
        texture,
        wind: [0.3, 0.1],
        seed,
    };
    scene.emitters.create(snow(Vec3::new(3.5, 1.2, 7.5), -1, 3));
    scene
        .emitters
        .create(snow(Vec3::new(4.0, 1.2, 8.5), s.figure[0], 4));

    let (cx, cz, b, hgt) = (4.2f32, 4.3f32, 0.3f32, 0.6f32);
    let apex = Vertex {
        x: cx,
        y: hgt,
        z: cz,
        u: 0.5,
        v: 0.0,
    };
    let base = [(-b, -b), (b, -b), (b, b), (-b, b)];
    let mut pyramid = Vec::new();
    for k in 0..4 {
        let (ax, az) = base[k];
        let (bx, bz) = base[(k + 1) % 4];
        pyramid.extend([
            apex,
            Vertex {
                x: cx + bx,
                y: 0.0,
                z: cz + bz,
                u: 1.0,
                v: 1.0,
            },
            Vertex {
                x: cx + ax,
                y: 0.0,
                z: cz + az,
                u: 0.0,
                v: 1.0,
            },
        ]);
    }
    let pyramid = scene.meshes.insert(Mesh::new(&pyramid));
    // a fan both windings, uv beyond [0, 1] (repeat)
    let mut fan = Vec::new();
    for k in 0..6 {
        let a = k as f32 * 0.9;
        let p = |x: f32, y: f32, z: f32, u: f32, v: f32| Vertex { x, y, z, u, v };
        let tri = [
            p(2.0, 0.6, 3.8, 0.5, 0.5),
            p(
                2.0 + det::cos(a) * 0.5,
                0.6 + det::sin(a) * 0.4,
                4.0,
                -1.0,
                2.0,
            ),
            p(
                2.0 + det::cos(a + 0.8) * 0.5,
                0.6 + det::sin(a + 0.8) * 0.4,
                4.1,
                2.5,
                -0.5,
            ),
        ];
        if k % 2 == 0 {
            fan.extend(tri);
        } else {
            fan.extend([tri[0], tri[2], tri[1]]);
        }
    }
    let fan = scene.meshes.insert(Mesh::new(&fan));
    scene.prepare();

    let mut list = DrawList::new();
    list.push(DrawItem::Grid(g));
    list.push(DrawItem::Mesh(pyramid, MeshDraw::new(s.stone, 1.0, true)));
    list.push(DrawItem::Mesh(
        fan,
        MeshDraw::new(common::T_WALL, 0.7, false),
    ));
    let sprite = |position, texture, flags, yaw| {
        DrawItem::Sprite(Sprite {
            position,
            width: 0.4,
            height: 0.8,
            texture,
            flags,
            yaw,
            light: 0.8,
            tag: 0,
            alpha: 1.0,
            blend: BLEND_NONE,
        })
    };
    list.push(sprite(
        Vec3::new(2.5, 0.0, 3.2),
        s.figure[0],
        SPRITE_BILLBOARD,
        0.0,
    ));
    list.push(sprite(
        Vec3::new(4.6, 0.0, 1.6),
        s.figure[1],
        SPRITE_BILLBOARD | SPRITE_FLIP_X,
        0.0,
    ));
    list.push(sprite(Vec3::new(3.3, 0.1, 2.4), anim, 0, 0.6));
    list.push(DrawItem::Mesh(pyramid, MeshDraw::new(s.stone, 0.5, true)));
    list.push(sprite(
        Vec3::new(1.6, 0.0, 2.2),
        common::T_DOOR,
        SPRITE_FLIP_X,
        -2.4,
    ));
    list.push(DrawItem::Emitters(Some(g)));
    (scene, list)
}

fn cpu(scene: &Scene3d, list: &DrawList, cam: &Camera, time: f64) -> Vec<u8> {
    let mut r = RendererCore::new(W, H).unwrap();
    r.set_time(time);
    r.begin(cam);
    r.draw_list(scene, list);
    r.end(scene);
    r.rgba().to_vec()
}

/// RGBA16F linear to RGBA8 sRGB, alpha 255 (the CPU picture has no alpha).
fn encode(hdr: &[u8]) -> Vec<u8> {
    hdr.as_chunks::<8>()
        .0
        .iter()
        .flat_map(|px| {
            let c = |i: usize| {
                let v = half_to_f32(u16::from_le_bytes([px[2 * i], px[2 * i + 1]]));
                (linear_to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u8
            };
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

fn cameras() -> [(&'static str, Camera, f64); 6] {
    let front = common::camera();
    [
        ("plain_front", front, 0.0),
        (
            "inside_room",
            Camera {
                position: Vec3::new(3.5, 0.5, 3.4),
                pitch: 0.3,
                ..front
            },
            0.0,
        ),
        (
            "look_up_turn",
            Camera {
                yaw: 0.8,
                pitch: 0.4,
                position: Vec3::new(2.0, 0.5, 4.5),
                ..front
            },
            0.7,
        ),
        // close to the fan and the step: near-plane clipping
        (
            "near_clip",
            Camera {
                yaw: -0.6,
                position: Vec3::new(2.3, 0.45, 4.35),
                ..front
            },
            1.3,
        ),
        // outside the grid looking away from it: backdrops only
        (
            "backdrop_away",
            Camera {
                yaw: std::f32::consts::PI,
                pitch: 0.25,
                position: Vec3::new(3.5, 0.6, 9.0),
                ..front
            },
            0.4,
        ),
        // back at the grid from outside: backdrops behind the geometry
        (
            "backdrop_behind",
            Camera {
                yaw: 0.3,
                pitch: 0.1,
                position: Vec3::new(4.0, 0.8, 11.0),
                ..front
            },
            2.2,
        ),
    ]
}

#[test]
fn opaque_grids_and_meshes_match_the_cpu() {
    // Vulkan, then D3D12 (storage buffers are bound differently there, `storage.hlsli`)
    let runs = on_each_backend(|gpu, packs| {
        let (scene, list) = scene();
        let usage = SDL_GPUTextureUsageFlags(
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
        );
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            usage,
            None,
        );
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut over = Vec::new();
        for (i, (name, cam, time)) in cameras().into_iter().enumerate() {
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time,
                options: Options3d::default(),
            };
            r.prepare(&frame, target.texture_ref()).expect("prepare");
            let stats = r.stats();
            if i == 0 {
                assert_eq!(
                    (stats.chunk_uploads, stats.mesh_uploads),
                    (1, 2),
                    "first frame"
                );
            } else {
                // the scene did not change: animation and scroll need no upload
                assert_eq!((stats.chunk_uploads, stats.mesh_uploads), (0, 0), "{name}");
            }
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.record(&mut cmd, target.texture_ref()).expect("record");
            cmd.submit_and_wait().unwrap();
            let got = encode(&read_texture(gpu, target.texture_ref()));
            let want = cpu(&scene, &list, &cam, time);
            let report = compare_rgba8(&got, &want, W as u32, H as u32, &[], &RASTER3D_START);
            eprintln!("{}: {name}: {report:?}", gpu.device().adapter().driver);
            if std::env::var_os("KNORKE_SAVE").is_some() {
                let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                common::save_png(&dir.join(format!("r3d_{name}_gpu.png")), W, H, &got, 3);
                common::save_png(&dir.join(format!("r3d_{name}_cpu.png")), W, H, &want, 3);
            }
            let report = report.expect("same size");
            if !report.within(&RASTER3D_START) {
                over.push(format!("{name}: {report:?}"));
            }
        }
        over
    });
    assert!(!runs.is_empty() || !gpu_required(), "no backend ran");
    for (backend, over) in ["vulkan", "d3d12"].iter().zip(&runs) {
        assert!(
            over.is_empty(),
            "{backend}: over the RASTER3D budget: {over:#?}"
        );
    }
}

/// Not a check: the same scene at high resolution, GPU and CPU, with frame times. Writes PNGs
/// to `KNORKE_SHOT_DIR` (default `CARGO_TARGET_TMPDIR`). Run with `--ignored --nocapture`.
#[test]
#[ignore]
fn high_res_shots() {
    knorke_gpu::test_support::with_shader_packs(|gpu, packs| {
        let (scene, list) = scene();
        let dir = std::env::var_os("KNORKE_SHOT_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| env!("CARGO_TARGET_TMPDIR").into());
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        for (w, h) in [(1920usize, 1080usize), (3840, 2160)] {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            let target = texture(
                gpu,
                (w as u32, h as u32),
                SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
                usage,
                None,
            );
            for (name, cam, time) in cameras().into_iter().take(3) {
                let cam = Camera { fov_y: 75.0, ..cam };
                let frame = Frame3d {
                    scene: &scene,
                    list: &list,
                    view: View::new(&cam, w, h, 0.0),
                    time,
                    options: Options3d::default(),
                };
                // warm once, then time 20 frames (prepare + record + submit and wait)
                let mut gpu_ms = 0.0;
                for i in 0..21 {
                    let t = std::time::Instant::now();
                    r.prepare(&frame, target.texture_ref()).unwrap();
                    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
                    r.record(&mut cmd, target.texture_ref()).unwrap();
                    cmd.submit_and_wait().unwrap();
                    if i > 0 {
                        gpu_ms += t.elapsed().as_secs_f64() * 1000.0 / 20.0;
                    }
                }
                let img = encode(&read_texture(gpu, target.texture_ref()));
                common::save_png(
                    &dir.join(format!("r3d_{w}x{h}_{name}_gpu.png")),
                    w,
                    h,
                    &img,
                    1,
                );
                let t = std::time::Instant::now();
                let mut c = RendererCore::new(w, h).unwrap();
                c.set_time(time);
                c.begin(&cam);
                c.draw_list(&scene, &list);
                c.end(&scene);
                let cpu_ms = t.elapsed().as_secs_f64() * 1000.0;
                common::save_png(
                    &dir.join(format!("r3d_{w}x{h}_{name}_cpu.png")),
                    w,
                    h,
                    c.rgba(),
                    1,
                );
                eprintln!(
                    "{w}x{h} {name}: GPU {gpu_ms:.2} ms/frame, CPU {cpu_ms:.1} ms (one frame)"
                );
            }
        }
    });
}
