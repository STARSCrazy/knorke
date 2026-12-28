//! Lights with a cone (3D-3 C12): a floor and a wall with a block before it under one lamp. The
//! CPU light has no cones (ADR 0014), so the pictures are compared with ones worked out here: the
//! light the same lamp gives without a cone, times the cone's share at the place each pixel shows.
//! Without shadows within the usual budget; with them the edges lie on other texels (one map as
//! wide as the cone against a cube), so a few more pixels may differ, far fewer than without the
//! shadow. The maps: one cell per cone, a row of six per cube, and lights that come and go draw
//! as in a new renderer.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`). `KNORKE_SAVE=1` writes the pictures to the target's tmp folder.
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_lighting::{Cone, PointLight};
use knorke_math::{Srgba8, linear_to_srgb};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Map, Options3d, Renderer3d};

use common::render3d::{draw, draw_hdr, encode, hdr_target};

const W: usize = 320;
const H: usize = 200;
const RES: u32 = 256;

/// Floor, wall and a block between the lamp and both.
fn build(scene: &mut Scene3d) -> DrawList {
    let texture = scene
        .textures
        .add(Texture::from_rgba(1, 1, &[200, 190, 180, 255]).unwrap());
    let mut list = DrawList::new();
    let mut quad = |origin: [f32; 3], du: [f32; 3], dv: [f32; 3]| {
        let v = |a: f32, b: f32| Vertex {
            x: origin[0] + du[0] * a + dv[0] * b,
            y: origin[1] + du[1] * a + dv[1] * b,
            z: origin[2] + du[2] * a + dv[2] * b,
            u: 0.5,
            v: 0.5,
        };
        let (a, b, c, d) = (v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0));
        let mesh = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
    };
    quad([-4.0, 0.0, -4.0], [8.0, 0.0, 0.0], [0.0, 0.0, 8.0]);
    quad([-4.0, 0.0, -4.0], [8.0, 0.0, 0.0], [0.0, 4.0, 0.0]);
    quad([-0.5, 0.0, -1.5], [1.0, 0.0, 0.0], [0.0, 1.2, 0.0]);
    scene.lights.ambient = (Srgba8::WHITE, 0.05);
    list
}

/// A lamp beside the eye that shines at the block.
fn lamp(x: f32, cone: Option<Cone>) -> PointLight {
    PointLight {
        pos: Vec3::new(x, 1.8, 2.5),
        color: Srgba8::WHITE,
        strength: 0.9,
        radius: 12.0,
        flicker: 0.0,
        seed: 0,
        shadows: true,
        cone,
        ..Default::default()
    }
}

fn cone(outer: f32) -> Option<Cone> {
    Some(Cone {
        dir: Vec3::new(-0.2, -0.3, -1.0),
        inner: outer * 0.6,
        outer,
    })
}

fn camera() -> Camera {
    Camera {
        position: Vec3::new(0.0, 1.8, 3.8),
        pitch: -0.15,
        ..Camera::default()
    }
}

fn view() -> View {
    View::new(&camera(), W, H, 0.0)
}

/// The place pixel `k` shows; `None` past floor, wall and block.
fn place(view: &View, k: usize) -> Option<Vec3> {
    let ray = view.ray(k % W, k / W);
    let on = |t: f32, inside: &dyn Fn(Vec3) -> bool| {
        let p = view.eye + ray * t;
        (t > 0.0 && inside(p)).then_some((t, p))
    };
    [
        on((-1.5 - view.eye.z) / ray.z, &|p| {
            p.x.abs() < 0.5 && (0.0..1.2).contains(&p.y)
        }),
        on((-4.0 - view.eye.z) / ray.z, &|p| {
            p.x.abs() < 4.0 && (0.0..4.0).contains(&p.y)
        }),
        on(-view.eye.y / ray.y, &|p| p.x.abs() < 4.0 && p.z.abs() < 4.0),
    ]
    .into_iter()
    .flatten()
    .min_by(|a, b| a.0.total_cmp(&b.0))
    .map(|(_, p)| p)
}

fn frame<'a>(scene: &'a Scene3d, list: &'a DrawList, options: Options3d) -> Frame3d<'a> {
    Frame3d {
        scene,
        list,
        view: view(),
        time: 0.0,
        options,
        palette: None,
    }
}

#[test]
fn a_cone_cuts_its_share_out_of_the_light_and_takes_one_map() {
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let mut scene = Scene3d::new();
        let list = build(&mut scene);
        let id = scene.lights.create(lamp(1.0, None));
        let mut options = Options3d {
            lighting: true,
            ..Options3d::default()
        };
        let target = hdr_target(gpu, W, H);
        let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let budget = ParityBudget::LIT3D;
        let differs = |got: &[u8], want: &[u8]| {
            compare_rgba8(got, want, W as u32, H as u32, &[], &budget)
                .expect("same size")
                .outliers
        };
        let places: Vec<_> = (0..W * H).map(|k| place(&view(), k)).collect();
        // the widest cone needs a map three times as fine for texels as small as a cube's
        for (outer, soft, res) in [
            (70.0, 0.1, 3 * RES),
            (60.0, 0.0, RES),
            (25.0, 0.0, RES),
            (25.0, 0.1, RES),
        ] {
            (options.point_shadow_res, options.point_shadow_soft) = (res, soft);
            let shape = cone(outer).unwrap().shape();
            let mut pictures = Vec::new();
            for shadows in [false, true] {
                // the lamp out, without a cone and with it, linear
                let mut linear = |strength, cone| {
                    let l = PointLight {
                        shadows,
                        strength,
                        ..lamp(1.0, cone)
                    };
                    assert!(scene.lights.set(id, l));
                    draw_hdr(gpu, &mut r3, &frame(&scene, &list, options), &target);
                    read_texture(gpu, target.texture_ref())
                };
                let (dark, full) = (linear(0.0, None), linear(0.9, None));
                let got = encode(&linear(0.9, cone(outer)));
                let value = |px: &[u8], i: usize| {
                    half_to_f32(u16::from_le_bytes([px[2 * i], px[2 * i + 1]]))
                };
                let mut want = Vec::with_capacity(W * H * 4);
                for (k, p) in places.iter().enumerate() {
                    let share = p.map_or(0.0, |p| {
                        let to = lamp(1.0, None).pos - p;
                        shape.factor(to, to.dot(to).sqrt())
                    });
                    want.extend((0..3).map(|c| {
                        let (d, f) = (value(&dark, 4 * k + c), value(&full, 4 * k + c));
                        let v = linear_to_srgb(d + (f - d) * share);
                        (v.clamp(0.0, 1.0) * 255.0).round() as u8
                    }));
                    want.push(255);
                }
                if std::env::var_os("KNORKE_SAVE").is_some() {
                    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                    for (side, px) in [("got", &got), ("want", &want)] {
                        let name = format!("cone{outer}_{soft}_{shadows}_{side}_{api}.png");
                        common::save_png(&dir.join(name), W, H, px, 2);
                    }
                }
                pictures.push((got, want));
            }
            let (plain, shadowed) = (&pictures[0], &pictures[1]);
            let n = differs(&plain.0, &plain.1);
            let edges = differs(&shadowed.0, &shadowed.1);
            let missing = differs(&plain.0, &shadowed.1);
            println!("{api} {outer} soft {soft}: {n} without, {edges} with, {missing} missing");
            assert!(n * 1000 <= (W * H * 4) as u64, "{n} pixels without shadow");
            assert!(edges * 100 <= (W * H) as u64, "{edges} pixels with shadow");
            assert!(missing > 4 * edges, "{missing} against {edges}");
        }

        // one map a cone, side by side; a cube takes a row of six; what is kept is not drawn
        let shape = |r3: &Renderer3d<'_>| {
            let map = r3.map(Map::PointShadows).expect("the atlas");
            (map.width() / RES, map.height() / RES)
        };
        options.point_shadow_soft = 0.0;
        // the cube the lamp was in between made it six wide
        let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        draw(gpu, &mut r3, &frame(&scene, &list, options), &target);
        assert_eq!(shape(&r3), (1, 1));
        assert_eq!(r3.stats().shadow_draws, 3, "three quads into one map");
        let other = scene.lights.create(lamp(-1.0, cone(30.0)));
        draw(gpu, &mut r3, &frame(&scene, &list, options), &target);
        assert_eq!(shape(&r3), (2, 1));
        assert_eq!(r3.stats().shadow_draws, 3 * 2, "three quads into each");
        let cube = scene.lights.create(lamp(0.0, None));
        draw(gpu, &mut r3, &frame(&scene, &list, options), &target);
        assert_eq!(shape(&r3), (6, 2));
        assert_eq!(r3.stats().shadow_draws, 3 * (1 + 1 + 6));
        draw(gpu, &mut r3, &frame(&scene, &list, options), &target);
        assert_eq!(r3.stats().shadow_maps_rebuilt, 0, "nothing changed");
        // the same picture as in a new renderer, whatever lay in the cells before
        let mut same = |scene: &Scene3d, what: &str| {
            let got = draw(gpu, &mut r3, &frame(scene, &list, options), &target);
            let mut new = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            assert!(
                got == draw(gpu, &mut new, &frame(scene, &list, options), &target),
                "{what}"
            );
        };
        // the cube becomes a cone and the cone a cube
        scene.lights.set(other, lamp(-1.0, None));
        scene.lights.set(cube, lamp(0.0, cone(40.0)));
        same(&scene, "swapped");
        // more cones than a row holds, then two of them gone: cones left in both rows, and
        // cubes take the place of the rest
        let lamps: Vec<u32> = (0..7)
            .map(|k| {
                let l = lamp(-1.5 + 0.4 * k as f32, cone(20.0));
                scene.lights.create(l)
            })
            .collect();
        same(&scene, "nine lamps");
        for &id in &lamps[1..6] {
            scene.lights.set(id, lamp(0.1 * id as f32, None));
        }
        same(&scene, "cubes for cones");
        // turned about its place, a lamp draws its map anew
        let turned = Cone {
            dir: Vec3::new(0.3, -0.3, -1.0),
            ..cone(20.0).unwrap()
        };
        scene.lights.set(lamps[0], lamp(-1.5, Some(turned)));
        same(&scene, "turned");
    });
    println!("backends: {runs:?}");
}

#[test]
fn a_lamp_has_shadow_maps_of_its_own_size() {
    let runs = on_each_backend(|gpu, packs| {
        let mut scene = Scene3d::new();
        let list = build(&mut scene);
        let sized = |x, cone, shadow_res| PointLight {
            strength: 0.4,
            shadow_res,
            ..lamp(x, cone)
        };
        let fine = scene.lights.create(sized(1.0, cone(40.0), Some(2 * RES)));
        let coarse = scene.lights.create(sized(-1.0, None, Some(RES / 2)));
        let options = |point_shadow_res| Options3d {
            lighting: true,
            point_shadow_res,
            ..Options3d::default()
        };
        let target = hdr_target(gpu, W, H);
        let new = || Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut r3 = new();
        let own = draw(gpu, &mut r3, &frame(&scene, &list, options(RES)), &target);
        let size = |r3: &Renderer3d<'_>| {
            let map = r3.map(Map::PointShadows).expect("the atlas");
            (map.width(), map.height())
        };
        assert_eq!(size(&r3), (3 * RES, 2 * RES + RES / 2));

        // a small map finds room beside the large one, which stays as it was drawn
        let small = sized(0.0, cone(20.0), Some(RES / 2));
        let third = scene.lights.create(small);
        let three = draw(gpu, &mut r3, &frame(&scene, &list, options(RES)), &target);
        assert_eq!(size(&r3), (3 * RES, 2 * RES + RES / 2));
        assert_eq!(r3.stats().shadow_maps_rebuilt, 1);
        assert!(
            three
                == draw(
                    gpu,
                    &mut new(),
                    &frame(&scene, &list, options(RES)),
                    &target
                )
        );
        scene.lights.set(
            third,
            PointLight {
                shadows: false,
                strength: 0.0,
                ..small
            },
        );

        // as if the size of all were that of the one
        scene.lights.set(fine, sized(1.0, cone(40.0), None));
        assert!(
            own == draw(
                gpu,
                &mut r3,
                &frame(&scene, &list, options(2 * RES)),
                &target
            )
        );
        scene.lights.set(coarse, sized(-1.0, None, None));
        assert!(
            own != draw(
                gpu,
                &mut r3,
                &frame(&scene, &list, options(2 * RES)),
                &target
            )
        );
        scene
            .lights
            .set(fine, sized(1.0, cone(40.0), Some(2 * RES)));
        assert!(
            own == draw(
                gpu,
                &mut r3,
                &frame(&scene, &list, options(RES / 2)),
                &target
            )
        );
    });
    println!("backends: {runs:?}");
}
