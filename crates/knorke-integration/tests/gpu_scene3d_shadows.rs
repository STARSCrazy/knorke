//! Shadows of the GPU 3D renderer that soften with the distance (docs/3d/unreal/shadows.md).
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`). `KNORKE_LOOK=1` writes pictures into `target/look`.
#![cfg(all(feature = "gpu", feature = "pixel"))]
// the reference values are for the eye's picture, not for the simulation
#![allow(clippy::disallowed_methods)]

mod common;

use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{Gpu, ShaderPacks};
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, Renderer3d};
use knorke_scene3d::light::{PointLight, Sun};
use knorke_types::Handle;

use common::render3d::{draw_hdr, encode, hdr_target, look};

const W: usize = 320;
const H: usize = 200;
/// How wide the real sun is.
const SUN: f32 = 0.53;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

struct Stage<'d> {
    gpu: Gpu<'d>,
    renderer: Renderer3d<'d>,
    scene: Scene3d,
    list: DrawList,
    how: MeshDraw,
    round: bool,
}

impl<'d> Stage<'d> {
    /// `round`: every mesh has a normal per vertex.
    fn new(gpu: Gpu<'d>, packs: &ShaderPacks, round: bool) -> Self {
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.0);
        let white = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        let white = scene.textures.add(white);
        Self {
            gpu,
            renderer: Renderer3d::new(gpu, packs.clone()).expect("renderer"),
            scene,
            list: DrawList::new(),
            how: MeshDraw::new(white, 1.0, false),
            round,
        }
    }

    /// Triangles over `rows` of places, each row as long as the first.
    fn sheet(&mut self, rows: &[Vec<Vec3>], normal: impl Fn(Vec3) -> Vec3) {
        let mut at = Vec::new();
        for (a, b) in rows.iter().zip(&rows[1..]) {
            for k in 0..a.len() - 1 {
                at.extend([a[k], a[k + 1], b[k + 1], a[k], b[k + 1], b[k]]);
            }
        }
        let corner = |p: &Vec3| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.5,
            v: 0.5,
        };
        let mut mesh = Mesh::new(&at.iter().map(corner).collect::<Vec<_>>());
        if self.round {
            mesh = mesh.with_vertex_normals(at.iter().map(|&p| normal(p)).collect());
        }
        let mesh = self.scene.meshes.insert(mesh);
        self.list.push(DrawItem::Mesh(mesh, self.how));
    }

    fn quad(&mut self, o: Vec3, du: Vec3, dv: Vec3, normal: Vec3) {
        self.sheet(&[vec![o, o + du], vec![o + dv, o + du + dv]], |_| normal);
    }

    fn floor(&mut self) {
        let up = v(0.0, 1.0, 0.0);
        let side = 60.0;
        self.quad(
            v(-30.0, 0.0, -30.0),
            v(side, 0.0, 0.0),
            v(0.0, 0.0, side),
            up,
        );
    }

    /// An upright round post on the floor.
    fn post(&mut self, foot: Vec3, radius: f32, height: f32) {
        let ring = |y: f32| {
            let around = (0..=24).map(|k| (k as f32 / 24.0 * std::f32::consts::TAU).sin_cos());
            around
                .map(|(s, c)| foot + v(radius * c, y, radius * s))
                .collect()
        };
        self.sheet(&[ring(0.0), ring(height)], |p| {
            let out = p - foot;
            v(out.x / radius, 0.0, out.z / radius)
        });
    }

    fn ball(&mut self, at: Vec3, radius: f32) {
        let ring = |k: usize| {
            let (s, c) = (k as f32 / 16.0 * std::f32::consts::PI).sin_cos();
            let around = (0..=32).map(|k| (k as f32 / 32.0 * std::f32::consts::TAU).sin_cos());
            around
                .map(|(x, z)| at + v(s * x, c, s * z) * radius)
                .collect()
        };
        let rings: Vec<_> = (0..=16).map(ring).collect();
        self.sheet(&rings, |p| (p - at) * (1.0 / radius));
    }

    fn sun(&mut self, dir: Vec3) {
        self.scene.lights.sun = Some(Sun {
            dir,
            shadows: true,
            ..Sun::default()
        });
    }

    fn shot(&mut self, (w, h): (usize, usize), camera: &Camera, options: Options3d) -> Vec<u8> {
        let target = hdr_target(self.gpu, w, h);
        let frame = Frame3d {
            scene: &self.scene,
            list: &self.list,
            view: View::new(camera, w, h, 0.0),
            time: 0.0,
            options: Options3d {
                lighting: true,
                open_light: true,
                ..options
            },
            palette: None,
        };
        draw_hdr(self.gpu, &mut self.renderer, &frame, &target);
        read_texture(self.gpu, target.texture_ref())
    }

    /// The red of every pixel over that without shadows: how much of the light arrives.
    fn lit(&mut self, camera: &Camera, options: Options3d) -> Vec<f32> {
        let with = red(&self.shot((W, H), camera, options));
        let lights = self.scene.lights.clone();
        if let Some(sun) = &mut self.scene.lights.sun {
            sun.shadows = false;
        }
        for (id, &l) in lights.iter() {
            self.scene.lights.set(
                id,
                PointLight {
                    shadows: false,
                    ..l
                },
            );
        }
        let without = red(&self.shot((W, H), camera, options));
        self.scene.lights = lights;
        with.iter().zip(without).map(|(a, b)| a / b).collect()
    }
}

fn red(picture: &[u8]) -> Vec<f32> {
    let pixels = picture.as_chunks::<8>().0.iter();
    pixels
        .map(|p| half_to_f32(u16::from_le_bytes([p[0], p[1]])))
        .collect()
}

/// Straight down onto the floor at `x`, `z`, right = +x.
fn above(x: f32, y: f32, z: f32, fov_y: f32) -> Camera {
    Camera {
        position: v(x, y, z),
        pitch: -core::f32::consts::FRAC_PI_2,
        fov_y,
        ..Camera::default()
    }
}

/// The share of a disc of radius 1 left of `x`.
fn disc(x: f32) -> f32 {
    let x = x.clamp(-1.0, 1.0);
    0.5 + (x * (1.0 - x * x).sqrt() + x.asin()) / std::f32::consts::PI
}

/// The one edge in a picture of `lit` whose shadow lies left: how wide it is from a tenth to nine tenths over that of a disc of
/// `radius` pixels, and how far single pixels are off the disc's own fall of light, at most and on the mean.
fn edge(lit: &[f32], radius: f32) -> (f32, f32, f32) {
    let rows: Vec<usize> = (H / 2 - 8..H / 2 + 8).collect();
    let mean: Vec<f32> = (0..W)
        .map(|x| rows.iter().map(|y| lit[y * W + x]).sum::<f32>() / rows.len() as f32)
        .collect();
    let cross = |level: f32| {
        let k = mean
            .iter()
            .rposition(|&l| l < level)
            .expect("a shadow on the left");
        k as f32 + (level - mean[k]) / (mean[k + 1] - mean[k])
    };
    // disc(0.687) = 0.9
    let wide = (cross(0.9) - cross(0.1)) / (2.0 * 0.687 * radius);
    let middle = cross(0.5);
    let off = |(x, y): (usize, usize)| (lit[y * W + x] - disc((x as f32 - middle) / radius)).abs();
    let all: Vec<f32> = rows
        .iter()
        .flat_map(|&y| (0..W).map(move |x| (x, y)))
        .map(off)
        .collect();
    let most = all.iter().copied().fold(0.0, f32::max);
    if std::env::var_os("KNORKE_ROWS").is_some() {
        for y in [H / 2 - 1, H / 2] {
            let row = (105..216)
                .step_by(3)
                .map(|x| (100.0 * lit[y * W + x]) as i32);
            println!("{:?}", row.collect::<Vec<_>>());
        }
        let row = (105..216)
            .step_by(3)
            .map(|x| (100.0 * disc((x as f32 - middle) / radius)) as i32);
        println!("{:?}", row.collect::<Vec<_>>());
    }
    let near = all.iter().filter(|&&d| d > 0.0).count().max(1) as f32;
    (wide, most, all.iter().sum::<f32>() / near)
}

/// The edge of a shadow is as wide as the light is large, seen past what casts it: near a post's foot, five metres on,
/// and under a bulb.
#[test]
fn edges_widen_with_the_distance_of_what_casts() {
    on_each_backend(|gpu, packs| {
        let o = Options3d {
            shadow_res: 2048,
            shadow_half: 20.0,
            shadow_near: 2.0,
            shadow_cascades: 3,
            point_shadow_res: 1024,
            penumbra: Some(SUN),
            ..Options3d::default()
        };
        for round in [false, true] {
            let mut stage = Stage::new(gpu, packs, round);
            stage.floor();
            // the sun stands half up in the north: shadows fall to the south
            stage.sun(v(0.0, -1.0, 1.0));
            // the east side of a post
            stage.quad(
                v(-1.0, 0.0, 0.0),
                v(1.0, 0.0, 0.0),
                v(0.0, 9.0, 0.0),
                v(0.0, 0.0, 1.0),
            );
            for south in [0.5_f32, 1.0, 5.0] {
                // at half height the light travels as far down as south
                let radius = south * 2.0_f32.sqrt() * (0.5 * SUN).to_radians().tan();
                let (up, fov) = (1.5, 16.0 * radius.max(0.006) / 1.5);
                let camera = above(0.0, up, south, fov.to_degrees());
                let pixel = 2.0 * up * (0.5 * fov).tan() / H as f32;
                let lit = stage.lit(&camera, o);
                let is = edge(&lit, radius / pixel);
                println!(
                    "round {round}, sun, {south} on, {:.1} mm wide: {is:?}",
                    2000.0 * radius
                );
                assert!(
                    south < 1.0 || (is.0 - 1.0).abs() < 0.2,
                    "sun, {south}: {is:?}"
                );
                assert!(south < 5.0 || is.1 < 0.15, "dots in the sun's edge: {is:?}");
            }
            for high in [0.5, 1.0, 2.0] {
                let mut stage = Stage::new(gpu, packs, round);
                stage.floor();
                let size = 0.1;
                stage.scene.lights.create(PointLight {
                    pos: v(0.0, 4.0, 0.0),
                    radius: 20.0,
                    strength: 4.0,
                    bulb: Some(size),
                    shadows: true,
                    ..PointLight::default()
                });
                stage.quad(
                    v(-3.0, high, -3.0),
                    v(3.0, 0.0, 0.0),
                    v(0.0, 0.0, 6.0),
                    v(0.0, 1.0, 0.0),
                );
                let radius = size * high / (4.0 - high);
                let (up, fov) = (0.4, 16.0 * radius / 0.4);
                let camera = above(0.0, up, 0.0, fov.to_degrees().min(100.0));
                let pixel = 2.0 * up * (camera.fov_y.to_radians() * 0.5).tan() / H as f32;
                let lit = stage.lit(&camera, o);
                let is = edge(&lit, radius / pixel);
                println!(
                    "round {round}, bulb, {high} up, {:.1} mm wide: {is:?}",
                    2000.0 * radius
                );
                assert!((is.0 - 1.0).abs() < 0.2, "bulb, {high}: {is:?}");
                assert!(is.1 < 0.2, "dots in the bulb's edge: {is:?}");
            }
        }
    });
}

/// Under a sun that grazes it a bare floor keeps all of its light, right behind the foot of a wall none.
#[test]
fn floors_have_no_stripes_and_walls_no_gap_at_the_foot() {
    on_each_backend(|gpu, packs| {
        for (round, penumbra) in [(false, SUN), (true, SUN), (false, 5.0), (true, 5.0)] {
            let mut stage = Stage::new(gpu, packs, round);
            stage.floor();
            stage.sun(v(0.35, -0.12, 0.93));
            stage.quad(
                v(-8.0, 0.0, 0.0),
                v(16.0, 0.0, 0.0),
                v(0.0, 3.0, 0.0),
                v(0.0, 0.0, 1.0),
            );
            let o = Options3d {
                shadow_res: 1024,
                shadow_half: 25.0,
                penumbra: Some(penumbra),
                ..Options3d::default()
            };
            // texels of 5 cm
            let bare = stage.lit(&above(0.0, 3.0, -8.0, 60.0), o);
            let least = bare.iter().copied().fold(1.0, f32::min);
            // and of 5 mm: the sun sees 4 cm of floor in one
            let fine = Options3d {
                shadow_near: 2.5,
                ..o
            };
            let foot = stage.lit(&above(0.0, 1.0, 0.0, 30.0), fine);
            let pixel = 2.0 * 15.0_f32.to_radians().tan() / H as f32;
            // the least disc and its mixing are two and a half texels wide, 10 cm of floor; a small sun does without
            let gap = if penumbra > 1.0 { 0.1 } else { 0.06 };
            let behind = (0..W * H).filter(|k| ((k / W) as f32 - 99.5) * pixel > gap);
            let most = behind.map(|k| foot[k]).fold(0.0, f32::max);
            println!(
                "round {round}, {penumbra}: bare floor at least {least}, behind the wall at most {most}"
            );
            assert!(least > 0.999, "stripes: {least}");
            assert!(most < 0.001, "a gap: {most}");
        }
    });
}

/// While the eye glides an edge stays where it is.
#[test]
fn soft_edges_stand_still_while_the_eye_glides() {
    on_each_backend(|gpu, packs| {
        let mut stage = Stage::new(gpu, packs, true);
        stage.floor();
        stage.sun(v(0.2, -1.0, 0.6));
        stage.quad(
            v(-1.0, 2.0, -4.0),
            v(1.0, 0.0, 0.3),
            v(0.0, 0.0, 3.0),
            v(0.0, 1.0, 0.0),
        );
        let o = Options3d {
            shadow_res: 1024,
            shadow_half: 20.0,
            shadow_near: 3.0,
            shadow_cascades: 2,
            penumbra: Some(2.0),
            ..Options3d::default()
        };
        let (up, fov) = (1.0, 40.0_f32);
        let pixel = 2.0 * up * (0.5 * fov).to_radians().tan() / H as f32;
        let at = |k: usize| above(0.4 + k as f32 * pixel, up, -1.2, fov);
        let first = stage.lit(&at(0), o);
        let (mut most, mut wander) = (0.0_f32, 0.0_f32);
        for k in 1..20 {
            let next = stage.lit(&at(k), o);
            let same = (0..H).flat_map(|y| (k..W).map(move |x| (y * W + x, y * W + x - k)));
            let off: Vec<f32> = same.map(|(a, b)| next[b] - first[a]).collect();
            most = off.iter().fold(most, |m, d| m.max(d.abs()));
            wander = wander.max((off.iter().sum::<f32>() / off.len() as f32).abs());
        }
        println!("gliding: a pixel by {most}, all by {wander}");
        // the pattern stays with the pixels: one alone may differ by its dots, the edge as a whole may not
        assert!(most < 0.25 && wander < 0.001, "{most} {wander}");
    });
}

/// A stage where a slab slides along and a flat one sinks. The slabs' meshes.
fn moving_stage<'d>(gpu: Gpu<'d>, packs: &ShaderPacks) -> (Stage<'d>, [Handle<Mesh>; 2]) {
    let mut stage = Stage::new(gpu, packs, false);
    stage.scene.lights.ambient = (Srgba8::WHITE, 0.1);
    stage.floor();
    stage.post(v(-1.5, 0.0, -2.0), 0.1, 3.0);
    stage.ball(v(1.0, 0.6, -3.0), 0.5);
    stage.post(v(4.0, 0.0, -8.0), 0.3, 6.0);
    stage.post(v(-6.0, 0.0, 3.0), 0.2, 4.0);
    let slabs = [0, 1].map(|_| {
        let mesh = stage.scene.meshes.insert(Mesh::new(&[]));
        stage.list.push(DrawItem::Mesh(mesh, stage.how));
        mesh
    });
    move_slabs(&mut stage.scene, slabs, 0.0);
    (stage, slabs)
}

fn move_slabs(scene: &mut Scene3d, slabs: [Handle<Mesh>; 2], t: f32) {
    let slab = |o: Vec3, du: Vec3, dv: Vec3| {
        [o, o + du, o + du + dv, o, o + du + dv, o + dv].map(|p| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.5,
            v: 0.5,
        })
    };
    let slide = slab(v(t - 1.0, 0.3, -1.0), v(0.5, 0.0, 0.1), v(0.0, 0.7, 0.0));
    let sink = slab(
        v(2.0, 2.0 - 0.5 * t, -5.0),
        v(1.0, 0.0, 0.0),
        v(0.0, 0.1, 1.0),
    );
    for (mesh, at) in slabs.into_iter().zip([slide, sink]) {
        scene
            .meshes
            .get_mut(mesh)
            .expect("a slab")
            .set_vertices(&at);
    }
}

/// While the eye walks and things move, start and stop, a picture with kept maps is bit for bit that of maps drawn anew.
#[test]
fn kept_maps_show_what_new_ones_do() {
    on_each_backend(|gpu, packs| {
        let kept = Options3d {
            shadow_res: 512,
            shadow_half: 24.0,
            shadow_levels: 5,
            penumbra: Some(SUN),
            ..Options3d::default()
        };
        let (mut stage, slabs) = moving_stage(gpu, packs);
        let mut fresh = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let sun = v(0.4, -0.7, 0.5);
        stage.sun(sun);
        let mut cheap = 0;
        for k in 0..60_u32 {
            // stands, moves, stands again
            let t = k.clamp(12, 40) as f32 * 0.07;
            if (12..=40).contains(&k) {
                move_slabs(&mut stage.scene, slabs, t);
            }
            let walk = k.saturating_sub(5) as f32;
            let camera = Camera {
                position: v(0.13 * walk - 2.0, 1.7, 5.0 - 0.21 * walk),
                yaw: 0.01 * walk,
                pitch: -0.3,
                ..Camera::default()
            };
            let picture = stage.shot((W, H), &camera, kept);
            let stats = stage.renderer.stats();
            cheap += u32::from(stats.shadow_draws == 0);
            if k % 20 == 10 {
                // a frame without them in between: they start anew, and it shows that they cast
                stage.scene.lights.sun.as_mut().expect("the sun").shadows = false;
                let bare = stage.shot((W, H), &camera, kept);
                assert!(bare != picture, "frame {k}: no shadow");
                stage.sun(sun);
            }
            if k % 3 != 0 {
                continue;
            }
            std::mem::swap(&mut stage.renderer, &mut fresh);
            // another sun: nothing of the maps can stay
            stage.sun(v(0.1, -1.0, 0.0));
            stage.shot((W, H), &camera, kept);
            stage.sun(sun);
            let anew = stage.shot((W, H), &camera, kept);
            assert!(stage.renderer.stats().shadow_draws > 0);
            std::mem::swap(&mut stage.renderer, &mut fresh);
            let off = picture.iter().zip(&anew).filter(|(a, b)| a != b).count();
            assert_eq!(off, 0, "frame {k}: {off} bytes differ");
        }
        println!("frames of 60 without a shadow draw: {cheap}");
    });
}

/// What stands is drawn once; what moves, alone.
#[test]
fn kept_maps_are_drawn_once() {
    on_each_backend(|gpu, packs| {
        let o = Options3d {
            shadow_res: 512,
            shadow_half: 24.0,
            shadow_levels: 4,
            ..Options3d::default()
        };
        let (mut stage, slabs) = moving_stage(gpu, packs);
        stage.sun(v(0.4, -0.7, 0.5));
        let camera = Camera {
            position: v(0.0, 1.7, 5.0),
            ..Camera::default()
        };
        let draws = |stage: &mut Stage<'_>, camera: &Camera| {
            stage.shot((W, H), camera, o);
            let s = stage.renderer.stats();
            (s.shadow_maps_rebuilt, s.shadow_draws)
        };
        let all = draws(&mut stage, &camera);
        assert_eq!(all.0, 4, "every box once");
        assert_eq!(draws(&mut stage, &camera), (0, 0));
        // a step to the side moves the finest box alone, if any
        let aside = Camera {
            position: v(0.05, 1.7, 5.0),
            ..camera
        };
        assert!(draws(&mut stage, &aside).0 <= 1);
        // the slabs move: their old places are drawn anew once, then only they are
        move_slabs(&mut stage.scene, slabs, 0.1);
        draws(&mut stage, &aside);
        move_slabs(&mut stage.scene, slabs, 0.2);
        let moving = draws(&mut stage, &aside);
        println!("all: {all:?}, two that move: {moving:?}");
        // each once into every box it lies in, or into the up to four parts of its map
        assert!(moving.0 <= 4 && moving.1 <= 2 * 4 * 4, "{moving:?}");
    });
}

/// The kept boxes are as fine near the eye as the finest says, and as wide as the widest.
#[test]
fn kept_boxes_are_fine_near_and_reach_far() {
    on_each_backend(|gpu, packs| {
        for round in [false, true] {
            let mut stage = Stage::new(gpu, packs, round);
            stage.floor();
            stage.sun(v(0.0, -1.0, 0.001));
            // slats 2 cm wide, 2 cm apart, near the eye and 12 m away
            for x in [0.0, 12.0] {
                for k in 0..10 {
                    let at = v(x + 0.04 * k as f32, 0.2, -1.0);
                    stage.quad(at, v(0.02, 0.0, 0.0), v(0.0, 0.0, 2.0), v(0.0, 1.0, 0.0));
                }
            }
            let o = Options3d {
                shadow_res: 1024,
                shadow_half: 32.0,
                shadow_levels: 6,
                ..Options3d::default()
            };
            // below the slats, along the floor
            let camera = |x: f32| above(x + 0.2, 0.15, 0.0, 60.0);
            let near = stage.lit(&camera(0.0), o);
            let row = &near[H / 2 * W..][..W];
            let edges = row
                .windows(2)
                .filter(|w| (w[0] < 0.5) != (w[1] < 0.5))
                .count();
            println!("round {round}: {edges} edges near");
            assert!(edges >= 7, "{edges}");
            // the eye right above the first slats: those 12 m on cast into a coarse box, yet they cast
            let far = Camera {
                position: v(0.0, 1.5, 0.0),
                yaw: core::f32::consts::FRAC_PI_2,
                pitch: -0.1,
                fov_y: 10.0,
                ..Camera::default()
            };
            let lit = stage.lit(&far, o);
            let shaded = lit.iter().filter(|&&l| l < 0.9).count();
            assert!(shaded > 100, "nothing casts far away: {shaded}");
        }
    });
}

/// Pictures for the eye.
#[test]
fn pictures() {
    if std::env::var_os("KNORKE_LOOK").is_none() {
        return;
    }
    on_each_backend(|gpu, packs| {
        let mut stage = Stage::new(gpu, packs, true);
        stage.scene.lights.ambient = (Srgba8::WHITE, 0.12);
        stage.floor();
        stage.post(v(-1.5, 0.0, 0.0), 0.12, 3.0);
        stage.post(v(-0.5, 0.0, 0.0), 0.03, 3.0);
        stage.ball(v(1.2, 0.5, 1.0), 0.5);
        stage.quad(
            v(0.4, 0.0, -1.0),
            v(3.0, 0.0, 0.0),
            v(0.0, 1.5, 0.0),
            v(0.0, 0.0, 1.0),
        );
        let camera = Camera {
            position: v(0.0, 2.2, 5.5),
            pitch: -0.35,
            ..Camera::default()
        };
        let o = Options3d {
            shadow_res: 2048,
            shadow_half: 30.0,
            shadow_near: 5.0,
            shadow_cascades: 3,
            shadow_soft: 0.05,
            point_shadow_res: 1024,
            point_shadow_soft: 0.05,
            ..Options3d::default()
        };
        let size = (1280, 800);
        let shoot = |stage: &mut Stage<'_>, name: &str| {
            for (n, penumbra, shadow_levels) in [
                ("old", None, 0),
                ("new", Some(SUN), 0),
                ("kept", Some(SUN), 6),
            ] {
                let options = Options3d {
                    penumbra,
                    shadow_levels,
                    ..o
                };
                let picture = stage.shot(size, &camera, options);
                look(&format!("shadows_{name}_{n}"), &encode(&picture), size.0);
            }
        };
        stage.sun(v(0.5, -0.5, 0.8));
        shoot(&mut stage, "sun");
        stage.scene.lights.sun = None;
        stage.scene.lights.create(PointLight {
            pos: v(-2.5, 2.5, -2.0),
            radius: 20.0,
            strength: 8.0,
            bulb: Some(0.12),
            shadows: true,
            ..PointLight::default()
        });
        shoot(&mut stage, "bulb");
    });
}
