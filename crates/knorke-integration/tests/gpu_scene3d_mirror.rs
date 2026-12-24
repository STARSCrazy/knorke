//! Reflections of the GPU 3D renderer (3D-3 C19): a smooth floor mirrors what the last frame showed.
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
use knorke_render3d::{Frame3d, Options3d, Renderer3d, Surface};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;

#[test]
fn a_smooth_floor_mirrors_the_last_picture() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // the floor in front of a red board, in the frames with the board there or gone; without a light but the
        // ambient the floor is black where it mirrors nothing but that
        let shots = |roughness: f32, reflections: bool, boards: &[bool]| {
            let mut scene = Scene3d::new();
            scene.lights.ambient = (Srgba8::WHITE, 0.1);
            let mut texture = |rgba: [u8; 4]| {
                let t = Texture::from_rgba(1, 1, &rgba).unwrap();
                scene.textures.add(t)
            };
            let (black, red) = (texture([0, 0, 0, 255]), texture([255, 0, 0, 255]));
            let surface = Surface {
                roughness,
                ..Surface::default()
            };
            assert!(scene.textures.set_surface(black, Some(surface)));
            let mut quad = |corners: [[f32; 3]; 4]| {
                let [a, b, c, d] = corners.map(|[x, y, z]| Vertex {
                    x,
                    y,
                    z,
                    u: 0.0,
                    v: 0.0,
                });
                scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]))
            };
            let floor = quad([
                [-9.0, 0.0, -9.0],
                [9.0, 0.0, -9.0],
                [9.0, 0.0, 2.0],
                [-9.0, 0.0, 2.0],
            ]);
            let board = quad([
                [-1.0, 1.5, -4.0],
                [1.0, 1.5, -4.0],
                [1.0, 0.0, -4.0],
                [-1.0, 0.0, -4.0],
            ]);
            let camera = Camera {
                position: Vec3::new(0.0, 0.6, 0.0),
                ..Camera::default()
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let shot = |(k, &there): (usize, &bool)| {
                let mut list = DrawList::new();
                list.push(DrawItem::Mesh(floor, MeshDraw::new(black, 1.0, false)));
                if there {
                    list.push(DrawItem::Mesh(board, MeshDraw::new(red, 1.0, false)));
                }
                let frame = Frame3d {
                    scene: &scene,
                    list: &list,
                    view: View::new(&camera, W, H, 0.0),
                    time: k as f64,
                    options: Options3d {
                        lighting: true,
                        reflections,
                        ..Options3d::default()
                    },
                    palette: None,
                };
                let picture = draw(gpu, &mut r, &frame, &target);
                // the floor three metres away, before the board and to the side of it
                let v = View::new(&camera, W, H, 0.0);
                let y = (v.cy + v.focal * 0.6 / 3.0) as usize;
                let at = |x: f32| {
                    let p = 4 * (y * W + (v.cx + v.focal * x / 3.0) as usize);
                    i32::from(picture[p]) - i32::from(picture[p + 1])
                };
                [at(0.0), at(1.6)]
            };
            boards.iter().enumerate().map(shot).collect::<Vec<_>>()
        };
        let there = [true, true, false, false];
        let smooth = shots(0.05, true, &there);
        assert!(smooth[0][0] < 3, "no picture before the first: {smooth:?}");
        assert!(smooth[1][0] > 25, "red before the board: {smooth:?}");
        assert!(smooth[1][1] < 3, "not beside it: {smooth:?}");
        assert!(smooth[2][0] > 25, "a frame late: {smooth:?}");
        assert!(smooth[3][0] < 3, "and gone: {smooth:?}");
        let rough = shots(0.6, true, &there);
        assert!(rough[1][0] < 3, "a rough floor: {rough:?}");
        let off = shots(0.05, false, &there);
        assert!(off[1][0] < 3, "switched off: {off:?}");
    });
}
