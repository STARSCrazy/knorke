//! Many frames gathered to one picture (`Options3d::temporal`, docs/3d/unreal/temporal.md): how close a standing
//! picture comes to the mean of many samples, and what is left of the last picture once something moves.
//!
//! With `KNORKE_LOOK` set the pictures are written into `target/look`. Needs a Vulkan device and the packs of
//! `cargo xtask shaders`; skips without them (a failure with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use std::time::Instant;

use knorke_gpu::test_support::{on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, ShaderPacks, Texture};
use knorke_render::camera::View;
use knorke_render::{
    Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Texture as Picture, Vec3, Vertex,
};
use knorke_render3d::{Frame3d, Inspect, Options3d, Renderer3d, Still, Stills};

use common::render3d::{draw_hdr, encode, hdr_target, look};

const W: usize = 320;
const H: usize = 200;

struct Yard {
    scene: Scene3d,
    list: DrawList,
}

impl Yard {
    fn new() -> Self {
        Self {
            scene: Scene3d::new(),
            list: DrawList::new(),
        }
    }

    fn paint(&mut self, greys: &[u8], w: usize) -> i32 {
        let texels: Vec<u8> = greys.iter().flat_map(|&g| [g, g, g, 255]).collect();
        let picture = Picture::from_rgba(w, greys.len() / w, &texels).unwrap();
        self.scene.textures.add(picture)
    }

    /// A flat piece from `a` by `along` and `up`.
    fn board(&mut self, paint: i32, a: Vec3, along: Vec3, up: Vec3) -> &mut Self {
        let v = |u: f32, v: f32| {
            let at = a + along * u + up * (1.0 - v);
            let (x, y, z) = (at.x, at.y, at.z);
            Vertex { x, y, z, u, v }
        };
        let [a, b, c, d] = [v(0., 0.), v(1., 0.), v(1., 1.), v(0., 1.)];
        let mesh = self.scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        let how = MeshDraw::new(paint, 1.0, false);
        self.list.push(DrawItem::Mesh(mesh, how));
        self
    }

    /// Moves the board drawn last.
    fn push(&mut self, by: Vec3) {
        let Some(DrawItem::Mesh(mesh, _)) = self.list.items().last() else {
            unreachable!("a mesh")
        };
        let mesh = self.scene.meshes.get_mut(*mesh).unwrap();
        let mut moved = mesh.vertices().to_vec();
        for v in &mut moved {
            (v.x, v.y, v.z) = (v.x + by.x, v.y + by.y, v.z + by.z);
        }
        mesh.set_vertices(&moved);
    }
}

fn at(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// What aliases: a chequered floor to the horizon, a wall with fine print, slanted edges and wires of
/// a third of a pixel.
fn fine_things() -> Yard {
    let mut yard = Yard::new();
    let chequers: Vec<u8> = (0..32 * 32)
        .map(|k| if (k % 32 + k / 32) % 2 == 0 { 210 } else { 60 })
        .collect();
    let mut seed = 7_u32;
    let print: Vec<u8> = (0..64 * 64)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            if seed >> 30 == 0 { 30 } else { 190 }
        })
        .collect();
    let floor = yard.paint(&chequers, 32);
    let wall = yard.paint(&print, 64);
    let (white, dark) = (yard.paint(&[250], 1), yard.paint(&[25], 1));
    for k in 0..8 {
        let z = -4.0 * k as f32;
        for x in [-8.0, -4.0, 0.0, 4.0] {
            yard.board(floor, at(x, -0.8, z - 4.0), at(4., 0., 0.), at(0., 0., 4.));
        }
    }
    yard.board(
        wall,
        at(-2.2, -0.8, -4.5),
        at(1.8, 0., 0.4),
        at(0., 1.8, 0.),
    )
    .board(
        white,
        at(0.2, -0.8, -3.0),
        at(0.5, 0.1, 0.),
        at(0.35, 1.3, 0.),
    )
    .board(
        dark,
        at(1.0, -0.8, -5.0),
        at(0.9, 0., 0.),
        at(-0.2, 2.2, 0.),
    );
    for k in 0..5 {
        let x = -0.9 + 0.45 * k as f32;
        // a pixel is 0.0145 wide there
        yard.board(
            white,
            at(x, -0.7, -2.5),
            at(0.004, 0., 0.),
            at(0.3, 1.8, 0.),
        );
    }
    yard
}

fn seen_from(position: Vec3, w: usize, h: usize) -> View {
    let camera = Camera {
        position,
        ..Camera::default()
    };
    View::new(&camera, w, h, 0.0)
}

fn over(share: impl Into<Option<f32>>) -> Options3d {
    Options3d {
        temporal: share.into(),
        ..Options3d::default()
    }
}

/// A renderer whose frames follow each other by a sixtieth of a second.
struct Film<'d> {
    gpu: Gpu<'d>,
    r: Renderer3d<'d>,
    target: Texture<'d>,
    frames: u32,
}

impl<'d> Film<'d> {
    fn new(gpu: Gpu<'d>, packs: &ShaderPacks) -> Self {
        Self {
            gpu,
            r: Renderer3d::new(gpu, packs.clone()).expect("renderer"),
            target: hdr_target(gpu, W, H),
            frames: 0,
        }
    }

    fn shot(&mut self, yard: &Yard, eye: Vec3, options: Options3d) -> Vec<u8> {
        self.go(yard, eye, options);
        encode(&read_texture(self.gpu, self.target.texture_ref()))
    }

    /// A frame nobody looks at.
    fn go(&mut self, yard: &Yard, eye: Vec3, options: Options3d) {
        self.frames += 1;
        let frame = Frame3d {
            scene: &yard.scene,
            list: &yard.list,
            view: seen_from(eye, W, H),
            time: f64::from(self.frames) / 60.0,
            options,
            palette: None,
        };
        draw_hdr(self.gpu, &mut self.r, &frame, &self.target);
    }
}

/// The mean of 64 pictures of `yard`, each shifted by a part of a pixel.
fn mean_of_many(gpu: Gpu<'_>, packs: &ShaderPacks, yard: &Yard, eye: Vec3) -> Vec<u8> {
    let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let mut stills = Stills::new(gpu, packs.clone()).expect("stills");
    let target = hdr_target(gpu, W, H);
    let still = Still {
        samples: 64,
        ..Still::default()
    };
    stills.begin(W as u32, H as u32).unwrap();
    for k in 0..still.samples {
        let frame = Frame3d {
            scene: &yard.scene,
            list: &yard.list,
            view: still.view(k, &seen_from(eye, W, H)),
            time: 0.0,
            options: over(None),
            palette: None,
        };
        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        r.prepare(&frame, stills.picture().unwrap()).unwrap();
        r.record(&mut cmd, stills.picture().unwrap()).unwrap();
        stills.add(&mut cmd).unwrap();
        cmd.submit_and_wait().unwrap();
    }
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    stills.mean(&mut cmd, target.texture_ref()).unwrap();
    cmd.submit_and_wait().unwrap();
    encode(&read_texture(gpu, target.texture_ref()))
}

/// Root of the mean square difference, in steps of 255.
fn error(a: &[u8], b: &[u8]) -> f32 {
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u64::from(a.abs_diff(*b)).pow(2))
        .sum();
    // alpha is the same everywhere
    (sum as f32 / (a.len() / 4 * 3) as f32).sqrt()
}

/// The red channel in the middle row.
fn row(picture: &[u8]) -> Vec<u8> {
    let row = &picture[4 * W * (H / 2)..][..4 * W];
    row.iter().step_by(4).copied().collect()
}

#[test]
#[allow(clippy::disallowed_methods, reason = "a bound on a picture")]
fn a_standing_picture_comes_near_the_mean_of_many_samples() {
    on_each_backend(|gpu, packs| {
        let yard = fine_things();
        let eye = Vec3::ZERO;
        let truth = mean_of_many(gpu, packs, &yard, eye);
        let mut film = Film::new(gpu, packs);
        let plain = error(&film.shot(&yard, eye, over(None)), &truth);
        look("temporal_truth", &truth, W);
        for share in [1.0, 0.67, 0.5] {
            let mut film = Film::new(gpu, packs);
            let mut last = Vec::new();
            let mut after = Vec::new();
            let mut flicker = 0.0_f32;
            for k in 1..=72 {
                if ![1, 4, 8, 16, 32].contains(&k) && k < 64 {
                    film.go(&yard, eye, over(share));
                    continue;
                }
                let shot = film.shot(&yard, eye, over(share));
                if k <= 64 {
                    after.push(error(&shot, &truth));
                } else {
                    flicker = flicker.max(error(&shot, &last));
                }
                last = shot;
            }
            println!(
                "share {share}: plain {plain:.2}, after 1, 4, 8, 16, 32, 64 {after:.2?}, flicker {flicker:.2}"
            );
            assert!(after[5] < 0.4 * plain, "share {share}: {after:?}");
            assert!(flicker < 0.15 * plain, "share {share}: {flicker}");
            look(&format!("temporal_{share}"), &last, W);
        }
    });
}

#[test]
fn a_thin_thing_that_moves_leaves_no_trail() {
    on_each_backend(|gpu, packs| {
        for share in [1.0, 0.67, 0.5] {
            // a wall, and before it a pole of 1.7 pixels that goes 2.6 to the right in every frame
            let mut yard = Yard::new();
            let (grey, white) = (yard.paint(&[60], 1), yard.paint(&[250], 1));
            yard.board(grey, at(-9., -9., -4.), at(18., 0., 0.), at(0., 18., 0.))
                .board(white, at(-0.6, -9., -2.), at(0.02, 0., 0.), at(0., 18., 0.));
            for moves in ["pole", "eye"] {
                let mut film = Film::new(gpu, packs);
                let mut eye = at(0., 0., 0.);
                let mut now = Vec::new();
                for _ in 0..32 {
                    now = row(&film.shot(&yard, eye, over(share)));
                    if moves == "pole" {
                        yard.push(at(0.03, 0., 0.));
                    } else {
                        eye.x += 0.03;
                    }
                }
                let sharp = {
                    if moves == "pole" {
                        yard.push(at(-0.03, 0., 0.));
                    } else {
                        eye.x -= 0.03;
                    }
                    row(&film.shot(&yard, eye, over(None)))
                };
                let first = sharp.iter().position(|&v| v > 200).unwrap();
                let last = sharp.iter().rposition(|&v| v > 200).unwrap();
                println!("{share} {moves}: {:?}", &now[first - 16..last + 16]);
                for (x, v) in now.iter().enumerate().take(last + 40).skip(first - 40) {
                    let off = (first.saturating_sub(x)).max(x.saturating_sub(last));
                    // the edge itself is soft, and at half the size a sample is two pixels wide
                    let trail = i16::from(*v) - 60;
                    assert!(
                        off <= 3 || trail.abs() <= 3,
                        "share {share}, {moves}: {trail} at {off} pixels"
                    );
                }
                let shows = now[first - 1..=last + 1].iter().max().unwrap();
                assert!(*shows > if share < 0.6 { 80 } else { 150 }, "{shows}");
            }
        }
    });
}

#[test]
fn a_cut_shows_nothing_of_the_old_picture_and_off_is_off() {
    on_each_backend(|gpu, packs| {
        let yard = fine_things();
        let (here, there) = (Vec3::ZERO, at(0.0, 0.0, -3.5));
        for share in [1.0, 0.67] {
            let mut film = Film::new(gpu, packs);
            for _ in 0..5 {
                film.shot(&yard, here, over(share));
            }
            // a cut starts as a new renderer does
            let mut new = Film::new(gpu, packs);
            for k in 0..3 {
                let [a, b] = [&mut film, &mut new].map(|f| f.shot(&yard, there, over(share)));
                assert!(a == b, "picture {k} after the cut");
            }
            // pictures of the probe and an inspection in between
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            let around = Frame3d {
                scene: &yard.scene,
                list: &yard.list,
                view: seen_from(here, W, H),
                time: 0.0,
                options: over(share),
                palette: None,
            };
            film.r.take_probe(&mut cmd, &around, 16).expect("probe");
            cmd.submit_and_wait().unwrap();
            let inspected = Options3d {
                inspect: Some(Inspect::Depth),
                ..over(share)
            };
            let depth = film.shot(&yard, there, inspected);
            let plain = Film::new(gpu, packs).shot(
                &yard,
                there,
                Options3d {
                    temporal: None,
                    ..inspected
                },
            );
            assert!(depth == plain, "an inspection shows the frame alone");
            for _ in 0..2 {
                let [a, b] = [&mut film, &mut new].map(|f| f.shot(&yard, there, over(share)));
                assert!(a == b, "undisturbed");
            }
            // off: the picture of a renderer that never gathered, and no map is left
            let held = |f: &Film<'_>| {
                let list = f.r.memory();
                list.iter().filter(|m| m.name.contains("gathered")).count()
            };
            assert_eq!(held(&film), 4);
            let off = film.shot(&yard, there, over(None));
            assert!(off == Film::new(gpu, packs).shot(&yard, there, over(None)));
            assert_eq!(held(&film), 0);
        }
    });
}

/// `cargo test … -- --ignored --nocapture the_time`.
#[test]
#[ignore = "measures"]
#[allow(clippy::disallowed_methods, reason = "it reads the clock")]
fn the_time_at_four_k() {
    on_each_backend(|gpu, packs| {
        let yard = fine_things();
        let (w, h) = (3840, 2160);
        let target = hdr_target(gpu, w, h);
        let ways = [None, Some(1.0), Some(0.67), Some(0.5)];
        let mut films = ways.map(|_| Renderer3d::new(gpu, packs.clone()).expect("renderer"));
        let mut best = [f64::MAX; 4];
        for k in 0..50 {
            for ((r, share), best) in films.iter_mut().zip(ways).zip(&mut best) {
                let frame = Frame3d {
                    scene: &yard.scene,
                    list: &yard.list,
                    view: seen_from(at(0.002 * k as f32, 0., 0.), w, h),
                    time: f64::from(k) / 60.0,
                    options: over(share),
                    palette: None,
                };
                let start = Instant::now();
                draw_hdr(gpu, r, &frame, &target);
                *best = best.min(start.elapsed().as_secs_f64() * 1e3);
            }
        }
        println!("off, 1.0, 0.67, 0.5: {best:.2?} ms");
        for (r, share) in films.iter().zip(ways) {
            let bytes: u64 = r.memory().iter().map(|m| m.bytes).sum();
            println!("{share:?}: {} MB", bytes >> 20);
        }
    });
}
