//! Skinned meshes and vertex normals (3D-3 C13): an arm of two boards, bent by the compute pass,
//! against the same boards with their corners moved here. The CPU renderer has neither (ADR
//! 0014).
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use std::f32::consts::FRAC_PI_2;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::on_each_backend;
use knorke_lighting::{Cone, PointLight, Sun};
use knorke_math::{Quat, Srgba8};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, RENDER3D_HAIR, RENDER3D_POSE, Renderer3d};
use knorke_scene3d::{
    Clung, HairPoint, HairShow, Hairs, Hard, JointMotion, Press, Skin, Soak, Wet,
};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;

fn board(low: Vec3, high: Vec3) -> [Vertex; 6] {
    let v = |x, y| Vertex {
        x,
        y,
        z: low.z,
        u: 0.5,
        v: 0.5,
    };
    let (a, b) = (v(low.x, low.y), v(high.x, low.y));
    let (c, d) = (v(high.x, high.y), v(low.x, high.y));
    [a, d, c, a, c, b]
}

fn turn(angle: f32) -> Quat {
    Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), angle)
}

/// Turned by `q` about `at`, then moved by `by`.
fn motion(q: Quat, at: Vec3, by: Vec3) -> JointMotion {
    let t = at - q.rotate(at) + by;
    [[q.x, q.y, q.z, q.w], [t.x, t.y, t.z, 0.0]]
}

fn moved(verts: &[Vertex], [[x, y, z, w], [tx, ty, tz, _]]: JointMotion) -> Vec<Vertex> {
    let q = Quat::from_xyzw(x, y, z, w);
    let place = |v: &Vertex| {
        let p = q.rotate(Vec3::new(v.x, v.y, v.z)) + Vec3::new(tx, ty, tz);
        Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            ..*v
        }
    };
    verts.iter().map(place).collect()
}

/// A lit floor and wall for the shadows.
fn build(scene: &mut Scene3d) -> (DrawList, MeshDraw) {
    let texture = scene
        .textures
        .add(Texture::from_rgba(1, 1, &[200, 190, 180, 255]).unwrap());
    let draw = MeshDraw::new(texture, 1.0, false);
    let mut list = DrawList::new();
    let wall = board(Vec3::new(-4.0, 0.0, -3.0), Vec3::new(4.0, 4.0, -3.0));
    list.push(DrawItem::Mesh(scene.meshes.insert(Mesh::new(&wall)), draw));
    scene.lights.ambient = (Srgba8::WHITE, 0.1);
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(-0.4, -0.5, -1.0),
        color: Srgba8::WHITE,
        strength: 0.8,
        shadows: true,
        ..Default::default()
    });
    (list, draw)
}

fn frame<'a>(scene: &'a Scene3d, list: &'a DrawList) -> Frame3d<'a> {
    let camera = Camera {
        position: Vec3::new(0.0, 1.5, 4.0),
        ..Camera::default()
    };
    Frame3d {
        scene,
        list,
        view: View::new(&camera, W, H, 0.0),
        time: 0.0,
        options: Options3d {
            lighting: true,
            shadow_res: 512,
            shadow_half: 6.0,
            ..Options3d::default()
        },
        palette: None,
    }
}

#[test]
fn joints_bend_a_body_as_if_its_corners_were_moved() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let elbow = Vec3::new(0.0, 1.5, 0.0);
        let upper = board(Vec3::new(-0.9, 1.4, 0.0), Vec3::new(0.0, 1.6, 0.0));
        let lower = board(Vec3::new(0.0, 1.4, 0.0), Vec3::new(0.9, 1.6, 0.0));
        // halfway between the joints: turned by half the angle, at full length
        let cuff = board(Vec3::new(-0.1, 1.1, 0.1), Vec3::new(0.1, 1.9, 0.1));
        let arm = [upper, lower, cuff].concat();
        let joints = [[0; 4], [1, 0, 0, 0], [0, 1, 0, 0]]
            .map(|j| [j; 6])
            .concat();
        let weights = [
            [1.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
            [0.5, 0.5, 0.0, 0.0],
        ]
        .map(|w| [w; 6])
        .concat();
        let by = [Vec3::new(-1.1, 0.0, 0.0), Vec3::new(1.1, 0.3, -0.5)];
        let pose = |by: Vec3, angle: f32| {
            let q = turn(angle);
            // the other sign is the same turn
            let far = Quat::from_xyzw(-q.x, -q.y, -q.z, -q.w);
            [
                motion(turn(0.0), elbow, by),
                motion(if angle < 0.0 { far } else { q }, elbow, by),
            ]
        };
        let angles = [FRAC_PI_2, -FRAC_PI_2];

        let mut scene = Scene3d::new();
        let (mut list, how) = build(&mut scene);
        let body = Mesh::new(&arm).with_skin(Skin::new(joints, weights));
        let body = scene.meshes.insert(body);
        let posed = [0, 1].map(|i| {
            let mut mesh = Mesh::posed(body);
            mesh.set_pose(pose(by[i], angles[i]));
            let handle = scene.meshes.insert(mesh);
            list.push(DrawItem::Mesh(handle, how));
            handle
        });
        let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let got = draw(gpu, &mut r3, &frame(&scene, &list), &target);
        assert_eq!(r3.stats().skinned, 2 * arm.len() as u32);

        let mut plain = Scene3d::new();
        let (mut plain_list, how) = build(&mut plain);
        for (by, angle) in by.into_iter().zip(angles) {
            let [rest, bent] = pose(by, angle);
            let corners = [
                moved(&upper, rest),
                moved(&lower, bent),
                moved(&cuff, motion(turn(angle / 2.0), elbow, by)),
            ];
            let mesh = plain.meshes.insert(Mesh::new(&corners.concat()));
            plain_list.push(DrawItem::Mesh(mesh, how));
        }
        let mut other = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let want = draw(gpu, &mut other, &frame(&plain, &plain_list), &target);
        let budget = ParityBudget::STRICT;
        let result = compare_rgba8(&got, &want, W as u32, H as u32, &[], &budget).unwrap();
        assert!(result.within(&budget), "{result:?}");

        // a pose stays until the next one
        assert!(got == draw(gpu, &mut r3, &frame(&scene, &list), &target));
        assert_eq!(r3.stats().skinned, 0);
        let mesh = scene.meshes.get_mut(posed[0]).unwrap();
        mesh.set_pose(pose(by[0], 0.3));
        assert!(got != draw(gpu, &mut r3, &frame(&scene, &list), &target));
        assert_eq!(r3.stats().skinned, arm.len() as u32);

        let mesh = scene.meshes.get_mut(posed[0]).unwrap();
        mesh.set_pose([motion(turn(0.0), elbow, by[0])]);
        let short = r3.prepare(&frame(&scene, &list), target.texture_ref());
        assert_eq!(short.expect_err("a joint is missing").code, RENDER3D_POSE);
    });
    println!("backends: {runs:?}");
}

#[test]
fn soft_skin_lies_flat_on_what_presses_and_hard_skin_does_not() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let face = |low: f32| board(Vec3::new(-0.8, low, 0.0), Vec3::new(0.8, 2.3, 0.0));
        let shot = |mesh: Mesh, soft: Option<(f32, Hard, f32)>| {
            let mut scene = Scene3d::new();
            let (mut list, how) = build(&mut scene);
            let mut handle = scene.meshes.insert(mesh);
            if let Some((soft, by, bulge)) = soft {
                let mut posed = Mesh::posed(handle);
                let mut still = motion(turn(0.0), Vec3::default(), Vec3::default());
                still[1][3] = soft;
                posed.set_pose([still]);
                posed.set_presses(&[Press { by, bulge }]);
                handle = scene.meshes.insert(posed);
            }
            list.push(DrawItem::Mesh(handle, how));
            let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            draw(gpu, &mut r3, &frame(&scene, &list), &target)
        };
        let skinned = |soft: f32, by: Hard| {
            let skin = Skin::new(vec![[0; 4]; 6], vec![[1.0, 0.0, 0.0, 0.0]; 6]);
            shot(Mesh::new(&face(0.7)).with_skin(skin), Some((soft, by, 0.0)))
        };
        let same = |got: &[u8], want: &[u8]| {
            let budget = ParityBudget::STRICT;
            let result = compare_rgba8(got, want, W as u32, H as u32, &[], &budget).unwrap();
            result.within(&budget)
        };
        let whole = shot(Mesh::new(&face(0.7)), None);
        let pushed_up = shot(Mesh::new(&face(1.5)), None);
        assert!(!same(&whole, &pushed_up));
        let ground = Hard::Box(
            Vec3::new(0.0, 0.5, 0.0),
            Vec3::new(5.0, 1.0, 5.0),
            Quat::IDENTITY,
        );
        assert!(same(&skinned(0.0, ground), &whole));
        assert!(same(&skinned(0.5, ground), &pushed_up));
        // its own bones press only what is softest
        let [a, b] = [-0.8, 0.8].map(|x| (Vec3::new(x, 0.65, 0.0), 0.3));
        let bone = Hard::Bone([a, b]);
        assert!(same(&skinned(0.5, bone), &whole));
        assert!(!same(&skinned(2.4, bone), &whole));
        assert!(!same(&skinned(0.5, Hard::Ball(a.0, 0.3)), &whole));
    });
    println!("backends: {runs:?}");
}

#[test]
fn vertex_normals_shade_round() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let face = board(Vec3::new(-0.8, 0.7, 0.0), Vec3::new(0.8, 2.3, 0.0));
        let ahead = Vec3::new(0.0, 0.0, 1.0);
        let tilted =
            |v: &Vertex| Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 0.4 * v.x).rotate(ahead);
        let shades = |mesh: Mesh| {
            let mut scene = Scene3d::new();
            let (mut list, how) = build(&mut scene);
            let handle = scene.meshes.insert(mesh);
            list.push(DrawItem::Mesh(handle, how));
            let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let picture = draw(gpu, &mut r3, &frame(&scene, &list), &target);
            // across the board, right to left as the light comes from the right
            [182, 171, 160, 149, 138].map(|x| picture[4 * (H / 2 * W + x)])
        };
        let flat = shades(Mesh::new(&face));
        assert!(flat.iter().all(|&s| s == flat[0]), "{flat:?}");
        let even = shades(Mesh::new(&face).with_vertex_normals(vec![ahead; 6]));
        assert!(even.iter().all(|s| s.abs_diff(flat[0]) <= 1), "{even:?}");
        let round = shades(Mesh::new(&face).with_vertex_normals(face.iter().map(tilted).collect()));
        assert!(round.is_sorted_by(|a, b| a > b), "{round:?}");
    });
    println!("backends: {runs:?}");
}

#[test]
fn soaked_cloth_clings_and_shows_what_is_below_unless_it_is_covered() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let at = |i: i32| 0.1 * i as f32;
        let tiles = (-8..8).flat_map(|x| (7..23).map(move |y| (x, y)));
        let tiles = tiles.flat_map(|(x, y)| {
            board(
                Vec3::new(at(x), at(y), 0.0),
                Vec3::new(at(x + 1), at(y + 1), 0.0),
            )
        });
        let cloth: Vec<Vertex> = tiles.collect();
        let ahead = Vec3::new(0.0, 0.0, 1.0);
        let shot = |clings: f32, covered: fn(f32) -> f32, soak: Option<Soak>| {
            let mut scene = Scene3d::new();
            let (mut list, how) = build(&mut scene);
            let clung = cloth.iter().map(|v| Clung {
                by: Vec3::new(-clings * v.x, 0.0, 0.0),
                normal: ahead,
                covered: covered(v.x),
            });
            let n = cloth.len();
            let body = Mesh::new(&cloth)
                .with_vertex_normals(vec![ahead; n])
                .with_skin(Skin::new(vec![[0; 4]; n], vec![[1.0, 0.0, 0.0, 0.0]; n]))
                .with_clung(clung.collect());
            let mut mesh = Mesh::posed(scene.meshes.insert(body));
            mesh.set_pose([motion(turn(0.0), Vec3::default(), Vec3::default())]);
            mesh.set_soaks(soak.as_slice());
            let wet = Wet {
                under: Srgba8::rgb(0, 200, 0),
                lining: Srgba8::rgb(200, 0, 0),
                slime: Srgba8 {
                    a: 0,
                    ..Srgba8::rgb(0, 0, 200)
                },
                ..Wet::default()
            };
            list.push(DrawItem::Mesh(
                scene.meshes.insert(mesh),
                MeshDraw { wet, ..how },
            ));
            let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            draw(gpu, &mut r3, &frame(&scene, &list), &target)
        };
        let green = |picture: &[u8], x: std::ops::Range<usize>| {
            let row = x.map(|x| &picture[4 * (H / 2 * W + x)..]);
            row.filter(|p| p[1] > p[0].max(p[2]) + 25).count()
        };
        let soak = Some(Soak {
            slime: false,
            at: Vec3::new(0.0, 1.5, 0.0),
            radius: 1.6,
            run: 0.0,
            much: 1.0,
        });
        // slime has its own colour, lets nothing through and draws nothing together
        let slime = soak.map(|s| Soak { slime: true, ..s });
        let slimy = shot(0.5, |_| 0.0, slime);
        assert_eq!(green(&slimy, 0..W), 0);
        let row = (0..W).map(|x| &slimy[4 * (H / 2 * W + x)..]);
        let blue = row.filter(|p| p[2] > p[0].max(p[1]) + 25).count();
        let dry = shot(0.5, |_| 0.0, None);
        assert_eq!(green(&dry, 0..W), 0);
        let bare = shot(0.0, |_| 0.0, soak);
        let (left, right) = (green(&bare, 0..W / 2), green(&bare, W / 2..W));
        assert!(left > 8 && right > 8, "{left} {right}");
        assert!(blue.abs_diff(left + right) <= 3, "{blue}");
        // drawn together to half its width
        let clung = green(&shot(0.5, |_| 0.0, soak), 0..W);
        assert!(clung.abs_diff((left + right) / 2) <= 2, "{clung}");
        // where it is covered one sees what is worn there and nothing of what is below
        let half = shot(0.0, |x| if x > -0.05 { 1.0 } else { 0.0 }, soak);
        assert!(green(&half, 0..W / 2) > 5);
        assert_eq!(green(&half, W / 2..W), 0);
        let row = (W / 2..W).map(|x| &half[4 * (H / 2 * W + x)..]);
        assert!(row.filter(|p| p[0] > p[1].max(p[2]) + 25).count() > 5);
    });
    println!("backends: {runs:?}");
}

#[test]
fn single_hairs_go_where_the_cards_go() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let ahead = Vec3::new(0.0, 0.0, 1.0);
        let mut scene = Scene3d::new();
        let (mut list, how) = build(&mut scene);
        let card = board(Vec3::new(-0.5, 1.0, 0.0), Vec3::new(0.5, 2.0, 0.0));
        let body = Mesh::new(&card)
            .with_vertex_normals(vec![ahead; 6])
            .with_skin(Skin::new(vec![[0; 4]; 6], vec![[1.0, 0.0, 0.0, 0.0]; 6]));
        let body = scene.meshes.insert(body);
        // one hair down the middle of the card's first triangle's long side, 10 cm before it
        let hair = |triangle| {
            let points = [0.05, 0.35, 0.65, 0.95].map(|s| HairPoint {
                triangle,
                shares: [0.0, s],
                out: 0.1,
                light: 1.0,
            });
            Hairs::new(4, points.to_vec(), vec![0.0005])
        };
        let hairs = [0, 2].map(|t| scene.hairs.insert(hair(t)));
        let green = Texture::from_rgba(1, 1, &[0, 255, 0, 255]).unwrap();
        let green = scene.textures.add(green);
        let posed = scene.meshes.insert(Mesh::posed(body));
        let place = |scene: &mut Scene3d, x| {
            let there = motion(turn(0.0), Vec3::default(), Vec3::new(x, 0.0, 0.0));
            scene.meshes.get_mut(posed).unwrap().set_pose([there]);
        };
        place(&mut scene, 0.0);
        let show = |hairs, share| MeshDraw {
            hairs: Some(HairShow {
                hairs,
                texture: green,
                share,
                cast: false,
            }),
            ..how
        };
        let mut r3 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // columns with green in them
        let mut see = |scene: &Scene3d, list: &DrawList| {
            let picture = draw(gpu, &mut r3, &frame(scene, list), &target);
            let pixels = picture.chunks(4).enumerate();
            let green = pixels.filter(|(_, p)| p[1] > 40 && p[1] / 2 > p[0]);
            let x: Vec<_> = green.map(|(i, _)| i % W).collect();
            (x.len(), x.iter().sum::<usize>() / x.len().max(1))
        };
        list.push(DrawItem::Mesh(posed, show(hairs[0], 1.0)));
        let (count, middle) = see(&scene, &list);
        assert!((20..200).contains(&count), "{count} pixels of a hair");
        place(&mut scene, 0.6);
        let (moved, right) = see(&scene, &list);
        // a slanted line one pixel wide meets one or two pixels of a row
        assert!(
            moved <= 2 * count + 4 && count <= 2 * moved + 4,
            "{moved} for {count}"
        );
        assert!(right > middle + 15, "{middle} to {right}");
        // the same once more without a new pose
        assert_eq!(see(&scene, &list), (moved, right));

        list.clear();
        list.push(DrawItem::Mesh(posed, show(hairs[0], 0.0)));
        assert_eq!(see(&scene, &list).0, 0, "none asked for");
        list.clear();
        list.push(DrawItem::Mesh(posed, show(hairs[1], 1.0)));
        let wrong = r3.prepare(&frame(&scene, &list), target.texture_ref());
        assert_eq!(wrong.expect_err("no such triangle").code, RENDER3D_HAIR);

        // in the finer sun map it shades its card, and nothing else changes; the sun comes from
        // the side, or the shadow hides behind the hair
        scene.lights.sun.as_mut().unwrap().dir = Vec3::new(0.5, -0.5, -1.0);
        let mut shadow = |scene: &Scene3d| {
            let [bare, shaded] = [false, true].map(|cast| {
                let mut how = show(hairs[0], 1.0);
                how.hairs.as_mut().unwrap().cast = cast;
                list.clear();
                list.push(DrawItem::Mesh(posed, how));
                let mut near = frame(scene, &list);
                (near.options.shadow_near, near.options.shadow_res) = (4.0, 512);
                near.options.point_shadow_res = 1024;
                draw(gpu, &mut r3, &near, &target)
            });
            let pairs = || bare.chunks(4).zip(shaded.chunks(4));
            let brighter = pairs().filter(|(b, s)| s[0] > b[0]).count();
            assert_eq!(brighter, 0, "a shadow only takes light");
            pairs()
                .filter(|(b, s)| s[0] < b[0].saturating_sub(5))
                .count()
        };
        let darker = shadow(&scene);
        assert!((10..400).contains(&darker), "{darker} pixels in the shadow");

        // and so in the light of a lamp all around, or of a cone, unless it is far away
        // (some forty rows of 2 cm pixels, the shadow 2 mm wide: a few of them meet it)
        scene.lights.sun = None;
        let cone = Cone {
            dir: Vec3::new(0.6, 0.0, -1.0),
            inner: 30.0,
            outer: 40.0,
        };
        for (cone, far, dark) in [
            (None, 1.0, 3..400),
            (Some(cone), 1.0, 3..400),
            (None, 4.0, 0..1),
        ] {
            // the shadow is thinner than a pixel and may fall between two: a little aside once more
            let darker = (0..6).map(|step| {
                let lamp = scene.lights.create(PointLight {
                    pos: Vec3::new(0.6 - 0.6 * far + 0.03 * step as f32, 1.5, far),
                    color: Srgba8::WHITE,
                    strength: 2.0,
                    radius: 9.0,
                    flicker: 0.0,
                    seed: 0,
                    shadows: true,
                    cone,
                    ..Default::default()
                });
                let darker = shadow(&scene);
                scene.lights.destroy(lamp);
                darker
            });
            let darker = darker.max().unwrap();
            assert!(dark.contains(&darker), "{darker} pixels, lamp at {far}");
        }
    });
    println!("backends: {runs:?}");
}
