//! More and better light of the GPU 3D renderer (docs/3d/unreal/light.md): the sun's shadow in several boxes, masks
//! before sun and lamps, panels, bulbs, light brighter than white, light
//! channels, hundreds of lamps.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`). `KNORKE_LOOK=1` writes pictures into `target/look`.
#![cfg(all(feature = "gpu", feature = "pixel"))]
// the reference values are for the eye's picture, not for the simulation
#![allow(clippy::disallowed_methods)]

mod common;

use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, ShaderPacks};
use knorke_math::{Srgba8, Vec3Ext, srgb_to_linear};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{
    BLEND_ALPHA, BLEND_NONE, Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex,
};
use knorke_render3d::{Frame3d, Glow, Mist, Options3d, Outlines, Probe, Renderer3d};
use knorke_scene3d::IesProfile;
use knorke_scene3d::light::{Cone, LightMask, Panel, PointLight, Sun, SunMask, light_basis};
use knorke_scene3d::textures::Surface;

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
    /// How the next quads are drawn.
    how: MeshDraw,
    time: f64,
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
            how: MeshDraw::new(white, 1.0, false),
            time: 0.0,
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
        self.list.push(DrawItem::Mesh(mesh, self.how));
    }

    /// The linear picture as the renderer left it.
    fn shot(&mut self, camera: &Camera, options: Options3d) -> Vec<u8> {
        self.sized((W, H), camera, options)
    }

    fn sized(&mut self, (w, h): (usize, usize), camera: &Camera, options: Options3d) -> Vec<u8> {
        let target = hdr_target(self.gpu, w, h);
        let view = View::new(camera, w, h, 0.0);
        let frame = frame(&self.scene, &self.list, view, self.time, options);
        draw_hdr(self.gpu, &mut self.renderer, &frame, &target);
        read_texture(self.gpu, target.texture_ref())
    }

    /// Takes the probe's pictures at the camera.
    fn probe(&mut self, camera: &Camera, options: Options3d) {
        let view = View::new(camera, W, H, 0.0);
        let frame = frame(&self.scene, &self.list, view, self.time, options);
        let mut cmd = CommandBuffer::acquire(self.gpu.device()).unwrap();
        self.renderer.take_probe(&mut cmd, &frame, 64).unwrap();
        cmd.submit_and_wait().unwrap();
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

fn frame<'s>(
    scene: &'s Scene3d,
    list: &'s DrawList,
    view: View,
    time: f64,
    options: Options3d,
) -> Frame3d<'s> {
    Frame3d {
        scene,
        list,
        view,
        time,
        options: Options3d {
            lighting: true,
            ..options
        },
        palette: None,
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
        ..Default::default()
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
            let mut stage = Stage::new(gpu, packs);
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
        let mut stage = Stage::new(gpu, packs);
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

/// A picture before the sun and before lamps: each pixel gets the unmasked light times what the mask lets through
/// at the place it shows.
#[test]
fn masks_shape_the_light_of_sun_and_lamps() {
    on_each_backend(|gpu, packs| {
        let mut stage = Stage::new(gpu, packs);
        stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
        let (wide, deep) = (v(16.0, 0.0, 0.0), v(0.0, 0.0, 16.0));
        // a flat floor, a wall 4 ahead
        stage.quad([v(-8.0, 0.0, -8.0), wide, deep], false);
        stage.quad([v(-8.0, 0.0, -4.0), wide, v(0.0, 8.0, 0.0)], false);
        // red, green / blue, grey: which side is which
        let slide = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [128, 128, 128, 255],
        ];
        let slide = Texture::from_rgba(2, 2, &slide.concat()).unwrap();
        // the four texels mixed as the shader mixes them
        let mixed = |t: &Texture, u: f32, v: f32| -> [f32; 3] {
            let (x, y) = (u * t.width as f32 - 0.5, v * t.height as f32 - 0.5);
            let at =
                |x: f32, y: f32| t.sample((x + 0.5) / t.width as f32, (y + 0.5) / t.height as f32);
            let (x0, y0) = (x.floor(), y.floor());
            let c = std::array::from_fn::<f32, 3, _>(|c| {
                let row = |y| {
                    f32::from(at(x0, y)[c]) * (1.0 - x + x0)
                        + f32::from(at(x0 + 1.0, y)[c]) * (x - x0)
                };
                row(y0) * (1.0 - y + y0) + row(y0 + 1.0) * (y - y0)
            });
            c.map(|c| srgb_to_linear(c / 255.0))
        };
        let camera = Camera {
            position: v(0.0, 2.0, 5.0),
            ..Camera::default()
        };
        let view = View::new(&camera, W, H, 0.0);
        // the place a pixel shows
        let place = |k: usize| {
            let ray = view.ray(k % W, k / W);
            let (wall, floor) = ((-4.0 - view.eye.z) / ray.z, -view.eye.y / ray.y);
            view.eye + ray * if floor > 0.0 { wall.min(floor) } else { wall }
        };
        let o = Options3d::default();
        let check = |stage: &mut Stage,
                     what: &str,
                     mask: &dyn Fn(Vec3) -> [f32; 3],
                     on: &mut dyn FnMut(&mut Stage, bool)| {
            on(stage, false);
            let bare = stage.shot(&camera, o);
            on(stage, true);
            let got = stage.shot(&camera, o);
            let (mut worst, mut lit, mut masked) = ((0.0f32, Vec3::default()), 0, 0);
            for k in 0..W * H {
                let at = place(k);
                let share = mask(at);
                for (c, share) in share.into_iter().enumerate() {
                    let full = value(&bare, k, c);
                    // brighter than white is cut off before the mask could count
                    if full <= 0.02 || full >= 1.0 {
                        continue;
                    }
                    lit += 1;
                    masked += usize::from(share < 0.5);
                    let off = (value(&got, k, c) - full * share).abs();
                    if off > worst.0 {
                        worst = (off, at);
                    }
                }
            }
            // corners lie on 1/16 pixels, which moves the floor by up to 0.005 where the mask is steep
            println!("{what}: {worst:?} at most, {masked} of {lit} masked");
            assert!(
                worst.0 < 0.01 && masked * 10 > lit && masked < lit,
                "{what}: {worst:?}"
            );
            stage.look(&format!("mask_{what}"), &camera, o);
        };

        // a flashlight towards the wall: red top left as seen from it
        let slide_id = stage.scene.textures.add(slide.clone());
        let lamp = PointLight {
            pos: v(0.3, 2.2, 3.0),
            strength: 0.9,
            radius: 20.0,
            cone: Some(Cone {
                dir: v(0.0, 0.0, -1.0),
                inner: 24.0,
                outer: 25.0,
            }),
            ..PointLight::default()
        };
        let id = stage.scene.lights.create(lamp);
        let tan = 25f32.to_radians().tan();
        let through = |p: Vec3| {
            let d = p - lamp.pos;
            let (x, y) = (d.x / -d.z / tan, d.y / -d.z / tan);
            if x.abs().max(y.abs()) > 1.0 {
                return [1.0; 3]; // outside of the cone
            }
            let clamp = |v: f32| v.clamp(0.25, 0.75); // no texel beyond the edge
            mixed(&slide, clamp(0.5 + 0.5 * x), clamp(0.5 - 0.5 * y))
        };
        check(&mut stage, "slide", &through, &mut |stage, on| {
            let mask = on.then_some(LightMask::Slide(slide_id));
            assert!(stage.scene.lights.set(id, PointLight { mask, ..lamp }));
        });

        // a lamp that throws its light to the east and south, a little of it down
        let file = "IESNA91\nTILT=NONE\n1 1000 1 4 5 1 2 0 0 0 1 1 20\n0 30 60 180\n0 90 180 270 360\n\
                    10 100 60 0 10 90 90 0 10 20 5 0 10 5 20 0 10 100 60 0";
        let profile = IesProfile::parse(file).unwrap();
        let profile_id = stage.scene.textures.add(profile.texture());
        let hung = PointLight {
            pos: v(0.0, 2.5, -1.0),
            cone: None,
            ..lamp
        };
        let sent = |p: Vec3| {
            let d = p - hung.pos;
            let around = d.z.atan2(d.x).to_degrees().rem_euclid(360.0);
            [profile.share((-d.y / d.dot(d).sqrt()).acos().to_degrees(), around); 3]
        };
        check(&mut stage, "profile", &sent, &mut |stage, on| {
            let mask = on.then_some(LightMask::Profile(profile_id));
            assert!(stage.scene.lights.set(id, PointLight { mask, ..hung }));
        });
        // before a lamp with a cone it turns with the cone, whose width changes no angle
        let aslant = v(0.4, -1.0, -0.5);
        let turned = PointLight {
            cone: Some(Cone {
                dir: aslant,
                inner: 60.0,
                outer: 70.0,
            }),
            ..hung
        };
        let (right, up) = light_basis(aslant);
        let sent = |p: Vec3| {
            let d = (p - hung.pos).normalized();
            let around = d.dot(up).atan2(d.dot(right)).to_degrees();
            let down = d.dot(aslant.normalized()).acos().to_degrees();
            [profile.share(down, around.rem_euclid(360.0)); 3]
        };
        check(&mut stage, "profile_cone", &sent, &mut |stage, on| {
            let mask = on.then_some(LightMask::Profile(profile_id));
            assert!(stage.scene.lights.set(id, PointLight { mask, ..turned }));
        });
        assert!(stage.scene.lights.destroy(id));

        // clouds that drift under a slanting sun; the wall sees them drawn out
        let cloud: Vec<u8> = (0..64)
            .flat_map(|k| [if k % 8 < 4 && k / 8 < 6 { 60 } else { 255 }; 4])
            .collect();
        let cloud = Texture::from_rgba(8, 8, &cloud).unwrap();
        let cloud_id = stage.scene.textures.add(cloud.clone());
        let clear = Sun {
            dir: v(0.5, -1.0, -0.7),
            strength: 0.8,
            ..Sun::default()
        };
        let time = 3.0;
        stage.time = time;
        let shade = |p: Vec3| {
            let at = [
                p.x + 0.5 * p.y - 0.4 * time as f32,
                p.z - 0.7 * p.y + 0.1 * time as f32,
            ];
            let [u, v] = at.map(|a| (a / 5.0).rem_euclid(1.0));
            mixed(&cloud, u, v)
        };
        check(&mut stage, "clouds", &shade, &mut |stage, on| {
            let mask = SunMask {
                texture: cloud_id,
                size: 5.0,
                drift: [0.4, -0.1],
            };
            stage.scene.lights.sun = Some(Sun {
                mask: on.then_some(mask),
                ..clear
            });
        });

        // nothing to show: as without
        let plain = stage.shot(&camera, o);
        let with = |stage: &mut Stage, texture, size| {
            let drift = [0.0; 2];
            stage.scene.lights.sun = Some(Sun {
                mask: Some(SunMask {
                    texture,
                    size,
                    drift,
                }),
                ..clear
            });
            stage.shot(&camera, o)
        };
        assert!(with(&mut stage, 99, 1.0) != plain, "that was with clouds");
        let bare = with(&mut stage, 99, 1.0);
        assert!(with(&mut stage, cloud_id, 0.0) == bare, "no size");
        stage.scene.lights.sun = Some(clear);
        assert!(stage.shot(&camera, o) == bare, "no texture");
    });
}

/// The mask shows in the air too.
#[test]
fn mist_shows_the_bars_of_a_mask() {
    on_each_backend(|gpu, packs| {
        let mut stage = Stage::new(gpu, packs);
        stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
        // bars across the beam, every second one dark
        let bars: Vec<u8> = (0..16)
            .flat_map(|k| {
                if k / 4 % 2 == 0 {
                    [0, 0, 0, 255]
                } else {
                    [255; 4]
                }
            })
            .collect();
        let bars = stage
            .scene
            .textures
            .add(Texture::from_rgba(4, 4, &bars).unwrap());
        stage.scene.lights.create(PointLight {
            pos: v(-3.0, 0.0, -4.0),
            strength: 2.0,
            radius: 14.0,
            cone: Some(Cone {
                dir: v(1.0, 0.0, 0.0),
                inner: 18.0,
                outer: 20.0,
            }),
            mask: Some(LightMask::Slide(bars)),
            ..PointLight::default()
        });
        let o = Options3d {
            mist: Some(Mist {
                density: 0.1,
                reach: 10.0,
                ..Mist::default()
            }),
            ..Options3d::default()
        };
        let camera = Camera::default();
        let picture = stage.shot(&camera, o);
        stage.look("mask_mist", &camera, o);
        // down through the beam 4 before the lamp, where the picture is 4 * 0.364 half high
        let view = View::new(&camera, W, H, 0.0);
        let x = W / 2 + (view.focal / 4.0) as usize;
        let at = |part: f32| {
            let y = view.cy - part * 4.0 * 20f32.to_radians().tan() / 4.0 * view.focal;
            value(&picture, y as usize * W + x, 0)
        };
        // from top to bottom dark, bright, dark, bright
        let rows = [0.75, 0.25, -0.25, -0.75].map(at);
        println!("{rows:?}");
        assert!(
            rows[0] * 2.0 < rows[1] && rows[2] * 2.0 < rows[1] && rows[2] * 2.0 < rows[3],
            "{rows:?}"
        );
    });
}

/// A bulb's light on a floor thins out with the square of the distance, up to its own size, and nothing cuts it off at
/// white if the picture may be brighter.
#[test]
fn a_bulb_thins_out_with_the_square() {
    on_each_backend(|gpu, packs| {
        let camera = Camera {
            position: v(0.0, 2.5, 6.0),
            pitch: -0.25,
            ..Camera::default()
        };
        let view = View::new(&camera, W, H, 0.0);
        let lamp = PointLight {
            pos: v(0.0, 0.5, 0.0),
            strength: 1.5,
            radius: 12.0,
            bulb: Some(0.8),
            ..PointLight::default()
        };
        for (round, open_light) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut stage = Stage::new(gpu, packs);
            stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
            stage.quad(
                [v(-6.0, 0.0, -6.0), v(12.0, 0.0, 0.0), v(0.0, 0.0, 12.0)],
                round,
            );
            stage.scene.lights.create(lamp);
            let options = Options3d {
                open_light,
                ..Options3d::default()
            };
            let picture = stage.shot(&camera, options);
            let (mut worst, mut bright, mut near) = (0.0f32, 0, 0);
            for k in (0..W * H).step_by(3) {
                let ray = view.ray(k % W, k / W);
                let p = view.eye + ray * (-view.eye.y / ray.y);
                if ray.y >= 0.0 || p.x.abs() > 5.9 || p.z.abs() > 5.9 {
                    continue;
                }
                let d2 = (lamp.pos - p).dot(lamp.pos - p);
                let end = 1.0 - (d2 / 144.0).powi(2);
                let want = 1.5 * lamp.pos.y / d2.sqrt() / d2.max(0.64) * end * end;
                bright += usize::from(want > 1.1);
                near += usize::from(d2 < 0.64);
                let want = if open_light { want } else { want.min(1.0) };
                worst = worst.max((value(&picture, k, 0) - want).abs() / want.max(0.05));
            }
            println!("round {round}, open {open_light}: {worst}, {bright} bright, {near} near");
            assert!(
                worst < 0.02 && bright > 5 && near > 5,
                "{worst} {bright} {near}"
            );
        }
    });
}

/// In a room whose walls shine six times as bright as white, the probe brings all of that light back.
#[test]
fn a_probe_holds_what_is_brighter_than_white() {
    on_each_backend(|gpu, packs| {
        let mut stage = Stage::new(gpu, packs);
        stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
        let glow = Glow {
            map: None,
            strength: 6.0,
        };
        assert!(stage.scene.textures.set_glow(stage.white, Some(glow)));
        let (x, y, z) = (v(4.0, 0.0, 0.0), v(0.0, 4.0, 0.0), v(0.0, 0.0, 4.0));
        let lo = v(-2.0, -2.0, -2.0);
        for (along, up, over) in [(x, y, z), (y, z, x), (z, x, y)] {
            stage.quad([lo, along, up], false);
            stage.quad([lo + over, along, up], false);
        }
        let camera = Camera::default();
        // the walls' own light, and the same once more from the white they are painted with
        for (open_light, want) in [(true, 12.0), (false, 7.0)] {
            let options = Options3d {
                open_light,
                probe: Some(Probe {
                    room: None,
                    strength: 1.0,
                }),
                ..Options3d::default()
            };
            stage.probe(&camera, options);
            let picture = stage.shot(&camera, options);
            let (lo, hi) = (0..W * H)
                .map(|k| value(&picture, k, 0))
                .fold((f32::MAX, 0.0f32), |(lo, hi), v| (lo.min(v), hi.max(v)));
            println!("open {open_light}: {lo} to {hi}");
            assert!(
                lo > want - 0.05 && hi < want + 0.05,
                "{lo} {hi}, not {want}"
            );
        }
    });
}

/// A panel's matte light against a sum over its area, its picture in a polished floor, and what lies behind it.
#[test]
fn a_panel_lights_as_its_area_does_and_shines_to_one_side() {
    on_each_backend(|gpu, packs| {
        let camera = Camera {
            position: v(0.0, 2.5, 6.0),
            pitch: -0.25,
            ..Camera::default()
        };
        let view = View::new(&camera, W, H, 0.0);
        let panel = Panel {
            facing: v(0.6, -0.5, 1.0),
            half_width: 1.5,
            half_height: 0.8,
        };
        let lamp = PointLight {
            pos: v(0.0, 1.2, -2.0),
            strength: 0.9,
            radius: 30.0,
            panel: Some(panel),
            ..PointLight::default()
        };
        let [wide, high] = panel.sides().unwrap();
        let facing = panel.facing.normalized();
        // share of a surface as bright all around: the integral of cos cos / (pi d^2)
        let summed = |p: Vec3, n: Vec3| {
            const N: usize = 24;
            let area = 4.0 * wide.length() * high.length() / (N * N) as f32;
            let at = |k: usize| (k as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let mut sum = 0.0;
            for k in 0..N * N {
                let to = lamp.pos + wide * at(k % N) + high * at(k / N) - p;
                let d2 = to.dot(to);
                sum += to.dot(n).max(0.0) * (-to.dot(facing)).max(0.0) / (d2 * d2);
            }
            sum * area / core::f32::consts::PI
        };
        for round in [false, true] {
            let mut stage = Stage::new(gpu, packs);
            stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
            stage.quad(
                [v(-6.0, 0.0, -6.0), v(12.0, 0.0, 0.0), v(0.0, 0.0, 12.0)],
                round,
            );
            stage.scene.lights.create(lamp);
            let o = Options3d::default();
            let picture = stage.shot(&camera, o);
            let (mut worst, mut lit, mut dark) = (0.0f32, 0, 0);
            for k in (0..W * H).step_by(7) {
                let ray = view.ray(k % W, k / W);
                let p = view.eye + ray * (-view.eye.y / ray.y);
                if ray.y >= 0.0 || p.x.abs() > 5.9 || p.z.abs() > 5.9 {
                    continue;
                }
                let d2 = (lamp.pos - p).dot(lamp.pos - p);
                let end = 1.0 - (d2 / 900.0).powi(2);
                let want = 0.9 * summed(p, v(0.0, 1.0, 0.0)) * end * end;
                let got = value(&picture, k, 0);
                // the sum is coarse right below the panel
                worst = worst.max((got - want).abs() - 0.02 * want);
                lit += usize::from(want > 0.05);
                if (p - lamp.pos).dot(facing) < -0.02 {
                    assert_eq!(got, 0.0, "behind it at {p:?}");
                    dark += 1;
                }
            }
            println!("round {round}: {worst} at most, {lit} lit, {dark} behind");
            assert!(
                worst < 0.003 && lit > 300 && dark > 300,
                "{worst} {lit} {dark}"
            );
            stage.look(&format!("panel_{round}"), &camera, o);
        }

        // a board under one that hangs shades the floor from its middle
        for round in [false, true] {
            let picture = |board: bool| {
                let mut stage = Stage::new(gpu, packs);
                stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
                stage.quad(
                    [v(-6.0, 0.0, -6.0), v(12.0, 0.0, 0.0), v(0.0, 0.0, 12.0)],
                    round,
                );
                if board {
                    stage.quad(
                        [v(-0.5, 1.0, -0.5), v(1.0, 0.0, 0.0), v(0.0, 0.0, 1.0)],
                        round,
                    );
                }
                stage.scene.lights.create(PointLight {
                    pos: v(0.0, 2.0, 0.0),
                    shadows: true,
                    panel: Some(Panel {
                        facing: v(0.0, -1.0, 0.0),
                        ..panel
                    }),
                    ..lamp
                });
                stage.look(
                    &format!("panel_shadow_{round}"),
                    &camera,
                    Options3d::default(),
                );
                stage.shot(&camera, Options3d::default())
            };
            let (open, shaded) = (picture(false), picture(true));
            let at = |p: &[u8], x: f32| {
                let to = v(x, 0.0, 0.0) - view.eye;
                let z = to.dot(view.forward);
                let px = view.cx + to.dot(view.right) / z * view.focal;
                let py = view.cy - to.dot(view.up) / z * view.focal;
                value(p, py as usize * W + px as usize, 0)
            };
            // the shadow is twice as wide as the board
            let is = [0.0, 0.9, 1.1, 2.0].map(|x| (at(&open, x), at(&shaded, x)));
            println!("before and in the shadow, round {round}: {is:?}");
            assert!(
                is[..2]
                    .iter()
                    .all(|&(open, shaded)| open > 0.1 && shaded == 0.0),
                "{is:?}"
            );
            assert!(
                is[2..]
                    .iter()
                    .all(|&(open, shaded)| open > 0.1 && shaded == open),
                "{is:?}"
            );
        }

        // a polished floor shows it where a mirror would, about as bright as it is
        let mut stage = Stage::new(gpu, packs);
        stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
        let chrome = Surface {
            metallic: 1.0,
            roughness: 0.15,
            ..Surface::default()
        };
        assert!(stage.scene.textures.set_surface(stage.white, Some(chrome)));
        stage.quad(
            [v(-6.0, 0.0, -6.0), v(12.0, 0.0, 0.0), v(0.0, 0.0, 12.0)],
            false,
        );
        stage.scene.lights.create(PointLight {
            panel: Some(Panel {
                facing: v(0.0, 0.0, 1.0),
                ..panel
            }),
            ..lamp
        });
        let picture = stage.shot(&camera, Options3d::default());
        stage.look("panel_mirror", &camera, Options3d::default());
        // the floor's point that mirrors `x`, `y` of the panel's plane
        let seen_in = |picture: &[u8], x: f32, y: f32| {
            let t = view.eye.y / (view.eye.y + y);
            let p = view.eye + (v(x, -y, -2.0) - view.eye) * t;
            let to = p - view.eye;
            let z = to.dot(view.forward);
            let px = view.cx + to.dot(view.right) / z * view.focal;
            let py = view.cy - to.dot(view.up) / z * view.focal;
            value(picture, py as usize * W + px as usize, 0)
        };
        let seen = |x, y| seen_in(&picture, x, y);
        let (inside, beside, above) = (seen(0.0, 1.2), seen(3.0, 1.2), seen(0.0, 3.2));
        println!("mirrored {inside}, beside {beside}, above {above}");
        assert!(inside > 0.7 && inside < 1.0 && beside < 0.1 && above < 0.1);
        assert!(seen(1.2, 1.2) > 0.6 * inside, "as wide as it is");
        // the programs with the outlines' second target know panels too
        let outlined = stage.shot(
            &camera,
            Options3d {
                outlines: Some(Outlines::default()),
                ..Options3d::default()
            },
        );
        let bright = |p: &[u8]| (0..W * H).filter(|&k| value(p, k, 0) > 0.7).count();
        assert_eq!(bright(&outlined), bright(&picture));
        // varnish over a rough floor mirrors it as sharply, but less of it
        let mut coated = |coat| {
            let rough = Surface {
                metallic: 1.0,
                roughness: 0.9,
                coat,
                ..Surface::default()
            };
            assert!(stage.scene.textures.set_surface(stage.white, Some(rough)));
            stage.shot(&camera, Options3d::default())
        };
        let (dull, varnished) = (coated(0.0), coated(1.0));
        let more = |x, y| seen_in(&varnished, x, y) - seen_in(&dull, x, y);
        let more = [more(0.0, 1.2), more(3.0, 1.2), more(0.0, 3.2)];
        println!("varnish adds {more:?}");
        assert!(more[0] > 0.03 && more[1] < 0.0 && more[2] < 0.0, "{more:?}");
    });
}

/// Three strips of floor side by side, each on its own light channels: every one is lit as if only its lights were
/// there, and shadows fall across the channels.
#[test]
fn lights_reach_only_the_draws_on_their_channels() {
    on_each_backend(|gpu, packs| {
        let camera = above(0.0, 6.0, 0.0);
        for (round, blend) in [
            (false, BLEND_NONE),
            (true, BLEND_NONE),
            (false, BLEND_ALPHA),
        ] {
            let picture = |channels: [u8; 3], sun_on: u8, lamps: [u8; 2], strengths: [f32; 3]| {
                let mut stage = Stage::new(gpu, packs);
                stage.scene.lights.ambient = (Srgba8::WHITE, 0.05);
                for (k, channels) in channels.into_iter().enumerate() {
                    stage.how = MeshDraw {
                        channels,
                        blend,
                        ..stage.how
                    };
                    let west = -3.0 + 2.0 * k as f32;
                    stage.quad(
                        [v(west, 0.0, -2.0), v(2.0, 0.0, 0.0), v(0.0, 0.0, 4.0)],
                        round,
                    );
                }
                // a board over all three, on a channel of its own
                stage.how = MeshDraw {
                    channels: 128,
                    blend: BLEND_NONE,
                    ..stage.how
                };
                stage.quad(
                    [v(-3.0, 1.0, 0.6), v(6.0, 0.0, 0.0), v(0.0, 0.0, 0.3)],
                    round,
                );
                stage.scene.lights.sun = Some(Sun {
                    strength: strengths[0],
                    channels: sun_on,
                    ..sun(v(0.2, -1.0, 0.1))
                });
                for k in 0..2 {
                    stage.scene.lights.create(PointLight {
                        pos: v(k as f32 - 0.5, 2.0, -0.5),
                        color: [Srgba8::rgb(255, 90, 0), Srgba8::rgb(0, 90, 255)][k],
                        strength: strengths[1 + k],
                        radius: 6.0,
                        shadows: true,
                        channels: lamps[k],
                        ..PointLight::default()
                    });
                }
                let picture = stage.shot(&camera, Options3d::default());
                if channels != [255; 3] {
                    stage.look(
                        &format!("channels_{round}_{blend}"),
                        &camera,
                        Options3d::default(),
                    );
                }
                picture
            };
            let all = [255; 3];
            // the first strip on channel 1, the second on 2, the last on none; the sun on 1, the lamps on 2 and 1 + 2
            let got = picture([1, 2, 0], 1, [2, 3], [0.5; 3]);
            let every = picture(all, 255, [255; 2], [0.5; 3]);
            // what each strip should be: the same with the other lights out
            let want = [[0.5, 0.0, 0.5], [0.0, 0.5, 0.5], [0.0; 3]];
            let want = want.map(|strengths| picture(all, 255, [255; 2], strengths));
            let (mut other, mut wrong) = (0, [0; 3]);
            let view = View::new(&camera, W, H, 0.0);
            for k in 0..W * H {
                let ray = view.ray(k % W, k / W);
                let p = view.eye + ray * (-view.eye.y / ray.y);
                // not where the board stands before the floor
                if p.x.abs() > 2.95 || p.z.abs() > 1.95 || (0.6..1.2).contains(&p.z) {
                    continue;
                }
                let strip = ((p.x + 3.0) / 2.0) as usize;
                if ((p.x + 3.0) / 2.0).fract() > 0.98 || ((p.x + 3.0) / 2.0).fract() < 0.02 {
                    continue;
                }
                let at = 8 * k..8 * k + 8;
                wrong[strip] += usize::from(got[at.clone()] != want[strip][at.clone()]);
                other += usize::from(got[at.clone()] != every[at]);
            }
            println!(
                "round {round} blend {blend}: {wrong:?} wrong, {other} unlike without channels"
            );
            assert_eq!(wrong, [0; 3]);
            assert!(other > 10_000, "{other}");
        }
    });
}

/// 200 lamps of every kind over a floor and a wall: the picture is the sum of pictures with 16 of them each.
#[test]
fn many_lamps_all_leave_their_light() {
    on_each_backend(|gpu, packs| {
        for (round, blend) in [
            (false, BLEND_NONE),
            (true, BLEND_NONE),
            (false, BLEND_ALPHA),
        ] {
            let mut stage = Stage::new(gpu, packs);
            stage.scene.lights.ambient = (Srgba8::WHITE, 0.0);
            let gloss = Surface {
                roughness: 0.5,
                ..Surface::default()
            };
            assert!(stage.scene.textures.set_surface(stage.white, Some(gloss)));
            let half = Texture::from_rgba(1, 1, &[188, 188, 188, 255]).unwrap();
            let half = stage.scene.textures.add(half);
            stage.how.blend = blend;
            stage.quad(
                [v(-12.0, 0.0, -24.0), v(24.0, 0.0, 0.0), v(0.0, 0.0, 26.0)],
                round,
            );
            stage.quad(
                [v(-12.0, 0.0, -24.0), v(24.0, 0.0, 0.0), v(0.0, 8.0, 0.0)],
                round,
            );
            let lamps: Vec<_> = (0..200)
                .map(|k| {
                    let (x, z) = ((k % 20) as f32 * 1.2 - 11.4, (k / 20) as f32 * -2.4 - 1.0);
                    let dir = v(0.3, -1.0, 0.2);
                    let cone = Cone {
                        dir,
                        inner: 25.0,
                        outer: 40.0,
                    };
                    let panel = Panel {
                        facing: dir,
                        half_width: 0.4,
                        half_height: 0.2,
                    };
                    PointLight {
                        pos: v(x, 0.5 + 0.1 * (k % 7) as f32, z),
                        color: [
                            Srgba8::rgb(255, 60, 30),
                            Srgba8::rgb(40, 255, 60),
                            Srgba8::rgb(60, 80, 255),
                        ][k % 3],
                        strength: 0.3,
                        radius: 2.0,
                        cone: (k % 4 == 1).then_some(cone),
                        panel: (k % 5 == 2).then_some(panel),
                        mask: (k % 7 == 3).then_some(LightMask::Profile(half)),
                        channels: if k % 11 == 5 { 2 } else { 255 },
                        ..PointLight::default()
                    }
                })
                .collect();
            let camera = Camera {
                position: v(0.0, 5.0, 4.0),
                pitch: -0.45,
                ..Camera::default()
            };
            let many = Options3d {
                many_lights: true,
                ..Options3d::default()
            };
            let mut shine = |lamps: &[PointLight], o: Options3d| {
                let ids: Vec<u32> = lamps
                    .iter()
                    .map(|l| stage.scene.lights.create(*l))
                    .collect();
                let picture = stage.shot(&camera, o);
                if lamps.len() == 200 && o.many_lights {
                    stage.look(&format!("many_{round}_{blend}"), &camera, o);
                }
                ids.into_iter()
                    .for_each(|id| assert!(stage.scene.lights.destroy(id)));
                picture
            };
            let picture = shine(&lamps, many);
            let few = shine(&lamps, Options3d::default());
            let mut sum = vec![[0.0f32; 3]; W * H];
            for some in lamps.chunks(16) {
                let part = shine(some, Options3d::default());
                assert!(part == shine(some, many), "16 lamps are as without");
                for (k, sum) in sum.iter_mut().enumerate() {
                    for (c, sum) in sum.iter_mut().enumerate() {
                        *sum += value(&part, k, c);
                    }
                }
            }
            let (mut worst, mut lit, mut more) = (0.0f32, 0, 0);
            for (k, sum) in sum.iter().enumerate() {
                for (c, &sum) in sum.iter().enumerate() {
                    if sum < 0.98 {
                        worst = worst.max((value(&picture, k, c) - sum).abs());
                    }
                    lit += usize::from(sum > 0.02);
                    more += usize::from(sum > value(&few, k, c) + 0.02);
                }
            }
            println!(
                "round {round} blend {blend}: {worst} at most, {lit} lit, {more} of them only with all"
            );
            assert!(
                worst < 0.002 && lit > 50_000 && more * 2 > lit,
                "{worst} {lit} {more}"
            );
        }
    });
}
