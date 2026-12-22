//! Sharp up close: textures that mix instead of taking the nearest texel, and the second, finer
//! sun shadow map before the eye.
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
