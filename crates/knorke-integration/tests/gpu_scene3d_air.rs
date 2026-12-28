//! The sky of the GPU 3D renderer and what hangs in it: the air by the height of the sun, a picture as sky, clouds
//! and banks of fog.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`). With `KNORKE_LOOK` set it writes pictures to look at into `target/look`.
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::half_to_f32;
use knorke_gpu::test_support::{on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu};
use knorke_math::{Srgba8, Vec2, det};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{
    Air, AirTables, Clouds, Environment, Frame3d, Mist, Options3d, Probe, Renderer3d, Sea, Sky,
    SkyPicture,
};
use knorke_scene3d::air::bright;
use knorke_scene3d::light::{PointLight, Sun};
use knorke_scene3d::sea::{Moment, Swell};
use knorke_scene3d::{FogBank, read_hdr};

use common::render3d::{draw_hdr, encode, hdr_target};

const W: usize = 320;
const H: usize = 200;

/// A scene, its list and the eye.
struct World {
    scene: Scene3d,
    list: DrawList,
    eye: Vec3,
    yaw: f32,
    pitch: f32,
    time: f64,
}

/// The unit vector to a sun so many degrees up, straight ahead of a camera without yaw.
fn sun_at(degrees: f32) -> Vec3 {
    let (s, c) = det::sin_cos(degrees.to_radians());
    Vec3::new(0.0, s, -c)
}

impl World {
    /// Boards of a colour, each a corner and two sides.
    fn new(boards: &[([Vec3; 3], Srgba8)]) -> Self {
        let mut world = Self {
            scene: Scene3d::new(),
            list: DrawList::new(),
            eye: Vec3::new(0.0, 2.0, 0.0),
            yaw: 0.0,
            pitch: 0.0,
            time: 0.0,
        };
        for &([o, du, dv], c) in boards {
            let texture = Texture::from_rgba(1, 1, &[c.r, c.g, c.b, 255]).unwrap();
            let texture = world.scene.textures.add(texture);
            let [a, b, c, d] = [o, o + du, o + du + dv, o + dv].map(|p| Vertex {
                x: p.x,
                y: p.y,
                z: p.z,
                u: 0.0,
                v: 0.0,
            });
            let mesh = world.scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
            let draw = MeshDraw::new(texture, 1.0, false);
            world.list.push(DrawItem::Mesh(mesh, draw));
        }
        world
    }

    /// Grass to the horizon with grey towers on it, farther and farther off.
    fn towers() -> Self {
        let v = Vec3::new;
        let wide = 60_000.0;
        let ground = [
            v(-wide, 0.0, -wide),
            v(2.0 * wide, 0.0, 0.0),
            v(0.0, 0.0, 2.0 * wide),
        ];
        let mut boards = vec![(ground, Srgba8::rgb(96, 110, 70))];
        for k in 0..12 {
            let far = 60.0 * det::powi(1.75, k);
            let (half, high) = (0.05 * far, 0.02 * far + 25.0 + 0.09 * far);
            let x = far * [0.1, -0.35, 0.5, -0.6][k as usize % 4];
            let o = v(x - half, 0.0, -far);
            let grey = Srgba8::rgb(150, 140, 130);
            boards.push(([o, v(2.0 * half, 0.0, 0.0), v(0.0, high, 0.0)], grey));
            let side = [
                o + v(2.0 * half, 0.0, 0.0),
                v(0.0, 0.0, -2.0 * half),
                v(0.0, high, 0.0),
            ];
            boards.push((side, grey));
        }
        Self::new(&boards)
    }

    /// Lights it by a sun at `to_sun` as the air has it.
    fn under(&mut self, to_sun: Vec3) -> Environment {
        let light = AirTables::new(&Air::default()).light(self.eye.y, to_sun);
        let (color, strength) = bright(light.sun);
        self.scene.lights.sun = Some(Sun {
            dir: -to_sun,
            color,
            strength,
            shadows: false,
            ..Default::default()
        });
        Environment::under(&light)
    }

    fn view(&self, w: usize, h: usize) -> View {
        let camera = Camera {
            position: self.eye,
            yaw: self.yaw,
            pitch: self.pitch,
            ..Camera::default()
        };
        View::new(&camera, w, h, 0.0)
    }

    /// The linear picture, RGBA16F.
    fn shot<'d>(
        &self,
        gpu: Gpu<'d>,
        r: &mut Renderer3d<'d>,
        (w, h): (usize, usize),
        options: Options3d,
    ) -> Vec<u8> {
        let target = hdr_target(gpu, w, h);
        let frame = Frame3d {
            scene: &self.scene,
            list: &self.list,
            view: self.view(w, h),
            time: self.time,
            options: Options3d {
                lighting: true,
                ..options
            },
            palette: None,
        };
        draw_hdr(gpu, r, &frame, &target);
        read_texture(gpu, target.texture_ref())
    }

    /// Writes `target/look/<name>.png`, if somebody wants to look.
    fn look<'d>(&self, gpu: Gpu<'d>, r: &mut Renderer3d<'d>, name: &str, options: Options3d) {
        if std::env::var_os("KNORKE_LOOK").is_none() {
            return;
        }
        let size = (1280, 720);
        let picture = encode(&self.shot(gpu, r, size, options));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/look");
        std::fs::create_dir_all(&dir).unwrap();
        common::save_png(
            &dir.join(format!("{name}.png")),
            size.0,
            size.1,
            &picture,
            1,
        );
    }
}

/// Linear colour of pixel (x, y) of a `W` x `H` picture.
fn at(picture: &[u8], x: usize, y: usize) -> [f32; 3] {
    let px = &picture[8 * (y * W + x)..][..6];
    [0, 2, 4].map(|i| half_to_f32(u16::from_le_bytes([px[i], px[i + 1]])))
}

fn sky(air: Air) -> Options3d {
    Options3d {
        sky: Some(Sky {
            clouds: 0.0,
            sun: 0.0,
            air: Some(air),
            ..Sky::default()
        }),
        ..Options3d::default()
    }
}

#[test]
fn the_sky_has_the_colours_of_the_air() {
    on_each_backend(|gpu, packs| {
        // a renderer knows a mesh by its handle: each world its own
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut world = World::new(&[]);
        let plain = Options3d {
            background: Srgba8::rgb(20, 40, 90),
            ..Options3d::default()
        };
        let before = world.shot(gpu, &mut r, (W, H), plain);
        for (degrees, pitch) in [(50.0, 0.5), (8.0, 0.2), (0.5, 0.1), (-4.0, 0.2)] {
            let to_sun = sun_at(degrees);
            let air = Air {
                to_sun: Some(to_sun),
                haze: 2.0,
                ..Air::default()
            };
            world.pitch = pitch;
            let picture = world.shot(gpu, &mut r, (W, H), sky(air));
            let (tables, view) = (AirTables::new(&air), world.view(W, H));
            for (x, y) in [(20, 10), (160, 40), (300, 70), (100, 100), (250, 185)] {
                let n = view.ray(x, y);
                // the table's height counts in steps
                let (gpu, cpu) = (at(&picture, x, y), tables.toward(0.0, n, to_sun));
                for c in 0..3 {
                    let off = (gpu[c] - cpu[c]).abs();
                    assert!(
                        off < 0.03 * cpu[c] + 1e-3,
                        "sun {degrees}, {n:?}: {gpu:?} on the GPU, {cpu:?} on the CPU"
                    );
                }
            }
        }
        assert!(
            world.shot(gpu, &mut r, (W, H), plain) == before,
            "off is off"
        );
    });
}

#[test]
fn far_things_take_the_colour_of_the_air_and_stars_show_only_at_night() {
    on_each_backend(|gpu, packs| {
        let v = Vec3::new;
        let black = |x: f32, far: f32| {
            let s = 0.4 * far;
            let o = v(x * far, -0.5 * s, -far);
            ([o, v(s, 0.0, 0.0), v(0.0, s, 0.0)], Srgba8::BLACK)
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // black boards 30 metres and 20 kilometres off
        let mut world = World::new(&[black(-0.5, 30.0), black(0.1, 20_000.0)]);
        world.eye = Vec3::default();
        let day = Air {
            to_sun: Some(sun_at(50.0)),
            ..Air::default()
        };
        let lit = world.shot(gpu, &mut r, (W, H), sky(day));
        let (near, far) = (at(&lit, 110, 100), at(&lit, 212, 100));
        assert_eq!(near, [0.0; 3], "near by the air is clear");
        assert!(
            far[2] > 0.05 && far[2] > 1.3 * far[0],
            "far off it is blue: {far:?}"
        );

        // the background shows through the air of the night and drowns by day
        let red = |air: Air| Options3d {
            background: Srgba8::rgb(200, 0, 0),
            ..sky(air)
        };
        let night = Air {
            to_sun: Some(sun_at(-30.0)),
            ..Air::default()
        };
        world.pitch = 0.6;
        let red_of = |p: &[u8]| at(p, W / 2, 20)[0];
        let (dark, clear) = (
            world.shot(gpu, &mut r, (W, H), red(night)),
            world.shot(gpu, &mut r, (W, H), sky(day)),
        );
        assert!(red_of(&dark) > 0.4, "{}", red_of(&dark));
        let bright = world.shot(gpu, &mut r, (W, H), red(day));
        assert!((red_of(&bright) - red_of(&clear)).abs() < 0.03);

        // no edge where the air begins to show, not even on black ground towards a low sun
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let floor = [
            v(-900.0, 0.0, -900.0),
            v(1800.0, 0.0, 0.0),
            v(0.0, 0.0, 900.0),
        ];
        let mut floor = World::new(&[(floor, Srgba8::BLACK)]);
        floor.eye.y = 6.0;
        floor.pitch = -0.1;
        let low = Air {
            to_sun: Some(sun_at(5.0)),
            ..Air::default()
        };
        let ground = floor.shot(gpu, &mut r, (W, H), sky(low));
        let row = |far: f32| {
            let off = |y: usize| (floor.view(W, H).ray(W / 2, y).y + 6.0 / far).abs();
            (0..H).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap()
        };
        let (far, near) = (row(100.0), row(20.0));
        assert!(at(&ground, W / 2, far)[0] > 2e-3);
        for y in far..near {
            let (a, b) = (at(&ground, W / 2, y)[0], at(&ground, W / 2, y + 1)[0]);
            assert!(a - b < 1e-3, "row {y}: {a} above {b}");
        }

        // pictures to look at
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut land = World::towers();
        for (name, degrees, yaw, haze) in [
            ("air_noon", 50.0, 0.0, 1.0),
            ("air_low", 12.0, 0.0, 1.0),
            ("air_dusk", 1.0, 0.0, 1.0),
            ("air_dusk_away", 1.0, std::f32::consts::PI, 1.0),
            ("air_after", -4.0, 0.0, 1.0),
            ("air_haze", 35.0, 0.0, 10.0),
        ] {
            land.yaw = yaw;
            land.eye.y = 30.0;
            let environment = Some(land.under(sun_at(degrees)));
            let air = Air {
                to_sun: Some(sun_at(degrees)),
                haze,
                ..Air::default()
            };
            let mut options = Options3d {
                environment,
                ..sky(air)
            };
            options.sky.as_mut().unwrap().sun = 1.0;
            land.look(gpu, &mut r, name, options);
        }
        let mut coast = World::new(&[]);
        coast.eye.y = 6.0;
        for (name, degrees) in [("air_sea_noon", 40.0), ("air_sea_dusk", 3.0)] {
            coast.under(sun_at(degrees));
            let mut options = sky(Air::default());
            options.sky.as_mut().unwrap().sun = 1.0;
            options.sea = Some(Sea::default());
            coast.look(gpu, &mut r, name, options);
        }
    });
}

#[test]
fn a_picture_is_the_sky_and_lights_the_scene() {
    on_each_backend(|gpu, packs| {
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // a white board before the lower half of the picture
        let v = Vec3::new;
        let board = [v(-9.0, -9.0, -3.0), v(18.0, 0.0, 0.0), v(0.0, 9.0, 0.0)];
        let mut world = World::new(&[(board, Srgba8::WHITE)]);
        world.eye = Vec3::default();
        world.pitch = 0.0;
        world.scene.lights.ambient = (Srgba8::WHITE, 0.0);
        // west green, north red, east white, south blue; its middle is the north
        let sides = [[0, 0, 200], [0, 200, 0], [200, 0, 0], [200, 200, 200]];
        let texels: Vec<u8> = (0..64 * 32)
            .flat_map(|k| {
                let [r, g, b] = sides[(k % 64 + 8) / 16 % 4];
                [r, g, b, 255]
            })
            .collect();
        let photo = Texture::from_rgba(64, 32, &texels).unwrap().smoothed();
        let photo = world.scene.textures.add(photo);
        let with = |texture, turn, brightness| Options3d {
            sky: Some(Sky {
                clouds: 0.0,
                sun: 0.0,
                picture: Some(SkyPicture {
                    texture,
                    turn,
                    brightness,
                }),
                ..Sky::default()
            }),
            ..Options3d::default()
        };
        let mut above = |world: &World, options| {
            let picture = world.shot(gpu, &mut r, (W, H), options);
            (at(&picture, W / 2, H / 4), at(&picture, W / 2, 3 * H / 4))
        };
        let full = knorke_math::srgb_to_linear(200.0 / 255.0);
        let near = |c: [f32; 3], want: [f32; 3]| (0..3).all(|i| (c[i] - want[i]).abs() < 0.01);
        let without = above(&world, Options3d::default());
        let (north, down) = above(&world, with(photo, 0.0, 1.0));
        assert!(near(north, [full, 0.0, 0.0]), "{north:?}");
        assert_eq!(down, [0.0; 3], "the board hides it and has no light");
        // turned to the east its middle leaves the north to what is left of it
        let quarter = std::f32::consts::FRAC_PI_2;
        let (turned, _) = above(&world, with(photo, quarter, 0.5));
        assert!(near(turned, [0.0, 0.5 * full, 0.0]), "{turned:?}");
        let gone = above(&world, with(99, 0.0, 1.0)).0;
        assert_eq!(gone, [0.0; 3], "no such texture, no picture");
        assert!(above(&world, Options3d::default()) == without, "off is off");

        // a photo with its light: four times as bright as white
        let light = [
            b"#?RADIANCE\n\n-Y 1 +X 2\n".as_slice(),
            &[128, 64, 0, 131].repeat(2),
        ]
        .concat();
        let light = world.scene.textures.add(read_hdr(&light).unwrap());
        let bright = above(&world, with(light, 0.0, 1.0)).0;
        assert!(
            (bright[0] - 4.0).abs() < 0.05 && (bright[1] - 2.0).abs() < 0.05,
            "{bright:?}"
        );
        // and one with a sun brighter than the picture can hold
        let sun = [
            b"#?RADIANCE\n\n-Y 1 +X 2\n".as_slice(),
            &[128, 64, 0, 160].repeat(2),
        ]
        .concat();
        let sun = world.scene.textures.add(read_hdr(&sun).unwrap());
        let bright = above(&world, with(sun, 0.0, 1.0)).0;
        assert!(bright[0] > 1e4 && bright[0].is_finite(), "{bright:?}");

        // the board faces south: with the sky in the probe its light is the blue of that side
        let mut lit = with(photo, 0.0, 1.0);
        lit.lighting = true;
        let frame = Frame3d {
            scene: &world.scene,
            list: &world.list,
            view: world.view(W, H),
            time: 0.0,
            options: lit,
            palette: None,
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        r.take_probe(&mut cmd, &frame, 64).expect("probe");
        cmd.submit_and_wait().unwrap();
        lit.probe = Some(Probe {
            room: None,
            strength: 1.0,
        });
        let picture = world.shot(gpu, &mut r, (W, H), lit);
        let board = at(&picture, W / 2, 3 * H / 4);
        assert!(board[2] > 0.25 && board[2] > 3.0 * board[0], "{board:?}");

        // a painted sky to look at
        let (w, h) = (1024, 512);
        let painted: Vec<u8> = (0..w * h)
            .flat_map(|k| {
                let (x, y) = ((k % w) as f32 / w as f32, (k / w) as f32 / h as f32);
                let hill = 0.5 - 0.03 * det::sin(40.0 * x) * det::sin(9.0 * x);
                let t = (y / 0.5).clamp(0.0, 1.0);
                let (r, g, b) = if y > hill {
                    (60.0, 80.0, 50.0)
                } else {
                    (70.0 + 170.0 * t, 110.0 + 110.0 * t, 200.0 + 20.0 * t)
                };
                [r as u8, g as u8, b as u8, 255]
            })
            .collect();
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut land = World::new(&[]);
        let painted = Texture::from_rgba(w, h, &painted).unwrap().smoothed();
        let painted = land.scene.textures.add(painted);
        land.look(gpu, &mut r, "picture", with(painted, 0.3, 1.0));
    });
}

#[test]
fn clouds_have_a_body() {
    on_each_backend(|gpu, packs| {
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        // a board across the lower half, nearer than any cloud
        let v = Vec3::new;
        let board = [
            v(-900.0, -900.0, -300.0),
            v(1800.0, 0.0, 0.0),
            v(0.0, 900.0, 0.0),
        ];
        let mut world = World::new(&[(board, Srgba8::rgb(90, 60, 40))]);
        world.eye = v(0.0, 2.0, 0.0);
        let environment = world.under(sun_at(50.0));
        let with = |cover, air| Options3d {
            sky: Some(Sky {
                clouds: 0.0,
                sun: 0.0,
                drift: Vec2::new(20.0, 0.0),
                air,
                thick: Some(Clouds {
                    cover,
                    ..Clouds::default()
                }),
                ..Sky::default()
            }),
            environment: Some(environment),
            background: Srgba8::rgb(20, 40, 90),
            lighting: true,
            ..Options3d::default()
        };
        let air = Some(Air::default());
        let without = |air| {
            let mut o = with(0.0, air);
            o.sky.as_mut().unwrap().thick = None;
            o
        };
        let mut land = World::towers();
        for (name, up, eye, pitch, yaw, cover) in [
            ("clouds_noon", 50.0, 20.0, 0.25, 0.0, 0.45),
            ("clouds_side", 35.0, 20.0, 0.35, 1.6, 0.45),
            ("clouds_away", 40.0, 20.0, 0.3, std::f32::consts::PI, 0.5),
            ("clouds_dusk", 3.0, 20.0, 0.2, 0.0, 0.4),
            ("clouds_grey", 40.0, 20.0, 0.25, 0.0, 0.9),
            ("clouds_above", 40.0, 4500.0, -0.2, 1.0, 0.5),
            ("clouds_within", 40.0, 2000.0, 0.0, 1.0, 0.5),
        ] {
            land.eye.y = eye;
            land.pitch = pitch;
            land.yaw = yaw;
            let mut o = with(cover, air);
            o.sky.as_mut().unwrap().sun = 1.0;
            o.environment = Some(land.under(sun_at(up)));
            land.look(gpu, &mut r, name, o);
        }

        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        world.pitch = 0.6;
        let clear = world.shot(gpu, &mut r, (W, H), without(air));
        let some = world.shot(gpu, &mut r, (W, H), with(0.5, air));
        let all = world.shot(gpu, &mut r, (W, H), with(1.0, air));
        let none = world.shot(gpu, &mut r, (W, H), with(0.0, air));
        assert!(none == clear, "no cover, no clouds");
        let again = world.shot(gpu, &mut r, (W, H), without(air));
        assert!(again == clear, "off is off");
        // the share of the sky that is another than without them
        let changed = |picture: &[u8]| {
            let hit = (0..W * H).filter(|k| {
                let (a, b) = (at(picture, k % W, k / W), at(&clear, k % W, k / W));
                (0..3).any(|c| (a[c] - b[c]).abs() > 0.03)
            });
            hit.count() as f32 / (W * H) as f32
        };
        let (half, full) = (changed(&some), changed(&all));
        assert!((0.1..0.9).contains(&half) && full > 0.95, "{half} {full}");
        world.time = 60.0;
        let later = world.shot(gpu, &mut r, (W, H), with(0.5, air));
        assert!(later != some, "they drift");
        world.time = 0.0;

        // nothing of them on what is nearer
        world.pitch = -0.4;
        let ground = world.shot(gpu, &mut r, (W, H), without(None));
        let below = world.shot(gpu, &mut r, (W, H), with(1.0, None));
        let row = 8 * W * (H - 20);
        assert!(ground[row..] == below[row..], "a cloud lies over the board");

        // nor on flat land up to the horizon, where no texel of their map is as far as the pixel
        let mut far = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        land.eye.y = 20.0;
        land.pitch = 0.0;
        land.yaw = 0.0;
        let view = land.view(W, H);
        let open = land.shot(gpu, &mut far, (W, H), without(air));
        let closed = land.shot(gpu, &mut far, (W, H), with(1.0, air));
        let first = (0..H).find(|&y| view.ray(5, y).y < -0.001).unwrap();
        for y in first..first + 8 {
            let (a, b) = (at(&open, 5, y)[1], at(&closed, 5, y)[1]);
            assert!((a - b).abs() < 0.01, "row {y}: {a} without, {b} with");
        }

        // and a wave that touches the lens does not take them out of the sky
        let mut r2 = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut swimmer = World::new(&[]);
        swimmer.pitch = 0.6;
        let sea = Sea::default();
        let mut o = with(1.0, air);
        o.sea = Some(sea);
        let mut at_height = |y: f32| {
            swimmer.eye.y = y;
            swimmer.under(sun_at(50.0));
            at(&swimmer.shot(gpu, &mut r2, (W, H), o), W / 2, 10)
        };
        let water = Moment::new(&sea, &Swell::new(sea.wind, sea.to), 0.0);
        let level = water.at(Vec2::ZERO).level;
        let (dry, wet) = (at_height(level + 0.2), at_height(level + 0.06));
        assert!(
            (0..3).all(|c| (dry[c] - wet[c]).abs() < 0.02),
            "{dry:?} {wet:?}"
        );

        // the sun is on their upper side: from above an overcast sky is brighter than from below
        let mean = |picture: &[u8]| {
            (0..W * H)
                .map(|k| at(picture, k % W, k / W)[1])
                .sum::<f32>()
                / (W * H) as f32
        };
        world.pitch = 1.2;
        let under = mean(&world.shot(gpu, &mut r, (W, H), with(1.0, air)));
        world.eye.y = 5000.0;
        world.pitch = -1.2;
        let over = mean(&world.shot(gpu, &mut r, (W, H), with(1.0, air)));
        assert!(over > 1.3 * under && over < 2.0, "{under} {over}");
    });
}

#[test]
fn banks_of_fog_lie_where_they_are_put() {
    on_each_backend(|gpu, packs| {
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let v = Vec3::new;
        let wide = |o, w, h| ([o, v(w, 0.0, 0.0), v(0.0, h, 0.0)], Srgba8::BLACK);
        // a black wall behind the banks and a black board before the left of them, which reaches
        // up between them and the sun
        let mut world = World::new(&[
            wide(v(-40.0, -40.0, -30.0), 80.0, 80.0),
            wide(v(-8.0, -8.0, -6.0), 7.0, 16.0),
        ]);
        world.eye = Vec3::default();
        world.scene.lights.ambient = (Srgba8::WHITE, 0.0);
        let bank = FogBank {
            at: v(0.0, 0.0, -10.0),
            half: v(2.0, 2.0, 2.0),
            round: false,
            soft: 0.0,
            density: 0.5,
            color: Srgba8::WHITE,
            glow: (Srgba8::WHITE, 0.6),
        };
        let mist = Options3d {
            mist: Some(Mist {
                around: 1.0,
                ..Mist::default()
            }),
            background: Srgba8::rgb(20, 40, 90),
            ..Options3d::default()
        };
        let plain = Options3d { mist: None, ..mist };
        let (mid, high) = ((W / 2, H / 2), (W / 2, 10));
        let mut shot = |world: &World, o| world.shot(gpu, &mut r, (W, H), o);
        let clear = shot(&world, plain);
        world.scene.fogs = vec![bank];
        let box_ = shot(&world, plain);
        // four units through it
        let gives = |thick: f32| 0.6 * (1.0 - det::exp(-thick));
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        let seen = at(&box_, mid.0, mid.1)[1];
        assert!(near(seen, gives(2.0)), "{seen} of {}", gives(2.0));
        assert_eq!(at(&box_, high.0, high.1), at(&clear, high.0, high.1));
        assert_eq!(at(&box_, 110, 100), [0.0; 3], "the board hides it");

        // a ball of the same size is as thick in its middle and has no corners
        world.scene.fogs[0].round = true;
        let ball = shot(&world, plain);
        assert!(near(at(&ball, mid.0, mid.1)[1], gives(2.0)));
        let corner = (mid.0 + 28, mid.1 - 28);
        let (of_box, of_ball) = (at(&box_, corner.0, corner.1), at(&ball, corner.0, corner.1));
        assert!(
            of_box[1] > 0.3 && of_ball[1] < 0.1,
            "{of_box:?} {of_ball:?}"
        );

        // within the general mist: more of it here, the same everywhere else
        let misty = shot(&world, mist);
        world.scene.fogs.clear();
        assert!(shot(&world, plain) == clear, "none, no change");
        let only = shot(&world, mist);
        let glow = at(&misty, mid.0, mid.1)[1] - at(&only, mid.0, mid.1)[1];
        assert!(glow > 0.25, "{glow}");
        assert!((at(&misty, high.0, high.1)[1] - at(&only, high.0, high.1)[1]).abs() < 0.01);

        // the mist ends where it does also where a bank lies beyond
        let short = Options3d {
            mist: Some(Mist {
                density: 0.1,
                reach: 15.0,
                ..mist.mist.unwrap()
            }),
            ..mist
        };
        world.scene.fogs.clear();
        world.scene.lights.ambient = (Srgba8::WHITE, 1.0);
        let only = at(&shot(&world, short), mid.0, mid.1)[1];
        world.scene.fogs = vec![FogBank {
            at: v(0.0, 0.0, -25.0),
            density: 1e-6,
            ..bank
        }];
        let beyond = at(&shot(&world, short), mid.0, mid.1)[1];
        assert!(
            only > 0.1 && (only - beyond).abs() < 0.003,
            "{only} {beyond}"
        );
        world.scene.lights.ambient = (Srgba8::WHITE, 0.0);

        // the board's shadow falls into it
        world.scene.fogs = vec![FogBank {
            half: v(4.0, 2.0, 2.0),
            glow: (Srgba8::BLACK, 0.0),
            ..bank
        }];
        world.scene.lights.sun = Some(Sun {
            dir: v(0.0, 0.0, -1.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            shadows: true,
            ..Default::default()
        });
        // from above: behind the board it is dark, beside it the fog shines
        world.eye = v(0.0, 14.0, -10.0);
        world.pitch = -1.5;
        let view = world.view(W, H);
        let column = |x: f32| {
            let off = |col: usize| {
                let n = view.ray(col, H / 2);
                (n.x * -14.0 / n.y - x).abs()
            };
            (0..W).min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap()
        };
        let sunny = shot(&world, plain);
        let [dark, lit] = [-2.8, 1.0].map(|x| at(&sunny, column(x), H / 2)[1]);
        assert!(lit > 0.1 && dark < 0.1 * lit, "{lit} beside, {dark} behind");

        // ground fog at dawn, a fire's smoke, a lamp in a box of haze
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut land = World::towers();
        land.eye.y = 6.0;
        land.pitch = -0.02;
        let mut o = sky(Air::default());
        o.environment = Some(land.under(sun_at(12.0)));
        land.scene.lights.sun.as_mut().unwrap().shadows = true;
        land.scene.lights.create(PointLight {
            pos: v(-6.0, 5.0, -30.0),
            color: Srgba8::rgb(255, 190, 110),
            strength: 2.0,
            radius: 12.0,
            flicker: 0.0,
            seed: 0,
            shadows: true,
            cone: None,
            ..Default::default()
        });
        land.scene.fogs = (0..12)
            .map(|k| FogBank {
                at: v(
                    -90.0 + 17.0 * k as f32,
                    1.0,
                    -70.0 - 30.0 * (k * 5 % 7) as f32,
                ),
                half: v(30.0, 4.0, 18.0),
                density: 0.06,
                ..FogBank::default()
            })
            .collect();
        land.scene.fogs.push(FogBank {
            at: v(9.0, 6.0, -32.0),
            half: v(3.0, 7.0, 3.0),
            density: 0.8,
            color: Srgba8::rgb(70, 66, 62),
            ..FogBank::default()
        });
        land.scene.fogs.push(FogBank {
            at: v(9.0, 1.0, -32.0),
            half: v(2.0, 1.5, 2.0),
            density: 0.6,
            glow: (Srgba8::rgb(255, 120, 30), 2.0),
            ..FogBank::default()
        });
        land.scene.fogs.push(FogBank {
            at: v(-6.0, 3.0, -30.0),
            half: v(5.0, 3.0, 4.0),
            round: false,
            soft: 0.3,
            density: 0.12,
            ..FogBank::default()
        });
        land.look(gpu, &mut r, "fogs", o);
    });
}
