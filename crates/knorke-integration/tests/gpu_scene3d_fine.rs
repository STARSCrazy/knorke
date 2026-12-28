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
use knorke_scene3d::mesh::Skin;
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
            ..Default::default()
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
                ..Default::default()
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

        // Skin: in full light as any other beside the highlight, where its film of oil shows;
        // redder where the light only grazes it.
        let (plain, skin) = (Some(Finish::Plain), Some(Finish::Skin));
        let corner = |finish| pixel(&shot(finish, ahead, true, false), 5, 5)[1];
        assert!(corner(plain).abs_diff(corner(skin)) <= 3);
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
            ..Default::default()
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

/// A wall straight ahead with `texture` once across it, seen in the light of `sun`; its normals
/// look at the eye.
fn wall(scene: &mut Scene3d, texture: Texture, finish: Finish, sun: Vec3) -> (Mesh, i32) {
    scene.lights.ambient = (Srgba8::WHITE, 0.2);
    scene.lights.sun = Some(Sun {
        dir: sun,
        color: Srgba8::WHITE,
        strength: 0.6,
        shadows: false,
        ..Default::default()
    });
    let texture = scene.textures.add(texture);
    let surface = Surface {
        roughness: 0.3,
        finish,
        ..Surface::default()
    };
    assert!(scene.textures.set_surface(texture, Some(surface)));
    let at = Vec3::new;
    let (du, dv) = (at(6.0, 0.0, 0.0), at(0.0, 6.0, 0.0));
    let wall = quad(at(-3.0, -3.0, -2.0), du, dv, 1.0);
    let normals = vec![at(0.0, 0.0, -1.0); 6];
    (wall.with_vertex_normals(normals), texture)
}

fn lit(scene: &Scene3d, list: &DrawList, soft_cutouts: bool) -> (Vec<u8>, bool) {
    let runs = on_each_backend(|gpu, packs| {
        let frame = Frame3d {
            scene,
            list,
            view: View::new(&Camera::default(), W, H, 0.0),
            time: 0.0,
            options: Options3d {
                lighting: true,
                soft_cutouts,
                ..Options3d::default()
            },
            palette: None,
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        draw(gpu, &mut r, &frame, &hdr_target(gpu, W, H))
    });
    let ran = !runs.is_empty();
    (runs.into_iter().last().unwrap_or_default(), ran)
}

#[test]
fn soft_cutouts_cover_pixels_by_alpha() {
    let covered = |alpha: u8, soft: bool| {
        let mut scene = Scene3d::new();
        let grey = Texture::from_rgba(1, 1, &[200, 200, 200, alpha]).unwrap();
        let ahead = Vec3::new(0.0, 0.0, -1.0);
        let (mesh, id) = wall(&mut scene, grey.smoothed(), Finish::Plain, ahead);
        let mesh = scene.meshes.insert(mesh);
        let mut list = DrawList::new();
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(id, 1.0, false)));
        let (picture, ran) = lit(&scene, &list, soft);
        let count = picture.as_chunks::<4>().0.iter().filter(|p| p[0] > 0);
        ran.then(|| count.count())
    };
    if covered(255, false).is_none() {
        return;
    }
    let of = |alpha, soft| covered(alpha, soft).map(|n| 4 * n / (W * H));
    assert_eq!([60, 128, 255].map(|a| of(a, false)), [0, 4, 4].map(Some));
    let soft = [60, 100, 128, 150, 255].map(|a| of(a, true));
    assert_eq!(soft, [0, 1, 2, 3, 4].map(Some));
}

/// Told which way its strands run, hair shines across them whatever its texture does, also when
/// joints turn it.
#[test]
fn hair_shines_across_the_strands_of_its_vertices() {
    let at = Vec3::new;
    let shot = |lying: bool, strands: bool, posed: bool| {
        let mut scene = Scene3d::new();
        let grey = Texture::from_rgba(1, 1, &[120, 120, 120, 255]).unwrap();
        let (mut mesh, id) = wall(&mut scene, grey, Finish::Hair, at(0.0, 0.0, -1.0));
        // a quarter turn about the way it looks, which its joint takes back
        let turned = |p: Vec3| if posed { at(p.y, -p.x, p.z) } else { p };
        let bent = mesh.vertices().iter().map(|&v| {
            let p = turned(at(v.x, v.y, v.z));
            let (u, v) = if lying { (v.v, v.u) } else { (v.u, v.v) };
            let Vec3 { x, y, z } = p;
            Vertex { x, y, z, u, v }
        });
        mesh =
            Mesh::new(&bent.collect::<Vec<_>>()).with_vertex_normals(vec![at(0.0, 0.0, -1.0); 6]);
        if strands {
            mesh = mesh.with_strands(vec![turned(at(0.0, 1.0, 0.0)); 6]);
        }
        let mesh = if posed {
            let all = Skin::new(vec![[0; 4]; 6], vec![[1.0, 0.0, 0.0, 0.0]; 6]);
            let body = scene.meshes.insert(mesh.with_skin(all));
            let mut mesh = Mesh::posed(body);
            let half = core::f32::consts::FRAC_1_SQRT_2;
            mesh.set_pose([[[0.0, 0.0, half, half], [0.0; 4]]]);
            mesh
        } else {
            mesh
        };
        let mesh = scene.meshes.insert(mesh);
        let mut list = DrawList::new();
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(id, 1.0, false)));
        lit(&scene, &list, false)
    };
    let (upright, ran) = shot(false, false, false);
    if !ran {
        return;
    }
    let off = |other: Vec<u8>| {
        let pairs = upright.iter().zip(&other);
        pairs.map(|(a, b)| a.abs_diff(*b)).max().unwrap()
    };
    assert!(
        off(shot(true, false, false).0) > 20,
        "the texture's own way"
    );
    let told = [
        shot(false, true, false),
        shot(true, true, false),
        shot(true, true, true),
    ];
    let told = told.map(|(picture, _)| off(picture));
    assert!(
        told.iter().all(|&o| o <= 1),
        "{told:?}, the last by a joint"
    );
}

/// An eye has a spark in its iris, on the side the light comes from.
#[test]
fn an_eye_has_a_spark() {
    let brightest = |finish| {
        let mut scene = Scene3d::new();
        let dark = Texture::from_rgba(1, 1, &[20, 20, 20, 255]).unwrap();
        let sun = Vec3::new(-0.6, -0.6, -0.6);
        let (mesh, id) = wall(&mut scene, dark, finish, sun);
        let mesh = scene.meshes.insert(mesh);
        let mut list = DrawList::new();
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(id, 1.0, false)));
        let (picture, _) = lit(&scene, &list, false);
        let pixels = picture.as_chunks::<4>().0.iter().enumerate();
        let (k, p) = pixels.max_by_key(|(_, p)| p[1])?;
        Some((
            (k % W) as i32 - W as i32 / 2,
            (k / W) as i32 - H as i32 / 2,
            p[1],
        ))
    };
    let (Some(plain), Some(eye)) = (brightest(Finish::Plain), brightest(Finish::Eye)) else {
        return;
    };
    assert!(eye.2 > 200 && eye.2 > plain.2 + 100, "{plain:?} {eye:?}");
    // the iris is 1.4 units wide in radius, 2 away
    assert!(eye.0 > 0 && eye.1 < 0 && eye.0 < 60, "{eye:?}");
}
