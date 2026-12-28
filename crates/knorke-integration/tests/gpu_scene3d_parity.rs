//! The GPU 3D renderer (`knorke-render3d`) against the CPU renderer (`knorke-render`) without
//! light (3D-2): the same `Scene3d` and `DrawList`, drawn by both; the GPU's linear HDR picture is
//! read back and encoded to sRGB on the CPU, so the comparison measures the raster alone.
//!
//! C3 covers opaque grids and meshes (the image test scene without sky and sprites, with an
//! animated and a scrolling texture). Measured (RX 6700 XT, Vulkan, 2026-12-16): at most 0.33 %
//! of the pixels differ by more than 2, single pixels at texel edges where the GPU's
//! barycentrics round a texture coordinate to the neighbouring texel (dividing u/z by 1/z per
//! pixel as the CPU does changes nothing). C5 fixed `ParityBudget::RASTER3D` from this test and
//! the goldens (`images.rs`, `goldens_on_the_gpu`): 0.4 %.
//!
//! C4 adds opaque sprites: the two figures of the image test scene (billboards, one mirrored,
//! holes where texel alpha < 128), one turned by its yaw with the animated texture, one with the
//! scrolling door texture. And backdrops: the legacy sky, an opaque band with holes, a scrolling
//! band blended by alpha, an opaque and an additive spot, seen from outside the grid (two more
//! cameras) and behind the geometry. And snow (the opaque particles; sparks, smoke and rain blend
//! and follow with C6), solid and textured, kept out of the grid's roofed cells.
//!
//! C6 adds transparency: a glass wall in the grid (scrolling texture, alpha 0.6), a sprite mixed
//! by alpha and one added, a pane mesh seen from both sides mixed by alpha and one added, sparks
//! (added) and smoke (mixed) over the room.
//!
//! C7 adds texture LOD (`texture_lod_matches_the_cpu`): the scene above with per-pixel levels
//! (dithered and not), one level per face, and a bias that pulls the far levels close; and a long
//! floor whose levels are flat colours (any wrong pick shows), seen along its length.
//!
//! 3D-3 C1 adds light without shadows (`light_matches_the_cpu`): the scene above lit by ambient
//! light, a slanted sun and five point lights (two flickering, one clipping, an id gap), smooth
//! and in four light levels, against the CPU light (`LitRenderer`, the lights in its scene), under
//! `ParityBudget::LIT3D`. C2 lets the sun cast its hard shadow (the walls, the pyramid, the sprites
//! and the meshes on the floor), without stippled see-through casters (C4); the same frames with
//! the GPU shadow switched off must fail the budget, so the test sees a missing shadow. C3 lets
//! three of the point lights cast too (cube faces, the billboards turned towards each); the same
//! frames with only the GPU's point light shadows switched off must fail the budget as well.
//! C5 gives the frames with light levels the look: fog, a sky gradient, sky tint, a colour grade
//! and fogged backdrop layers; the same frames without each of them on the GPU must fail too.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]
#![allow(clippy::disallowed_methods)] // the high-res shots read the clock on purpose (host side)

mod common;

use knorke_contract_tests::parity::{ParityBudget, ParityReport, compare_rgba8};
use knorke_gpu::CommandBuffer;
use knorke_gpu::test_support::{gpu_required, on_each_backend, read_texture};
use knorke_integration::pixel::{self, LitRenderer};
use knorke_lighting::{PointLight, Sun};
use knorke_math::{Srgba8, det};
use knorke_render::GridMap;
use knorke_render::camera::View;
use knorke_render::particles::{EMIT_SMOKE, EMIT_SNOW, EMIT_SPARKS, Emitter};
use knorke_render::renderer::Options;
use knorke_render::texture::Texture;
use knorke_render::{
    BACKDROP_CLAMP_BOTTOM, BACKDROP_FOG, BACKDROP_SPOT, BLEND_ADD, BLEND_ALPHA, BLEND_NONE,
    Backdrop, Camera, DrawItem, DrawList, Mesh, MeshDraw, RendererCore, SPRITE_BILLBOARD,
    SPRITE_FLIP_X, Scene3d, SceneGrid, Sprite, Vec3, Vertex,
};
use knorke_render3d::{Fog, Frame3d, Options3d, Renderer3d};

use common::render3d::{draw, encode, hdr_target};
use knorke_integration::pixel::options3d;

const W: usize = common::W;
const H: usize = common::H;

/// [`build`] into a new scene.
fn scene() -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    let list = build(&mut scene);
    (scene, list)
}

/// The image test scene (`common::scene`) into `scene`: its textures and grid, the pyramid of
/// `common::render` as a mesh plus an open fan drawn from both sides, sprites, no sky. The
/// platform side animates, the door scrolls. Returns the list drawing it.
fn build(scene: &mut Scene3d) -> DrawList {
    let s = common::scene(W, H);
    scene.textures = s.renderer.scene().textures.clone();
    let floor = 0;
    let anim = scene.textures.add_anim(&[s.stone, floor], 2.0);
    scene.textures.set_scroll(common::T_DOOR, 0.3, 0.1);
    let mut grid = s.grid.clone();
    grid.cell_mut(5, 1).unwrap().side_texture = anim;
    // glass between the yard and the room, from both sides
    for x in 1..=3 {
        for (z, side) in [
            (4, knorke_render::grid::NORTH),
            (3, knorke_render::grid::SOUTH),
        ] {
            let w = &mut grid.cell_mut(x, z).unwrap().walls[side];
            w.texture = common::T_DOOR;
            w.open = 0.0;
            w.alpha = 0.6;
        }
    }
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
    let fire = |kind, y, rate, color, size| Emitter {
        kind,
        position: Vec3::new(4.4, y, 1.4),
        box_size: Vec3::new(0.4, 0.0, 0.4),
        rate,
        speed: 0.0,
        size,
        color,
        texture: -1,
        wind: [0.15, 0.0],
        seed: 5,
    };
    scene.emitters.create(fire(
        EMIT_SPARKS,
        0.05,
        50.0,
        Srgba8::rgb(0xff, 0xa0, 0x40),
        0.0,
    ));
    scene.emitters.create(fire(
        EMIT_SMOKE,
        0.3,
        6.0,
        Srgba8::rgb(0x70, 0x70, 0x70),
        0.0,
    ));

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
    // upright panes, one quad each
    let pane = |x: f32, z: f32| {
        let p = |x: f32, y: f32, u: f32, v: f32| Vertex { x, y, z, u, v };
        let (a, b, c, d) = (
            p(x, 0.0, 0.0, 1.0),
            p(x + 0.8, 0.0, 1.0, 1.0),
            p(x + 0.8, 0.7, 1.0, 0.0),
            p(x, 0.7, 0.0, 0.0),
        );
        Mesh::new(&[a, b, c, a, c, d])
    };
    let pane_mix = scene.meshes.insert(pane(2.2, 2.6));
    let pane_add = scene.meshes.insert(pane(3.6, 3.0));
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
    list.push(DrawItem::Mesh(
        pane_mix,
        MeshDraw {
            alpha: 0.4,
            blend: BLEND_ALPHA,
            ..MeshDraw::new(s.stone, 0.9, false)
        },
    ));
    list.push(DrawItem::Mesh(
        pane_add,
        MeshDraw {
            alpha: 0.5,
            blend: BLEND_ADD,
            ..MeshDraw::new(common::T_WALL, 1.0, false)
        },
    ));
    let see_through = |position, texture, alpha, blend| {
        DrawItem::Sprite(Sprite {
            position,
            width: 0.5,
            height: 0.7,
            texture,
            flags: SPRITE_BILLBOARD,
            yaw: 0.0,
            light: 0.9,
            tag: 0,
            alpha,
            blend,
        })
    };
    list.push(see_through(
        Vec3::new(3.6, 0.0, 2.0),
        s.figure[1],
        0.5,
        BLEND_ALPHA,
    ));
    list.push(see_through(Vec3::new(2.9, 0.2, 1.9), anim, 0.6, BLEND_ADD));
    list.push(DrawItem::Emitters(Some(g)));
    list
}

fn cpu(scene: &Scene3d, list: &DrawList, cam: &Camera, time: f64) -> Vec<u8> {
    cpu_with(scene, list, cam, time, Options::default())
}

fn cpu_with(
    scene: &Scene3d,
    list: &DrawList,
    cam: &Camera,
    time: f64,
    options: Options,
) -> Vec<u8> {
    let mut r = RendererCore::new(W, H).unwrap();
    r.options = options;
    r.set_time(time);
    r.begin(cam);
    r.draw_list(scene, list);
    r.end(scene);
    r.rgba().to_vec()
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
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut over = Vec::new();
        for (i, (name, cam, time)) in cameras().into_iter().enumerate() {
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time,
                options: Options3d::default(),
                palette: None,
            };
            let got = draw(gpu, &mut r, &frame, &target);
            let stats = r.stats();
            if i == 0 {
                assert_eq!(
                    (stats.chunk_uploads, stats.mesh_uploads),
                    (1, 4),
                    "first frame"
                );
            } else {
                // the scene did not change: animation and scroll need no upload
                assert_eq!((stats.chunk_uploads, stats.mesh_uploads), (0, 0), "{name}");
            }
            let want = cpu(&scene, &list, &cam, time);
            let report = compare_rgba8(
                &got,
                &want,
                W as u32,
                H as u32,
                &[],
                &ParityBudget::RASTER3D,
            );
            eprintln!("{}: {name}: {report:?}", gpu.device().adapter().driver);
            if std::env::var_os("KNORKE_SAVE").is_some() {
                let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                common::save_png(&dir.join(format!("r3d_{name}_gpu.png")), W, H, &got, 3);
                common::save_png(&dir.join(format!("r3d_{name}_cpu.png")), W, H, &want, 3);
            }
            let report = report.expect("same size");
            if !report.within(&ParityBudget::RASTER3D) {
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
            let target = hdr_target(gpu, w, h);
            for (name, cam, time) in cameras().into_iter().take(3) {
                let cam = Camera { fov_y: 75.0, ..cam };
                let frame = Frame3d {
                    scene: &scene,
                    list: &list,
                    view: View::new(&cam, w, h, 0.0),
                    time,
                    options: Options3d::default(),
                    palette: None,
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

/// A long floor whose texture levels are flat colours (red base 16 x 16, then green, blue,
/// white), seen along its length, so every pixel shows the level it picked.
fn level_floor() -> (Scene3d, DrawList, Camera) {
    let mut scene = Scene3d::new();
    let solid = |n: usize, c: [u8; 3]| {
        Texture::from_rgba(n, n, &[c[0], c[1], c[2], 255].repeat(n * n)).unwrap()
    };
    let t = scene.textures.add(solid(16, [255, 0, 0]));
    for (n, c) in [(8, [0, 255, 0]), (4, [0, 0, 255]), (2, [255, 255, 255])] {
        assert!(scene.textures.add_level(t, solid(n, c)));
    }
    let mut g = GridMap::new(3, 60, 1.0);
    for z in 0..60 {
        for x in 0..3 {
            let c = g.cell_mut(x, z).unwrap();
            c.floor_texture = t;
            c.ceiling_texture = -1;
        }
    }
    let g = scene.grids.insert(SceneGrid::new(g));
    scene.prepare();
    let mut list = DrawList::new();
    list.push(DrawItem::Grid(g));
    let cam = Camera {
        position: Vec3::new(1.5, 0.6, 59.5),
        yaw: 0.0,
        pitch: -0.15,
        fov_y: 60.0,
        near: 0.05,
        shift_x: 0.0,
        shift_y: 0.0,
    };
    (scene, list, cam)
}

#[test]
fn texture_lod_matches_the_cpu() {
    let lod = |lod_dither, face_lod, lod_bias| Options {
        texture_lod: true,
        lod_dither,
        face_lod,
        lod_bias,
        ..Options::default()
    };
    let modes = [
        ("dither", lod(true, false, 0.0)),
        ("hard", lod(false, false, 0.0)),
        ("face", lod(true, true, 0.0)),
        ("face_hard", lod(false, true, 0.0)),
        ("bias", lod(true, false, 1.5)),
        ("face_bias", lod(true, true, 1.5)),
    ];
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut over = Vec::new();
        let mut shots: Vec<(String, Scene3d, DrawList, Camera, f64)> = Vec::new();
        let cams = cameras();
        for (name, cam, time) in [cams[0], cams[2], cams[3]] {
            let (scene, list) = scene();
            shots.push((name.into(), scene, list, cam, time));
        }
        let (scene, list, cam) = level_floor();
        shots.push(("level_floor".into(), scene, list, cam, 0.0));
        for (name, scene, list, cam, time) in &shots {
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            for (mode, options) in modes {
                let frame = Frame3d {
                    scene,
                    list,
                    view: View::new(cam, W, H, 0.0),
                    time: *time,
                    options: options3d(&options),
                    palette: None,
                };
                let got = draw(gpu, &mut r, &frame, &target);
                let want = cpu_with(scene, list, cam, *time, options);
                let budget = ParityBudget::RASTER3D;
                let report = compare_rgba8(&got, &want, W as u32, H as u32, &[], &budget)
                    .expect("same size");
                eprintln!(
                    "{}: {name} {mode}: {report:?}",
                    gpu.device().adapter().driver
                );
                if std::env::var_os("KNORKE_SAVE").is_some() {
                    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                    let f = |w: &str| dir.join(format!("r3d_lod_{name}_{mode}_{w}.png"));
                    common::save_png(&f("gpu"), W, H, &got, 3);
                    common::save_png(&f("cpu"), W, H, &want, 3);
                }
                if !report.within(&budget) {
                    over.push(format!("{name} {mode}: {report:?}"));
                }
            }
        }
        over
    });
    assert!(!runs.is_empty() || !gpu_required(), "no backend ran");
    for (backend, over) in ["vulkan", "d3d12"].iter().zip(&runs) {
        assert!(over.is_empty(), "{backend}: over RASTER3D: {over:#?}");
    }
}

/// The lights of the lit comparison: ambient, a slanted sun and five point lights without
/// shadows, two of them flickering, one strong enough to clip; a destroyed light leaves an id gap.
/// Lets the scene's sun cast shadows or not.
fn set_sun_shadows(r: &mut LitRenderer, shadows: bool) {
    let lights = &mut r.scene_mut().lights;
    lights.sun = lights.sun.map(|s| Sun { shadows, ..s });
}

/// Lets the fire, the blue and the white light cast shadows or not (the other two never do).
fn set_point_shadows(r: &mut LitRenderer, shadows: bool) {
    let lights = &mut r.scene_mut().lights;
    let ids: Vec<u32> = lights.iter().map(|(id, _)| id).take(3).collect();
    for id in ids {
        let l = *lights.get(id).unwrap();
        lights.set(id, PointLight { shadows, ..l });
    }
}

/// The look of the lit comparison's frames with light levels (3D-3 C5): distance fog, a sky
/// gradient over a background of the fog colour (the legacy sky goes, so the background shows),
/// sky tint, a colour grade, and fog on two backdrop layers; and the look pass (C6): outlines and
/// a dithered palette; `on` false puts the plain look back.
fn set_look(r: &mut LitRenderer, on: bool) {
    let haze = Srgba8::rgb(0x50, 0x60, 0x78);
    r.options.outlines = on;
    r.options.quantize = on;
    r.options.dither = on;
    let palette = if on { common::palette16() } else { Vec::new() };
    assert!(r.set_palette(&palette));
    let (fog, sky_texture) = if on {
        r.options.fog_start = 1.5;
        r.options.fog_end = 7.0;
        r.options.fog_min = 0.25;
        r.options.fog_color = haze;
        r.options.background = haze;
        r.set_sky_gradient(Srgba8::rgb(0x20, 0x30, 0x80), 40.0);
        r.set_grade(Srgba8::rgb(0xff, 0xe8, 0xd0), 0.9, 0.7);
        r.set_sky_tint(Srgba8::rgb(0xc0, 0xa0, 0xff), 0.8);
        (BACKDROP_FOG, -1)
    } else {
        r.set_sky_gradient(Srgba8::WHITE, 0.0);
        r.set_grade(Srgba8::WHITE, 1.0, 1.0);
        r.set_sky_tint(Srgba8::WHITE, 1.0);
        (0, common::T_WALL)
    };
    let scene = r.scene_mut();
    let b = &mut scene.backdrops;
    b.set_sky(&scene.textures, sky_texture, 3.0);
    // the band with holes and the door band blended by alpha
    for id in [0, 1] {
        let l = b.get(id).expect("a layer");
        let flags = l.flags & !BACKDROP_FOG | fog;
        assert!(b.set(&scene.textures, id, Backdrop { flags, ..l }));
    }
}

fn add_lights(scene: &mut Scene3d) {
    let l = &mut scene.lights;
    l.ambient = (Srgba8::rgb(0x80, 0x90, 0xb0), 0.25);
    l.sun = Some(Sun {
        dir: Vec3::new(0.5, -0.8, 0.4),
        color: Srgba8::rgb(0xff, 0xf0, 0xd0),
        strength: 0.8,
        shadows: false,
        ..Default::default()
    });
    let torch = |pos: [f32; 3], color, strength, radius, flicker, seed| PointLight {
        pos: Vec3::new(pos[0], pos[1], pos[2]),
        color,
        strength,
        radius,
        flicker,
        seed,
        shadows: false,
        ..Default::default()
    };
    let gone = l.create(torch([0.0; 3], Srgba8::WHITE, 1.0, 1.0, 0.0, 0));
    assert!(l.destroy(gone));
    let warm = Srgba8::rgb(0xff, 0xc0, 0x80);
    l.create(torch([4.4, 0.4, 1.4], warm, 1.5, 3.0, 0.4, 7)); // the fire
    l.create(torch(
        [2.0, 0.8, 2.0],
        Srgba8::rgb(0x80, 0xa0, 0xff),
        1.2,
        2.5,
        0.0,
        1,
    ));
    l.create(torch([3.0, 1.0, 5.0], Srgba8::WHITE, 2.0, 4.0, 0.0, 2)); // clips near it
    l.create(torch(
        [1.5, 0.3, 3.6],
        Srgba8::rgb(0xff, 0x60, 0x60),
        1.0,
        1.5,
        0.7,
        3,
    ));
    l.create(torch(
        [6.0, 0.5, 2.0],
        Srgba8::rgb(0x60, 0xff, 0x60),
        1.0,
        2.0,
        0.0,
        4,
    ));
}

#[test]
fn light_matches_the_cpu() {
    let budget = ParityBudget::LIT3D;
    let runs = on_each_backend(|gpu, packs| {
        // the CPU light reads the lights from its renderer's scene; the GPU draws that scene
        let mut r = LitRenderer::new(W, H).unwrap();
        let list = build(r.scene_mut());
        add_lights(r.scene_mut());
        let target = hdr_target(gpu, W, H);
        let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut reports: Vec<(String, ParityReport)> = Vec::new();
        // outliers of the shadowed frames drawn on the GPU without any shadow, without the
        // point lights' shadows, without the stippled see-through casters and (soft frames)
        // with hard edges
        let (mut unshadowed, mut no_points, mut no_stipple, mut hard) = (0, 0, 0, 0);
        // and of the frames with the look drawn without fog, grade, sky gradient or sky tint,
        // outlines, palette or dither
        let (mut no_fog, mut no_grade, mut no_gradient, mut no_tint) = (0, 0, 0, 0);
        let (mut no_outlines, mut no_palette, mut no_dither) = (0, 0, 0);
        for shadows in [false, true] {
            set_sun_shadows(&mut r, shadows);
            set_point_shadows(&mut r, shadows);
            for levels in [0, 4] {
                // the frames with light levels have soft edges, sun and point lights (C4)
                let soft = if levels > 0 { 0.2 } else { 0.0 };
                r.options = pixel::Options {
                    lighting: true,
                    light_levels: levels,
                    shadow_soft: soft,
                    point_shadow_soft: soft,
                    shadow_stipple: true,
                    ..pixel::Options::default()
                };
                // and the look (C5)
                set_look(&mut r, levels > 0);
                for (name, cam, time) in cameras() {
                    r.set_time(time);
                    r.begin(&cam);
                    r.draw_list(&list);
                    r.end();
                    let rebuilt = r.stats().shadow_maps_rebuilt;
                    assert_eq!(rebuilt > 0, shadows, "the CPU draws the shadow maps");
                    let want = r.rgba().to_vec();
                    let frame = Frame3d {
                        scene: r.scene(),
                        list: &list,
                        view: View::new(&cam, W, H, r.options.snap),
                        time,
                        options: r.options3d(),
                        palette: r.palette(),
                    };
                    let got = draw(gpu, &mut r3, &frame, &target);
                    if std::env::var_os("KNORKE_SAVE").is_some() {
                        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                        let file = |side: &str| {
                            format!(
                                "r3d_lit{levels}_{}{name}_{side}.png",
                                ["", "sun_"][shadows as usize]
                            )
                        };
                        common::save_png(&dir.join(file("gpu")), W, H, &got, 3);
                        common::save_png(&dir.join(file("cpu")), W, H, &want, 3);
                    }
                    let report = compare_rgba8(&got, &want, W as u32, H as u32, &[], &budget);
                    let shadow = ["", ", shadows"][shadows as usize];
                    let label = format!("{name} (levels {levels}{shadow})");
                    reports.push((label, report.expect("same size")));
                    if shadows {
                        assert!(r3.stats().shadow_maps_rebuilt >= 1, "{name}: a new box");
                        let again = draw(gpu, &mut r3, &frame, &target);
                        assert_eq!(
                            r3.stats().shadow_maps_rebuilt,
                            0,
                            "{name}: the maps are kept"
                        );
                        assert!(again == got, "{name}: the kept maps draw the same");
                        // the counter-checks: the same frame without stipple, with hard edges
                        let full = r.options3d();
                        let mut changed = vec![(
                            Options3d {
                                shadow_stipple: false,
                                ..full
                            },
                            &mut no_stipple,
                        )];
                        if soft > 0.0 {
                            let hard_edges = Options3d {
                                shadow_soft: 0.0,
                                point_shadow_soft: 0.0,
                                ..full
                            };
                            changed.push((hard_edges, &mut hard));
                        }
                        for (options, count) in changed {
                            let frame = Frame3d { options, ..frame };
                            let bare = draw(gpu, &mut r3, &frame, &target);
                            let report =
                                compare_rgba8(&bare, &want, W as u32, H as u32, &[], &budget);
                            *count += report.expect("same size").outliers;
                        }
                        // and without the GPU's point light shadows, and without any
                        let lights = r.scene().lights.clone();
                        for (sun, count) in [(true, &mut no_points), (false, &mut unshadowed)] {
                            set_point_shadows(&mut r, false);
                            set_sun_shadows(&mut r, sun);
                            let frame = Frame3d {
                                scene: r.scene(),
                                list: &list,
                                view: View::new(&cam, W, H, r.options.snap),
                                time,
                                options: r.options3d(),
                                palette: r.palette(),
                            };
                            let bare = draw(gpu, &mut r3, &frame, &target);
                            let report =
                                compare_rgba8(&bare, &want, W as u32, H as u32, &[], &budget);
                            *count += report.expect("same size").outliers;
                        }
                        r.scene_mut().lights = lights;
                    }
                    if levels > 0 {
                        let full = r.options3d();
                        let mut look = full.look;
                        look.grade = None;
                        let mut flat = full.look;
                        flat.sky = None;
                        for (options, count) in [
                            (
                                Options3d {
                                    fog: Fog::default(),
                                    ..full
                                },
                                &mut no_fog,
                            ),
                            (Options3d { look, ..full }, &mut no_grade),
                            (Options3d { look: flat, ..full }, &mut no_gradient),
                            (
                                Options3d {
                                    outlines: None,
                                    ..full
                                },
                                &mut no_outlines,
                            ),
                            (
                                Options3d {
                                    quantize: false,
                                    ..full
                                },
                                &mut no_palette,
                            ),
                            (
                                Options3d {
                                    dither: false,
                                    ..full
                                },
                                &mut no_dither,
                            ),
                        ] {
                            let frame = Frame3d {
                                scene: r.scene(),
                                list: &list,
                                view: View::new(&cam, W, H, r.options.snap),
                                time,
                                options,
                                palette: r.palette(),
                            };
                            let bare = draw(gpu, &mut r3, &frame, &target);
                            let report =
                                compare_rgba8(&bare, &want, W as u32, H as u32, &[], &budget);
                            *count += report.expect("same size").outliers;
                        }
                        let tint = r.scene().lights.sky_tint;
                        r.scene_mut().lights.sky_tint = (Srgba8::WHITE, 1.0);
                        let frame = Frame3d {
                            scene: r.scene(),
                            list: &list,
                            view: View::new(&cam, W, H, r.options.snap),
                            time,
                            options: r.options3d(),
                            palette: r.palette(),
                        };
                        let bare = draw(gpu, &mut r3, &frame, &target);
                        let report = compare_rgba8(&bare, &want, W as u32, H as u32, &[], &budget);
                        no_tint += report.expect("same size").outliers;
                        r.scene_mut().lights.sky_tint = tint;
                    }
                }
            }
        }
        for (name, r) in &reports {
            eprintln!("{}: {name}: {r:?}", gpu.device().adapter().driver);
        }
        eprintln!("without the GPU shadows: {unshadowed} outliers in all");
        eprintln!("without the GPU point light shadows: {no_points} outliers in all");
        eprintln!("without the GPU stipple: {no_stipple} outliers in all");
        eprintln!("hard instead of soft on the GPU: {hard} outliers in all");
        eprintln!(
            "without the GPU fog / grade / sky gradient / sky tint: {no_fog} / {no_grade} / \
             {no_gradient} / {no_tint} outliers in all"
        );
        eprintln!(
            "without the GPU outlines / palette / dither: {no_outlines} / {no_palette} / \
             {no_dither} outliers in all"
        );
        let mut over = reports
            .into_iter()
            .filter(|(_, r)| !r.within(&budget))
            .map(|(name, r)| format!("{name}: {r:?}"))
            .collect::<Vec<_>>();
        // twelve shadowed frames, six of them soft, twelve with the look: without each part far
        // more outliers than the budget allows in all of them
        let per_frame = 16_000 * u64::from(budget.max_outlier_ppm) / 1_000_000;
        for (missing, n, frames) in [
            ("shadows", unshadowed, 12),
            ("point light shadows", no_points, 12),
            ("stipple", no_stipple, 12),
            ("soft edges", hard, 6),
            ("fog", no_fog, 12),
            ("grade", no_grade, 12),
            ("sky gradient", no_gradient, 12),
            ("sky tint", no_tint, 12),
            ("outlines", no_outlines, 12),
            ("palette", no_palette, 12),
            ("dither", no_dither, 12),
        ] {
            if n < frames * per_frame {
                over.push(format!("the missing {missing} went unseen: {n} outliers"));
            }
        }
        over
    });
    assert!(!runs.is_empty() || !gpu_required(), "no backend ran");
    for (backend, over) in ["vulkan", "d3d12"].iter().zip(&runs) {
        assert!(over.is_empty(), "{backend}: over LIT3D: {over:#?}");
    }
}
