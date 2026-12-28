//! Mist of the GPU 3D renderer (3D-3 C16): the beams of lamps and sun show in the air and end where something
//! stands in their way. The scene is nothing but black boards in empty air under no other light, so whatever is
//! bright in the picture is mist.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::on_each_backend;
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Mist, Options3d, Renderer3d};
use knorke_scene3d::light::{Cone, PointLight, Sun};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;

/// The brightest channel of the picture around where the default camera sees `p`.
fn at(picture: &[u8], p: Vec3) -> u8 {
    // 60 degrees from top to bottom
    let focal = 0.5 * H as f32 * 3.0_f32.sqrt();
    let x = (0.5 * W as f32 - p.x / p.z * focal) as usize;
    let y = (0.5 * H as f32 + p.y / p.z * focal) as usize;
    *picture[4 * (y * W + x)..][..3].iter().max().unwrap()
}

/// Air with black boards, each from a corner along two sides.
fn air(boards: &[[Vec3; 3]]) -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    scene.lights.ambient = (Srgba8::WHITE, 0.0);
    let black = Texture::from_rgba(1, 1, &[0, 0, 0, 255]).unwrap();
    let black = scene.textures.add(black);
    let mut list = DrawList::new();
    for &[o, du, dv] in boards {
        let [a, b, c, d] = [o, o + du, o + du + dv, o + dv].map(|p| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.0,
            v: 0.0,
        });
        let mesh = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(black, 1.0, false)));
    }
    (scene, list)
}

#[test]
fn beams_show_in_the_air_and_end_at_what_stands_in_them() {
    let mist = Mist {
        density: 0.1,
        reach: 10.0,
        ..Mist::default()
    };
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let shot = |(scene, list): &(Scene3d, DrawList), mist: Option<Mist>| {
            // each scene its own: a renderer knows a mesh by its handle
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let options = Options3d {
                lighting: true,
                shadow_half: 12.0,
                mist,
                ..Options3d::default()
            };
            let frame = Frame3d {
                scene,
                list,
                view: View::new(&Camera::default(), W, H, 0.0),
                time: 0.0,
                options,
                palette: None,
            };
            draw(gpu, &mut r, &frame, &target)
        };
        let v = Vec3::new;

        // a lamp from the left across the picture, a board upright in its beam
        let lamp = |board: bool| {
            let across = [v(0.0, -0.6, -3.6), v(0.0, 1.2, 0.0), v(0.0, 0.0, 1.2)];
            let mut air = air(&[across][..usize::from(board)]);
            air.0.lights.create(PointLight {
                pos: v(-3.0, 0.0, -3.0),
                color: Srgba8::WHITE,
                strength: 2.0,
                radius: 12.0,
                flicker: 0.0,
                seed: 1,
                shadows: true,
                cone: Some(Cone {
                    dir: v(1.0, 0.0, 0.0),
                    inner: 6.0,
                    outer: 8.0,
                }),
                ..Default::default()
            });
            air
        };
        let (before, behind, beside) = (v(-1.0, 0.0, -3.0), v(1.2, 0.0, -3.0), v(-1.0, 1.0, -3.0));
        let free = shot(&lamp(false), Some(mist));
        assert!(at(&free, before) > 40 && at(&free, behind) > 40, "the beam");
        assert!(at(&free, beside) < 5, "nothing beside it");
        let cut = shot(&lamp(true), Some(mist));
        assert!(at(&cut, before) > 40, "the beam before the board");
        assert!(at(&cut, behind) < 5, "none behind it");
        let clear = shot(&lamp(true), None);
        assert!(at(&clear, before) == 0, "clear air shows no beam");
        let thin = Mist {
            density: 0.0,
            ..mist
        };
        assert!(shot(&lamp(true), Some(thin)) == clear, "no density is off");

        // the sun from above, a roof over the right half
        let (x, z) = (v(12.0, 0.0, 0.0), v(0.0, 0.0, 12.0));
        // and a floor, for the sun's map goes no lower than the lowest thing
        let mut roof = air(&[
            [v(0.0, 3.0, -12.0), x, z],
            [v(-12.0, -1.0, -12.0), x * 2.0, z],
        ]);
        roof.0.lights.sun = Some(Sun {
            dir: v(0.0, -1.0, 0.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            shadows: true,
            ..Default::default()
        });
        let sunny = shot(&roof, Some(mist));
        let (open, under) = (
            at(&sunny, v(-1.0, 0.0, -3.0)),
            at(&sunny, v(1.0, 0.0, -3.0)),
        );
        assert!(open > 40 && under < 5, "sun {open}, under the roof {under}");
        // it thins out upwards; with light sent on ahead it would glow the more the nearer to the sun one looks
        let even = shot(&roof, Some(Mist { ahead: 0.0, ..mist }));
        let (high, low) = (at(&even, v(-1.0, 1.5, -3.0)), at(&even, v(-1.0, 0.0, -3.0)));
        assert!(high < low, "{high} above, {low} below");

        // patches: here thicker and there thinner than the even mist, elsewhere after a while, and in no wind the same
        let wide = Mist {
            patches: 1.0,
            patch: 1.0,
            ..mist
        };
        let uneven = shot(&roof, Some(wide));
        let left = |p: &[u8]| -> Vec<u8> {
            (0..W * H)
                .filter(|i| i % W < W / 2 - 40)
                .map(|i| p[4 * i])
                .collect()
        };
        let (even, patched) = (left(&sunny), left(&uneven));
        let off = |by: i32| {
            let both = even.iter().zip(&patched);
            both.filter(|(a, b)| (i32::from(**b) - i32::from(**a)) * by > 8)
                .count()
        };
        let some = even.len() / 100;
        assert!(
            off(1) > some && off(-1) > some,
            "{} more, {} less",
            off(1),
            off(-1)
        );
        assert!(
            shot(
                &roof,
                Some(Mist {
                    drift: v(1.0, 0.0, 0.0),
                    ..wide
                })
            ) == uneven,
            "at the start"
        );
        (cut, sunny, uneven)
    });
    if let [vulkan, d3d12] = &runs[..] {
        for (a, b) in [
            (&vulkan.0, &d3d12.0),
            (&vulkan.1, &d3d12.1),
            (&vulkan.2, &d3d12.2),
        ] {
            let budget = ParityBudget::LIT3D;
            let report = compare_rgba8(a, b, W as u32, H as u32, &[], &budget).expect("same size");
            assert!(
                report.within(&budget),
                "Vulkan and D3D12 differ: {report:?}"
            );
        }
    }
}
