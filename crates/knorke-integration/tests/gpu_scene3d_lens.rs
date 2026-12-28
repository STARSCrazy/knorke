//! The lens of the GPU 3D renderer (3D-3 C17): exposure that follows the picture over time, and blur of what lies
//! far behind the thing in focus; and what else happens to the finished picture (docs/3d/unreal/lens.md).
//!
//! With `KNORKE_LOOK` set each feature writes a picture to look at into `target/look`.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::on_each_backend;
use knorke_math::srgb_to_linear;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Palette, Scene3d, Vec3, Vertex};
use knorke_render3d::{Exposure, Film, Focus, Frame3d, Options3d, Outlines, Renderer3d};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;

/// Upright squares before the default camera: grey of the texels, texels a side, half its width, middle x, depth.
fn scene(squares: &[(&[u8], f32, f32, f32)]) -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    let mut list = DrawList::new();
    for &(greys, half, x, depth) in squares {
        let texels: Vec<u8> = greys.iter().flat_map(|&g| [g, g, g, 255]).collect();
        let texture = Texture::from_rgba(greys.len(), 1, &texels).unwrap();
        let texture = scene.textures.add(texture);
        let corner = |u: f32, v: f32| Vertex {
            x: x + half * (2.0 * u - 1.0),
            y: half * (1.0 - 2.0 * v),
            z: -depth,
            u,
            v,
        };
        let [a, b, c, d] = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(u, v)| corner(u, v));
        let mesh = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
    }
    (scene, list)
}

fn frame<'a>(scene: &'a Scene3d, list: &'a DrawList, time: f64, options: Options3d) -> Frame3d<'a> {
    Frame3d {
        scene,
        list,
        view: View::new(&Camera::default(), W, H, 0.0),
        time,
        options,
        palette: None,
    }
}

/// A yard to look at: a chequered floor to the horizon, a row of coloured blocks from near to far and, high
/// above, small lamps as bright as white gets.
#[allow(clippy::disallowed_methods, reason = "a picture to look at")]
fn yard() -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    let mut list = DrawList::new();
    let paint = |scene: &mut Scene3d, texels: &[[u8; 3]]| {
        let side = texels.len().isqrt();
        let texels: Vec<u8> = texels
            .iter()
            .flat_map(|t| [t[0], t[1], t[2], 255])
            .collect();
        let texture = Texture::from_rgba(side, side, &texels).unwrap();
        scene.textures.add(texture)
    };
    let mut quad =
        |scene: &mut Scene3d, texture: i32, light: f32, corners: [[f32; 3]; 4], repeat: f32| {
            let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            let v = |k: usize| {
                let ([x, y, z], [u, v]) = (corners[k], uv[k].map(|c| c * repeat));
                Vertex { x, y, z, u, v }
            };
            let mesh = scene.meshes.insert(Mesh::new(&[0, 1, 2, 0, 2, 3].map(v)));
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, light, false)));
        };
    let stone = paint(
        &mut scene,
        &[[90, 86, 80], [60, 58, 56], [60, 58, 56], [90, 86, 80]],
    );
    // tiles of their own, a texture on a mesh ends at its edge
    for k in 0..40 * 40 {
        let (x, z) = ((k % 40) as f32 * 2.0 - 40.0, 2.0 - (k / 40) as f32 * 2.0);
        let floor = [[x, z - 2.0], [x + 2.0, z - 2.0], [x + 2.0, z], [x, z]];
        quad(&mut scene, stone, 1.0, floor.map(|[x, z]| [x, 0.0, z]), 1.0);
    }
    let colours = [
        [190, 60, 50],
        [70, 140, 190],
        [210, 170, 70],
        [80, 160, 90],
        [170, 90, 170],
    ];
    for (k, colour) in colours.into_iter().enumerate() {
        let paint = paint(&mut scene, &[colour]);
        let (x, z) = (
            -0.75 + 1.1 * k as f32 - if k > 0 { 1.4 } else { 0.0 },
            -0.9 - 2.2 * k as f32,
        );
        let (r, turn) = (0.35 + 0.09 * k as f32, 0.4 + 0.5 * k as f32);
        let at = |a: f32| [x + r * (turn + a).cos(), z + r * (turn + a).sin()];
        let top = 1.0 + 0.45 * k as f32;
        for side in 0..4 {
            let [a, b] = [0.0, 1.0].map(|n| at((side as f32 + n) * std::f32::consts::FRAC_PI_2));
            let wall = [
                [a[0], top, a[1]],
                [b[0], top, b[1]],
                [b[0], 0.0, b[1]],
                [a[0], 0.0, a[1]],
            ];
            quad(&mut scene, paint, [0.5, 0.75, 1.0, 0.65][side], wall, 1.0);
        }
        let lid = [0.0, 1.0, 2.0, 3.0].map(|n| at(n * std::f32::consts::FRAC_PI_2));
        quad(&mut scene, paint, 1.15, lid.map(|[x, z]| [x, top, z]), 1.0);
    }
    let lamp = paint(&mut scene, &[[255, 236, 200]]);
    for (x, y, z, r) in [
        (-2.6, 3.4, -9.0, 0.09),
        (1.6, 3.1, -7.0, 0.05),
        (4.6, 4.4, -12.0, 0.12),
    ] {
        let square = [
            [x - r, y + r, z],
            [x + r, y + r, z],
            [x + r, y - r, z],
            [x - r, y - r, z],
        ];
        quad(&mut scene, lamp, 1.0, square, 1.0);
    }
    (scene, list)
}

/// Draws the yard for `target/look/<name>.png` on Vulkan, if `KNORKE_LOOK` is set. `before` readies the renderer.
fn look<'d>(
    gpu: knorke_gpu::Gpu<'d>,
    packs: &knorke_gpu::ShaderPacks,
    name: &str,
    options: Options3d,
    before: impl FnOnce(&mut Renderer3d<'d>, &mut dyn FnMut(&mut Renderer3d<'d>, f32)),
) {
    if std::env::var_os("KNORKE_LOOK").is_none()
        || packs.format() != Some(knorke_gpu::kpak::ShaderFormat::Spirv)
    {
        return;
    }
    let (w, h) = (960, 540);
    let target = hdr_target(gpu, w, h);
    let (scene, list) = yard();
    let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let shot = |r: &mut Renderer3d<'d>, yaw: f32| {
        let camera = Camera {
            position: Vec3::new(0.0, 1.3, 1.0),
            yaw,
            ..Camera::default()
        };
        let frame = Frame3d {
            view: View::new(&camera, w, h, 0.0),
            ..frame(&scene, &list, 0.0, options)
        };
        draw(gpu, r, &frame, &target)
    };
    before(&mut r, &mut |r, yaw| {
        shot(r, yaw);
    });
    let picture = shot(&mut r, 0.0);
    let dir = knorke_gpu::test_support::workspace_root().join("target/look");
    std::fs::create_dir_all(&dir).unwrap();
    common::save_png(&dir.join(format!("{name}.png")), w, h, &picture, 1);
}

/// The red channel in the middle row.
fn row(picture: &[u8]) -> Vec<u8> {
    let row = &picture[4 * W * (H / 2)..][..4 * W];
    row.iter().step_by(4).copied().collect()
}

#[test]
fn the_eye_gets_used_to_the_light() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let with = |factor| Options3d {
            exposure: Some(Exposure {
                aim: 0.1,
                factor,
                seconds: 1.0,
            }),
            ..Options3d::default()
        };
        let middle = |p: &[u8]| row(p)[W / 2];
        // a dark wall and a bright one, one at a time
        let (walls, both) = scene(&[(&[30], 9.0, 0.0, 2.0), (&[230], 9.0, 0.0, 2.0)]);
        let [dark, bright] = [0, 1].map(|k| {
            let mut list = DrawList::new();
            list.push(both.items()[k]);
            list
        });
        let mut plain = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let before = draw(
            gpu,
            &mut plain,
            &frame(&walls, &dark, 0.0, Options3d::default()),
            &target,
        );
        assert!(
            draw(
                gpu,
                &mut plain,
                &frame(&walls, &dark, 0.0, with((1.0, 1.0))),
                &target
            ) == before,
            "factor 1 leaves the picture as it is"
        );
        let options = with((1.0, 3.0));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let first = middle(&draw(
            gpu,
            &mut r,
            &frame(&walls, &dark, 5.0, options),
            &target,
        ));
        assert!(first > 45, "the first picture is used to the dark: {first}");

        // from the bright wall to the dark one the eye opens bit by bit
        let mut lit = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        draw(
            gpu,
            &mut lit,
            &frame(&walls, &bright, 0.0, options),
            &target,
        );
        let mut opening = Vec::new();
        for k in 0..6 {
            let time = 0.5 * f64::from(k);
            opening.push(middle(&draw(
                gpu,
                &mut lit,
                &frame(&walls, &dark, time, options),
                &target,
            )));
        }
        assert_eq!(
            opening[0],
            middle(&before),
            "no time has passed: {opening:?}"
        );
        assert!(
            opening.is_sorted() && opening[1] < opening[5],
            "{opening:?}"
        );
        assert!(opening[5] > 40, "after a while: {opening:?}");

        // white stays white however far the eye is open
        let sign = scene(&[(&[20], 9.0, 0.0, 2.0), (&[255], 0.05, 0.0, 1.0)]);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let signed = row(&draw(
            gpu,
            &mut r,
            &frame(&sign.0, &sign.1, 0.0, options),
            &target,
        ));
        assert!(
            signed[W / 2] >= 254 && signed[8] > 30,
            "{} {}",
            signed[W / 2],
            signed[8]
        );
    });
}

#[test]
fn a_film_has_dark_corners_and_grain() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let wall = scene(&[(&[128], 9.0, 0.0, 2.0)]);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |rim, grain, time| {
            let options = Options3d {
                film: Some(Film { rim, grain }),
                ..Options3d::default()
            };
            draw(
                gpu,
                &mut r,
                &frame(&wall.0, &wall.1, time, options),
                &target,
            )
        };
        let plain = shot(0.0, 0.0, 0.0);
        assert!(row(&plain).iter().all(|&v| v == 128), "neither: as it is");
        let dark = shot(0.8, 0.0, 0.0);
        let (corner, middle) = (dark[0], row(&dark)[W / 2]);
        assert!(
            corner < 70 && middle == 128,
            "{corner} in the corner, {middle}"
        );
        let grain = shot(0.0, 0.1, 0.0);
        let red: Vec<f64> = grain.iter().step_by(4).map(|&v| f64::from(v)).collect();
        let mean = red.iter().sum::<f64>() / red.len() as f64;
        assert!((mean - 128.0).abs() < 2.0, "as bright on average: {mean}");
        assert!(red.iter().any(|v| *v > 134.0) && red.iter().any(|v| *v < 122.0));
        assert!(shot(0.0, 0.1, 0.01) == grain, "one picture of the film");
        assert!(shot(0.0, 0.1, 0.05) != grain, "and the next");
    });
}

#[test]
fn what_lies_far_behind_is_blurred_and_what_is_near_is_not() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // stripes far away behind the left half of a white board near by
        let stripes: Vec<u8> = (0..64).map(|k| if k % 2 == 0 { 0 } else { 160 }).collect();
        let yard = scene(&[(&stripes, 20.0, 0.0, 20.0), (&[255], 0.5, 0.5, 1.0)]);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |blur: Option<f32>, outlines: Option<Outlines>| {
            let options = Options3d {
                focus: blur.map(|blur| Focus {
                    distance: 1.2,
                    blur,
                    near: 0.0,
                }),
                outlines,
                ..Options3d::default()
            };
            draw(gpu, &mut r, &frame(&yard.0, &yard.1, 0.0, options), &target)
        };
        let sharp = shot(None, None);
        assert!(shot(Some(0.0), None) == sharp, "no blur leaves the picture");
        let (sharp, soft) = (row(&sharp), row(&shot(Some(0.06), None)));
        let spread = |r: &[u8]| {
            let part = &r[20..W / 2 - 20];
            part.iter().max().unwrap() - part.iter().min().unwrap()
        };
        assert!(spread(&sharp) > 150 && spread(&soft) < 60, "{soft:?}");
        // the board keeps its edge and none of its white runs out
        let edge = sharp.iter().position(|&v| v == 255).unwrap();
        assert!(edge.abs_diff(W / 2) < 2);
        assert!(soft[edge..edge + 60].iter().all(|&v| v == 255), "{soft:?}");
        assert!(soft[edge - 12..edge].iter().all(|&v| v < 165), "{soft:?}");
        // before the look pass: its lines are drawn over the blur
        let lined = row(&shot(Some(0.06), Some(Outlines::default())));
        assert!(spread(&lined) < 60 && lined != soft, "{lined:?}");
    });
}

#[test]
fn a_slanted_edge_loses_its_steps_and_nothing_else_changes() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // a white board whose left edge leans over the dark wall
        let (mut yard, mut list) = scene(&[(&[60], 9.0, 0.0, 4.0)]);
        let white = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        let white = yard.textures.add(white);
        let v = |x, y| Vertex {
            x,
            y,
            z: -2.0,
            u: 0.0,
            v: 0.0,
        };
        let board = [
            v(-0.1, 2.0),
            v(2.0, 2.0),
            v(2.0, -2.0),
            v(-0.1, 2.0),
            v(2.0, -2.0),
            v(0.1, -2.0),
        ];
        let board = yard.meshes.insert(Mesh::new(&board));
        list.push(DrawItem::Mesh(board, MeshDraw::new(white, 1.0, false)));
        let palette = Palette::new(&[60, 60, 60, 255, 255, 255, 150, 150, 150]).unwrap();
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |smooth_edges, quantize| {
            let options = Options3d {
                smooth_edges,
                quantize,
                ..Options3d::default()
            };
            let frame = Frame3d {
                palette: Some(&palette),
                ..frame(&yard, &list, 0.0, options)
            };
            draw(gpu, &mut r, &frame, &target)
        };
        let (hard, soft) = (shot(false, false), shot(true, false));
        // the edge crosses the middle of the picture and leans by 0.05 a pixel
        let edge = |y: usize| W as f32 / 2.0 + (y as f32 + 0.5 - H as f32 / 2.0) * 0.05;
        // how far off the edge is where a row's share of white puts it
        let dark = srgb_to_linear(60.0 / 255.0);
        let off = |picture: &[u8]| {
            let of = |y: usize| {
                let row = &picture[4 * W * y..][..4 * W];
                let light = |v: u8| (srgb_to_linear(f32::from(v) / 255.0) - dark) / (1.0 - dark);
                let white: f32 = row.iter().step_by(4).map(|&v| light(v)).sum();
                (W as f32 - white - edge(y)).abs()
            };
            (10..H - 10).map(of).sum::<f32>() / (H - 20) as f32
        };
        let (steps, smooth) = (off(&hard), off(&soft));
        assert!(steps > 0.2 && smooth < 0.4 * steps, "{steps} {smooth}");
        for (i, (a, b)) in hard.chunks(4).zip(soft.chunks(4)).enumerate() {
            let (x, y) = (i % W, i / W);
            assert!(a == b || (x as f32 + 0.5 - edge(y)).abs() < 2.0, "{x} {y}");
        }
        assert!(
            shot(true, true) == shot(false, true),
            "a palette stays hard"
        );
        for on in [false, true] {
            let options = Options3d {
                smooth_edges: on,
                ..Options3d::default()
            };
            look(
                gpu,
                packs,
                ["edges_off", "edges"][usize::from(on)],
                options,
                |_, _| (),
            );
        }
    });
}

#[test]
fn what_is_close_before_the_eye_blurs_over_the_sharp_things_behind_its_edge() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // stripes in focus behind a white board close to the eye that covers the right half
        let stripes: Vec<u8> = (0..64).map(|k| if k % 2 == 0 { 60 } else { 90 }).collect();
        let yard = scene(&[(&stripes, 3.0, 0.0, 2.0), (&[255], 2.0, 2.0, 0.5)]);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |near: f32| {
            let options = Options3d {
                focus: Some(Focus {
                    distance: 2.5,
                    blur: 0.06,
                    near,
                }),
                ..Options3d::default()
            };
            row(&draw(
                gpu,
                &mut r,
                &frame(&yard.0, &yard.1, 0.0, options),
                &target,
            ))
        };
        let (sharp, soft) = (shot(0.0), shot(1.5));
        assert!(shot(0.4) == sharp, "nothing is nearer than that");
        // it spreads by 0.06 of the height, 12 pixels, to both sides of its edge
        let middle = W / 2;
        assert_eq!((sharp[middle - 1] < 100, sharp[middle]), (true, 255));
        assert!(sharp[..middle - 15] == soft[..middle - 15], "{soft:?}");
        assert!(soft[middle + 15..].iter().all(|&v| v == 255), "{soft:?}");
        let over = &soft[middle - 15..middle + 15];
        let jump = over.windows(2).map(|w| w[0].abs_diff(w[1])).max().unwrap();
        assert!(jump < 45, "no hard line is left: {jump} {over:?}");
        assert!((120..220).contains(&soft[middle]), "{over:?}");
        let options = Options3d {
            focus: Some(Focus {
                distance: 4.5,
                blur: 0.03,
                near: 3.0,
            }),
            ..Options3d::default()
        };
        look(gpu, packs, "focus_near", options, |_, _| ());
    });
}
