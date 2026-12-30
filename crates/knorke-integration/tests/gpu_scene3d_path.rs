//! The traced picture (`knorke_render::path`) as the measure of the GPU renderer's: a small room of
//! grid walls with a lamp. By the lamp alone both are the same, so units, falloff, normals and
//! texels agree; with all light `KNORKE_LOOK=1` puts both pictures into `target/look`.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use std::path::Path;

use knorke_exec::Rayon;
use knorke_gpu::CommandBuffer;
use knorke_gpu::test_support::on_each_backend;
use knorke_math::{LinearRgba, Srgba8, det, linear_to_srgb};
use knorke_render::camera::View;
use knorke_render::grid::{EAST, NORTH, SOUTH, WEST};
use knorke_render::path::{PathOptions, PathTracer};
use knorke_render::texture::Texture;
use knorke_render::{
    Camera, DrawItem, DrawList, GridMap, Mesh, MeshDraw, Scene3d, SceneGrid, Vec3, Vertex,
};
use knorke_render3d::{AmbientOcclusion, Frame3d, Options3d, Places, Probe, Renderer3d, Surface};
use knorke_scene3d::PointLight;
use knorke_types::{Seed, Serial};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;
/// Cells of a metre each way, and the ceiling's height.
const SIDE: usize = 4;
const HIGH: f32 = 2.5;

/// A box of `size` on the floor around `at`, turned by `turn`.
fn cuboid(at: Vec3, size: Vec3, turn: f32) -> Mesh {
    let (sin, cos) = det::sin_cos(turn);
    let mut vertices = Vec::new();
    // each side by its first corner and its two edges, the front outside
    for (corner, right, up) in [
        ([-1., 0., 1.], [2., 0., 0.], [0., 1., 0.]),
        ([1., 0., 1.], [0., 0., -2.], [0., 1., 0.]),
        ([1., 0., -1.], [-2., 0., 0.], [0., 1., 0.]),
        ([-1., 0., -1.], [0., 0., 2.], [0., 1., 0.]),
        ([-1., 1., 1.], [2., 0., 0.], [0., 0., -2.]),
    ] {
        for (u, v) in [(0., 0.), (0., 1.), (1., 1.), (0., 0.), (1., 1.), (1., 0.)] {
            let p: [f32; 3] = std::array::from_fn(|k| corner[k] + right[k] * u + up[k] * v);
            let (x, z) = (0.5 * size.x * p[0], 0.5 * size.z * p[2]);
            vertices.push(Vertex {
                x: at.x + cos * x + sin * z,
                y: at.y + size.y * p[1],
                z: at.z - sin * x + cos * z,
                u,
                v: 1.0 - v,
            });
        }
    }
    Mesh::new(&vertices)
}

/// A white room with a red and a green wall, a box of plaster and one of metal; `shiny` = the metal
/// and a waxed floor have their surfaces.
fn room(shiny: bool) -> (Scene3d, DrawList) {
    let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
    let mut paint = |rgb: [u8; 3]| {
        let shade = |k: u8| rgb.map(|c| (f32::from(c) * (0.92 + 0.08 * f32::from(k))) as u8);
        let texels: Vec<u8> = [0, 1, 1, 0]
            .into_iter()
            .flat_map(|k| {
                let [r, g, b] = shade(k);
                [r, g, b, 255]
            })
            .collect();
        scene
            .textures
            .add(Texture::from_rgba(2, 2, &texels).unwrap())
    };
    let [white, red, green, wood, steel] = [
        [225, 222, 215],
        [190, 40, 30],
        [50, 150, 50],
        [165, 120, 80],
        [205, 205, 210],
    ]
    .map(&mut paint);
    if shiny {
        let surface = |roughness, metallic| {
            Some(Surface {
                roughness,
                metallic,
                ..Surface::default()
            })
        };
        scene.textures.set_surface(wood, surface(0.25, 0.0));
        scene.textures.set_surface(steel, surface(0.2, 1.0));
    }
    let mut grid = GridMap::new(SIDE, SIDE, 1.0);
    for z in 0..SIDE {
        for x in 0..SIDE {
            let c = grid.cell_mut(x, z).unwrap();
            (c.floor_texture, c.ceiling_texture) = (wood, white);
            c.ceiling_height = HIGH;
            for (side, edge, texture) in [
                (NORTH, z == 0, white),
                (SOUTH, z == SIDE - 1, white),
                (WEST, x == 0, red),
                (EAST, x == SIDE - 1, green),
            ] {
                if edge {
                    c.walls[side].texture = texture;
                }
            }
        }
    }
    list.push(DrawItem::Grid(scene.grids.insert(SceneGrid::new(grid))));
    let v = Vec3::new;
    for (at, size, turn, texture) in [
        (v(1.3, 0., 1.2), v(0.9, 1.4, 0.9), 0.35, steel),
        (v(2.7, 0., 1.9), v(0.8, 0.7, 0.8), -0.3, white),
    ] {
        let mesh = scene.meshes.insert(cuboid(at, size, turn));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
    }
    scene.lights.create(PointLight {
        pos: v(2.2, 2.2, 2.2),
        color: Srgba8::rgb(255, 240, 220),
        strength: 0.85,
        radius: 7.0,
        flicker: 0.0,
        seed: 0,
        shadows: true,
        cone: None,
        ..Default::default()
    });
    scene.prepare();
    (scene, list)
}

fn view() -> View {
    let camera = Camera {
        position: Vec3::new(2.0, 1.4, 3.9),
        pitch: -0.12,
        fov_y: 62.0,
        ..Camera::default()
    };
    View::new(&camera, W, H, 0.0)
}

fn traced(
    (scene, list): &(Scene3d, DrawList),
    options: &PathOptions,
    threads: usize,
) -> Vec<LinearRgba> {
    let mut out = vec![LinearRgba::BLACK; W * H];
    let tracer = PathTracer::new(scene, list, 0.0);
    let (view, seed) = (view(), Seed(1));
    if threads == 1 {
        tracer.trace(&view, W, options, seed, &Serial, &mut out);
    } else {
        let pool = Rayon::with_threads(threads).unwrap();
        tracer.trace(&view, W, options, seed, &pool, &mut out);
    }
    out
}

fn encode(picture: &[LinearRgba]) -> Vec<u8> {
    let code = |v: f32| (linear_to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u8;
    let px = picture.iter();
    px.flat_map(|c| [code(c.r), code(c.g), code(c.b), 255])
        .collect()
}

#[test]
fn a_traced_picture_has_the_same_bits_on_any_number_of_threads() {
    let room = room(true);
    let options = PathOptions {
        samples: 2,
        ..PathOptions::default()
    };
    let one = traced(&room, &options, 1);
    assert!(one == traced(&room, &options, 8));
    assert!(one.iter().any(|c| c.r > 0.1));
}

#[test]
fn the_lamp_alone_lights_the_room_as_the_gpu_renderer_does() {
    let direct = room(false);
    let options = PathOptions {
        samples: 4,
        bounces: 0,
        around: None,
    };
    let reference = encode(&traced(&direct, &options, 8));
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let frame = |(scene, list), options| Frame3d {
            scene,
            list,
            view: view(),
            time: 0.0,
            options,
            palette: None,
        };
        let options = Options3d {
            lighting: true,
            point_shadow_res: 1024,
            ..Options3d::default()
        };
        let seen = draw(
            gpu,
            &mut r,
            &frame((&direct.0, &direct.1), options),
            &target,
        );
        let pixels = seen.as_chunks::<4>().0.iter();
        let off = pixels
            .zip(reference.as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 3))
            .count();
        println!("{off} of {} pixels differ", W * H);
        // edges, which only the samples smooth, and those of the shadows
        assert!(off < W * H / 25, "{off} pixels differ");

        if std::env::var_os("KNORKE_LOOK").is_some() {
            let mut whole = room(true);
            let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/look");
            std::fs::create_dir_all(&folder).unwrap();
            let options = PathOptions {
                samples: 256,
                ..PathOptions::default()
            };
            let picture = encode(&traced(&whole, &options, 8));
            common::save_png(&folder.join("path_traced.png"), W, H, &picture, 1);
            // what a host adds for the light it does not trace
            whole.0.lights.ambient = (Srgba8::WHITE, 0.2);
            let side = SIDE as f32;
            let options = Options3d {
                lighting: true,
                point_shadow_res: 1024,
                ambient_occlusion: Some(AmbientOcclusion::default()),
                reflections: true,
                probe: Some(Probe {
                    room: Some((Vec3::default(), Vec3::new(side, HIGH, side))),
                    strength: 1.0,
                }),
                ..Options3d::default()
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let middle = Camera {
                position: Vec3::new(2.0, 1.3, 2.4),
                ..Camera::default()
            };
            let around = Frame3d {
                view: View::new(&middle, 1, 1, 0.0),
                ..frame((&whole.0, &whole.1), options)
            };
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.take_probe(&mut cmd, &around, 128).expect("probe");
            cmd.submit_and_wait().unwrap();
            let frame = frame((&whole.0, &whole.1), options);
            draw(gpu, &mut r, &frame, &target);
            // the second mirrors the first
            let picture = draw(gpu, &mut r, &frame, &target);
            common::save_png(&folder.join("path_gpu.png"), W, H, &picture, 1);
        }
    });
    println!("backends: {}", runs.len());
}

/// The light the walls send on, taken at places, is as bright as the traced one, which goes on from wall to wall.
#[test]
fn light_goes_from_wall_to_wall_as_often_as_when_traced() {
    let (scene, list) = room(false);
    let room = (scene, list);
    let options = PathOptions {
        samples: 8,
        ..PathOptions::default()
    };
    let reference = encode(&traced(&room, &options, 8));
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let frame = Frame3d {
            scene: &room.0,
            list: &room.1,
            view: view(),
            time: 0.0,
            options: Options3d {
                lighting: true,
                open_light: true,
                point_shadow_res: 1024,
                probe: Some(Probe {
                    room: None,
                    strength: 1.0,
                }),
                ..Options3d::default()
            },
            palette: None,
        };
        let places = Places {
            lo: Vec3::new(0.4, 0.4, 0.4),
            hi: Vec3::new(3.6, 2.1, 3.6),
            count: [4, 3, 5],
        };
        let linear = |c: u8| Srgba8::rgb(c, c, c).to_linear().r;
        let mut bright = |rounds: u32| {
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.take_probe(&mut cmd, &frame, 128).expect("probe");
            r.take_light(&mut cmd, &frame, &places, rounds * places.len())
                .expect("light");
            cmd.submit_and_wait().unwrap();
            let seen = draw(gpu, &mut r, &Frame3d { time: 9.0, ..frame }, &target);
            common::render3d::look(&format!("path_places_{rounds}"), &seen, W);
            // fields of 20 x 20 pixels, in which the noise of the traced picture is gone
            let field = |picture: &[u8], f: usize| -> f32 {
                let (x, y) = (f % (W / 20) * 20, f / (W / 20) * 20);
                let rows = (y..y + 20).flat_map(|y| &picture[4 * (y * W + x)..][..80]);
                rows.enumerate()
                    .filter(|(k, _)| k % 4 < 3)
                    .map(|(_, c)| linear(*c))
                    .sum()
            };
            let fields = (0..W * H / 400).map(|f| (field(&seen, f), field(&reference, f)));
            let (sum, want, off) = fields.fold((0.0, 0.0, 0.0), |(s, w, o), (a, b)| {
                (s + a, w + b, o + (a - b).abs())
            });
            (sum / want, off / want)
        };
        let (once, all) = (bright(1), bright(4));
        println!(
            "brightness and error against the traced picture: once {once:.3?}, on and on {all:.3?}"
        );
        assert!((all.0 - 1.0).abs() < 0.1, "{all:?}");
        assert!(all.1 < 0.15, "{all:?}");
    });
}
