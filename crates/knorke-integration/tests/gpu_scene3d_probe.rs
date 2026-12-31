//! The probe of the GPU 3D renderer (3D-3 C9): pictures of the scene all around one place light
//! and mirror on its surfaces. The CPU renderer has none, so the test checks the probe against
//! the scene itself, in a room of six walls with four colours each:
//! a mirror floor shows the walls as a camera below the floor sees them, a rough one blurs them
//! without edges where two pictures meet, a matte one is lit by the mean colours around it, and
//! both backends agree. Taking the pictures and drawing the frame in one command buffer gives
//! the same picture as in two, and without the option nothing changes.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`). `KNORKE_SAVE=1` writes the pictures to the target's tmp folder.
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::{on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, Texture as GpuTexture};
use knorke_math::{Srgba8, linear_to_srgb};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{
    Frame3d, Options3d, Places, Probe, RENDER3D_NOT_PREPARED, RENDER3D_PROBE_SIZE, Renderer3d,
    Surface,
};
use knorke_scene3d::light::PointLight;

use common::render3d::{draw, encode, hdr_target};

const W: usize = common::W;
const H: usize = common::H;
/// The room: x and z in -HALF..HALF, y in 0..2 * HALF. From its middle every wall fills one of
/// the probe's pictures exactly.
const HALF: f32 = 3.0;
/// Colours of the quarters of the ceiling and the walls +x, -x, +z, -z.
const WALLS: [[u32; 4]; 5] = [
    [0xf0f0f0, 0x202020, 0x808080, 0xc0c0ff],
    [0xff2020, 0x801010, 0xff8000, 0xffff40],
    [0x2040ff, 0x101060, 0x20c0ff, 0x8040c0],
    [0x20c020, 0x104010, 0xa0ff20, 0x208060],
    [0xff40c0, 0x601040, 0xffc0e0, 0xc02020],
];

struct Room {
    scene: Scene3d,
    /// Everything, and the same without the floor.
    list: DrawList,
    walls: DrawList,
    floor: i32,
    ceiling: i32,
}

/// A flat quad from `origin` along `du` and `dv`, the texture once across it.
fn quad(scene: &mut Scene3d, origin: Vec3, du: Vec3, dv: Vec3) -> knorke_types::Handle<Mesh> {
    let v = |p: Vec3, u: f32, v: f32| Vertex {
        x: p.x,
        y: p.y,
        z: p.z,
        u,
        v,
    };
    let (a, b) = (v(origin, 0.0, 0.0), v(origin + du, 1.0, 0.0));
    let (c, d) = (v(origin + du + dv, 1.0, 1.0), v(origin + dv, 0.0, 1.0));
    scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]))
}

fn room() -> Room {
    let mut scene = Scene3d::new();
    scene.lights.ambient = (Srgba8::WHITE, 1.0);
    let floor = scene
        .textures
        .add(Texture::from_rgba(1, 1, &[255; 4]).unwrap());
    let (x, y, z) = (
        Vec3::new(2.0 * HALF, 0.0, 0.0),
        Vec3::new(0.0, 2.0 * HALF, 0.0),
        Vec3::new(0.0, 0.0, 2.0 * HALF),
    );
    let corner = Vec3::new(-HALF, 0.0, -HALF);
    let mut list = DrawList::new();
    let mut walls = DrawList::new();
    let mesh = quad(&mut scene, corner, x, z);
    list.push(DrawItem::Mesh(mesh, MeshDraw::new(floor, 1.0, false)));
    let sides = [
        (corner + y, x, z),
        (corner + x, z, y),
        (corner, z, y),
        (corner + z, x, y),
        (corner, x, y),
    ];
    let mut ceiling = -1;
    for (colors, (origin, du, dv)) in WALLS.iter().zip(sides) {
        let texels: Vec<u8> = colors
            .iter()
            .flat_map(|&c| {
                let c = Srgba8::from_rgb_u32(c);
                [c.r, c.g, c.b, 255]
            })
            .collect();
        let tex = scene
            .textures
            .add(Texture::from_rgba(2, 2, &texels).unwrap());
        if ceiling < 0 {
            ceiling = tex;
        }
        let mesh = quad(&mut scene, origin, du, dv);
        for l in [&mut list, &mut walls] {
            l.push(DrawItem::Mesh(mesh, MeshDraw::new(tex, 1.0, false)));
        }
    }
    Room {
        scene,
        list,
        walls,
        floor,
        ceiling,
    }
}

/// Linear mean colour of a wall.
fn mean(colors: &[u32; 4]) -> [f32; 3] {
    let mut sum = [0.0; 3];
    for &c in colors {
        let c = Srgba8::from_rgb_u32(c).to_linear();
        for (s, v) in sum.iter_mut().zip([c.r, c.g, c.b]) {
            *s += v * 0.25;
        }
    }
    sum
}

/// The eye of the pictures: above the floor, looking down into a corner.
fn camera() -> Camera {
    Camera {
        position: Vec3::new(1.0, 1.5, 1.5),
        yaw: 0.6,
        pitch: -0.5,
        ..Camera::default()
    }
}

/// The pixels of `view` that show the floor, a little away from its edges.
fn floor_pixels(view: &View) -> Vec<usize> {
    let inside = |v: f32| v.abs() < HALF - 0.1;
    (0..W * H)
        .filter(|k| {
            let ray = view.ray(k % W, k / W);
            let t = -view.eye.y / ray.y;
            ray.y < 0.0 && inside(view.eye.x + ray.x * t) && inside(view.eye.z + ray.z * t)
        })
        .collect()
}

fn frame<'a>(
    room: &'a Room,
    list: &'a DrawList,
    cam: &Camera,
    probe: Option<Probe>,
) -> Frame3d<'a> {
    Frame3d {
        scene: &room.scene,
        list,
        view: View::new(cam, W, H, 0.0),
        time: 0.0,
        options: Options3d {
            lighting: true,
            probe,
            ..Options3d::default()
        },
        palette: None,
    }
}

/// The probe's pictures of the whole room from its middle, in a command buffer of their own.
fn take<'d>(gpu: Gpu<'d>, r: &mut Renderer3d<'d>, room: &Room, size: u32) {
    let middle = Camera {
        position: Vec3::new(0.0, HALF, 0.0),
        ..Camera::default()
    };
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    r.take_probe(&mut cmd, &frame(room, &room.list, &middle, None), size)
        .expect("probe");
    cmd.submit_and_wait().unwrap();
}

fn save(name: &str, rgba: &[u8]) {
    if std::env::var_os("KNORKE_SAVE").is_some() {
        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        common::save_png(&dir.join(format!("r3d_probe_{name}.png")), W, H, rgba, 4);
    }
}

/// Sum of the colour channels of pixel `k`.
fn sum(rgba: &[u8], k: usize) -> i32 {
    rgba[4 * k..4 * k + 3].iter().map(|&c| i32::from(c)).sum()
}

#[test]
fn a_probe_lights_and_mirrors_the_room() {
    let walls = Probe {
        room: Some((
            Vec3::new(-HALF, 0.0, -HALF),
            Vec3::new(HALF, 2.0 * HALF, HALF),
        )),
        strength: 1.0,
    };
    let runs = on_each_backend(|gpu, packs| {
        let mut room = room();
        let cam = camera();
        let target: GpuTexture<'_> = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let floor = floor_pixels(&View::new(&cam, W, H, 0.0));
        assert!(floor.len() > W * H / 4, "the floor fills the lower picture");

        // without pictures the option changes nothing
        let plain = draw(gpu, &mut r, &frame(&room, &room.list, &cam, None), &target);
        let early = draw(
            gpu,
            &mut r,
            &frame(&room, &room.list, &cam, Some(walls)),
            &target,
        );
        assert_eq!(early, plain, "no pictures taken yet");

        // a matte white floor takes the light of the ceiling above and of the four walls around
        take(gpu, &mut r, &room, 64);
        let matte = draw(
            gpu,
            &mut r,
            &frame(&room, &room.list, &cam, Some(walls)),
            &target,
        );
        save("matte", &matte);
        let want = |ceiling: [f32; 3]| -> [i32; 3] {
            std::array::from_fn(|c| {
                let around: f32 = WALLS[1..].iter().map(|w| mean(w)[c]).sum();
                let l = 0.554 * ceiling[c] + 0.1115 * around;
                (linear_to_srgb(l) * 255.0).round() as i32
            })
        };
        let lit = |picture: &[u8], want: [i32; 3]| {
            for &k in &floor {
                for (c, w) in want.iter().enumerate() {
                    let got = i32::from(picture[4 * k + c]);
                    assert!((got - w).abs() <= 3, "pixel {k}: {got} for {w}");
                }
            }
        };
        lit(&matte, want(mean(&WALLS[0])));
        assert_eq!(
            draw(gpu, &mut r, &frame(&room, &room.list, &cam, None), &target),
            plain,
            "off again: the picture without a probe, bit for bit"
        );
        // taken again, the new pictures replace the old: a red ceiling
        let red = [0xff0000; 4];
        let texels: Vec<u8> = (0..4).flat_map(|_| [255, 0, 0, 255]).collect();
        let old = room.scene.textures.get(room.ceiling).unwrap().clone();
        assert!(
            room.scene
                .textures
                .replace(room.ceiling, Texture::from_rgba(2, 2, &texels).unwrap())
        );
        take(gpu, &mut r, &room, 64);
        let under_red = draw(
            gpu,
            &mut r,
            &frame(&room, &room.list, &cam, Some(walls)),
            &target,
        );
        lit(&under_red, want(mean(&red)));
        assert!(room.scene.textures.replace(room.ceiling, old));

        // a mirror floor shows the room as a camera below the floor sees it, upside down
        let surface = |roughness| {
            Some(Surface {
                roughness,
                metallic: 1.0,
                ..Surface::default()
            })
        };
        assert!(room.scene.textures.set_surface(room.floor, surface(0.0)));
        take(gpu, &mut r, &room, 256);
        let mirror = draw(
            gpu,
            &mut r,
            &frame(&room, &room.list, &cam, Some(walls)),
            &target,
        );
        save("mirror", &mirror);
        let below = Camera {
            position: Vec3::new(cam.position.x, -cam.position.y, cam.position.z),
            pitch: -cam.pitch,
            ..cam
        };
        let direct = draw(
            gpu,
            &mut r,
            &frame(&room, &room.walls, &below, None),
            &target,
        );
        save("direct", &direct);
        let apart = |flip: bool| -> i64 {
            let all: i64 = floor
                .iter()
                .map(|&k| {
                    let (x, y) = (k % W, k / W);
                    let x = if flip { W - 1 - x } else { x };
                    let other = (H - 1 - y) * W + x;
                    (0..3)
                        .map(|c| {
                            (i64::from(mirror[4 * k + c]) - i64::from(direct[4 * other + c])).abs()
                        })
                        .sum::<i64>()
                })
                .sum();
            all / floor.len() as i64
        };
        let (right, wrong) = (apart(false), apart(true));
        assert!(
            right <= 12,
            "the mirror image is the room: {right} per pixel"
        );
        assert!(
            wrong > 6 * right.max(4),
            "and not the room turned round: {wrong}"
        );

        // a rough floor blurs the room, and no edge shows where two pictures meet
        assert!(room.scene.textures.set_surface(room.floor, surface(1.0)));
        let rough = draw(
            gpu,
            &mut r,
            &frame(&room, &room.list, &cam, Some(walls)),
            &target,
        );
        save("rough", &rough);
        let spread = |picture: &[u8]| {
            let sums = floor.iter().map(|&k| sum(picture, k));
            sums.clone().max().unwrap() - sums.min().unwrap()
        };
        assert!(
            3 * spread(&rough) < spread(&mirror),
            "{} of {}",
            spread(&rough),
            spread(&mirror)
        );
        let step = floor
            .windows(2)
            .filter(|w| w[1] == w[0] + 1 && w[1] % W != 0)
            .map(|w| (sum(&rough, w[1]) - sum(&rough, w[0])).abs())
            .max()
            .unwrap();
        assert!(step <= 9, "the blur has no edges: a step of {step}");

        // the pictures and the frame in one command buffer: the same picture
        assert!(room.scene.textures.set_surface(room.floor, surface(0.3)));
        let shot = frame(&room, &room.list, &cam, Some(walls));
        let apart = {
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            take(gpu, &mut r, &room, 64);
            draw(gpu, &mut r, &shot, &target)
        };
        let together = {
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let middle = Camera {
                position: Vec3::new(0.0, HALF, 0.0),
                ..Camera::default()
            };
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.take_probe(&mut cmd, &frame(&room, &room.list, &middle, None), 64)
                .expect("probe");
            // the pictures took the place of a prepared frame
            let e = r.record(&mut cmd, target.texture_ref()).unwrap_err();
            assert_eq!(e.code, RENDER3D_NOT_PREPARED);
            r.prepare(&shot, target.texture_ref()).expect("prepare");
            r.record(&mut cmd, target.texture_ref()).expect("record");
            cmd.submit_and_wait().unwrap();
            encode(&read_texture(gpu, target.texture_ref()))
        };
        save("glossy", &together);
        assert_eq!(together, apart, "one command buffer or two");

        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        let e = r.take_probe(&mut cmd, &shot, 100).unwrap_err();
        assert_eq!(e.code, RENDER3D_PROBE_SIZE);
        drop(cmd);
        (matte, mirror, rough, together)
    });
    if let [vulkan, d3d12] = &runs[..] {
        let pairs = [
            (&vulkan.0, &d3d12.0),
            (&vulkan.1, &d3d12.1),
            (&vulkan.2, &d3d12.2),
            (&vulkan.3, &d3d12.3),
        ];
        for (k, (a, b)) in pairs.into_iter().enumerate() {
            let report = compare_rgba8(a, b, W as u32, H as u32, &[], &ParityBudget::LIT3D);
            let report = report.expect("same size");
            assert!(
                report.within(&ParityBudget::LIT3D),
                "picture {k}: Vulkan and D3D12 differ: {report:?}"
            );
        }
    }
}

/// Takes the next of the places.
fn step<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    frame: &Frame3d<'_>,
    places: &Places,
) -> Result<bool, knorke_types::Diagnostic> {
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    let done = r.take_light(&mut cmd, frame, places, 1);
    cmd.submit_and_wait().unwrap();
    done
}

/// Two places, near the red wall and near the blue one: a floor between them goes from the one's light to the other's.
#[test]
fn light_is_taken_at_places() {
    on_each_backend(|gpu, packs| {
        let room = room();
        let cam = Camera {
            position: Vec3::new(0.0, 3.0, 2.9),
            pitch: -0.7,
            ..Camera::default()
        };
        let target: GpuTexture<'_> = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let probe = Probe {
            room: None,
            strength: 1.0,
        };
        let places = Places {
            lo: Vec3::new(-2.5, 1.0, 0.0),
            hi: Vec3::new(2.5, 1.0, 0.0),
            count: [2, 1, 1],
        };
        let at = |time| Frame3d {
            time,
            ..frame(&room, &room.list, &cam, Some(probe))
        };
        let early = step(gpu, &mut r, &at(0.0), &places).expect_err("before the probe");
        assert_eq!(early.code, RENDER3D_PROBE_SIZE);
        take(gpu, &mut r, &room, 32);
        let many = Places {
            count: [5, 1, 1],
            ..places
        };
        let full = step(gpu, &mut r, &at(0.0), &many).expect_err("32 texels have room for four");
        assert_eq!(full.code, RENDER3D_PROBE_SIZE);
        let one = draw(gpu, &mut r, &at(9.0), &target);
        assert_eq!(step(gpu, &mut r, &at(0.0), &places), Ok(false));
        assert!(draw(gpu, &mut r, &at(9.0), &target) == one, "half of them");
        assert_eq!(step(gpu, &mut r, &at(0.0), &places), Ok(false));
        assert!(draw(gpu, &mut r, &at(0.0), &target) == one, "fades in");
        // three times more for the light that goes on from there
        for k in 1..=6 {
            assert_eq!(step(gpu, &mut r, &at(1.0), &places), Ok(k == 6));
        }
        let lit = draw(gpu, &mut r, &at(9.0), &target);
        save("places", &lit);
        // red less blue of the floor by where it lies
        let view = View::new(&cam, W, H, 0.0);
        let hue = |picture: &[u8], from: f32, to: f32| {
            let (mut sum, mut n) = (0, 0);
            for k in floor_pixels(&view) {
                let ray = view.ray(k % W, k / W);
                let x = view.eye.x - ray.x * view.eye.y / ray.y;
                if x > from && x < to {
                    sum += i32::from(picture[4 * k]) - i32::from(picture[4 * k + 2]);
                    n += 1;
                }
            }
            assert!(n > 50, "{n} pixels");
            sum / n
        };
        let [left, middle, right] =
            [(-2.9, -2.0), (-0.4, 0.4), (2.0, 2.9)].map(|(a, b)| hue(&lit, a, b));
        assert!(
            right > middle + 8 && middle > left + 8,
            "red on the right, blue on the left: {left} {middle} {right}"
        );
        let even = hue(&one, 1.0, 2.9) - hue(&one, -2.9, -1.0);
        assert!(
            even.abs() < 3,
            "the one place is the same everywhere: {even}"
        );
        assert_eq!(
            step(gpu, &mut r, &at(0.0), &places),
            Ok(true),
            "nothing left to do"
        );
        take(gpu, &mut r, &room, 32);
        assert!(
            draw(gpu, &mut r, &at(9.0), &target) == one,
            "new pictures start over"
        );
    });
}

/// Two closed rooms side by side, a lamp in the left one and a place in each: the wall between them keeps the light in,
/// up to its foot on both sides.
#[test]
fn a_wall_hides_the_light_of_the_next_room() {
    on_each_backend(|gpu, packs| {
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::BLACK, 0.0);
        scene.lights.create(PointLight {
            pos: Vec3::new(-1.5, 1.8, 0.0),
            radius: 6.0,
            strength: 0.3,
            shadows: true,
            ..PointLight::default()
        });
        let white = scene
            .textures
            .add(Texture::from_rgba(1, 1, &[200, 200, 200, 255]).unwrap());
        let (x, y, z) = (
            Vec3::new(6.0, 0.0, 0.0),
            Vec3::new(0.0, 3.0, 0.0),
            Vec3::new(0.0, 0.0, 6.0),
        );
        let corner = Vec3::new(-3.0, 0.0, -3.0);
        let mut list = DrawList::new();
        for (origin, du, dv) in [
            (corner, x, z),
            (corner + y, x, z),
            (corner, z, y),
            (corner + x * 0.5, z, y),
            (corner + x, z, y),
            (corner, x, y),
            (corner + z, x, y),
        ] {
            let mesh = quad(&mut scene, origin, du, dv);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
        }
        let places = Places {
            lo: Vec3::new(-1.5, 1.2, 0.0),
            hi: Vec3::new(1.5, 1.2, 0.0),
            count: [2, 1, 1],
        };
        let target: GpuTexture<'_> = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // a floor seen from above in either room, by the light of the places alone and with the lamp
        let mut floor = |side: f32| {
            let cam = Camera {
                position: Vec3::new(1.5 * side, 2.9, 0.0),
                pitch: -1.57,
                fov_y: 80.0,
                ..Camera::default()
            };
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time: 9.0,
                options: Options3d {
                    lighting: true,
                    probe: Some(Probe {
                        room: None,
                        strength: 1.0,
                    }),
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.take_probe(&mut cmd, &frame, 32).expect("probe");
            let start = Frame3d { time: 0.0, ..frame };
            assert_eq!(r.take_light(&mut cmd, &start, &places, 8), Ok(true));
            cmd.submit_and_wait().unwrap();
            let with = draw(gpu, &mut r, &frame, &target);
            let without = Frame3d {
                options: Options3d {
                    probe: None,
                    ..frame.options
                },
                ..frame
            };
            let lamp = draw(gpu, &mut r, &without, &target);
            save(if side < 0.0 { "lit_room" } else { "dark_room" }, &with);
            // the light around in linear steps of 1 / 255 by the distance from the wall
            let linear = |c: u8| Srgba8::new(c, c, c, 255).to_linear().r * 255.0;
            move |from: f32, to: f32| {
                let (mut sum, mut n) = (0.0, 0);
                for k in 0..W * H {
                    let ray = frame.view.ray(k % W, k / W);
                    if ray.y >= 0.0 {
                        continue;
                    }
                    let at = frame.view.eye - ray * (frame.view.eye.y / ray.y);
                    if at.x * side > from && at.x * side < to && at.z.abs() < 0.8 {
                        sum += linear(with[4 * k]) - linear(lamp[4 * k]);
                        n += 1;
                    }
                }
                assert!(n > 50, "{n} pixels");
                sum / n as f32
            }
        };
        let lit = floor(-1.0);
        let dark = floor(1.0);
        let (near, middle) = (lit(0.05, 0.3), lit(1.3, 1.7));
        let (beyond, away) = (dark(0.05, 0.3), dark(0.5, 1.7));
        println!("lit {near:.2} {middle:.2}, dark {beyond:.2} {away:.2}");
        assert!(middle > 5.0, "the lamp's light comes back from the walls");
        assert!(
            near > 0.8 * middle,
            "up to the foot of the wall: {near} of {middle}"
        );
        assert!(
            beyond < 0.1 * middle && away < 0.02 * middle,
            "none beyond it: {beyond} {away} of {middle}"
        );
    });
}

/// A closed room of walls that show only their inner side, as most levels are built, with a lamp outside and places in
/// the room, beside it and below its floor: it stays dark in the room, up to the foot of its walls.
#[test]
fn walls_seen_from_behind_keep_the_light_out() {
    on_each_backend(|gpu, packs| {
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::BLACK, 0.0);
        scene.lights.create(PointLight {
            pos: Vec3::new(5.0, 1.0, 0.0),
            radius: 20.0,
            strength: 0.3,
            shadows: true,
            ..PointLight::default()
        });
        let white = scene
            .textures
            .add(Texture::from_rgba(1, 1, &[200, 200, 200, 255]).unwrap());
        let (x, y, z) = (
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(0.0, 3.0, 0.0),
            Vec3::new(0.0, 0.0, 6.0),
        );
        let corner = Vec3::new(-2.0, 0.0, -3.0);
        let mut list = DrawList::new();
        for (origin, du, dv) in [
            (corner, x, z),
            (corner + y, z, x),
            (corner, z, y),
            (corner + x, y, z),
            (corner, y, x),
            (corner + z, x, y),
            // the ground outside, below the room
            (Vec3::new(-10.0, -3.0, -10.0), x * 5.0, z * 3.0),
        ] {
            let mesh = quad(&mut scene, origin, du, dv);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, true)));
        }
        let places = Places {
            lo: Vec3::new(-1.0, -1.5, 0.0),
            hi: Vec3::new(3.0, 1.5, 0.0),
            count: [2, 2, 1],
        };
        let target: GpuTexture<'_> = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut around = |name: &str, position: Vec3, yaw: f32, pitch: f32| {
            let cam = Camera {
                position,
                yaw,
                pitch,
                fov_y: 80.0,
                ..Camera::default()
            };
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time: 9.0,
                options: Options3d {
                    lighting: true,
                    probe: Some(Probe {
                        room: None,
                        strength: 1.0,
                    }),
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            // from in the room, so that the one place's light does not come from outside either
            let inside = Frame3d {
                view: View::new(
                    &Camera {
                        position: Vec3::new(0.0, 1.5, 0.0),
                        ..cam
                    },
                    W,
                    H,
                    0.0,
                ),
                time: 0.0,
                ..frame
            };
            r.take_probe(&mut cmd, &inside, 32).expect("probe");
            assert_eq!(r.take_light(&mut cmd, &inside, &places, 16), Ok(true));
            cmd.submit_and_wait().unwrap();
            let picture = draw(gpu, &mut r, &frame, &target);
            let without = Frame3d {
                options: Options3d {
                    probe: None,
                    ..frame.options
                },
                ..frame
            };
            let lamp = draw(gpu, &mut r, &without, &target);
            // the light around in linear steps of 1 / 255
            let linear = |c: u8| Srgba8::new(c, c, c, 255).to_linear().r * 255.0;
            let both = picture.chunks(4).zip(lamp.chunks(4));
            let light: Vec<f32> = both.map(|(p, l)| linear(p[0]) - linear(l[0])).collect();
            save(name, &picture);
            light
        };
        let mean = |light: &[f32]| light.iter().sum::<f32>() / light.len() as f32;
        let outside = mean(&around(
            "beside_the_room",
            Vec3::new(5.0, 1.0, 0.0),
            0.0,
            -1.57,
        ));
        println!("outside {outside:.2}");
        assert!(outside > 2.0, "the walls light the ground: {outside}");
        for k in 0..4 {
            let name = format!("closed_room_{k}");
            let light = around(
                &name,
                Vec3::new(0.0, 1.8, 0.0),
                k as f32 * std::f32::consts::FRAC_PI_2,
                -0.6,
            );
            let seen = light.iter().filter(|&&l| l > 0.05 * outside).count();
            let share = seen as f32 / light.len() as f32;
            println!("{name}: {:.4}, seen in {share:.4}", mean(&light));
            assert!(mean(&light) < 0.01 * outside, "{name}: {}", mean(&light));
            assert!(share < 0.03, "{name}: light in {share} of the picture");
        }
    });
}
