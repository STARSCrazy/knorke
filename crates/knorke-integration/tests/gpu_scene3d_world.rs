//! More things in the world for less (docs/3d/unreal/geometry.md): what does not show is not drawn, crowds of one mesh,
//! terrain, meshes along curves, particles without state, pictures without perspective and signs.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]
#![allow(
    clippy::disallowed_methods,
    reason = "pictures and timings of a test, no simulation"
)]

mod common;

use knorke_gpu::test_support::on_each_backend;
use knorke_integration::sign::Sign;
use knorke_math::{Srgba8, Vec2};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Fog, Frame3d, Options3d, Renderer3d};
use knorke_scene3d::blend::BLEND_ADD;
use knorke_scene3d::light::{Cone, PointLight, Sun};
use knorke_scene3d::textures::Surface;
use knorke_scene3d::{
    Births, Crowd, Curve, GridMap, Heights, Layers, Placement, Profile, Ribbon, RibbonPoint,
    SceneGrid, Swarm, Terrain, Wind, scatter,
};
use knorke_text::{Font, Style};
use knorke_types::{Seed, Slots};

use common::render3d::{draw, hdr_target, look};

const W: usize = 480;
const H: usize = 300;

fn vertex(p: Vec3, u: f32, v: f32) -> Vertex {
    let Vec3 { x, y, z } = p;
    Vertex { x, y, z, u, v }
}

/// An upright board `wide` and `high` on the ground at `at`.
fn board(at: Vec3, wide: f32, high: f32) -> [Vertex; 6] {
    let [a, b, c, d] = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(u, v)| {
        let up = Vec3::new(wide * (u - 0.5), high * (1.0 - v), 0.0);
        vertex(at + up, u, v)
    });
    [a, b, c, a, c, d]
}

fn frame<'a>(
    scene: &'a Scene3d,
    list: &'a DrawList,
    camera: &Camera,
    options: Options3d,
) -> Frame3d<'a> {
    Frame3d {
        scene,
        list,
        view: View::new(camera, W, H, 0.0),
        time: 0.0,
        options,
        palette: None,
    }
}

fn grey(scene: &mut Scene3d, g: u8) -> i32 {
    scene
        .textures
        .add(Texture::from_rgba(1, 1, &[g, g, g, 255]).unwrap())
}

const SUN: Sun = Sun {
    dir: Vec3::new(0.6, -1.0, -0.5),
    color: Srgba8::rgb(255, 240, 220),
    strength: 0.9,
    shadows: true,
    mask: None,
    channels: 255,
};

/// 400 boards all around the eye, one mesh each, give the picture of one mesh with all of them, shadows included;
/// most are not drawn.
#[test]
fn what_does_not_show_is_not_drawn() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.3);
        scene.lights.sun = Some(SUN);
        let (wall, ground) = (grey(&mut scene, 220), grey(&mut scene, 150));
        let how = MeshDraw::new(wall, 1.0, false);
        let v = Vec3::new;
        let [a, b, c, d] = [
            v(-30., 0., -30.),
            v(30., 0., -30.),
            v(30., 0., 30.),
            v(-30., 0., 30.),
        ]
        .map(|p| vertex(p, 0.0, 0.0));
        let floor = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        let floor = DrawItem::Mesh(floor, MeshDraw::new(ground, 1.0, false));
        let (mut each, mut at_once) = (DrawList::new(), DrawList::new());
        for l in [&mut each, &mut at_once] {
            l.push(floor);
        }
        let mut all = Vec::new();
        for k in 0..400 {
            let at = v(
                (k % 20) as f32 * 2.0 - 19.0,
                0.0,
                (k / 20) as f32 * 2.0 - 19.0,
            );
            let one = board(at, 0.5, 1.0 + 0.1 * (k % 7) as f32);
            all.extend(one);
            let mesh = scene.meshes.insert(Mesh::new(&one));
            each.push(DrawItem::Mesh(mesh, how));
        }
        let all = scene.meshes.insert(Mesh::new(&all));
        at_once.push(DrawItem::Mesh(all, how));
        let options = Options3d {
            lighting: true,
            shadow_res: 1024,
            shadow_half: 20.0,
            ..Options3d::default()
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        for yaw in [0.3, 2.0, 4.0] {
            let camera = Camera {
                position: v(0.0, 1.7, 0.0),
                yaw,
                pitch: -0.15,
                ..Camera::default()
            };
            let apart = draw(
                gpu,
                &mut r,
                &frame(&scene, &each, &camera, options),
                &target,
            );
            let stats = r.stats();
            assert!(
                stats.culled > 200 && stats.draws + stats.culled == 401,
                "{stats:?}"
            );
            assert_eq!(stats.shadow_draws, 401, "all of them cast");
            let whole = draw(
                gpu,
                &mut r,
                &frame(&scene, &at_once, &camera, options),
                &target,
            );
            assert_eq!(r.stats().culled, 0);
            assert!(apart == whole, "turned by {yaw}");
            if yaw == 0.3 {
                look("cull", &apart, W);
            }
        }

        // a sight range leaves out what is far, and not its shadow
        let mut near = DrawList::new();
        for item in each.items() {
            let mut item = *item;
            if let DrawItem::Mesh(_, d) = &mut item {
                d.sight = 6.0;
            }
            near.push(item);
        }
        let camera = Camera {
            position: v(0.0, 1.7, 0.0),
            ..Camera::default()
        };
        draw(
            gpu,
            &mut r,
            &frame(&scene, &each, &camera, options),
            &target,
        );
        let far = r.stats();
        draw(
            gpu,
            &mut r,
            &frame(&scene, &near, &camera, options),
            &target,
        );
        let stats = r.stats();
        assert!(
            (2..far.draws / 2).contains(&stats.draws),
            "{stats:?} of {far:?}"
        );
    });
}

/// A hall of 64 x 64 cells is drawn in the chunks that show.
#[test]
fn chunks_that_do_not_show_are_not_drawn() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        let floor = grey(&mut scene, 150);
        let mut map = GridMap::new(64, 64, 1.0);
        for z in 0..64 {
            for x in 0..64 {
                map.cell_mut(x, z).unwrap().floor_texture = floor;
            }
        }
        let grid = scene.grids.insert(SceneGrid::new(map));
        scene.prepare();
        let mut list = DrawList::new();
        list.push(DrawItem::Grid(grid));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |yaw, pitch, draw_distance| {
            let camera = Camera {
                position: Vec3::new(32.0, 1.7, 32.0),
                yaw,
                pitch,
                ..Camera::default()
            };
            let options = Options3d {
                draw_distance,
                ..Options3d::default()
            };
            let picture = draw(
                gpu,
                &mut r,
                &frame(&scene, &list, &camera, options),
                &target,
            );
            (picture, r.stats())
        };
        let (_, all) = shot(0.0, 0.0, 0.0);
        assert!(all.culled >= all.draws, "{all:?}");
        let (picture, up) = shot(0.0, 1.4, 0.0);
        assert_eq!(up.draws, 0, "nothing but sky: {up:?}");
        assert!(picture.chunks(4).all(|p| p[..3] == [0, 0, 0]));
        let (_, near) = shot(0.0, 0.0, 6.0);
        assert!(near.draws < all.draws && near.draws > 0, "{near:?}");
        // the draw distance goes along the ground: how high the eye is does not matter
        let mut above = |draw_distance| {
            let camera = Camera {
                position: Vec3::new(32.0, 30.0, 32.0),
                pitch: -1.57,
                ..Camera::default()
            };
            let options = Options3d {
                draw_distance,
                ..Options3d::default()
            };
            let f = frame(&scene, &list, &camera, options);
            let picture = draw(gpu, &mut r, &f, &target);
            picture.chunks(4).filter(|p| p[0] > 0).count()
        };
        let (some, whole) = (above(6.0), above(0.0));
        assert!(some > 1000 && some < whole / 2, "{some} of {whole}");
    });
}

/// A grid casts the same shadows in a parallel picture as in one from far off, those of its unseen roofs too.
#[test]
fn a_grid_casts_in_a_parallel_picture() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.3);
        scene.lights.sun = Some(SUN);
        let floor = grey(&mut scene, 150);
        let mut map = GridMap::new(16, 16, 1.0);
        for z in 0..16 {
            for x in 0..16 {
                let cell = map.cell_mut(x, z).unwrap();
                cell.floor_texture = floor;
                cell.ceiling_height = if (x, z) == (8, 8) { 0.0 } else { 2.0 };
            }
        }
        let grid = scene.grids.insert(SceneGrid::new(map));
        scene.prepare();
        let mut list = DrawList::new();
        list.push(DrawItem::Grid(grid));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let middle = Vec3::new(8.0, 0.0, 8.0);
        let down = Camera {
            position: middle + Vec3::new(0.0, 60.0, 0.0),
            pitch: -1.57,
            fov_y: 2.0 * (5.0_f32 / 60.0).atan().to_degrees(),
            ..Camera::default()
        };
        let far_off = View::new(&down, W, H, 0.0);
        let parallel = View::parallel(&down, middle, 10.0, 20.0, (W, H));
        let mut shade = |view, draw_distance| {
            let [with, without] = [4096, 0].map(|shadow_res| {
                let options = Options3d {
                    lighting: true,
                    shadow_res,
                    // the box lies around the eye
                    shadow_half: 45.0,
                    draw_distance,
                    ..Options3d::default()
                };
                let f = Frame3d {
                    view,
                    ..frame(&scene, &list, &down, options)
                };
                draw(gpu, &mut r, &f, &target)
            });
            differ(&with, &without, 20)
        };
        let want = shade(far_off, 0.0);
        assert!(want > 0.01, "{want}");
        for draw_distance in [0.0, 12.0] {
            let got = shade(parallel, draw_distance);
            assert!((got / want - 1.0).abs() < 0.1, "{got}, not {want}");
        }
    });
}

/// A blade of grass: a strip `parts` high that gets narrow, lit as the ground it stands on.
fn blade(parts: u32, wide: f32, high: f32) -> (Vec<Vertex>, Vec<Vec3>) {
    let row = |k: u32| {
        let v = k as f32 / parts as f32;
        let half = 0.5 * wide * (1.0 - v * v);
        [-1.0, 1.0].map(|s| vertex(Vec3::new(s * half, high * v, 0.05 * v * v), 0.5, 1.0 - v))
    };
    let mut verts = Vec::new();
    for k in 0..parts {
        let ([a, b], [c, d]) = (row(k), row(k + 1));
        verts.extend([a, c, b, b, c, d]);
    }
    let up = Vec3::new(0.0, 0.9, 0.436);
    (verts.clone(), vec![up; verts.len()])
}

/// The share of pixels that differ by more than `by` in a channel.
fn differ(a: &[u8], b: &[u8], by: u8) -> f32 {
    let far = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > by);
    let n = a.chunks(4).zip(b.chunks(4)).filter(|&p| far(p)).count();
    n as f32 / (a.len() / 4) as f32
}

/// 10 000 blades in one draw call give the picture of 10 000 meshes, in the light of sun and lamp and with their shadows.
#[test]
fn a_crowd_is_the_same_as_each_by_itself() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let v = Vec3::new;
        for smooth in [false, true] {
            let mut scene = Scene3d::new();
            scene.lights.ambient = (Srgba8::WHITE, 0.3);
            scene.lights.sun = Some(SUN);
            let lamp = scene.lights.create(PointLight {
                pos: v(-1.0, 2.0, -5.0),
                color: Srgba8::rgb(255, 120, 60),
                strength: 1.0,
                radius: 6.0,
                flicker: 0.0,
                seed: 0,
                shadows: true,
                cone: Some(Cone {
                    dir: v(0.2, -1.0, 0.0),
                    inner: 30.0,
                    outer: 45.0,
                }),
                ..Default::default()
            });
            let texels = [90, 150, 60, 255, 40, 80, 30, 255];
            let green = scene
                .textures
                .add(Texture::from_rgba(1, 2, &texels).unwrap());
            let soil = grey(&mut scene, 110);
            let [a, b, c, d] = [
                v(-9., 0., -19.),
                v(9., 0., -19.),
                v(9., 0., 1.),
                v(-9., 0., 1.),
            ]
            .map(|p| vertex(p, 0.0, 0.0));
            let ground = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
            let ground = DrawItem::Mesh(ground, MeshDraw::new(soil, 1.0, false));
            let (verts, normals) = blade(2, 0.05, 0.4);
            let build = |verts: &[Vertex], normals: Vec<Vec3>| {
                let mesh = Mesh::new(verts);
                if smooth {
                    mesh.with_vertex_normals(normals)
                } else {
                    mesh
                }
            };
            let area = (Vec2::new(-8.0, -18.0), Vec2::new(8.0, 0.0));
            let mut places = scatter(Seed(3), area, 0.095, |_, _| Some(0.0));
            places.truncate(10_000);
            assert_eq!(places.len(), 10_000);
            for (k, p) in places.iter_mut().enumerate() {
                p.scale = 0.7 + 0.1 * (k % 7) as f32;
            }
            let how = MeshDraw {
                channels: 2,
                ..MeshDraw::new(green, 1.0, false)
            };
            let (mut each_of, mut at_once) = (DrawList::new(), DrawList::new());
            for l in [&mut each_of, &mut at_once] {
                l.push(ground);
            }
            for p in &places {
                let stand =
                    |w: &Vertex| vertex(p.turn.rotate(v(w.x, w.y, w.z) * p.scale) + p.at, w.u, w.v);
                let verts: Vec<_> = verts.iter().map(stand).collect();
                let normals = normals.iter().map(|&n| p.turn.rotate(n)).collect();
                let mesh = scene.meshes.insert(build(&verts, normals));
                each_of.push(DrawItem::Mesh(mesh, how));
            }
            let one = scene.meshes.insert(build(&verts, normals.clone()));
            let crowd = scene.crowds.insert(Crowd::new(one, places));
            at_once.push(DrawItem::Crowd(crowd, how));
            let options = Options3d {
                lighting: true,
                shadow_res: 1024,
                shadow_half: 12.0,
                ..Options3d::default()
            };
            let camera = Camera {
                position: v(0.0, 1.6, 1.0),
                pitch: -0.3,
                ..Camera::default()
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let shots = [&each_of, &each_of, &at_once, &at_once].map(|list| {
                let start = std::time::Instant::now();
                let picture = draw(gpu, &mut r, &frame(&scene, list, &camera, options), &target);
                (picture, r.stats(), start.elapsed())
            });
            let [_, each, first, again] = shots;
            println!("second picture: {:?} each, {:?} at once", each.2, again.2);
            assert_eq!(
                (first.1.draws, first.1.shadow_draws),
                (2, 4),
                "{:?}",
                first.1
            );
            assert_eq!((first.1.mesh_uploads, again.1.mesh_uploads), (2, 0));
            let off = differ(&each.0, &first.0, 8);
            assert!(off < 0.002, "{off}");
            assert!(first.0 == again.0);
            // the same in the cube maps of a bare lamp and with outlines, which take normals and depth too, and out of
            // the sun by its light channels
            scene.lights.sun = Some(Sun { channels: 1, ..SUN });
            let bare = PointLight {
                cone: None,
                ..*scene.lights.get(lamp).unwrap()
            };
            scene.lights.set(lamp, bare);
            let options = Options3d {
                outlines: Some(knorke_render3d::Outlines::default()),
                point_shadow_res: 256,
                ..options
            };
            let shots = [&each_of, &at_once]
                .map(|list| draw(gpu, &mut r, &frame(&scene, list, &camera, options), &target));
            let off = differ(&shots[0], &shots[1], 8);
            assert!(off < 0.004, "{off}");
            assert!(differ(&shots[1], &first.0, 8) > 0.05);
            look(
                if smooth { "crowd_smooth" } else { "crowd_flat" },
                &first.0,
                W,
            );
        }
    });
    assert_eq!(runs.len(), 2, "both backends");
}

/// The wind moves the top of a reed and not its foot, by the time alone; a crowd ends softly at its sight range and
/// takes the tint of each place.
#[test]
fn reeds_sway_and_the_far_ones_go() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let v = Vec3::new;
        let mut scene = Scene3d::new();
        let white = grey(&mut scene, 255);
        let (verts, _) = blade(12, 0.1, 1.0);
        let reed = scene.meshes.insert(Mesh::new(&verts));
        let mut crowd = Crowd::new(
            reed,
            [Placement {
                tint: Srgba8::rgb(255, 0, 0),
                ..Placement::new(v(0.0, -0.5, -2.0))
            }],
        );
        crowd.bend = 0.2;
        let crowd = scene.crowds.insert(crowd);
        let mut list = DrawList::new();
        list.push(DrawItem::Crowd(crowd, MeshDraw::new(white, 1.0, false)));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let camera = Camera::default();
        // the middle of what is red in the row a share `up` of the reed's height from its foot
        let middle = |picture: &[u8], up: f32| {
            let y = H as f32 * 0.5 + (0.5 - up) / 2.0 * 0.5 * H as f32 * 3.0_f32.sqrt();
            let row = &picture[4 * W * y as usize..][..4 * W];
            let red = row
                .chunks(4)
                .enumerate()
                .filter(|(_, p)| p[..3] == [255, 0, 0]);
            let all: Vec<_> = red.map(|(x, _)| x as f32).collect();
            (!all.is_empty()).then(|| all.iter().sum::<f32>() / all.len() as f32)
        };
        let mut shot = |scene: &Scene3d, time| {
            let mut f = frame(scene, &list, &camera, Options3d::default());
            f.time = time;
            draw(gpu, &mut r, &f, &target)
        };
        let calm = shot(&scene, 0.0);
        assert!(shot(&scene, 1.0) == calm, "no wind");
        scene.wind = Wind {
            velocity: v(4.0, 0.0, 0.0),
            gusts: 0.0,
        };
        let blown = shot(&scene, 0.0);
        assert!(shot(&scene, 1.0) == blown, "steady");
        let still = middle(&calm, 0.5).unwrap();
        let foot = middle(&blown, 0.02).unwrap();
        // an arc of 0.8 radians: 0.0995 to the side at half its length and 0.487 high
        let half = middle(&blown, 0.487).unwrap();
        let per = 0.5 * H as f32 * 3.0_f32.sqrt() / 2.0;
        assert!((foot - still).abs() < 1.0, "{foot} {still}");
        assert!((half - still - 0.0995 * per).abs() < 1.5, "{half} {still}");
        assert!(middle(&blown, 0.95).is_none(), "it is no longer so high");
        scene.wind.gusts = 1.0;
        let gusts = [0.0, 0.3, 0.6].map(|t| shot(&scene, t));
        assert!(gusts[0] != gusts[1] && gusts[1] != gusts[2]);
        assert!(shot(&scene, 0.3) == gusts[1], "the time alone");
        // no jump, whenever a wave starts anew
        let mut last = shot(&scene, 5.0);
        for k in 1..=240 {
            let next = shot(&scene, 5.0 + f64::from(k) / 240.0);
            let moved = differ(&last, &next, 100) * (W * H) as f32;
            assert!(moved < 200.0, "{moved} pixels at {k}");
            last = next;
        }

        // a row of posts into the distance
        scene.wind = Wind::default();
        let posts = (0..400).map(|k| {
            let at = v((k % 20) as f32 * 0.4 - 3.8, -0.5, -1.0 - (k / 20) as f32);
            Placement::new(at)
        });
        scene.crowds.get_mut(crowd).unwrap().set_places(posts);
        let mut shot = |sight| {
            let how = MeshDraw {
                sight,
                ..MeshDraw::new(white, 1.0, false)
            };
            list.clear();
            list.push(DrawItem::Crowd(crowd, how));
            let camera = Camera {
                position: v(0.0, 3.0, 0.0),
                pitch: -0.4,
                ..Camera::default()
            };
            let picture = draw(
                gpu,
                &mut r,
                &frame(&scene, &list, &camera, Options3d::default()),
                &target,
            );
            let count = |rows: &[u8]| rows.chunks(4).filter(|p| p[0] > 0).count();
            // the rest thins out from 8.4 on
            let (far, near) = picture.split_at(4 * W * (H * 2 / 3));
            (count(far), count(near), r.stats().culled)
        };
        let (all, near) = (shot(0.0), shot(12.0));
        assert_eq!(all.1, near.1, "what is near stays");
        assert!(
            near.0 < all.0 * 2 / 3 && near.0 > all.0 / 50,
            "{near:?} of {all:?}"
        );
        assert_eq!((near.2, shot(0.5).2), (0, 1));
    });
}

/// A smooth texture with spots of light and dark around `color`, that goes on over its rims.
fn spotted(seed: u64, color: [f32; 3], strong: f32) -> Texture {
    const N: i32 = 64;
    let lot = |x: i32, y: i32, cells: i32| {
        let (x, y) = (x.rem_euclid(cells) as u64, y.rem_euclid(cells) as u64);
        let at = Seed(seed).derive(cells as u64).derive(x).derive(y);
        knorke_types::unit_f32(at.0)
    };
    let noise = |x: i32, y: i32, cells: i32| {
        let (fx, fy) = ((x * cells) as f32 / N as f32, (y * cells) as f32 / N as f32);
        let (i, j) = (fx as i32, fy as i32);
        let (u, v) = (fx.fract(), fy.fract());
        let row = |j: i32| lot(i, j, cells) * (1.0 - u) + lot(i + 1, j, cells) * u;
        row(j) * (1.0 - v) + row(j + 1) * v
    };
    let texels: Vec<u8> = (0..N * N)
        .flat_map(|k| {
            let (x, y) = (k % N, k / N);
            let n = 0.5 * noise(x, y, 8) + 0.3 * noise(x, y, 16) + 0.2 * noise(x, y, 32);
            let [r, g, b] = color.map(|c| (c * (1.0 + strong * (2.0 * n - 1.0))).min(255.0) as u8);
            [r, g, b, 255]
        })
        .collect();
    Texture::from_rgba(N as usize, N as usize, &texels)
        .unwrap()
        .smoothed()
}

/// Tiles of every level cover the ground without a gap and hardly change the picture, and a texture of shares shows the
/// layer it names, with its own surface and normal map.
#[test]
fn terrain_has_no_gaps_and_shows_its_layers() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.4);
        scene.lights.sun = Some(Sun {
            shadows: false,
            ..SUN
        });
        let hills = |x: f32, z: f32| {
            3.0 * (0.11 * x).sin() * (0.13 * z).cos() + 0.5 * (0.9 * x + 0.4 * z).sin()
        };
        let ground = Heights::new(Vec2::new(-64.0, -64.0), 1.0, [129, 129], hills);
        let grey = scene.textures.add(spotted(1, [120.0; 3], 0.0));
        let terrain = Terrain::new(&ground, 16, &mut scene.meshes);
        let options = Options3d {
            lighting: true,
            ..Options3d::default()
        };
        let camera = Camera {
            position: Vec3::new(0.0, ground.at(0.0, 20.0).unwrap() + 9.0, 20.0),
            pitch: -0.75,
            ..Camera::default()
        };
        let mut list = DrawList::new();
        let mut shot = |fine| {
            list.clear();
            let how = MeshDraw::new(grey, 1.0, false);
            terrain.draw(&mut list, camera.position, fine, how);
            let picture = draw(
                gpu,
                &mut r,
                &frame(&scene, &list, &camera, options),
                &target,
            );
            (picture, r.stats().vertices)
        };
        let (fine, coarse) = (shot(1e9), shot(6.0));
        for (picture, _) in [&fine, &coarse] {
            assert!(picture.chunks(4).all(|p| p[0] > 20), "a gap");
        }
        assert!(3 * coarse.1 < fine.1, "{} of {}", coarse.1, fine.1);
        let off = differ(&fine.0, &coarse.0, 24);
        assert!(off < 0.02, "{off}");

        // all of it the second layer: the same as that texture by itself
        let mut layers = [0; 4];
        for (k, layer) in layers.iter_mut().enumerate() {
            let mut color = [40.0; 3];
            color[k % 3] = 180.0;
            *layer = scene.textures.add(spotted(k as u64, color, 0.5));
        }
        let bumps = scene.textures.add(spotted(9, [128.0, 128.0, 250.0], 0.3));
        let surface = Surface {
            roughness: 0.15,
            metallic: 0.5,
            ..Surface::default()
        };
        assert!(scene.textures.set_surface(layers[1], Some(surface)));
        assert!(scene.textures.set_relief(layers[1], Some((bumps, 2))));
        let flat = Heights::new(Vec2::new(-8.0, -8.0), 8.0, [3, 3], |_, _| 0.0);
        let shares = scene.textures.add(flat.paint(|_, _| [0.0, 2.0, 0.0, 0.0]));
        let mix = Layers {
            textures: layers,
            repeat: [1.0; 2],
        };
        assert!(scene.textures.set_layers(shares, Some(mix)));
        let plain = Terrain::new(&flat, 2, &mut scene.meshes);
        // with the outlines' second target too: the mix has a program of its own for that
        let options = Options3d {
            outlines: Some(knorke_render3d::Outlines::default()),
            reflections: true,
            ..options
        };
        // for the floor to mirror
        let wall = Mesh::new(&board(Vec3::new(0.0, 0.0, -1.5), 12.0, 1.5));
        let wall = scene.meshes.insert(wall);
        let camera = Camera {
            position: Vec3::new(0.0, 4.0, 5.0),
            pitch: -0.9,
            ..Camera::default()
        };
        let mut shot = |scene: &Scene3d, texture| {
            list.clear();
            let how = MeshDraw::new(texture, 1.0, false);
            plain.draw(&mut list, camera.position, 100.0, how);
            list.push(DrawItem::Mesh(wall, MeshDraw::new(layers[0], 1.0, false)));
            let frame = frame(scene, &list, &camera, options);
            // the first is what the second mirrors
            draw(gpu, &mut r, &frame, &target);
            draw(gpu, &mut r, &frame, &target)
        };
        let (by_itself, mixed) = (shot(&scene, layers[1]), shot(&scene, shares));
        let off = differ(&by_itself, &mixed, 3);
        assert!(off < 0.002, "{off}");
        // a layer without a surface stays as matte as it is by itself
        let first = scene.textures.add(flat.paint(|_, _| [1.0, 0.0, 0.0, 0.0]));
        assert!(scene.textures.set_layers(first, Some(mix)));
        let off = differ(&shot(&scene, layers[0]), &shot(&scene, first), 3);
        assert!(off < 0.002, "matte: {off}");
        assert!(scene.textures.set_layers(shares, None));
        assert!(differ(&by_itself, &shot(&scene, shares), 3) > 0.5);

        // half and half: every place shows one of the two or something between, and both show
        let half = scene.textures.add(flat.paint(|_, _| [1.0, 1.0, 0.0, 0.0]));
        assert!(scene.textures.set_layers(half, Some(mix)));
        let both = shot(&scene, half);
        look("layers", &both, W);
        let more = |a: usize, b: usize| {
            let much = |p: &&[u8]| p[a] > p[b].saturating_add(40);
            both.chunks(4).filter(much).count() as f32 / (W * H) as f32
        };
        assert!(
            more(0, 1) > 0.1 && more(1, 0) > 0.1,
            "{} {}",
            more(0, 1),
            more(1, 0)
        );
    });
}

/// The middle, weighed by brightness, and the sum of all that shows (linear, all channels).
fn weigh(gpu: knorke_gpu::Gpu<'_>, target: &knorke_gpu::Texture<'_>) -> ([f32; 2], f32) {
    let texels = knorke_gpu::test_support::read_texture(gpu, target.texture_ref());
    let half = |b: &[u8]| knorke_gpu::test_support::half_to_f32(u16::from_le_bytes([b[0], b[1]]));
    let (mut at, mut sum) = ([0.0; 2], 0.0);
    for (k, px) in texels.chunks(8).enumerate() {
        let c = half(px) + half(&px[2..]) + half(&px[4..]);
        at[0] += c * ((k % W) as f32 + 0.5);
        at[1] += c * ((k / W) as f32 + 0.5);
        sum += c;
    }
    (at.map(|v| v / sum), sum)
}

/// Where a particle is follows from the time by the laws of motion; light, softness and count do what they say.
#[test]
fn a_swarm_follows_the_time_alone() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let v = Vec3::new;
        let mut scene = Scene3d::new();
        let white = grey(&mut scene, 255);
        let camera = Camera::default();
        // pixels per unit two units off
        let per = 0.5 * H as f32 * 3.0_f32.sqrt() / 2.0;
        let one = Swarm {
            count: 1,
            at: v(-0.5, 0.0, -2.0),
            births: Births::Once(10.0, 0.0),
            life: 8.0,
            velocity: v(0.5, 0.5, 0.0),
            gravity: v(0.0, -0.4, 0.0),
            size: (0.2, 0.2),
            colors: [Srgba8::rgb(128, 128, 128); 3],
            texture: white,
            blend: BLEND_ADD,
            ..Swarm::default()
        };
        let mut shot = |scene: &mut Scene3d, swarm: Swarm, time, options| {
            scene.swarms = Slots::new();
            let mut list = DrawList::new();
            for item in scene.meshes.iter().map(|(h, _)| h) {
                list.push(DrawItem::Mesh(item, MeshDraw::new(white, 0.0, false)));
            }
            list.push(DrawItem::Swarm(scene.swarms.insert(swarm)));
            let mut f = frame(scene, &list, &camera, options);
            f.time = time;
            common::render3d::draw_hdr(gpu, &mut r, &f, &target);
            (weigh(gpu, &target), r.stats().transparent)
        };
        let bare = Options3d::default();
        let at = |([x, y], _): ([f32; 2], f32), p: [f32; 2]| {
            let off = (x - 240.0 - p[0] * per).hypot(y - 150.0 + p[1] * per);
            assert!(off < 0.6, "{x} {y}, not {p:?}");
        };
        // it flies as a stone does
        for t in [0.0, 1.0, 2.0, 3.0] {
            let (seen, _) = shot(&mut scene, one, 10.0 + f64::from(t), bare);
            at(seen, [-0.5 + 0.5 * t, 0.5 * t - 0.2 * t * t]);
            // 26 pixels a side in the grey of 128
            let sum = 3.0 * 0.2159 * (0.2 * per) * (0.2 * per);
            assert!((seen.1 / sum - 1.0).abs() < 0.1, "{} {sum}", seen.1);
        }
        assert_eq!(shot(&mut scene, one, 9.9, bare).0.1, 0.0, "not yet");
        let gone = shot(&mut scene, one, 18.1, bare);
        assert_eq!((gone.0.1, gone.1), (0.0, 0), "no more");
        // in thick air it goes with the wind
        scene.wind.velocity = v(0.3, 0.0, 0.0);
        let slow = Swarm {
            velocity: Vec3::default(),
            gravity: Vec3::default(),
            drag: 50.0,
            ..one
        };
        at(
            shot(&mut scene, slow, 13.0, bare).0,
            [-0.5 + 0.3 * (3.0 - 0.02), 0.0],
        );
        // lit as a whole: half the light is half as bright
        let still = Swarm {
            velocity: Vec3::default(),
            gravity: Vec3::default(),
            ..one
        };
        let full = shot(&mut scene, still, 11.0, bare).0.1;
        scene.lights.ambient = (Srgba8::WHITE, 0.5);
        let lit = Swarm { lit: true, ..still };
        let lighting = Options3d {
            lighting: true,
            ..bare
        };
        let half = shot(&mut scene, lit, 11.0, lighting).0.1;
        assert!((half / full - 0.5).abs() < 0.01, "{half} of {full}");
        // a black wall half a unit behind it: hard it stays, soft over one unit half of it is left
        let wall = Mesh::new(&board(v(0.0, -4.0, -2.5), 20.0, 8.0));
        scene.meshes.insert(wall);
        let soft = Swarm { soft: 1.0, ..still };
        let [hard, soft] = [still, soft].map(|s| shot(&mut scene, s, 11.0, bare).0.1);
        assert!((hard / full - 1.0).abs() < 0.01, "{hard} of {full}");
        assert!((soft / full - 0.5).abs() < 0.02, "{soft} of {full}");
        let behind = Swarm {
            at: v(0.0, 0.0, -3.0),
            ..still
        };
        assert_eq!(shot(&mut scene, behind, 11.0, bare).0.1, 0.0);
        // each of many is there, all of the time and every time the same
        scene.meshes = Slots::new();
        let many = Swarm {
            count: 4000,
            at: v(0.0, 0.0, -3.0),
            half: Vec3::splat(0.8),
            births: Swarm::default().births,
            velocity: v(0.0, 0.05, 0.0),
            gravity: Vec3::default(),
            spread: 180.0,
            eddies: (0.1, 0.5),
            size: (0.02, 0.02),
            ..one
        };
        let sums = [0.0, 3.3, 1e6, -7.0].map(|t| shot(&mut scene, many, t, bare).0);
        // three quarters of the longest life on average
        let each = 3.0 * 0.2159 * (0.02 * per * 2.0 / 3.0).powi(2);
        for (_, sum) in sums {
            let there = sum / each / 4000.0;
            assert!((0.68..0.86).contains(&there), "{there}");
        }
        assert!(sums[0] != sums[1]);
        assert_eq!(shot(&mut scene, many, 3.3, bare).0, sums[1]);
        let most = Swarm {
            count: knorke_scene3d::swarm::SWARM_MAX,
            ..many
        };
        scene.swarms = Slots::new();
        let mut list = DrawList::new();
        list.push(DrawItem::Swarm(scene.swarms.insert(most)));
        for count in ["first", "second"] {
            let start = std::time::Instant::now();
            common::render3d::draw_hdr(gpu, &mut r, &frame(&scene, &list, &camera, bare), &target);
            println!("a million particles, {count}: {:?}", start.elapsed());
        }
        let there = weigh(gpu, &target).1 / each / most.count as f32;
        assert!((0.68..0.86).contains(&there), "{there}");
    });
}

/// A band is as wide as it says from wherever it is seen, and a texture lies along it.
#[test]
fn a_ribbon_turns_to_the_eye() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut scene = Scene3d::new();
        let texels = [255, 0, 0, 255, 0, 255, 0, 255];
        let texture = Texture::from_rgba(2, 1, &texels).unwrap();
        let texture = scene.textures.add(texture);
        let point = |x: f32, y: f32, z: f32| RibbonPoint {
            at: Vec3::new(x, y, z),
            width: 0.2,
            color: Srgba8::WHITE,
        };
        let per = 0.5 * H as f32 * 3.0_f32.sqrt() / 2.0;
        for (a, b) in [((-0.5, 0.0), (0.5, 0.0)), ((0.0, -0.5), (0.0, 0.5))] {
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let points = [a, mid, b].map(|(x, y)| point(x, y, -2.0)).to_vec();
            scene.ribbons = Slots::new();
            let ribbon = scene.ribbons.insert(Ribbon {
                points,
                texture,
                ..Ribbon::default()
            });
            let mut list = DrawList::new();
            list.push(DrawItem::Ribbon(ribbon));
            let f = frame(&scene, &list, &Camera::default(), Options3d::default());
            let picture = draw(gpu, &mut r, &f, &target);
            let count = |c: usize| picture.chunks(4).filter(|p| p[c] > 128).count() as f32;
            // the colours mix over half the band between the texels' middles
            let area = 0.2 * per * per;
            let both = picture.chunks(4).filter(|p| p[0] > 0 || p[1] > 0).count() as f32;
            assert!((both / area - 1.0).abs() < 0.05, "{both} of {area}");
            assert!((count(0) / count(1) - 1.0).abs() < 0.05);
        }
    });
}

/// Without perspective a thing is as large in front as at the back, and shadows and occlusion still lie where they belong.
#[test]
fn a_parallel_picture_has_no_vanishing_point() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let v = Vec3::new;
        let mut scene = Scene3d::new();
        let white = grey(&mut scene, 255);
        let cam = Camera::default();
        let view = View::parallel(&cam, v(100.0, 5.0, 40.0), 15.0, 60.0, (W, H));
        let mut list = DrawList::new();
        for (x, z) in [(95.0, 0.0), (105.0, 80.0)] {
            let mesh = scene
                .meshes
                .insert(Mesh::new(&board(v(x, 4.0, z), 2.0, 3.0)));
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
        }
        let f = Frame3d {
            view,
            ..frame(&scene, &list, &cam, Options3d::default())
        };
        let picture = draw(gpu, &mut r, &f, &target);
        // 20 pixels a unit
        for left in [true, false] {
            let on = picture.chunks(4).enumerate();
            let on = on.filter(|(k, p)| p[0] > 0 && (k % W < W / 2) == left);
            let on: Vec<_> = on.map(|(k, _)| (k % W, k / W)).collect();
            let span = |f: fn(&(usize, usize)) -> usize| {
                let all = on.iter().map(f);
                (all.clone().min().unwrap(), all.max().unwrap() + 1)
            };
            let (x, y) = (span(|p| p.0), span(|p| p.1));
            let near = |a: usize, b: f32| assert!((a as f32 - b).abs() <= 1.0, "{x:?} {y:?}");
            near(x.0, if left { 120.0 } else { 320.0 });
            near(x.1, if left { 160.0 } else { 360.0 });
            near(y.0, 110.0);
            near(y.1, 170.0);
        }

        // posts on the ground, seen from above at a slant
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.4);
        scene.lights.sun = Some(SUN);
        let (light, soil) = (grey(&mut scene, 220), grey(&mut scene, 150));
        let floor = Heights::new(Vec2::new(70.0, 10.0), 60.0, [2, 2], |_, _| 0.0);
        let floor = Terrain::new(&floor, 2, &mut scene.meshes);
        let mut list = DrawList::new();
        floor.draw(
            &mut list,
            v(100.0, 0.0, 40.0),
            100.0,
            MeshDraw::new(soil, 1.0, false),
        );
        let post = Curve::through([v(0.0, 0.0, 0.0), v(0.0, 2.0, 0.0)], false);
        let post = Mesh::along(&post.stations(2.0, false), &Profile::pipe(0.4, 16), 1.0);
        let post = scene.meshes.insert(post);
        let places = (0..49).map(|k| {
            Placement::new(v(
                88.0 + (k % 7) as f32 * 4.0,
                0.0,
                28.0 + (k / 7) as f32 * 4.0,
            ))
        });
        let posts = scene.crowds.insert(Crowd::new(post, places));
        list.push(DrawItem::Crowd(posts, MeshDraw::new(light, 1.0, false)));
        let slant = Camera {
            yaw: 0.6,
            pitch: -0.7,
            ..Camera::default()
        };
        let view = View::parallel(&slant, v(100.0, 0.0, 40.0), 16.0, 60.0, (W, H));
        let mut shot = |shadows: bool| {
            let options = Options3d {
                lighting: true,
                shadow_res: if shadows { 1024 } else { 0 },
                shadow_half: 24.0,
                ambient_occlusion: Some(knorke_render3d::AmbientOcclusion::default()),
                ..Options3d::default()
            };
            let f = Frame3d {
                view,
                ..frame(&scene, &list, &slant, options)
            };
            draw(gpu, &mut r, &f, &target)
        };
        let (with, without) = (shot(true), shot(false));
        look("parallel", &with, W);
        let shade = differ(&with, &without, 20);
        // a post shades a strip 0.8 wide and 1.56 long of its 16 square units, half of it behind the post
        assert!((0.02..0.08).contains(&shade), "{shade}");

        // fog that begins far behind all of it changes nothing, contact shadows neither
        let mut shot = |fog: Fog| {
            let options = Options3d {
                lighting: true,
                contact_shadows: Some(0.5),
                fog,
                ..Options3d::default()
            };
            let f = Frame3d {
                view,
                ..frame(&scene, &list, &slant, options)
            };
            draw(gpu, &mut r, &f, &target)
        };
        let far = Fog {
            start: 500.0,
            end: 1000.0,
            color: Srgba8::rgb(255, 0, 0),
            ..Fog::default()
        };
        assert!(shot(far) == shot(Fog::default()), "far fog");
    });
}

fn font(px: f32) -> Font {
    let ttf = include_bytes!("../../knorke-stealth/assets/fonts/atkinson_hyperlegible.ttf");
    Font::from_ttf(ttf, px, ' '..='z').unwrap()
}

/// Letters stand in the world as high as asked, with their rim between them and what is behind.
#[test]
fn a_sign_can_be_read() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut scene = Scene3d::new();
        let red = scene
            .textures
            .add(Texture::from_rgba(1, 1, &[200, 0, 0, 255]).unwrap());
        let rim = (4, Srgba8::BLACK);
        let big = font(96.0);
        let sign = Sign::new(&big, "HILL", &Style::default(), Srgba8::WHITE, rim).unwrap();
        assert!(Sign::new(&font(20.0), "  ", &Style::default(), Srgba8::WHITE, rim).is_none());
        let id = scene.textures.add(sign.texture.clone());
        let v = Vec3::new;
        let wall = Mesh::new(&board(v(0.0, -4.0, -3.0), 20.0, 8.0));
        let wall = scene.meshes.insert(wall);
        let mut list = DrawList::new();
        list.push(DrawItem::Mesh(wall, MeshDraw::new(red, 1.0, false)));
        list.push(DrawItem::Sprite(sign.sprite(id, v(0.0, -0.4, -2.0), 0.8)));
        let f = frame(&scene, &list, &Camera::default(), Options3d::default());
        let picture = draw(gpu, &mut r, &f, &target);
        look("sign", &picture, W);
        let rows = |on: fn(&[u8]) -> bool| {
            let k = picture
                .chunks(4)
                .enumerate()
                .filter(|(_, p)| on(p))
                .map(|(k, _)| k / W);
            let k: Vec<_> = k.collect();
            (
                k.iter().max().unwrap() - k.iter().min().unwrap() + 1,
                k.len(),
            )
        };
        let (white, black) = (rows(|p| p[1] > 200), rows(|p| p[0] < 40));
        let capital = big.metrics(big.index('H').unwrap()).h;
        let line = 0.8 * f32::from(capital) / big.line_height() as f32;
        let high = line * 0.5 * H as f32 * 3.0_f32.sqrt() / 2.0;
        assert!(
            (white.0 as f32 - high).abs() < 3.0,
            "{} not {high}",
            white.0
        );
        assert!(black.0 > white.0 && black.1 > 500, "{white:?} {black:?}");
    });
}

/// All of it together, to be looked at; the ground is where `Heights::at` says and nothing is written anew for the
/// second picture.
#[test]
fn a_meadow() {
    on_each_backend(|gpu, packs| {
        const WIDE: usize = 960;
        const HIGH: usize = 540;
        let target = hdr_target(gpu, WIDE, HIGH);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let v = Vec3::new;
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::rgb(170, 200, 255), 0.45);
        scene.lights.sun = Some(SUN);
        let hills = |x: f32, z: f32| {
            let far = ((-z - 25.0) / 60.0).clamp(0.0, 1.0);
            0.8 * (0.13 * x + 0.4).sin() * (0.11 * z).cos()
                + 0.12 * (0.7 * x + 0.5 * z).sin()
                + 26.0
                    * far
                    * far
                    * (0.7 + 0.5 * (0.06 * x).sin() + 0.12 * (0.31 * x + 0.2 * z).sin())
        };
        let ground = Heights::new(Vec2::new(-128.0, -200.0), 1.0, [257, 257], hills);
        let kinds = [
            ([96.0, 122.0, 58.0], 0.35),
            ([128.0, 100.0, 72.0], 0.4),
            ([140.0, 136.0, 130.0], 0.6),
            ([235.0, 240.0, 250.0], 0.05),
        ];
        let mut layers = [0; 4];
        for (k, (color, strong)) in kinds.into_iter().enumerate() {
            layers[k] = scene.textures.add(spotted(k as u64, color, strong));
        }
        let way = |x: f32, z: f32| (x - 2.5 * (0.15 * z).sin() - 1.0).abs();
        let shares = scene.textures.add(ground.paint(|p, n| {
            let steep = ((0.9 - n.y) / 0.12).clamp(0.0, 1.0);
            let snow = ((p.y - 14.0) / 4.0).clamp(0.0, 1.0) * (1.0 - steep);
            let path = ((1.8 - way(p.x, p.z)) / 1.0).clamp(0.0, 1.0);
            let grass = (1.0 - steep - path).max(0.0) * (1.0 - snow);
            [grass, path * (1.0 - snow), steep, snow]
        }));
        let mix = Layers {
            textures: layers,
            repeat: [128.0; 2],
        };
        assert!(scene.textures.set_layers(shares, Some(mix)));
        let terrain = Terrain::new(&ground, 32, &mut scene.meshes);
        let eye = v(0.0, hills(0.0, 6.0) + 1.7, 6.0);

        let green = [[70, 110, 38, 255], [120, 160, 62, 255]]
            .as_flattened()
            .to_vec();
        let green = Texture::from_rgba(1, 2, &[&green[4..], &green[..4]].concat()).unwrap();
        let green = scene.textures.add(green.smoothed());
        let (verts, normals) = blade(4, 0.035, 0.38);
        let grass = Mesh::new(&verts).with_vertex_normals(normals);
        let grass = scene.meshes.insert(grass);
        let on = |x: f32, z: f32| (way(x, z) > 1.2).then(|| ground.at(x, z)).flatten();
        let area = (Vec2::new(-22.0, -32.0), Vec2::new(22.0, 5.0));
        let mut blades = scatter(Seed(5), area, 0.075, on);
        for (k, b) in blades.iter_mut().enumerate() {
            let lot = knorke_types::unit_f32(Seed(8).derive(k as u64).0);
            b.scale = 0.6 + 0.7 * lot;
            b.tint = Srgba8::rgb(255, 235 + (lot * 20.0) as u8, 200);
        }
        println!("{} blades", blades.len());
        let mut meadow = Crowd::new(grass, blades);
        meadow.bend = 0.12;
        let meadow = scene.crowds.insert(meadow);
        scene.wind = Wind {
            velocity: v(3.0, 0.0, -0.8),
            gusts: 0.8,
        };

        // two posts with a cable between and a sign over the way
        let wood = scene.textures.add(spotted(20, [110.0, 84.0, 60.0], 0.3));
        let dark = scene.textures.add(spotted(21, [40.0, 40.0, 44.0], 0.1));
        let mut list = DrawList::new();
        let how = |t| MeshDraw::new(t, 1.0, false);
        terrain.draw(&mut list, eye, 40.0, how(shares));
        let grass = MeshDraw {
            sight: 34.0,
            ..how(green)
        };
        list.push(DrawItem::Crowd(meadow, grass));
        let tops = [-3.2, 4.4].map(|x| {
            let foot = v(x, ground.at(x, -4.0).unwrap(), -4.0);
            let top = foot + v(0.0, 3.0, 0.0);
            let post = Curve::through([foot, top], false).stations(1.0, false);
            let post = Mesh::along(&post, &Profile::pipe(0.09, 12), 1.0);
            let post = scene.meshes.insert(post);
            list.push(DrawItem::Mesh(post, how(wood)));
            top
        });
        let cable = Curve::hanging(tops[0], tops[1], 0.5).stations(0.15, false);
        let cable = Mesh::along(&cable, &Profile::pipe(0.02, 8), 1.0);
        let cable = scene.meshes.insert(cable);
        list.push(DrawItem::Mesh(cable, how(dark)));
        let sign = Sign::new(
            &font(64.0),
            "Snow Peak",
            &Style::default(),
            Srgba8::rgb(255, 240, 190),
            (3, Srgba8::rgb(40, 30, 20)),
        )
        .unwrap();
        let name = scene.textures.add(sign.texture.clone());
        let at = v(0.6, tops[0].y - 0.35, -4.0);
        list.push(DrawItem::Sprite(sign.sprite(name, at, 0.45)));
        // smoke from beside the way, sparks in it, and a shot across
        let fire = v(-1.6, ground.at(-1.6, -2.5).unwrap(), -2.5);
        let smoke = scene.swarms.insert(Swarm {
            count: 260,
            at: fire,
            half: v(0.15, 0.05, 0.15),
            life: 5.0,
            velocity: v(0.0, 1.0, 0.0),
            spread: 14.0,
            uneven: 0.4,
            drag: 0.35,
            gravity: v(0.0, 0.12, 0.0),
            eddies: (0.45, 0.9),
            size: (0.2, 1.3),
            spin: 0.1,
            colors: [
                Srgba8::new(120, 112, 105, 0),
                Srgba8::new(170, 168, 166, 90),
                Srgba8::new(200, 200, 205, 0),
            ],
            lit: true,
            soft: 0.4,
            ..Swarm::default()
        });
        let sparks = scene.swarms.insert(Swarm {
            count: 500,
            seed: 1,
            at: fire,
            half: v(0.12, 0.02, 0.12),
            life: 1.4,
            velocity: v(0.0, 2.4, 0.0),
            spread: 24.0,
            uneven: 0.6,
            drag: 0.8,
            eddies: (0.25, 0.4),
            size: (0.03, 0.012),
            streak: 0.05,
            colors: [
                Srgba8::rgb(255, 230, 150),
                Srgba8::rgb(255, 130, 40),
                Srgba8::new(200, 40, 10, 0),
            ],
            blend: BLEND_ADD,
            ..Swarm::default()
        });
        let shot = (0..12).map(|k| {
            let t = k as f32 / 11.0;
            RibbonPoint {
                at: v(3.0, eye.y - 0.3, 2.0).lerp(v(-5.0, eye.y + 1.6, -16.0), t),
                width: 0.02 + 0.03 * t,
                color: Srgba8::new(255, 220, 140, (255.0 * t * t) as u8),
            }
        });
        let shot = scene.ribbons.insert(Ribbon {
            points: shot.collect(),
            blend: BLEND_ADD,
            ..Ribbon::default()
        });
        list.push(DrawItem::Swarm(smoke));
        list.push(DrawItem::Swarm(sparks));
        list.push(DrawItem::Ribbon(shot));
        let options = Options3d {
            lighting: true,
            shadow_res: 2048,
            shadow_half: 30.0,
            fog: knorke_render3d::Fog {
                start: 30.0,
                end: 260.0,
                min: 0.3,
                color: Srgba8::rgb(170, 195, 225),
            },
            background: Srgba8::rgb(150, 185, 225),
            ..Options3d::default()
        };
        let camera = Camera {
            position: eye,
            pitch: 0.02,
            ..Camera::default()
        };
        let mut shot = |time| {
            let f = Frame3d {
                view: View::new(&camera, WIDE, HIGH, 0.0),
                time,
                ..frame(&scene, &list, &camera, options)
            };
            (draw(gpu, &mut r, &f, &target), r.stats())
        };
        let (_, first) = shot(20.0);
        let (picture, second) = shot(20.5);
        look("meadow", &picture, WIDE);
        assert!(first.mesh_uploads > 0 && second.mesh_uploads == 0);
        assert_eq!(second.transparent, 4);
        assert!(second.culled > 15, "{second:?}");
    });
}
