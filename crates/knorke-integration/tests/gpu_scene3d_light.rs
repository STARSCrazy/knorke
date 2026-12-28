//! More and better light of the GPU 3D renderer (docs/3d/unreal/light.md): the sun's shadow in several boxes.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`). `KNORKE_LOOK=1` writes pictures into `target/look`.
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{Gpu, ShaderPacks};
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, Renderer3d};
use knorke_scene3d::light::Sun;

use common::render3d::{draw_hdr, encode, hdr_target};

const W: usize = 320;
const H: usize = 200;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// A scene of white quads, each from a corner along two sides, and what draws it. The round ones have a normal per
/// vertex, up.
struct Stage<'d> {
    gpu: Gpu<'d>,
    renderer: Renderer3d<'d>,
    scene: Scene3d,
    list: DrawList,
    white: i32,
}

impl<'d> Stage<'d> {
    fn new(gpu: Gpu<'d>, packs: &ShaderPacks) -> Self {
        let mut scene = Scene3d::new();
        let white = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        let white = scene.textures.add(white);
        Self {
            gpu,
            renderer: Renderer3d::new(gpu, packs.clone()).expect("renderer"),
            scene,
            list: DrawList::new(),
            white,
        }
    }

    fn quad(&mut self, [o, du, dv]: [Vec3; 3], round: bool) {
        let [a, b, c, d] = [o, o + du, o + du + dv, o + dv].map(|p| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.5,
            v: 0.5,
        });
        let mut mesh = Mesh::new(&[a, b, c, a, c, d]);
        if round {
            mesh = mesh.with_vertex_normals(vec![v(0.0, 1.0, 0.0); 6]);
        }
        let mesh = self.scene.meshes.insert(mesh);
        let how = MeshDraw::new(self.white, 1.0, false);
        self.list.push(DrawItem::Mesh(mesh, how));
    }

    /// The linear picture as the renderer left it.
    fn shot(&mut self, camera: &Camera, options: Options3d) -> Vec<u8> {
        self.sized((W, H), camera, options)
    }

    fn sized(&mut self, (w, h): (usize, usize), camera: &Camera, options: Options3d) -> Vec<u8> {
        let target = hdr_target(self.gpu, w, h);
        let frame = Frame3d {
            scene: &self.scene,
            list: &self.list,
            view: View::new(camera, w, h, 0.0),
            time: 0.0,
            options: Options3d {
                lighting: true,
                ..options
            },
            palette: None,
        };
        draw_hdr(self.gpu, &mut self.renderer, &frame, &target);
        read_texture(self.gpu, target.texture_ref())
    }

    /// Writes a large picture for the eye, if asked to.
    fn look(&mut self, name: &str, camera: &Camera, options: Options3d) {
        if std::env::var_os("KNORKE_LOOK").is_none() {
            return;
        }
        let (w, h) = (1280, 800);
        let picture = encode(&self.sized((w, h), camera, options));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/look");
        std::fs::create_dir_all(&dir).unwrap();
        common::save_png(&dir.join(format!("{name}.png")), w, h, &picture, 1);
    }
}

/// Channel `c` of pixel `k`, linear.
fn value(picture: &[u8], k: usize, c: usize) -> f32 {
    let at = 8 * k + 2 * c;
    half_to_f32(u16::from_le_bytes([picture[at], picture[at + 1]]))
}

/// Straight down onto the floor at `x`, `z`.
fn above(x: f32, y: f32, z: f32) -> Camera {
    Camera {
        position: v(x, y, z),
        pitch: -core::f32::consts::FRAC_PI_2,
        ..Camera::default()
    }
}

fn sun(dir: Vec3) -> Sun {
    Sun {
        dir,
        color: Srgba8::WHITE,
        strength: 0.8,
        shadows: true,
    }
}

/// A fence whose slats and gaps are too fine for the wide map.
#[test]
fn several_boxes_shade_the_near_and_the_middle_without_a_seam() {
    on_each_backend(|gpu, packs| {
        let o = Options3d {
            shadow_res: 512,
            shadow_half: 40.0,
            ..Options3d::default()
        };
        let boxes = |shadow_near, shadow_cascades| Options3d {
            shadow_near,
            shadow_cascades,
            ..o
        };
        for round in [false, true] {
            let mut stage = Stage::new(gpu, &packs);
            stage.scene.lights.ambient = (Srgba8::WHITE, 0.2);
            stage.scene.lights.sun = Some(sun(v(0.0, -1.0, -0.6)));
            stage.quad(
                [v(-60.0, 0.0, -60.0), v(120.0, 0.0, 0.0), v(0.0, 0.0, 120.0)],
                round,
            );
            for k in -100..100 {
                let x = 0.2 * k as f32;
                stage.quad(
                    [v(x, 1.0, -30.0), v(0.1, 0.0, 0.0), v(0.0, 0.0, 60.0)],
                    false,
                );
            }
            let camera = Camera {
                position: v(0.05, 0.9, 6.0),
                pitch: -0.12,
                ..Camera::default()
            };
            let mut shot = |o| stage.shot(&camera, o);
            let plain = shot(o);
            assert!(shot(boxes(0.0, 3)) == plain, "off changes nothing");
            let exact = shot(Options3d {
                shadow_res: 4096,
                ..o
            });
            // the rows of the picture that show the floor from 3 to 5 and from 9 to 14 ahead
            let off = |picture: &[u8], near: f32, far: f32| {
                let view = View::new(&camera, W, H, 0.0);
                let seen = (0..W * H).filter(|k| {
                    let ray = view.ray(k % W, k / W);
                    let t = -view.eye.y / ray.y;
                    t > 0.0 && (near..far).contains(&(-ray.z * t))
                });
                let (mut wrong, mut all) = (0, 0);
                for k in seen {
                    all += 1;
                    wrong += usize::from((value(picture, k, 0) - value(&exact, k, 0)).abs() > 0.1);
                }
                wrong as f32 / all as f32
            };
            let (one, three) = (shot(boxes(4.0, 1)), shot(boxes(4.0, 3)));
            let is = [&plain, &one, &three].map(|p| (off(p, 3.0, 5.0), off(p, 9.0, 14.0)));
            println!("wrong near and in the middle, round {round}: {is:?}");
            let name = |n| format!("cascades_{n}_{round}");
            for (n, o) in [(0, o), (1, boxes(4.0, 1)), (3, boxes(4.0, 3))] {
                stage.look(&name(n), &camera, o);
            }
            let [none, one, three] = is;
            assert!(
                one.0 * 3.0 < none.0 && three.0 * 3.0 < none.0,
                "near: {is:?}"
            );
            assert!(three.1 * 2.0 < one.1 && one.1 > 0.3, "middle: {is:?}");
        }
    });
}

/// From above on one straight edge of shadow that lies between two texels of the wide map: where the fine box
/// ends the light changes little by little, and the edge stays where it is while the eye moves.
#[test]
fn a_box_fades_into_the_next_and_its_edges_stand_still() {
    on_each_backend(|gpu, packs| {
        let mut stage = Stage::new(gpu, &packs);
        stage.scene.lights.ambient = (Srgba8::WHITE, 0.2);
        stage.scene.lights.sun = Some(sun(v(0.0, -1.0, 0.0)));
        stage.quad(
            [v(-60.0, 0.0, -60.0), v(120.0, 0.0, 0.0), v(0.0, 0.0, 120.0)],
            false,
        );
        stage.quad(
            [v(-60.0, 1.0, -60.0), v(60.13, 0.0, 0.0), v(0.0, 0.0, 120.0)],
            false,
        );
        let o = Options3d {
            shadow_res: 256,
            shadow_half: 40.0,
            shadow_near: 2.0,
            ..Options3d::default()
        };
        // under the roof; a pixel is 1/200 of 2 * 0.577 * 0.866 across
        let pixel = 2.0 * 0.9 * (core::f32::consts::PI / 6.0).tan() / H as f32;
        let mut at = |x: f32| stage.shot(&above(x, 0.9, 0.0), o);
        // the edge in the middle row: the first bright pixel
        let edge = |p: &[u8]| (0..W).find(|x| value(p, H / 2 * W + x, 0) > 0.5).unwrap();
        let first = edge(&at(0.0));
        for step in 1..24 {
            let there = edge(&at(pixel * step as f32));
            assert_eq!(there + step, first, "the edge crawls");
        }
        // from above the roof, the sun aslant, so that the edge lies beside it: the fine box ends 2 to both sides
        // along z, and there the edges of both maps show, one passing into the other
        stage.scene.lights.sun = Some(sun(v(0.5, -1.0, 0.0)));
        let camera = above(-0.67, 4.0, 0.0);
        // the wide map's texels are too coarse for the default
        let o = Options3d {
            shadow_bias: 0.2,
            ..o
        };
        let seam = stage.shot(&camera, o);
        stage.look("seam", &camera, o);
        let view = View::new(&camera, W, H, 0.0);
        let (mut within, mut beside) = (0, 0);
        for k in 0..W * H {
            let ray = view.ray(k % W, k / W);
            let z = (view.eye.z - ray.z / ray.y * view.eye.y).abs();
            if (0.25..0.9).contains(&value(&seam, k, 0)) {
                if (1.7..1.96).contains(&z) {
                    within += 1;
                } else {
                    beside += 1;
                }
            }
        }
        println!("{within} grey pixels in the seam, {beside} beside it");
        assert!(
            within > 20 && beside == 0,
            "{within} within, {beside} beside"
        );
    });
}
