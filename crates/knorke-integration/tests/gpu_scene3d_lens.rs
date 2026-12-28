//! The lens of the GPU 3D renderer (3D-3 C17): exposure that follows the picture over time, and blur of what lies
//! far behind the thing in focus; and what else happens to the finished picture (docs/3d/unreal/lens.md).
//!
//! With `KNORKE_LOOK` set each feature writes a picture to look at into `target/look`.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, ShaderPacks};
use knorke_math::srgb_to_linear;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Palette, Scene3d, Vec3, Vertex};
use knorke_render3d::{
    Exposure, Film, Flare, Focus, Frame3d, Inspect, Lut, Options3d, Outlines, RENDER3D_EFFECT,
    Renderer3d, Upscaler,
};
use knorke_scene3d::Skin;

use common::render3d::{draw, draw_hdr, hdr_target};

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
fn yard_to_look_at() -> (Scene3d, DrawList) {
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
    let (scene, list) = yard_to_look_at();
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
    save_look(name, w, h, &picture);
}

fn save_look(name: &str, w: usize, h: usize, picture: &[u8]) {
    let dir = knorke_gpu::test_support::workspace_root().join("target/look");
    std::fs::create_dir_all(&dir).unwrap();
    common::save_png(&dir.join(format!("{name}.png")), w, h, picture, 1);
}

/// The `k`th of the squares alone. A renderer draws one scene, so what is to differ lies in one.
fn one(squares: &DrawList, k: usize) -> DrawList {
    let mut list = DrawList::new();
    list.push(squares.items()[k]);
    list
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
        let [dark, bright] = [0, 1].map(|k| one(&both, k));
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
        // another pass over the picture from now on is no reason to start anew
        let mut lit = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let smooth = Options3d {
            smooth_edges: true,
            ..options
        };
        for (list, options) in [(&bright, options), (&dark, smooth)] {
            let frame = frame(&walls, list, 0.0, options);
            opening.push(middle(&draw(gpu, &mut lit, &frame, &target)));
        }
        assert_eq!(opening[7], opening[0], "{opening:?}");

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
                film: Some(Film {
                    rim,
                    grain,
                    ..Film::default()
                }),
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
        // nor if the stripes are a little too near themselves
        for picture in [&soft, &shot(2.5)] {
            let over = &picture[middle - 15..middle + 15];
            let jump = over.windows(2).map(|w| w[0].abs_diff(w[1])).max().unwrap();
            assert!(jump < 45, "no hard line is left: {jump} {over:?}");
            assert!(over[19] < 240, "it thins out on its own side too: {over:?}");
        }
        assert!((120..220).contains(&soft[middle]), "{soft:?}");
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

#[test]
fn a_cheap_lens_parts_the_colours_towards_the_corners() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // where red, green and blue of a white board begin, in the middle and 0.8 left of it at depth 1
        let (yard, boards) = scene(&[(&[255], 2.0, 2.0, 1.0), (&[255], 2.0, 1.2, 1.0)]);
        let mut edges = |board: usize| {
            let list = one(&boards, board);
            let options = Options3d {
                film: Some(Film {
                    fringe: 0.03,
                    ..Film::default()
                }),
                ..Options3d::default()
            };
            let picture = draw(gpu, &mut r, &frame(&yard, &list, 0.0, options), &target);
            let middle = &picture[4 * W * (H / 2)..][..4 * W];
            [0, 1, 2].map(|c| {
                let mut row = middle.iter().skip(c).step_by(4);
                row.position(|&v| v > 188).unwrap()
            })
        };
        let [red, green, blue] = edges(0);
        assert!(red.abs_diff(green) <= 1 && blue.abs_diff(green) <= 1);
        // 6 pixels in the corners, with the square of the way from the middle
        let [red, green, blue] = edges(1);
        let far = (W as f32 / 2.0 - green as f32) / 188.7;
        let want = 6.0 * far * far;
        for off in [red as f32 - green as f32, green as f32 - blue as f32] {
            assert!((off - want).abs() < 1.1, "{red} {green} {blue}, not {want}");
        }
        assert!(want > 2.0, "{want}");
    });
}

#[test]
fn bright_light_flares_in_the_lens_and_dull_light_does_not() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // a wall, a lamp 80 pixels left of the middle, and one of 2 x 2 pixels in eight places
        let pixel = 1.0 / 173.2;
        let mut things: Vec<(&[u8], f32, f32, f32)> = vec![(&[90, 200], 9.0, 0.0, 2.0)];
        things.push((&[255], 0.03, -0.462, 1.0));
        things.extend((0..8).map(|k| (&[255][..], pixel, (k as f32 - 60.0) * pixel, 1.0)));
        things.push((&[255], 0.01, 0.0, 1.0));
        let (yard, things) = scene(&things);
        let (wall, lamp) = (0, 1);
        let mut shot = |thing: usize, flare: Option<Flare>| {
            let list = one(&things, thing);
            let options = Options3d {
                flare,
                ..Options3d::default()
            };
            draw(gpu, &mut r, &frame(&yard, &list, 0.0, options), &target)
        };
        let clean = Flare {
            glow: 0.0,
            ghosts: 0.0,
            halo: 0.0,
            dirt: 0.0,
            ..Flare::default()
        };
        assert!(
            shot(wall, Some(Flare::default())) == shot(wall, None),
            "what is duller than the threshold does not flare"
        );
        let dark = shot(lamp, None);
        assert!(shot(lamp, Some(clean)) == dark, "nothing of it asked for");
        let glow = row(&shot(lamp, Some(Flare { glow: 1.0, ..clean })));
        let at = W / 2 - 80;
        assert!(
            glow[at + 8] > glow[at + 12] && glow[at + 12] > 10,
            "{glow:?}"
        );
        assert!(
            glow[W / 2..].iter().all(|&v| v == 0),
            "it stays around the lamp"
        );
        // the first ghost, on the other side and nearer to the middle
        let ghost = row(&shot(
            lamp,
            Some(Flare {
                ghosts: 1.0,
                ..clean
            }),
        ));
        assert!(
            ghost[W / 2 + 35] > 30 && ghost[..70].iter().all(|&v| v == 0),
            "{ghost:?}"
        );
        // the ring stands 0.42 of the height, 84 pixels, off the lamp on the way through the middle
        let halo = row(&shot(lamp, Some(Flare { halo: 1.0, ..clean })));
        assert!(halo[W / 2 + 14] > 10 && halo[W / 2 + 60] == 0, "{halo:?}");
        // dirt shows where the glow is and nowhere else
        let [clean_glass, dirty] = [0.0, 4.0].map(|dirt| {
            let flare = Flare {
                glow: 1.0,
                dirt,
                ..clean
            };
            shot(lamp, Some(flare))
        });
        let brighter = clean_glass
            .iter()
            .zip(&dirty)
            .filter(|(a, b)| a < b)
            .count();
        assert!(brighter > 300, "{brighter}");
        for (i, (a, b)) in clean_glass.chunks(4).zip(dirty.chunks(4)).enumerate() {
            assert!(a[0] > 0 || b[0] < 8, "dirt in the dark at {i}");
        }
        // a lamp of 2 x 2 pixels gives as much light wherever it stands
        let light: Vec<f32> = (2..10)
            .map(|lamp| {
                let flare = Flare { glow: 8.0, ..clean };
                let lit = shot(lamp, Some(flare));
                let red = lit.iter().step_by(4).filter(|v| **v < 250);
                red.map(|&v| srgb_to_linear(f32::from(v) / 255.0)).sum()
            })
            .collect();
        let (low, high) = light.iter().fold((f32::MAX, 0.0), |(l, h), &v| {
            (if v < l { v } else { l }, if v > h { v } else { h })
        });
        assert!(low > 0.9 * high && low > 1.0, "{light:?}");
        // and in a picture 2160 high, whose glow reaches 214 pixels, it fades evenly
        let large = hdr_target(gpu, 480, 2160);
        let middle = one(&things, 10);
        let glowing = Options3d {
            flare: Some(Flare { glow: 1.0, ..clean }),
            ..Options3d::default()
        };
        let frame = Frame3d {
            view: View::new(&Camera::default(), 480, 2160, 0.0),
            ..frame(&yard, &middle, 0.0, glowing)
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        draw_hdr(gpu, &mut r, &frame, &large);
        let picture = read_texture(gpu, large.texture_ref());
        let fading: Vec<f32> = (0..100)
            .map(|x| 8 * (480 * 1080 + 264 + 2 * x))
            .map(|at| half_to_f32(u16::from_le_bytes([picture[at], picture[at + 1]])))
            .collect();
        assert!(
            fading[0] > 1e-4 && fading.is_sorted_by(|a, b| a >= b),
            "{fading:?}"
        );
        let options = Options3d {
            flare: Some(Flare::default()),
            film: Some(Film {
                fringe: 0.004,
                ..Film::default()
            }),
            ..Options3d::default()
        };
        look(gpu, packs, "flare", options, |_, _| ());
        let strong = Flare {
            glow: 4.0,
            ghosts: 2.0,
            halo: 1.0,
            ..Flare::default()
        };
        let options = Options3d {
            flare: Some(strong),
            ..options
        };
        look(gpu, packs, "flare_strong", options, |_, _| ());
    });
}

#[test]
fn a_moving_camera_blurs_and_a_standing_or_jumping_one_does_not() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // stripes 9 pixels wide at depth 3 behind a narrow board at depth 1
        let stripes: Vec<u8> = (0..64).map(|k| if k % 2 == 0 { 40 } else { 200 }).collect();
        let yard = scene(&[(&stripes, 5.0, 0.0, 3.0), (&[255], 0.1, 0.0, 1.0)]);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // each frame a sixtieth of a second after the last
        let mut frames = 0;
        let mut shot = |x: f32, yaw: f32, motion_blur: f32| {
            let camera = Camera {
                position: Vec3::new(x, 0.0, 0.0),
                yaw,
                ..Camera::default()
            };
            frames += 1;
            let options = Options3d {
                motion_blur,
                ..Options3d::default()
            };
            let frame = Frame3d {
                view: View::new(&camera, W, H, 0.0),
                ..frame(&yard.0, &yard.1, f64::from(frames) / 60.0, options)
            };
            draw(gpu, &mut r, &frame, &target)
        };
        let turned = shot(0.0, 0.3, 0.0);
        assert!(shot(0.0, 0.3, 0.5) == turned, "nothing before the first");
        assert!(shot(0.0, 0.3, 0.5) == turned, "a standing camera");
        let contrast = |r: &[u8]| r.iter().max().unwrap() - r.iter().min().unwrap();
        // a turn of 0.1 is some 17 pixels, a light and a dark stripe
        let sharp = shot(0.0, 0.2, 0.0);
        shot(0.0, 0.3, 0.5);
        let soft = shot(0.0, 0.2, 1.0);
        let part = |p: &[u8]| contrast(&row(p)[10..80]);
        assert!(part(&sharp) == 160 && part(&soft) < 60, "{}", part(&soft));
        // to the side the board goes three times as far as the stripes
        shot(0.0, 0.0, 0.5);
        let aside = row(&shot(0.03, 0.0, 0.5));
        let hard = row(&shot(0.03, 0.0, 0.0));
        let mixed = |r: &[u8], from: usize, to: usize| {
            let known = |v: &&u8| [40, 200, 255].iter().all(|k| v.abs_diff(*k) > 3);
            r[from..to].iter().filter(known).count()
        };
        assert_eq!(mixed(&hard, 0, W), 0);
        // the board's right edge at 172
        let edge = mixed(&aside, 169, 176);
        assert!((2..6).contains(&edge), "{edge}: {aside:?}");
        assert_eq!(contrast(&aside[20..100]), 160, "{aside:?}");
        // a cut to another place, and to another way to look
        let there = shot(1.5, 1.2, 0.0);
        shot(1.5, -0.2, 0.5);
        assert!(shot(1.5, 1.2, 0.5) == there, "a cut");
        let options = Options3d {
            motion_blur: 0.5,
            ..Options3d::default()
        };
        look(gpu, packs, "motion_turn", options, |r, shot| shot(r, 0.08));
    });
}

/// The mesh of the `k`th draw, moved by `by`.
fn push_aside(scene: &mut Scene3d, list: &DrawList, k: usize, by: Vec3) {
    let DrawItem::Mesh(mesh, _) = list.items()[k] else {
        unreachable!("a mesh")
    };
    let mesh = scene.meshes.get_mut(mesh).unwrap();
    let moved = |v: &Vertex| Vertex {
        x: v.x + by.x,
        y: v.y + by.y,
        z: v.z + by.z,
        ..*v
    };
    let moved: Vec<Vertex> = mesh.vertices().iter().map(moved).collect();
    mesh.set_vertices(&moved);
}

#[test]
fn a_thing_that_moves_by_itself_blurs_and_what_keeps_up_with_the_camera_does_not() {
    on_each_backend(moves_by_itself);
}

fn moves_by_itself<'d>(gpu: Gpu<'d>, packs: &ShaderPacks) {
    let target = hdr_target(gpu, W, H);
    let new = || Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let half_open = Options3d {
        motion_blur: 0.5,
        ..Options3d::default()
    };
    let mut frames = 0;
    // each frame a sixtieth of a second after the last, seen from x
    let mut shot =
        |r: &mut Renderer3d<'d>, yard: (&Scene3d, &DrawList), x: f32, options: Options3d| {
            let camera = Camera {
                position: Vec3::new(x, 0.0, 0.0),
                ..Camera::default()
            };
            frames += 1;
            let frame = Frame3d {
                view: View::new(&camera, W, H, 0.0),
                ..frame(yard.0, yard.1, f64::from(frames) / 60.0, options)
            };
            draw(gpu, r, &frame, &target)
        };
    let aside = |x: f32| Vec3::new(x, 0.0, 0.0);
    // a dark wall and before it a bright board 69 pixels wide
    let mut yard = scene(&[(&[40], 5.0, 0.0, 3.0), (&[255], 0.2, 0.0, 1.0)]);
    let mut r = new();
    let start = shot(&mut r, (&yard.0, &yard.1), 0.0, half_open);
    assert!(
        shot(&mut r, (&yard.0, &yard.1), 0.0, half_open) == start,
        "all things stand"
    );
    // 26 pixels to the right, half of them while the shutter is open
    push_aside(&mut yard.0, &yard.1, 1, aside(0.15));
    let soft = shot(&mut r, (&yard.0, &yard.1), 0.0, half_open);
    let after = shot(&mut r, (&yard.0, &yard.1), 0.0, half_open);
    let mut plain = new();
    let hard = shot(&mut plain, (&yard.0, &yard.1), 0.0, Options3d::default());
    assert!(after == hard, "it stands again");
    assert!(
        shot(&mut plain, (&yard.0, &yard.1), 0.0, half_open) == hard,
        "a first frame"
    );
    let line = row(&soft);
    let light = |x: usize| {
        let [v, dark] = [line[x], 40].map(|v| srgb_to_linear(f32::from(v) / 255.0));
        (v - dark) / (1.0 - dark)
    };
    for (edge, sign) in [(151, 1), (221, -1)] {
        let ramp: Vec<f32> = (-9..9).map(|k| light((edge + sign * k) as usize)).collect();
        assert!(ramp.is_sorted_by(|a, b| *a <= b + 0.01), "{ramp:?}");
        let mixed = ramp.iter().filter(|v| (0.01..0.99).contains(*v)).count();
        assert!((11..=15).contains(&mixed), "{mixed}: {ramp:?}");
        assert!((0.35..0.65).contains(&ramp[9]), "{ramp:?}");
    }
    for (i, (a, b)) in soft.chunks(4).zip(hard.chunks(4)).enumerate() {
        let (x, y) = (i % W, i / W);
        let near = (142..230).contains(&x) && (64..136).contains(&y);
        assert!(near || a == b, "the wall at {x} {y}");
    }
    // pictures of the probe and an inspection between two frames see the new place first
    push_aside(&mut yard.0, &yard.1, 1, aside(-0.15));
    shot(&mut r, (&yard.0, &yard.1), 0.0, half_open);
    push_aside(&mut yard.0, &yard.1, 1, aside(0.15));
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    let around = frame(&yard.0, &yard.1, 0.0, half_open);
    r.take_probe(&mut cmd, &around, 16).expect("probe");
    cmd.submit_and_wait().unwrap();
    let inspected = Options3d {
        inspect: Some(Inspect::Depth),
        ..half_open
    };
    assert!(
        shot(&mut r, (&yard.0, &yard.1), 0.0, inspected)
            == shot(&mut plain, (&yard.0, &yard.1), 0.0, inspected),
        "an inspection is sharp"
    );
    assert!(
        shot(&mut r, (&yard.0, &yard.1), 0.0, half_open) == soft,
        "undisturbed"
    );
    // a cut of the camera, and a thing that was away
    push_aside(&mut yard.0, &yard.1, 1, aside(0.05));
    let cut = shot(&mut r, (&yard.0, &yard.1), 3.5, half_open);
    assert!(cut == shot(&mut plain, (&yard.0, &yard.1), 3.5, Options3d::default()));
    shot(&mut r, (&yard.0, &one(&yard.1, 0)), 0.0, half_open);
    push_aside(&mut yard.0, &yard.1, 1, aside(-0.05));
    assert!(
        shot(&mut r, (&yard.0, &yard.1), 0.0, half_open) == hard,
        "it was not there before"
    );
    let DrawItem::Mesh(board, _) = yard.1.items()[1] else {
        unreachable!("a mesh")
    };
    let board = yard.0.meshes.get_mut(board).unwrap();
    board.set_vertices(&[board.vertices(), &board.vertices()[..3]].concat());
    push_aside(&mut yard.0, &yard.1, 1, aside(0.05));
    let hard = shot(&mut plain, (&yard.0, &yard.1), 0.0, Options3d::default());
    assert!(
        shot(&mut r, (&yard.0, &yard.1), 0.0, half_open) == hard,
        "as many vertices as before"
    );
    // without blur nothing is kept
    let named = |r: &Renderer3d<'_>, name| {
        let list = r.memory();
        list.iter().filter(|m| m.name == name).count()
    };
    assert_eq!((named(&r, "mesh"), named(&r, "ways")), (3, 1));
    assert!(shot(&mut r, (&yard.0, &yard.1), 0.0, Options3d::default()) == hard);
    assert_eq!((named(&r, "mesh"), named(&r, "ways")), (2, 0));

    // stripes 9 pixels wide that go two of them far, and a board that goes with the camera
    let stripes: Vec<u8> = (0..64).map(|k| if k % 2 == 0 { 40 } else { 200 }).collect();
    let mut yard = scene(&[(&stripes, 5.0, 0.0, 3.0), (&[255], 0.2, 0.0, 1.0)]);
    let mut r = new();
    shot(&mut r, (&yard.0, &yard.1), 0.0, half_open);
    push_aside(&mut yard.0, &yard.1, 1, aside(0.6));
    let [line, sharp] = [half_open, Options3d::default()]
        .map(|options| row(&shot(&mut r, (&yard.0, &yard.1), 0.6, options)));
    let board = 126..194;
    assert!(board.clone().all(|x| sharp[x] == 255));
    assert!(board.clone().all(|x| line[x] == 255), "{line:?}");
    assert!(line[..125].iter().chain(&line[196..]).all(|&v| v <= 200));
    let contrast = |r: &[u8]| r.iter().max().unwrap() - r.iter().min().unwrap();
    for part in [20..124, 196..300] {
        assert_eq!(contrast(&sharp[part.clone()]), 160);
        assert!(contrast(&line[part]) < 60, "{line:?}");
    }
    look_at_moving(gpu, packs);
}

/// The yard for `target/look`, if `KNORKE_LOOK` is set: of the coloured blocks one goes to the right, one rises, one
/// turns and one stands, once before a standing camera and once before one that goes along with the first.
#[allow(clippy::disallowed_methods, reason = "a picture to look at")]
fn look_at_moving(gpu: Gpu<'_>, packs: &ShaderPacks) {
    if std::env::var_os("KNORKE_LOOK").is_none() {
        return;
    }
    let (w, h) = (960, 540);
    let target = hdr_target(gpu, w, h);
    let format = packs.format().expect("a format").tag();
    for (name, follows) in [("motion_own", 0.0), ("motion_follow", 1.0)] {
        let (mut yard, list) = yard_to_look_at();
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut picture = Vec::new();
        for k in 0..2 {
            let camera = Camera {
                position: Vec3::new(0.12 * follows * k as f32, 1.3, 1.0),
                ..Camera::default()
            };
            let options = Options3d {
                motion_blur: 0.5,
                smooth_edges: true,
                ..Options3d::default()
            };
            let frame = Frame3d {
                view: View::new(&camera, w, h, 0.0),
                ..frame(&yard, &list, 0.0, options)
            };
            picture = draw(gpu, &mut r, &frame, &target);
            for side in 0..5 {
                push_aside(&mut yard, &list, 1600 + side, Vec3::new(0.12, 0.0, 0.0));
                push_aside(&mut yard, &list, 1605 + side, Vec3::new(0.0, 0.25, 0.0));
                let DrawItem::Mesh(mesh, _) = list.items()[1615 + side] else {
                    unreachable!("a mesh")
                };
                let mesh = yard.meshes.get_mut(mesh).unwrap();
                let (sin, cos) = 0.3_f32.sin_cos();
                let turned = |v: &Vertex| {
                    let (x, z) = (v.x - 1.15, v.z + 7.5);
                    Vertex {
                        x: 1.15 + cos * x + sin * z,
                        z: -7.5 + cos * z - sin * x,
                        ..*v
                    }
                };
                let turned: Vec<Vertex> = mesh.vertices().iter().map(turned).collect();
                mesh.set_vertices(&turned);
            }
        }
        save_look(&format!("{name}_{format}"), w, h, &picture);
    }
}

#[test]
fn a_posed_mesh_blurs_as_a_written_one() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let stripes: Vec<u8> = (0..9).map(|k| if k % 2 == 0 { 90 } else { 255 }).collect();
        let things = [(&[40][..], 5.0, 0.0, 3.0), (&stripes, 0.3, 0.0, 1.0)];
        let (mut yard, written) = scene(&things);
        let DrawItem::Mesh(board, how) = written.items()[1] else {
            unreachable!("a mesh")
        };
        let body = Mesh::new(yard.meshes.get(board).unwrap().vertices());
        let count = body.vertices().len();
        let skin = Skin::new(vec![[0; 4]; count], vec![[1.0, 0.0, 0.0, 0.0]; count]);
        let body = yard.meshes.insert(body.with_skin(skin));
        let figure = yard.meshes.insert(Mesh::posed(body));
        let mut posed = one(&written, 0);
        posed.push(DrawItem::Mesh(figure, how));
        let mut pictures = |list: &DrawList| {
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let mut was = 0.0;
            let shots = [0.0, 0.1, 0.2].map(|x| {
                let pose = [[[0.0, 0.0, 0.0, 1.0], [x, 0.5 * x, 0.0, 0.0]]];
                yard.meshes.get_mut(figure).unwrap().set_pose(pose);
                let step = x - std::mem::replace(&mut was, x);
                push_aside(&mut yard, &written, 1, Vec3::new(step, 0.5 * step, 0.0));
                let options = Options3d {
                    motion_blur: 0.5,
                    ..Options3d::default()
                };
                draw(
                    gpu,
                    &mut r,
                    &frame(&yard, list, f64::from(x), options),
                    &target,
                )
            });
            push_aside(&mut yard, &written, 1, Vec3::new(-was, -0.5 * was, 0.0));
            shots
        };
        let [of_pose, of_vertices] = [&posed, &written].map(&mut pictures);
        for (k, (a, b)) in of_pose.iter().zip(&of_vertices).enumerate() {
            let far = a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 3).count();
            assert!(far < 20, "{far} bytes of picture {k}");
        }
        let hard = |p: &[u8]| {
            let line = row(p);
            line.windows(2).filter(|w| w[0].abs_diff(w[1]) > 60).count()
        };
        assert_eq!((hard(&of_pose[0]), hard(&of_pose[2])), (8, 0));
    });
}

/// The text of a `.cube` file with `side` steps up to `most` that holds `of` each colour.
fn cube(side: usize, most: f32, of: impl Fn([f32; 3]) -> [f32; 3]) -> String {
    let mut text = format!("LUT_3D_SIZE {side}\nDOMAIN_MAX {most} {most} {most}\n");
    for k in 0..side * side * side {
        let at = |i: usize| most * (i % side) as f32 / (side - 1) as f32;
        let [r, g, b] = of([at(k), at(k / side), at(k / side / side)]);
        text += &format!("{r} {g} {b}\n");
    }
    text
}

#[test]
fn a_colour_table_changes_what_it_says_and_nothing_else() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // a wall of colours, every value of each channel among them
        let (mut wall, mut list) = scene(&[(&[0], 9.0, 0.0, 9.0)]);
        let texels: Vec<u8> = (0..256 * 160u32)
            .flat_map(|k| {
                let mixed = k.wrapping_mul(2_654_435_761).to_le_bytes();
                [k as u8, mixed[2], mixed[3], 255]
            })
            .collect();
        let colours = Texture::from_rgba(256, 160, &texels).unwrap();
        let colours = wall.textures.add(colours);
        let side = |x: f32, y: f32| Vertex {
            x: x * 0.92,
            y: y * 0.575,
            z: -1.0,
            u: 0.5 + 0.5 * x,
            v: 0.5 - 0.5 * y,
        };
        let [a, b, c, d] = [(-1., 1.), (1., 1.), (1., -1.), (-1., -1.)].map(|(x, y)| side(x, y));
        let mesh = wall.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(colours, 1.0, false)));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |text: Option<String>, inspect| {
            let lut = text.map(|t| Lut::from_cube(&t).unwrap());
            r.set_lut(lut.as_ref()).unwrap();
            let options = Options3d {
                inspect,
                ..Options3d::default()
            };
            draw(gpu, &mut r, &frame(&wall, &list, 0.0, options), &target)
        };
        let plain = shot(None, None);
        let red: std::collections::BTreeSet<u8> = plain.iter().step_by(4).copied().collect();
        assert!(red.len() > 250, "{} shades of red", red.len());
        for (side, most) in [(2, 1.0), (33, 1.0), (17, 2.0)] {
            let same = shot(Some(cube(side, most, |c| c)), None);
            assert!(same == plain, "a table that changes nothing, {side} {most}");
        }
        let swapped = shot(Some(cube(5, 1.0, |[r, g, b]| [b, g, r])), None);
        for (a, b) in plain.chunks(4).zip(swapped.chunks(4)) {
            assert_eq!([a[2], a[1], a[0]], b[..3]);
        }
        let depth = shot(None, Some(Inspect::Depth));
        let table = Some(cube(2, 1.0, |_| [0.0; 3]));
        assert!(
            shot(table, Some(Inspect::Depth)) == depth,
            "a view of depth keeps its values"
        );
        // dusk: cold shadows, warm lights
        let dusk = cube(16, 1.0, |[r, g, b]| {
            let light = 0.3 * r + 0.6 * g + 0.1 * b;
            let curve = |v: f32| v * v * (3.0 - 2.0 * v);
            [
                curve(r) * (0.7 + 0.45 * light),
                curve(g) * 0.95,
                0.12 * (1.0 - light) + b * 0.8,
            ]
        });
        look(gpu, packs, "lut", Options3d::default(), |r, _| {
            r.set_lut(Some(&Lut::from_cube(&dusk).unwrap())).unwrap();
        });
    });
}

#[test]
fn a_game_draws_its_own_effect_over_the_picture() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let stripes: Vec<u8> = (0..64).map(|k| if k % 2 == 0 { 40 } else { 200 }).collect();
        let yard = scene(&[(&stripes, 5.0, 0.0, 3.0), (&[255], 0.3, 0.0, 1.5)]);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // as if they were the game's: this one shows the left upper quarter twice as large, and in alpha the depth
        // its uniform (width, height, near plane) lets it find
        let zoom = r.add_effect("scene3d_mirror.frag").unwrap();
        let wrong = r.add_effect("scene3d_lens.frag").unwrap_err();
        assert_eq!(wrong.code, RENDER3D_EFFECT);
        assert!(r.add_effect("no_such.frag").is_err());
        assert!(r.set_effect(zoom, Some(&[0; 257])).is_err());
        let mut shot = |uniform: Option<[f32; 4]>, options| {
            let bytes = uniform.map(|u| u.map(f32::to_le_bytes).concat());
            r.set_effect(zoom, bytes.as_deref()).unwrap();
            draw_hdr(gpu, &mut r, &frame(&yard.0, &yard.1, 0.0, options), &target);
            read_texture(gpu, target.texture_ref())
        };
        let plain = Options3d::default();
        let before = shot(None, plain);
        let size = Some([W as f32, H as f32, 0.05, 0.0]);
        let after = shot(size, plain);
        assert!(shot(None, plain) == before, "off again");
        let light = |p: &[u8], x: usize, y: usize, c: usize| {
            let at = 8 * (y * W + x) + 2 * c;
            half_to_f32(u16::from_le_bytes([p[at], p[at + 1]]))
        };
        for (x, y) in (0..W / 2).step_by(3).zip((0..H / 2).cycle()) {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)]
                .map(|(i, j)| light(&before, 2 * x + i, 2 * y + j, 0));
            let mean = four.iter().sum::<f32>() / 4.0;
            assert!((light(&after, x, y, 0) - mean).abs() < 2e-3, "{x} {y}");
        }
        // the middle of the wall's board and of the wall beside it
        for (x, deep) in [(W / 2 - 5, 1.5), (W / 4, 3.0)] {
            let depth = light(&after, x / 2, H / 4, 3);
            assert!((depth - deep).abs() < 0.01, "{depth} at {x}");
        }
        // a view of the frame's parts is not for effects, and smooth edges come after them
        let view = Options3d {
            inspect: Some(Inspect::Depth),
            ..plain
        };
        assert!(shot(size, view) == shot(None, view));
        let smooth = Options3d {
            smooth_edges: true,
            ..plain
        };
        let last = shot(size, smooth);
        assert!(last != after && light(&last, 40, 50, 3) == 1.0);
    });
}

#[test]
fn a_smaller_picture_is_enlarged_with_sharp_edges_and_without_seams() {
    on_each_backend(|gpu, packs| {
        // a light board that leans, before a wall of two greys; drawn with smooth edges at a size of the target
        let (mut yard, mut list) = scene(&[(&[60, 90], 9.0, 0.3, 4.0)]);
        let grey = Texture::from_rgba(1, 1, &[200, 200, 200, 255]).unwrap();
        let grey = yard.textures.add(grey);
        let v = |x, y| Vertex {
            x,
            y,
            z: -2.0,
            u: 0.0,
            v: 0.0,
        };
        let [a, b, c, d] =
            [(-0.9, 0.7), (0.5, 0.9), (0.8, -0.5), (-0.6, -0.8)].map(|(x, y)| v(x, y));
        let board = yard.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        list.push(DrawItem::Mesh(board, MeshDraw::new(grey, 1.0, false)));
        let options = Options3d {
            smooth_edges: true,
            ..Options3d::default()
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut at = |w: usize, h: usize| {
            let target = hdr_target(gpu, w, h);
            let frame = Frame3d {
                view: View::new(&Camera::default(), w, h, 0.0),
                ..frame(&yard, &list, 0.0, options)
            };
            draw_hdr(gpu, &mut r, &frame, &target);
            target
        };
        let light = |t: &knorke_gpu::Texture<'_>| -> Vec<f32> {
            let bytes = read_texture(gpu, t.texture_ref());
            let red = bytes.chunks(8).map(|p| [p[0], p[1]]);
            red.map(|b| half_to_f32(u16::from_le_bytes(b))).collect()
        };
        let whole = light(&at(W, H));
        let (w, h) = (W / 2, H / 2);
        let small = at(w, h);
        let target = hdr_target(gpu, W, H);
        let mut up = Upscaler::new(gpu, packs.clone()).unwrap();
        up.prepare(target.texture_ref()).unwrap();
        let enlarged = |sharpen: f32| {
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            up.record(&mut cmd, small.texture_ref(), target.texture_ref(), sharpen)
                .unwrap();
            cmd.submit_and_wait().unwrap();
            light(&target)
        };
        let (smooth, sharp) = (enlarged(0.0), enlarged(1.0));
        let small = light(&small);
        let texel = |x: i32, y: i32| {
            small[y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize]
        };
        let mut plain = Vec::new();
        for i in 0..W * H {
            let [x, y] = [i % W, i / W].map(|v| (v as f32 + 0.5) / 2.0 - 0.5);
            let (i, j) = (x.floor() as i32, y.floor() as i32);
            let (fx, fy) = (x - i as f32, y - j as f32);
            let row = |j| texel(i, j) * (1.0 - fx) + texel(i + 1, j) * fx;
            plain.push(row(j) * (1.0 - fy) + row(j + 1) * fy);
            // no brighter and no darker than what is around in the small picture
            let near = (0..16).map(|k| texel(i - 1 + k % 4, j - 1 + k / 4));
            let (low, high) = near.fold((9.0, 0.0), |(l, h): (f32, f32), v| {
                (if v < l { v } else { l }, if v > h { v } else { h })
            });
            for picture in [&smooth, &sharp] {
                let v = picture[plain.len() - 1];
                assert!(
                    v > low - 2e-3 && v < high + 2e-3,
                    "{v} at {x} {y}: {low} {high}"
                );
            }
        }
        // how far each is from the picture drawn at full size
        let off = |p: &[f32]| {
            let square = |(a, b): (&f32, &f32)| (a - b) * (a - b);
            (p.iter().zip(&whole).map(square).sum::<f32>() / p.len() as f32).sqrt()
        };
        let (bilinear, smooth, sharp) = (off(&plain), off(&smooth), off(&sharp));
        println!("off the full size: bilinear {bilinear}, enlarged {smooth}, sharpened {sharp}");
        assert!(
            smooth < 0.9 * bilinear && sharp < smooth,
            "{bilinear} {smooth} {sharp}"
        );

        if std::env::var_os("KNORKE_LOOK").is_some() {
            let (scene, list) = yard_to_look_at();
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let camera = Camera {
                position: Vec3::new(0.0, 1.3, 1.0),
                ..Camera::default()
            };
            let mut shot = |w: usize, h: usize| {
                let target = hdr_target(gpu, w, h);
                let frame = Frame3d {
                    view: View::new(&camera, w, h, 0.0),
                    ..frame(&scene, &list, 0.0, options)
                };
                draw_hdr(gpu, &mut r, &frame, &target);
                target
            };
            let small = shot(640, 360);
            let target = hdr_target(gpu, 960, 540);
            up.prepare(target.texture_ref()).unwrap();
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            up.record(&mut cmd, small.texture_ref(), target.texture_ref(), 0.8)
                .unwrap();
            cmd.submit_and_wait().unwrap();
            for (name, w, h, t) in [
                ("upscaled", 960, 540, &target),
                ("upscale_from", 640, 360, &small),
            ] {
                let picture = common::render3d::encode(&read_texture(gpu, t.texture_ref()));
                save_look(name, w, h, &picture);
            }
        }
    });
}
