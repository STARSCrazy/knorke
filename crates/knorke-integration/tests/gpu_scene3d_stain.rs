//! Stains of the GPU 3D renderer (3D-3 C21): traces that colour all opaque things within them.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::on_each_backend;
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, Renderer3d};
use knorke_scene3d::{Stain, Sun};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;

/// A grey step seen from above: its upper face (y = 0) ends at z = -3 in an upright face down to y = -1, and the
/// ground goes on there. A stain on its edge runs over all of it.
#[test]
fn a_stain_runs_over_an_edge() {
    let v = Vec3::new;
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        let grey = Texture::from_rgba(1, 1, &[200, 200, 200, 255]).unwrap();
        let grey = scene.textures.add(grey);
        let mut list = DrawList::new();
        for [a, b, c, d] in [
            [
                v(-4., 0., -6.),
                v(4., 0., -6.),
                v(4., 0., -3.),
                v(-4., 0., -3.),
            ],
            [
                v(-4., 0., -3.),
                v(4., 0., -3.),
                v(4., -1., -3.),
                v(-4., -1., -3.),
            ],
            [
                v(-4., -1., -3.),
                v(4., -1., -3.),
                v(4., -1., 1.),
                v(-4., -1., 1.),
            ],
        ] {
            let [a, b, c, d] = [a, b, c, d].map(|p| Vertex {
                x: p.x,
                y: p.y,
                z: p.z,
                u: 0.0,
                v: 0.0,
            });
            let mesh = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(grey, 1.0, false)));
        }
        let camera = Camera {
            position: v(0.0, 1.5, 0.0),
            pitch: -0.6,
            ..Camera::default()
        };
        let view = View::new(&camera, W, H, 0.0);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot_in = |stains: &[Stain], sun: Option<Sun>| {
            scene.stains = stains.to_vec();
            scene.lights.sun = sun;
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view,
                time: 0.0,
                options: Options3d {
                    lighting: scene.lights.sun.is_some(),
                    ..Options3d::default()
                },
                palette: None,
            };
            draw(gpu, &mut r, &frame, &target)
        };
        let mut shot = |stains: &[Stain]| shot_in(stains, None);
        let at = |picture: &[u8], p: Vec3| {
            let q = view.to_view(p);
            let x = view.cx + q.x / q.z * view.focal;
            let y = view.cy - q.y / q.z * view.focal;
            let k = 4 * (y as usize * W + x as usize);
            [picture[k], picture[k + 1], picture[k + 2]]
        };
        let plain = shot(&[]);
        let red = Stain {
            at: v(0.0, 0.0, -3.0),
            radius: 0.5,
            color: Srgba8::rgb(255, 0, 0),
            soft: 0.1,
            ..Stain::default()
        };
        let stained = shot(&[red]);
        let (top, side) = (v(0.0, 0.0, -3.3), v(0.0, -0.3, -3.0));
        for p in [top, side] {
            let [r, g, b] = at(&stained, p);
            assert!(r >= 199 && g < 2 && b < 2, "{p:?}: {r} {g} {b}");
        }
        for p in [v(0.7, 0.0, -3.3), v(0.0, -0.7, -3.0), v(0.0, -1.0, -2.7)] {
            assert_eq!(at(&stained, p), at(&plain, p), "{p:?} is out of its reach");
        }
        // flat it stays on the face it lies on
        let flat = shot(&[Stain {
            normal: v(0.0, 1.0, 0.0),
            depth: 0.05,
            ..red
        }]);
        assert!(at(&flat, top)[1] < 2 && at(&flat, side)[1] > 190);
        // two darken twice, and a ragged one has another outline but about the same size
        let grey = Stain {
            color: Srgba8::rgb(188, 188, 188),
            ..red
        };
        let [once, twice] = [shot(&[grey]), shot(&[grey, grey])].map(|p| at(&p, top)[0]);
        let clean = at(&plain, top)[0];
        assert!(
            clean > once + 20 && once > twice + 20,
            "{clean} {once} {twice}"
        );
        let count = |a: &[u8], b: &[u8]| {
            let pairs = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
            pairs.filter(|(a, b)| a != b).count()
        };
        let ragged = shot(&[Stain { ragged: 0.5, ..red }]);
        let (round, torn) = (count(&stained, &plain), count(&ragged, &plain));
        assert!(count(&ragged, &stained) > round / 20, "another outline");
        assert!(torn > round / 2 && torn < 2 * round, "{torn} for {round}");
        // around the eye it covers the picture, far behind it nothing
        let all = shot(&[Stain {
            at: camera.position,
            radius: 50.0,
            ..red
        }]);
        assert!(at(&all, top)[1] < 2 && at(&all, v(2.0, -1.0, -2.0))[1] < 2);
        let behind = shot(&[Stain {
            at: v(0.0, 0.0, 5.0),
            ..red
        }]);
        assert!(behind == plain, "behind the eye");
        // drawn out sideways it reaches there and no further ahead
        let long = shot(&[Stain {
            along: v(0.8, 0.0, 0.0),
            ..red
        }]);
        let (beside, ahead) = (v(0.9, 0.0, -3.1), v(0.0, 0.0, -3.7));
        assert!(at(&stained, beside) == at(&plain, beside) && at(&long, beside)[1] < 2);
        assert!(at(&long, ahead) == at(&plain, ahead));

        // pressed into the ground: the wall next to the sun lies in shade, the other one shines
        let sun = Some(Sun {
            dir: v(-0.7, -0.7, 0.0),
            color: Srgba8::WHITE,
            strength: 0.5,
            shadows: false,
            ..Default::default()
        });
        let print = Stain {
            at: v(0.0, 0.0, -4.0),
            color: Srgba8::WHITE,
            dent: 1.0,
            ..red
        };
        let (flat, pressed) = (shot_in(&[], sun), shot_in(&[print], sun));
        let (east, west) = (v(0.32, 0.0, -4.0), v(-0.32, 0.0, -4.0));
        assert!(at(&pressed, east)[0] + 8 < at(&flat, east)[0]);
        assert!(at(&pressed, west)[0] > at(&flat, west)[0] + 8);
    });
}
