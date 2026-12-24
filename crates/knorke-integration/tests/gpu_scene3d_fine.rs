//! Good up close: textures that mix instead of taking the nearest texel, the second, finer sun
//! shadow map before the eye, and skin and hair in the light.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::on_each_backend;
use knorke_lighting::Sun;
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, Renderer3d};
use knorke_scene3d::textures::{Finish, Surface};

use common::render3d::{draw, hdr_target};

const W: usize = 160;
const H: usize = 120;

/// The quad from `origin` along `du` and `dv`, `tiles` textures wide and high.
fn quad(origin: Vec3, du: Vec3, dv: Vec3, tiles: f32) -> Mesh {
    let v = |a: f32, b: f32| {
        let Vec3 { x, y, z } = origin + du * a + dv * b;
        let (u, v) = (a * tiles, b * tiles);
        Vertex { x, y, z, u, v }
    };
    let (a, b, c, d) = (v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 1.0));
    Mesh::new(&[a, b, c, a, c, d])
}

#[test]
fn a_smooth_texture_mixes_texels_and_levels() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // a black and white chequerboard straight ahead, `size` texels a side
        let shot = |size: usize, smooth: bool| {
            let rgba: Vec<u8> = (0..size * size)
                .flat_map(|i| {
                    let c = if (i % size + i / size).is_multiple_of(2) {
                        0
                    } else {
                        255
                    };
                    [c, c, c, 255]
                })
                .collect();
            let mut texture = Texture::from_rgba(size, size, &rgba).unwrap();
            if smooth {
                texture = texture.smoothed();
            }
            let mut scene = Scene3d::new();
            let texture = scene.textures.add(texture);
            let at = Vec3::new;
            let wall = quad(
                at(-4.0, -4.0, -2.0),
                at(8.0, 0.0, 0.0),
                at(0.0, 8.0, 0.0),
                1.0,
            );
            let mesh = scene.meshes.insert(wall);
            let mut list = DrawList::new();
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&Camera::default(), W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    texture_lod: true,
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let picture = draw(gpu, &mut r, &frame, &target);
            let codes: Vec<u8> = picture.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
            codes
        };
        let grey = |p: &[u8]| p.iter().filter(|&&c| (20..235).contains(&c)).count();
        // Few texels, each many pixels wide.
        assert_eq!(grey(&shot(16, false)), 0, "nearest: hard edges");
        assert!(grey(&shot(16, true)) > W * H / 2, "smooth: soft ones");
        // Many texels a pixel: an even grey.
        let far = shot(2048, true);
        let off = far.iter().filter(|c| c.abs_diff(128) > 3).count();
        assert_eq!(off, 0, "{off} pixels are not the mean");
    });
    println!("backends: {}", runs.len());
}

#[test]
fn a_near_box_sharpens_the_suns_shadow() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.2);
        scene.lights.sun = Some(Sun {
            dir: Vec3::new(0.4, -1.0, 0.3),
            color: Srgba8::WHITE,
            strength: 0.8,
            shadows: true,
        });
        let white = scene
            .textures
            .add(Texture::from_rgba(1, 1, &[255; 4]).unwrap());
        let mut list = DrawList::new();
        let at = Vec3::new;
        let mut add = |mesh| {
            let mesh = scene.meshes.insert(mesh);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
        };
        add(quad(
            at(-30.0, 0.0, -30.0),
            at(60.0, 0.0, 0.0),
            at(0.0, 0.0, 60.0),
            1.0,
        ));
        // thin slats close by; far off towards the sun a tall wall whose shadow reaches them
        for k in 0..6 {
            let x = -1.2 + 0.4 * k as f32;
            add(quad(
                at(x, 0.4, -3.4),
                at(0.15, 0.0, 0.0),
                at(0.0, 0.0, 1.0),
                1.0,
            ));
        }
        add(quad(
            at(-8.0, 0.0, -20.0),
            at(0.0, 0.0, 40.0),
            at(0.0, 20.0, 0.0),
            1.0,
        ));
        let camera = Camera {
            position: at(0.0, 1.8, 0.0),
            pitch: -0.5,
            ..Camera::default()
        };
        let shot = |shadow_res, shadow_half, shadow_near| {
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&camera, W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    lighting: true,
                    shadow_res,
                    shadow_half,
                    shadow_near,
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let picture = draw(gpu, &mut r, &frame, &target);
            // the map stays as it is while nothing moves
            assert!(draw(gpu, &mut r, &frame, &target) == picture);
            assert_eq!(r.stats().shadow_maps_rebuilt, 0);
            picture
        };
        let differ = |a: &[u8], b: &[u8]| {
            let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
            a.iter()
                .zip(b)
                .filter(|(a, b)| a[0].abs_diff(b[0]) > 8)
                .count()
        };
        let exact = shot(4096, 32.0, 0.0);
        let coarse = differ(&shot(256, 32.0, 0.0), &exact);
        let near = differ(&shot(256, 32.0, 4.0), &exact);
        assert!(
            coarse > 500 && near * 3 < coarse,
            "{coarse} pixels off, {near} with the near box"
        );
    });
    println!("backends: {}", runs.len());
}

#[test]
fn skin_and_hair_take_the_light_their_own_way() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let at = Vec3::new;
        // a wall straight ahead under a sun that travels along `sun`; the texture's v runs up it
        // or, `lying`, along it
        let shot = |finish: Option<Finish>, sun: Vec3, round: bool, lying: bool| {
            let mut scene = Scene3d::new();
            scene.lights.ambient = (Srgba8::WHITE, 0.0);
            scene.lights.sun = Some(Sun {
                dir: sun,
                color: Srgba8::WHITE,
                strength: 0.8,
                shadows: false,
            });
            let grey = Texture::from_rgba(1, 1, &[120, 120, 120, 255]).unwrap();
            let texture = scene.textures.add(grey);
            let surface = finish.map(|finish| Surface {
                roughness: 0.6,
                finish,
                ..Surface::default()
            });
            assert!(scene.textures.set_surface(texture, surface));
            let (du, dv) = (at(6.0, 0.0, 0.0), at(0.0, 6.0, 0.0));
            let mut wall = quad(at(-3.0, -3.0, -2.0), du, dv, 1.0);
            if lying {
                let turned = wall.vertices().iter().map(|&v| Vertex {
                    u: v.v,
                    v: v.u,
                    ..v
                });
                wall = Mesh::new(&turned.collect::<Vec<_>>());
            }
            if round {
                // towards its front, which is the other side: the eye sees the back, turned round
                let normals = vec![at(0.0, 0.0, -1.0); wall.vertices().len()];
                wall = wall.with_vertex_normals(normals);
            }
            let mesh = scene.meshes.insert(wall);
            let mut list = DrawList::new();
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&Camera::default(), W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    lighting: true,
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            draw(gpu, &mut r, &frame, &target)
        };
        let pixel = |p: &[u8], x: usize, y: usize| p.as_chunks::<4>().0[y * W + x];
        let ahead = at(0.0, 0.0, -1.0);
        let grazing = at(-1.0, 0.0, -0.2);

        // Skin: as any other in full light, redder where the light only grazes it.
        let (plain, skin) = (Some(Finish::Plain), Some(Finish::Skin));
        assert!(shot(plain, ahead, true, false) == shot(skin, ahead, true, false));
        let middle = |finish| pixel(&shot(finish, grazing, true, false), W / 2, H / 2);
        let (p, s) = (middle(plain), middle(skin));
        assert!(
            p[0] == p[2] && s[0] > s[2] + 5 && s[2] >= p[2],
            "{p:?} {s:?}"
        );

        // Hair: a band of light across the strands, whichever way they run.
        let hair = Some(Finish::Hair);
        let fall = |lying| {
            let p = shot(hair, ahead, true, lying);
            let at = |x: usize, y: usize| i32::from(pixel(&p, x, y)[1]);
            let (x, y) = (W / 2, H / 2);
            let sides = 2 * at(x, y) - at(x - 55, y) - at(x + 55, y);
            let ends = 2 * at(x, y) - at(x, y - 55) - at(x, y + 55);
            (sides, ends)
        };
        let (upright, lying) = (fall(false), fall(true));
        assert!(upright.1 > upright.0 + 5, "band along x: {upright:?}");
        assert!(lying.0 > lying.1 + 5, "band along y: {lying:?}");

        // Flat faces know neither.
        assert!(shot(hair, grazing, false, false) == shot(plain, grazing, false, false));
    });
    println!("backends: {}", runs.len());
}

/// On a mesh with a normal each vertex the edge of the sun's shadow runs evenly: no texel of the
/// map shows, however coarse it is.
#[test]
fn a_round_mesh_has_no_steps_in_its_shadow() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.2);
        scene.lights.sun = Some(Sun {
            dir: Vec3::new(0.4, -1.0, 0.3),
            color: Srgba8::WHITE,
            strength: 0.6,
            shadows: true,
        });
        let white = Texture::from_rgba(1, 1, &[200, 200, 200, 255]).unwrap();
        let white = scene.textures.add(white.smoothed());
        let mut list = DrawList::new();
        let at = Vec3::new;
        let floor = quad(
            at(-10.0, 0.0, -10.0),
            at(20.0, 0.0, 0.0),
            at(0.0, 0.0, 20.0),
            1.0,
        );
        let floor = floor.with_vertex_normals(vec![at(0.0, 1.0, 0.0); 6]);
        let lid = quad(
            at(-5.0, 1.0, -6.0),
            at(5.0, 0.0, 0.0),
            at(0.0, 0.0, 8.0),
            1.0,
        );
        for mesh in [floor, lid] {
            let mesh = scene.meshes.insert(mesh);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
        }
        // straight down on the edge, which runs up the picture
        let camera = Camera {
            position: at(0.45, 0.9, -2.0),
            pitch: -core::f32::consts::FRAC_PI_2,
            ..Camera::default()
        };
        let frame = Frame3d {
            scene: &scene,
            list: &list,
            view: View::new(&camera, W, H, 0.0),
            time: 0.0,
            options: Options3d {
                lighting: true,
                shadow_res: 256,
                shadow_half: 4.0,
                shadow_soft: 0.2,
                ..Options3d::default()
            },
            palette: None,
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let got = draw(gpu, &mut r, &frame, &target);
        let row: Vec<i32> = (0..W)
            .map(|x| i32::from(got[(H / 2 * W + x) * 4]))
            .collect();
        let (dark, light) = (*row.iter().min().unwrap(), *row.iter().max().unwrap());
        assert!(light - dark > 40, "the edge is in the picture: {row:?}");
        let step = row.windows(2).map(|p| (p[1] - p[0]).abs()).max().unwrap();
        assert!(step * 8 < light - dark, "{step} of {}", light - dark);
    });
}
