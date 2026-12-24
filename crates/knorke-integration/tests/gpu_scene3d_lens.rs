//! The lens of the GPU 3D renderer (3D-3 C17): exposure that follows the picture over time, and blur of what lies
//! far behind the thing in focus.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::on_each_backend;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vertex};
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
