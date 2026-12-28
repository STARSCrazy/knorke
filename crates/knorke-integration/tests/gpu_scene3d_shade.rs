//! Shade and bounced light the GPU 3D renderer takes from the picture's own depth: contact
//! shadows, ambient occlusion on the ambient light alone, capsule shadows, thin things, the map at
//! half the size and light bounced by what the picture shows (`docs/3d/unreal/shade.md`).
//!
//! The scenes are matte and lit by numbers a test can work out by hand, so the pictures are
//! compared in linear light with what the light table says.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`). `KNORKE_LOOK=1` writes larger pictures to `target/look`.
#![cfg(all(feature = "gpu", feature = "pixel"))]
// shapes and closed forms of a picture test, and the clock of a measurement; no simulation
#![allow(clippy::disallowed_methods)]

mod common;

use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, ShaderPacks};
use knorke_math::{Srgba8, Vec3Ext};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{AmbientOcclusion, Bounce, Fog, Frame3d, Options3d, Renderer3d};
use knorke_scene3d::Capsule;
use knorke_scene3d::light::{Cone, LightMask, Panel, PointLight, Sun, SunMask};
use knorke_scene3d::look::Look;
use knorke_scene3d::sprite::{SPRITE_BILLBOARD, SPRITE_NO_SHADOW, Sprite};
use knorke_scene3d::textures::{Finish, Glow, Surface};

use common::render3d::{draw_hdr, encode, hdr_target};

const W: usize = 320;
const H: usize = 200;

const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const Y: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// A scene of matte things and what draws them.
struct Set {
    scene: Scene3d,
    list: DrawList,
}

impl Set {
    fn new(ambient: f32) -> Self {
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, ambient);
        Self {
            scene,
            list: DrawList::new(),
        }
    }

    fn mesh(&mut self, mesh: Mesh, color: [u8; 3]) {
        let [r, g, b] = color;
        let texel = Texture::from_rgba(1, 1, &[r, g, b, 255]).unwrap();
        let texture = self.scene.textures.add(texel);
        let mesh = self.scene.meshes.insert(mesh);
        let draw = MeshDraw::new(texture, 1.0, false);
        self.list.push(DrawItem::Mesh(mesh, draw));
    }

    /// A flat quad from `at` along `du` and `dv`.
    fn quad(&mut self, at: Vec3, du: Vec3, dv: Vec3, color: [u8; 3]) {
        let [a, b, c, d] = [at, at + du, at + du + dv, at + dv].map(vertex);
        self.mesh(Mesh::new(&[a, b, c, a, c, d]), color);
    }

    /// A box between two corners.
    fn cuboid(&mut self, lo: Vec3, hi: Vec3, color: [u8; 3]) {
        let s = hi - lo;
        let mut corners = Vec::new();
        for (at, du, dv) in [
            (lo, X * s.x, Y * s.y),
            (lo, Z * s.z, Y * s.y),
            (lo, X * s.x, Z * s.z),
            (hi, X * -s.x, Y * -s.y),
            (hi, Z * -s.z, Y * -s.y),
            (hi, X * -s.x, Z * -s.z),
        ] {
            let [a, b, c, d] = [at, at + du, at + du + dv, at + dv].map(vertex);
            corners.extend([a, b, c, a, c, d]);
        }
        self.mesh(Mesh::new(&corners), color);
    }

    /// A round pole or ball from `a` to `b`, shaded smoothly.
    fn round(&mut self, a: Vec3, b: Vec3, radius: f32, color: [u8; 3]) {
        const AROUND: usize = 24;
        const CAP: usize = 8;
        let axis = if a == b { Y } else { (b - a).normalized() };
        let side = axis
            .cross(if axis.x.abs() < 0.7 { X } else { Z })
            .normalized();
        let other = axis.cross(side);
        let point = |row: usize, col: usize| {
            let end = if row <= CAP { a } else { b };
            let k = if row <= CAP { row } else { row - 1 };
            let up = (k as f32 / (2 * CAP) as f32 - 0.5) * core::f32::consts::PI;
            let turn = col as f32 / AROUND as f32 * core::f32::consts::TAU;
            let out = side * turn.cos() + other * turn.sin();
            let n = axis * up.sin() + out * up.cos();
            (vertex(end + n * radius), n)
        };
        let (mut corners, mut normals) = (Vec::new(), Vec::new());
        for row in 0..2 * CAP + 1 {
            for col in 0..AROUND {
                let [a, b, c, d] = [
                    (row, col),
                    (row, col + 1),
                    (row + 1, col + 1),
                    (row + 1, col),
                ]
                .map(|(r, c)| point(r, c));
                for (v, n) in [a, c, b, a, d, c] {
                    corners.push(v);
                    normals.push(n);
                }
            }
        }
        self.mesh(Mesh::new(&corners).with_vertex_normals(normals), color);
    }

    /// The last mesh shines by itself.
    fn glow(&mut self) {
        let id = self.scene.textures.len() as i32 - 1;
        let texture = self.scene.textures.get(id).unwrap().clone().smoothed();
        assert!(self.scene.textures.replace(id, texture));
        let surface = Surface {
            finish: Finish::Glow,
            ..Surface::default()
        };
        assert!(self.scene.textures.set_surface(id, Some(surface)));
    }

    fn sun(&mut self, dir: Vec3, strength: f32, shadows: bool) {
        self.scene.lights.sun = Some(Sun {
            dir,
            color: Srgba8::WHITE,
            strength,
            shadows,
            ..Default::default()
        });
    }
}

fn vertex(p: Vec3) -> Vertex {
    Vertex {
        x: p.x,
        y: p.y,
        z: p.z,
        u: 0.5,
        v: 0.5,
    }
}

/// The scene's light and nothing else.
fn lit() -> Options3d {
    Options3d {
        lighting: true,
        ..Options3d::default()
    }
}

/// The camera of a test and the size of its picture.
#[derive(Clone, Copy)]
struct Shot {
    camera: Camera,
    size: (usize, usize),
}

impl Shot {
    fn at(position: Vec3, yaw: f32, pitch: f32) -> Self {
        Self {
            camera: Camera {
                position,
                yaw,
                pitch,
                ..Camera::default()
            },
            size: (W, H),
        }
    }

    fn view(&self) -> View {
        View::new(&self.camera, self.size.0, self.size.1, 0.0)
    }

    /// The pixel that shows the point.
    fn pixel(&self, p: Vec3) -> usize {
        let v = self.view();
        let q = v.to_view(p);
        let x = (v.cx + q.x / q.z * v.focal) as usize;
        let y = (v.cy - q.y / q.z * v.focal) as usize;
        assert!(q.z > 0.0 && x < self.size.0 && y < self.size.1, "{p:?}");
        y * self.size.0 + x
    }
}

/// Draws one frame after another of one scene, as a renderer does.
struct Drawer<'d> {
    gpu: Gpu<'d>,
    renderer: Renderer3d<'d>,
    set: Set,
}

impl<'d> Drawer<'d> {
    fn new(gpu: Gpu<'d>, packs: &ShaderPacks, set: Set) -> Self {
        let renderer = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        Self { gpu, renderer, set }
    }

    /// The picture's bytes, RGBA half floats.
    fn raw(&mut self, shot: Shot, options: Options3d) -> Vec<u8> {
        let target = hdr_target(self.gpu, shot.size.0, shot.size.1);
        let frame = Frame3d {
            scene: &self.set.scene,
            list: &self.set.list,
            view: shot.view(),
            time: 0.0,
            options,
            palette: None,
        };
        draw_hdr(self.gpu, &mut self.renderer, &frame, &target);
        read_texture(self.gpu, target.texture_ref())
    }

    /// The picture in linear light.
    fn draw(&mut self, shot: Shot, options: Options3d) -> Vec<[f32; 3]> {
        linear(&self.raw(shot, options))
    }

    /// Writes a large picture to look at, if asked.
    fn look(&mut self, name: &str, shot: Shot, options: Options3d) {
        if std::env::var_os("KNORKE_LOOK").is_none() {
            return;
        }
        let size = (1280, 800);
        let picture = encode(&self.raw(Shot { size, ..shot }, options));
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

fn linear(raw: &[u8]) -> Vec<[f32; 3]> {
    let half = |px: &[u8; 8], k: usize| half_to_f32(u16::from_le_bytes([px[2 * k], px[2 * k + 1]]));
    raw.as_chunks::<8>()
        .0
        .iter()
        .map(|px| [half(px, 0), half(px, 1), half(px, 2)])
        .collect()
}

#[track_caller]
fn near(got: f32, want: f32, by: f32, what: &str) {
    assert!((got - want).abs() <= by, "{what}: {got}, not {want}");
}

const WHITE: [u8; 3] = [255; 3];

#[test]
fn small_things_shade_the_light_where_they_touch() {
    const AMBIENT: f32 = 0.2;
    const SUN: f32 = 0.6;
    // the sun comes from the left, as high as it is far
    let dir = Vec3::new(1.0, -1.0, 0.0);
    let shot = Shot::at(Vec3::new(0.0, 1.0, 1.2), 0.0, -0.7);
    let floor = |set: &mut Set| {
        set.quad(Vec3::new(-6.0, 0.0, -9.0), X * 12.0, Z * 12.0, WHITE);
    };
    let on = Options3d {
        contact_shadows: Some(0.3),
        ..lit()
    };
    let off = lit();
    on_each_backend(|gpu, packs| {
        // a pebble, and a plate that hangs before the eye far above the floor
        let mut set = Set::new(AMBIENT);
        floor(&mut set);
        set.cuboid(
            Vec3::new(-0.05, 0.0, -0.05),
            Vec3::new(0.05, 0.08, 0.05),
            WHITE,
        );
        set.cuboid(Vec3::new(0.24, 0.6, 0.6), Vec3::new(0.3, 0.61, 0.7), WHITE);
        set.sun(dir, SUN, false);
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.raw(shot, off);
        let none = Options3d {
            contact_shadows: Some(0.0),
            ..off
        };
        assert!(d.raw(shot, none) == plain, "no reach is off");
        let raw = d.raw(shot, on);
        let (before, after) = (linear(&plain), linear(&raw));
        let lit = AMBIENT + SUN * 0.5f32.sqrt();
        let behind = shot.pixel(Vec3::new(0.085, 0.0, 0.0));
        near(before[behind][0], lit, 0.004, "the floor without them");
        near(after[behind][0], AMBIENT, 0.01, "right behind the pebble");
        // the sun side, far off, and all around the plate's image: bit for bit as before
        let same = |k: usize| before[k] == after[k];
        for x in [-0.08, -0.2, 0.3, 0.6] {
            assert!(same(shot.pixel(Vec3::new(x, 0.0, 0.0))), "x = {x}");
        }
        let darker = |at: Vec3, half: usize| {
            let c = shot.pixel(at);
            let mut n = 0;
            for y in 0..2 * half {
                for x in 0..2 * half {
                    n += usize::from(!same(c + (y * W + x) - half * (W + 1)));
                }
            }
            n
        };
        assert_eq!(
            darker(Vec3::new(0.27, 0.6, 0.65), 24),
            0,
            "around the plate"
        );
        assert!(
            darker(Vec3::new(0.08, 0.0, 0.0), 6) > 30,
            "the shadow is there"
        );

        // fog lies over the shadow as over the floor
        let fog = Fog {
            start: 0.0,
            end: 3.0,
            min: 0.0,
            color: Srgba8::rgb(90, 160, 220),
        };
        let misty = d.draw(shot, Options3d { fog, ..on });
        let c = fog.color.to_linear();
        let z = shot.view().to_view(Vec3::new(0.085, 0.0, 0.0)).z / 3.0;
        for (k, c) in [c.r, c.g, c.b].into_iter().enumerate() {
            let want = after[behind][k] * (1.0 - z) + c * z;
            near(misty[behind][k], want, 0.01, "in the fog");
        }

        // a look without colours stays so in the light of a coloured sun
        let mut look = Look::default();
        look.set_grade(Srgba8::WHITE, 1.0, 0.0);
        d.set.scene.lights.sun.as_mut().unwrap().color = Srgba8::rgb(255, 160, 60);
        for c in d.draw(shot, Options3d { look, ..on })[behind] {
            near(c, AMBIENT, 0.01, "the shadow without colours");
        }

        // where the shadow map says shade nothing more is taken
        let mut set = Set::new(AMBIENT);
        floor(&mut set);
        set.cuboid(Vec3::new(-0.8, 0.0, -0.5), Vec3::new(-0.4, 1.0, 0.5), WHITE);
        set.cuboid(
            Vec3::new(-0.05, 0.0, -0.05),
            Vec3::new(0.05, 0.08, 0.05),
            WHITE,
        );
        set.sun(dir, SUN, true);
        let mut d = Drawer::new(gpu, packs, set);
        let shadows = Options3d {
            shadow_half: 4.0,
            ..off
        };
        let plain = d.draw(shot, shadows);
        let with = d.draw(
            shot,
            Options3d {
                shadow_half: 4.0,
                ..on
            },
        );
        near(plain[behind][0], AMBIENT, 0.004, "in the box's shadow");
        near(with[behind][0], AMBIENT, 0.004, "no second shadow in it");

        // the strongest lamp's light alone goes, not the other's
        let mut set = Set::new(AMBIENT);
        floor(&mut set);
        set.cuboid(
            Vec3::new(-0.05, 0.0, -0.05),
            Vec3::new(0.05, 0.08, 0.05),
            WHITE,
        );
        let lamp = |x: f32, strength: f32| PointLight {
            pos: Vec3::new(x, 1.0, 0.0),
            color: Srgba8::WHITE,
            strength,
            radius: 20.0,
            flicker: 0.0,
            seed: 0,
            shadows: false,
            cone: None,
            ..Default::default()
        };
        set.scene.lights.create(lamp(1.0, 0.2));
        let mut d = Drawer::new(gpu, packs, set);
        let weak = d.draw(shot, off)[behind][0];
        d.set.scene.lights.create(lamp(-1.0, 0.5));
        let plain = d.draw(shot, off)[behind][0];
        let with = d.draw(shot, on)[behind][0];
        assert!(plain > weak + 0.2, "{plain} {weak}");
        near(with, weak, 0.01, "without the strongest lamp");

        let mut d = Drawer::new(gpu, packs, table());
        d.look("contact_off", LOOK, off_look());
        let on = Options3d {
            contact_shadows: Some(0.3),
            ..off_look()
        };
        d.look("contact_on", LOOK, on);
    });
}

#[test]
fn occlusion_can_leave_sun_and_lamps_alone() {
    const AMBIENT: f32 = 0.4;
    const SUN: f32 = 0.5;
    let shot = Shot::at(Vec3::new(0.0, 1.5, 2.0), 0.0, -0.6);
    let with = |ambient_only| Options3d {
        ambient_occlusion: Some(AmbientOcclusion {
            radius: 1.0,
            ambient_only,
            ..AmbientOcclusion::default()
        }),
        ..lit()
    };
    let room = |ambient: f32, sun: f32| {
        let mut set = Set::new(ambient);
        set.quad(Vec3::new(-4.0, 0.0, -1.0), X * 8.0, Z * 6.0, WHITE);
        set.quad(Vec3::new(-4.0, 0.0, -1.0), X * 8.0, Y * 4.0, WHITE);
        // straight down: it lights the floor in full and the wall not at all
        set.sun(Vec3::new(0.0, -1.0, 0.0), sun, false);
        set
    };
    on_each_backend(|gpu, packs| {
        let mut d = Drawer::new(gpu, packs, room(AMBIENT, SUN));
        let plain = d.draw(shot, lit());
        let all = d.draw(shot, with(false));
        let around = d.draw(shot, with(true));
        let at = |y: f32, z: f32| shot.pixel(Vec3::new(0.3, y, z));
        let (floor, wall, open) = (at(0.0, -0.96), at(0.04, -1.0), at(0.0, 0.9));
        // the share the old way takes from all light, the new one takes from the light around
        let shut = 1.0 - all[floor][0] / plain[floor][0];
        assert!(shut > 0.25, "the corner is shaded: {shut}");
        let want = AMBIENT * (1.0 - shut) + SUN;
        near(
            around[floor][0],
            want,
            0.004,
            "the sunlit floor in the corner",
        );
        near(
            around[wall][0],
            all[wall][0],
            0.002,
            "the wall has no other light",
        );
        assert_eq!(around[open], plain[open], "the open floor");
        // without any lamp both ways are one
        d.set.scene.lights.sun = None;
        let (all, around) = (d.draw(shot, with(false)), d.draw(shot, with(true)));
        for (k, (a, b)) in all.iter().zip(&around).enumerate() {
            near(b[0], a[0], 0.002, &format!("pixel {k}"));
        }
        // an unlit picture knows no light around: the shade lies over all
        let unlit = |ambient_only| Options3d {
            lighting: false,
            ..with(ambient_only)
        };
        assert!(d.raw(shot, unlit(true)) == d.raw(shot, unlit(false)));

        let mut d = Drawer::new(gpu, packs, table());
        let on = |ambient_only| Options3d {
            ambient_occlusion: with(ambient_only).ambient_occlusion,
            contact_shadows: Some(0.3),
            ..off_look()
        };
        d.look("around_off", LOOK, on(false));
        d.look("around_on", LOOK, on(true));
    });
}

/// The shade on the light around takes the same from a pixel whatever else lights it: the pass must know a mask, a
/// panel and the lamps beyond the first sixteen as the surfaces do.
#[test]
fn occlusion_on_the_light_around_knows_every_light() {
    let shot = Shot::at(Vec3::new(0.0, 1.5, 2.0), 0.0, -0.6);
    let options = |ambient_only: bool| Options3d {
        ambient_occlusion: ambient_only.then(|| AmbientOcclusion {
            radius: 1.0,
            ambient_only,
            ..AmbientOcclusion::default()
        }),
        many_lights: true,
        ..lit()
    };
    let room = || {
        let mut set = Set::new(0.3);
        set.quad(Vec3::new(-4.0, 0.0, -1.0), X * 8.0, Z * 6.0, WHITE);
        set.quad(Vec3::new(-4.0, 0.0, -1.0), X * 8.0, Y * 4.0, WHITE);
        set
    };
    let half = |set: &mut Set| {
        let texels = [255, 255, 255, 255, 40, 80, 120, 255];
        let texture = Texture::from_rgba(2, 1, &texels).unwrap();
        set.scene.textures.add(texture)
    };
    let hung = |pos: Vec3, radius: f32| PointLight {
        pos,
        radius,
        color: Srgba8::WHITE,
        strength: 0.5,
        shadows: false,
        ..PointLight::default()
    };
    type Light<'a> = (&'a str, &'a dyn Fn(&mut Set));
    let lights: [Light<'_>; 4] = [
        ("a sun behind a mask", &|set| {
            let texture = half(set);
            set.sun(Vec3::new(0.0, -1.0, -0.5), 0.5, false);
            set.scene.lights.sun.as_mut().unwrap().mask = Some(SunMask {
                texture,
                size: 1.0,
                drift: [0.0; 2],
            });
        }),
        ("a slide", &|set| {
            let texture = half(set);
            set.scene.lights.create(PointLight {
                cone: Some(Cone {
                    dir: Vec3::new(0.0, -1.0, -0.3),
                    inner: 30.0,
                    outer: 40.0,
                }),
                mask: Some(LightMask::Slide(texture)),
                ..hung(Vec3::new(0.0, 2.0, 0.0), 6.0)
            });
        }),
        ("a panel", &|set| {
            set.scene.lights.create(PointLight {
                panel: Some(Panel {
                    facing: Vec3::new(0.0, -1.0, -0.2),
                    half_width: 0.6,
                    half_height: 0.3,
                }),
                strength: 1.5,
                ..hung(Vec3::new(0.0, 1.0, 0.0), 6.0)
            });
        }),
        ("fifty lamps", &|set| {
            for k in 0..50 {
                let (column, row) = (k % 10, k / 10);
                let pos = Vec3::new(0.5 * column as f32 - 2.3, 0.4, 0.5 * row as f32 - 0.7);
                set.scene.lights.create(hung(pos, 0.7));
            }
        }),
    ];
    on_each_backend(|gpu, packs| {
        let pair = |set: Set| {
            let mut d = Drawer::new(gpu, packs, set);
            [d.draw(shot, options(false)), d.draw(shot, options(true))]
        };
        let [dark, shut] = pair(room());
        for (name, add) in lights {
            let mut set = room();
            add(&mut set);
            let [plain, around] = pair(set);
            let brighter = (0..W * H).filter(|&k| plain[k][0] > dark[k][0] + 0.05);
            assert!(brighter.count() > W * H / 10, "{name} lights the room");
            for k in 0..W * H {
                let took = plain[k][0] - around[k][0];
                near(
                    took,
                    dark[k][0] - shut[k][0],
                    0.004,
                    &format!("{name}, pixel {k}"),
                );
            }
        }
    });
}

#[test]
fn capsules_shade_as_the_shape_they_stand_for() {
    const AMBIENT: f32 = 0.5;
    const SUN: f32 = 0.4;
    /// Shade below this does not count (`kFaint`).
    const FAINT: f32 = 0.004;
    let shot = Shot::at(Vec3::new(0.0, 2.0, 2.0), 0.0, -0.8);
    let ball = |y: f32, radius: f32, soft: f32| Capsule {
        a: Vec3::new(0.0, y, 0.0),
        b: Vec3::new(0.0, y, 0.0),
        radius,
        soft,
    };
    on_each_backend(|gpu, packs| {
        let mut set = Set::new(AMBIENT);
        set.quad(Vec3::new(-6.0, 0.0, -4.0), X * 12.0, Z * 8.0, WHITE);
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.raw(shot, lit());
        // a ball of radius r at height h takes r^2 h / l^3 of the light around from a point of the floor l away
        let (h, r) = (0.5, 0.2);
        d.set.scene.capsules = vec![ball(h, r, 0.0)];
        let shaded = d.draw(shot, lit());
        for x in [0.0, 0.1, 0.25, 0.5, -0.5, 1.0] {
            let l = (h * h + x * x).sqrt();
            let want = AMBIENT * (1.0 - (r * r * h / (l * l * l) - FAINT));
            let got = shaded[shot.pixel(Vec3::new(x, 0.0, 0.0))][0];
            near(got, want, 0.003, &format!("a ball, x = {x}"));
        }
        // a long rod of radius r at height h takes r / h right under it
        d.set.scene.capsules = vec![Capsule {
            a: Vec3::new(-20.0, 0.5, 0.0),
            b: Vec3::new(20.0, 0.5, 0.0),
            radius: 0.1,
            soft: 0.0,
        }];
        let under = d.draw(shot, lit())[shot.pixel(Vec3::default())][0];
        near(under, AMBIENT * (1.0 - 0.2 + FAINT), 0.003, "under a rod");
        // far away, without a radius or without lighting there is none
        for none in [
            ball(40.0, 0.2, 0.3),
            ball(0.5, 0.0, 0.3),
            ball(-0.5, 0.2, 0.3),
        ] {
            d.set.scene.capsules = vec![none];
            assert!(d.raw(shot, lit()) == plain, "{none:?}");
        }
        d.set.scene.capsules = vec![ball(h, r, 0.3)];
        let unlit = Options3d {
            lighting: false,
            ..lit()
        };
        let dark = d.raw(shot, unlit);
        d.set.scene.capsules.clear();
        assert!(dark == d.raw(shot, unlit), "unlit");

        // the sun straight above: full shade in the middle, half of it at the ball's outline, none beyond the
        // width of the edge
        d.set.sun(Vec3::new(0.0, -1.0, 0.0), SUN, false);
        let plain = d.draw(shot, lit());
        d.set.scene.capsules = vec![ball(h, r, 0.0)];
        let around = d.draw(shot, lit());
        d.set.scene.capsules = vec![ball(h, r, 0.2)];
        let both = d.draw(shot, lit());
        for (x, share) in [(0.0, 1.0), (0.05, 1.0), (0.2, 0.5), (0.32, 0.0), (0.6, 0.0)] {
            let k = shot.pixel(Vec3::new(x, 0.0, 0.0));
            // half a pixel of the edge is 3 % of it
            let by = if share == 0.5 { 0.04 } else { 0.004 };
            near(
                around[k][0] - both[k][0],
                SUN * share,
                by,
                &format!("sun, x = {x}"),
            );
        }
        near(
            plain[shot.pixel(Vec3::default())][0],
            AMBIENT + SUN,
            0.002,
            "none",
        );

        // a limb leaves its own skin alone and shades the next one
        let limb = |x: f32| Capsule {
            a: Vec3::new(x, 0.6, 0.0),
            b: Vec3::new(x, 1.4, 0.0),
            radius: 0.1,
            soft: 0.2,
        };
        let mut set = Set::new(AMBIENT);
        set.round(limb(0.0).a, limb(0.0).b, 0.1, WHITE);
        set.sun(Vec3::new(1.0, -0.4, -1.0), SUN, false);
        let shot = Shot::at(Vec3::new(0.0, 1.0, 1.5), 0.0, 0.0);
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.draw(shot, lit());
        d.set.scene.capsules = vec![limb(0.0)];
        let own = d.draw(shot, lit());
        for (k, (a, b)) in plain.iter().zip(&own).enumerate() {
            near(b[0], a[0], 0.01, &format!("its own skin, pixel {k}"));
        }
        d.set.scene.capsules = vec![limb(0.3)];
        let beside = d.draw(shot, lit());
        let side = |x: f32| shot.pixel(Vec3::new(x, 1.0, 0.06));
        let lost = |x: f32| 1.0 - beside[side(x)][0] / plain[side(x)][0];
        assert!(lost(0.08) > 0.08, "towards the other limb: {}", lost(0.08));
        near(lost(-0.06), 0.0, 0.01, "away from it");

        // a billboard faces the lamp behind it, whose light no capsule takes
        let mut set = Set::new(AMBIENT);
        let white = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        let texture = set.scene.textures.add(white);
        set.list.push(DrawItem::Sprite(Sprite {
            position: Vec3::default(),
            width: 1.0,
            height: 1.0,
            texture,
            flags: SPRITE_BILLBOARD | SPRITE_NO_SHADOW,
            yaw: 0.0,
            light: 1.0,
            tag: 0,
            alpha: 1.0,
            blend: knorke_render::BLEND_NONE,
        }));
        set.scene.lights.create(PointLight {
            pos: Vec3::new(0.0, 1.0, -1.0),
            color: Srgba8::WHITE,
            strength: SUN,
            radius: 20.0,
            flicker: 0.0,
            seed: 0,
            shadows: false,
            cone: None,
            ..Default::default()
        });
        let shot = Shot::at(Vec3::new(0.0, 0.5, 2.0), 0.0, 0.0);
        let middle = shot.pixel(Vec3::new(0.0, 0.5, 0.0));
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.draw(shot, lit())[middle][0];
        assert!(plain > AMBIENT + 0.8 * SUN, "{plain}");
        let before = Vec3::new(0.0, 0.5, 0.4);
        d.set.scene.capsules = vec![Capsule {
            a: before,
            b: before,
            radius: 0.2,
            soft: 0.0,
        }];
        let shaded = d.draw(shot, lit())[middle][0];
        let want = plain - AMBIENT * (0.25 - FAINT);
        near(shaded, want, 0.004, "a billboard");
        // one that shines keeps what it shows, as every surface with light of its own
        let glow = Glow {
            map: None,
            strength: 3.0,
        };
        assert!(d.set.scene.textures.set_glow(texture, Some(glow)));
        let shaded = d.draw(shot, lit())[middle];
        d.set.scene.capsules.clear();
        assert_eq!(shaded, d.draw(shot, lit())[middle], "a sign that shines");

        let mut d = Drawer::new(gpu, packs, table());
        let look = Options3d {
            shadow_soft: 0.0,
            ..off_look()
        };
        d.set.sun(Vec3::new(0.7, -1.0, -0.35), 0.75, false);
        d.look("capsules_off", LOOK, look);
        d.set.scene.capsules = LIMBS
            .iter()
            .map(|&(a, b, radius)| Capsule {
                a,
                b,
                radius,
                soft: 0.15,
            })
            .collect();
        d.look("capsules_on", LOOK, look);
        d.set.scene.lights.sun = None;
        d.look("capsules_dull", LOOK, look);
    });
}

/// Ambient occlusion over all light, a unit around.
fn shaded(thickness: f32, half_size: bool) -> Options3d {
    Options3d {
        ambient_occlusion: Some(AmbientOcclusion {
            radius: 1.0,
            thickness,
            half_size,
            ..AmbientOcclusion::default()
        }),
        ..lit()
    }
}

/// A floor and a wall, and a pole of 4 cm that stands 40 cm before the wall.
fn pole() -> Set {
    let mut set = Set::new(0.5);
    set.quad(Vec3::new(-4.0, 0.0, -1.0), X * 8.0, Z * 6.0, WHITE);
    set.quad(Vec3::new(-4.0, 0.0, -1.0), X * 8.0, Y * 4.0, WHITE);
    set.round(
        Vec3::new(0.0, 0.0, -0.6),
        Vec3::new(0.0, 3.0, -0.6),
        0.02,
        WHITE,
    );
    set
}

#[test]
fn thin_things_have_no_dark_halo() {
    let shot = Shot::at(Vec3::new(0.0, 1.5, 1.6), 0.0, -0.3);
    on_each_backend(|gpu, packs| {
        let mut d = Drawer::new(gpu, packs, pole());
        let endless = d.draw(shot, shaded(0.0, false));
        let thin = d.draw(shot, shaded(0.05, false));
        let limb = d.draw(shot, shaded(0.4, false));
        let lost = |picture: &[[f32; 3]], p| 1.0 - picture[shot.pixel(p)][0] / 0.5;
        let halo = Vec3::new(0.05, 1.4, -1.0);
        let corner = Vec3::new(1.0, 0.0, -0.96);
        let all = (lost(&endless, halo), lost(&thin, halo), lost(&limb, halo));
        let corners = [&endless, &thin, &limb].map(|p| lost(p, corner));
        // the pole itself takes a twentieth of the wall's light there
        assert!(all.0 > 0.15 && all.1 < 0.05, "{all:?}");
        assert!(corners[2] > 0.8 * corners[0], "{corners:?}");
        // a thing thicker than the reach is as good as endless
        let thick = d.draw(shot, shaded(100.0, false));
        near(
            lost(&thick, corner),
            corners[0],
            0.03,
            "endless and very thick",
        );

        let mut d = Drawer::new(gpu, packs, table());
        let on = |thickness| Options3d {
            ambient_occlusion: shaded(thickness, false).ambient_occlusion,
            ..off_look()
        };
        d.look("thickness_off", LOOK, on(0.0));
        d.look("thickness_on", LOOK, on(0.15));
    });
}

#[test]
fn occlusion_at_half_the_size_looks_the_same() {
    let shot = Shot::at(Vec3::new(0.0, 1.5, 1.6), 0.0, -0.3);
    on_each_backend(|gpu, packs| {
        for (thickness, name) in [(0.0, "half"), (0.15, "half_thin")] {
            let mut d = Drawer::new(gpu, packs, pole());
            let full = d.draw(shot, shaded(thickness, false));
            let half = d.draw(shot, shaded(thickness, true));
            let off: Vec<f32> = full
                .iter()
                .zip(&half)
                .map(|(a, b)| (a[0] - b[0]).abs())
                .collect();
            let mean = off.iter().sum::<f32>() / off.len() as f32;
            let far = off.iter().filter(|&&d| d > 0.04).count();
            assert!(mean < 0.004, "{name}: {mean}");
            // at the feet of the walls the coarser map has coarser steps
            assert!(far < off.len() / 40, "{name}: {far} pixels are far off");

            // an odd size, and back to the full one
            let odd = Shot {
                size: (321, 201),
                ..shot
            };
            d.draw(odd, shaded(thickness, true));
            assert!(d.draw(shot, shaded(thickness, false)) == full);

            let mut d = Drawer::new(gpu, packs, table());
            let on = Options3d {
                ambient_occlusion: shaded(thickness, true).ambient_occlusion,
                ..off_look()
            };
            d.look(name, LOOK, on);
        }
    });
}

#[test]
fn surfaces_light_what_is_near_them() {
    const AMBIENT: f32 = 0.1;
    const SUN: f32 = 0.7;
    const RED: [u8; 3] = [255, 0, 0];
    let shot = Shot::at(Vec3::new(0.2, 2.4, 2.4), 0.0, -0.75);
    let on = Options3d {
        bounce: Some(Bounce {
            reach: 2.5,
            strength: 1.0,
        }),
        ..lit()
    };
    // a red wall, one unit high and two long; the sun comes level, so it lights the wall in full and the floor not at all
    let wall = |set: &mut Set| {
        set.quad(Vec3::new(-0.6, 0.0, -4.0), X * 6.0, Z * 6.0, WHITE);
        set.quad(Vec3::new(-0.6, 0.0, -1.3), Z * 2.0, Y, RED);
        set.sun(Vec3::new(-1.0, 0.0, 0.0), SUN, false);
    };
    let floor = |x: f32| shot.pixel(Vec3::new(x, 0.0, -0.3));
    /// The picture after some frames.
    fn after(d: &mut Drawer<'_>, shot: Shot, options: Options3d, frames: usize) -> Vec<[f32; 3]> {
        for _ in 1..frames {
            d.raw(shot, options);
        }
        d.draw(shot, options)
    }
    on_each_backend(|gpu, packs| {
        let mut set = Set::new(AMBIENT);
        wall(&mut set);
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.draw(shot, lit());
        let lit_floor = after(&mut d, shot, on, 16);
        for (x, by) in [(-0.4, 0.1), (-0.2, 0.1), (0.0, 0.1), (0.3, 0.2)] {
            // the share of its light a matte face takes from the wall's place
            let away: f32 = x + 0.6;
            let top = (away * away + 1.0).sqrt();
            let share =
                ((1.0 / away).atan() - away / top * (1.0 / top).atan()) / core::f32::consts::PI;
            let (got, was) = (lit_floor[floor(x)], plain[floor(x)]);
            let want = share * (AMBIENT + SUN);
            near(
                got[0] - was[0],
                want,
                by * want,
                &format!("red light, x = {x}"),
            );
            near(got[1], was[1], 0.0005, "no green in it");
        }
        // it does not go round and grow
        let later = after(&mut d, shot, on, 60);
        for x in [-0.4, 0.0, 0.3] {
            near(
                later[floor(x)][0],
                lit_floor[floor(x)][0],
                0.015,
                "60 frames later",
            );
        }
        // smooth over the floor: a pixel is close to the mean of its neighbours
        for x in 0..40 {
            let k = floor(-0.2) + x;
            let mean = 0.5 * (later[k - 1][0] + later[k + 1][0]);
            near(later[k][0], mean, 0.004, "noise");
        }
        // without strength there is none, bit for bit
        let none = Options3d {
            bounce: Some(Bounce {
                strength: 0.0,
                ..Bounce::default()
            }),
            ..lit()
        };
        assert!(d.raw(shot, none) == d.raw(shot, lit()));

        // the tint of the look lies on the light once, not on each of its two ways
        let mut look = Look::default();
        look.set_grade(Srgba8::WHITE, 0.5, 1.0);
        let dim = after(&mut d, shot, Options3d { look, ..on }, 16);
        let k = floor(-0.2);
        near(2.0 * dim[k][0], lit_floor[k][0], 0.02, "in a dim look");

        // pictures for the probe in between leave what the frames gathered alone
        after(&mut d, shot, on, 16);
        let still = d.draw(shot, on)[k][0];
        let frame = Frame3d {
            scene: &d.set.scene,
            list: &d.set.list,
            view: shot.view(),
            time: 0.0,
            options: on,
            palette: None,
        };
        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        d.renderer.take_probe(&mut cmd, &frame, 32).unwrap();
        cmd.submit_and_wait().unwrap();
        near(d.draw(shot, on)[k][0], still, 0.02, "after a probe");

        // the camera steps aside: the light stays where it was
        after(&mut d, shot, on, 16);
        let aside = Shot::at(Vec3::new(0.35, 2.4, 2.3), 0.05, -0.75);
        let moved = d.draw(aside, on);
        for x in [-0.3, 0.0, 0.3] {
            let p = Vec3::new(x, 0.0, -0.3);
            let (was, is) = (lit_floor[shot.pixel(p)][0], moved[aside.pixel(p)][0]);
            near(is, was, 0.02, &format!("one frame after a step, x = {x}"));
        }
        // the sun goes: after ten frames a tenth of its light is left
        after(&mut d, shot, on, 16);
        d.set.scene.lights.sun = None;
        let dark = after(&mut d, shot, on, 40);
        d.set.sun(Vec3::new(-1.0, 0.0, 0.0), SUN, false);
        after(&mut d, shot, on, 40);
        d.set.scene.lights.sun = None;
        let trail = after(&mut d, shot, on, 10);
        let (was, is) = (lit_floor[floor(-0.2)][0], trail[floor(-0.2)][0]);
        let end = dark[floor(-0.2)][0];
        assert!(
            is - end < 0.13 * (was - end),
            "{was} -> {is}, ends at {end}"
        );

        // a white screen between wall and floor: behind it no red arrives
        let mut set = Set::new(AMBIENT);
        wall(&mut set);
        set.cuboid(
            Vec3::new(-0.25, 0.0, -1.6),
            Vec3::new(-0.2, 1.1, 1.0),
            WHITE,
        );
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.draw(shot, lit());
        let shut = after(&mut d, shot, on, 16);
        for x in [0.1, 0.3] {
            let (got, was) = (shut[floor(x)], plain[floor(x)]);
            // what the white screen sends on has as much green as red
            let red = (got[0] - was[0]) - (got[1] - was[1]);
            assert!(red < 0.01, "behind the screen, x = {x}: {red}");
        }

        // a black wall sends nothing, whatever the fog before it looks like
        let mut set = Set::new(0.5);
        wall(&mut set);
        set.quad(Vec3::new(-0.59, 0.0, -1.3), Z * 2.0, Y, [0; 3]);
        set.scene.lights.sun = None;
        let fog = Fog {
            start: 0.0,
            end: 6.0,
            min: 0.0,
            color: Srgba8::WHITE,
        };
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.draw(shot, Options3d { fog, ..lit() });
        let misty = after(&mut d, shot, Options3d { fog, ..on }, 16);
        let k = floor(-0.3);
        near(misty[k][0], plain[k][0], 0.002, "a black wall in fog");

        // a band that glows lights the floor and stays as it is
        let mut set = Set::new(AMBIENT);
        set.quad(Vec3::new(-2.0, 0.0, -4.0), X * 6.0, Z * 6.0, WHITE);
        set.round(
            Vec3::new(-0.2, 0.15, -0.6),
            Vec3::new(0.6, 0.15, -0.6),
            0.1,
            [0, 255, 0],
        );
        set.glow();
        let mut d = Drawer::new(gpu, packs, set);
        let plain = d.draw(shot, lit());
        let lights = after(&mut d, shot, on, 16);
        let before = shot.pixel(Vec3::new(0.2, 0.0, -0.4));
        let band = shot.pixel(Vec3::new(0.2, 0.22, -0.53));
        assert!(plain[band][1] > 0.9, "{:?}", plain[band]);
        assert_eq!(plain[band], lights[band], "the band");
        let gain = lights[before][1] - plain[before][1];
        assert!(gain > 0.1, "the floor before the band: {gain}");
        let red = lights[before][0] - plain[before][0];
        assert!(red < 0.05 * gain, "the band is green: {red}");

        let mut d = Drawer::new(gpu, packs, table());
        let look = Options3d {
            contact_shadows: Some(0.3),
            ..off_look()
        };
        d.look("bounce_off", LOOK, look);
        let look = Options3d {
            bounce: Some(Bounce::default()),
            ..look
        };
        d.look("bounce_first", LOOK, look);
        for _ in 0..12 {
            d.look("bounce_on", LOOK, look);
        }
    });
}

/// What the pictures to look at show: a stool, a man of capsules, pebbles, a red wall.
const LOOK: Shot = Shot {
    camera: Camera {
        position: Vec3::new(-0.3, 1.5, 2.3),
        yaw: 0.0,
        pitch: -0.42,
        fov_y: 55.0,
        near: 0.05,
        shift_x: 0.0,
        shift_y: 0.0,
    },
    size: (W, H),
};

fn off_look() -> Options3d {
    Options3d {
        background: Srgba8::rgb(120, 150, 190),
        shadow_res: 1024,
        shadow_half: 12.0,
        shadow_soft: 0.06,
        shadow_bias: 0.05,
        ..lit()
    }
}

/// The man's limbs: two ends and a radius.
const LIMBS: [(Vec3, Vec3, f32); 8] = [
    (
        Vec3::new(0.95, 0.08, 0.1),
        Vec3::new(0.95, 0.85, 0.05),
        0.07,
    ),
    (Vec3::new(1.2, 0.08, 0.0), Vec3::new(1.15, 0.85, 0.05), 0.07),
    (
        Vec3::new(0.95, 0.05, 0.1),
        Vec3::new(0.93, 0.05, 0.28),
        0.05,
    ),
    (Vec3::new(1.2, 0.05, 0.0), Vec3::new(1.22, 0.05, 0.18), 0.05),
    (
        Vec3::new(1.05, 0.95, 0.05),
        Vec3::new(1.05, 1.35, 0.05),
        0.15,
    ),
    (Vec3::new(0.85, 1.4, 0.05), Vec3::new(0.76, 0.8, 0.1), 0.045),
    (Vec3::new(1.25, 1.4, 0.05), Vec3::new(1.36, 0.8, 0.1), 0.045),
    (
        Vec3::new(1.05, 1.63, 0.05),
        Vec3::new(1.05, 1.68, 0.06),
        0.11,
    ),
];

fn table() -> Set {
    let mut set = Set::new(0.35);
    set.quad(
        Vec3::new(-4.0, 0.0, -2.0),
        X * 8.0,
        Z * 6.0,
        [200, 195, 185],
    );
    set.quad(
        Vec3::new(-4.0, 0.0, -2.0),
        X * 8.0,
        Y * 3.0,
        [210, 205, 200],
    );
    set.cuboid(
        Vec3::new(-2.6, 0.0, -2.0),
        Vec3::new(-2.4, 2.0, 0.6),
        [220, 40, 30],
    );
    // the stool
    let wood = [170, 120, 70];
    set.cuboid(
        Vec3::new(-0.7, 0.45, -0.7),
        Vec3::new(-0.2, 0.5, -0.2),
        wood,
    );
    for (x, z) in [
        (-0.68, -0.68),
        (-0.26, -0.68),
        (-0.68, -0.26),
        (-0.26, -0.26),
    ] {
        set.cuboid(
            Vec3::new(x, 0.0, z),
            Vec3::new(x + 0.04, 0.45, z + 0.04),
            wood,
        );
    }
    for (x, z, r) in [
        (0.1, 0.5, 0.04),
        (0.25, 0.7, 0.025),
        (-0.3, 0.6, 0.03),
        (0.4, 0.3, 0.05),
    ] {
        let at = Vec3::new(x, r * 0.8, z);
        set.round(at, at, r, [150, 150, 155]);
    }
    for (a, b, r) in LIMBS {
        set.round(a, b, r, [200, 170, 150]);
    }
    set.sun(Vec3::new(0.7, -1.0, -0.35), 0.75, true);
    set
}

/// Milliseconds of a frame with each feature, for a release build:
/// `cargo test --release -p knorke-integration --features gpu,pixel --test gpu_scene3d_shade -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn cost_of_large_pictures() {
    const FRAMES: usize = 200;
    let ao = |half_size, ambient_only, thickness| Options3d {
        ambient_occlusion: Some(AmbientOcclusion {
            half_size,
            ambient_only,
            thickness,
            ..AmbientOcclusion::default()
        }),
        ..off_look()
    };
    let contact = Options3d {
        contact_shadows: Some(0.3),
        ..off_look()
    };
    let bounce = Options3d {
        bounce: Some(Bounce::default()),
        ..off_look()
    };
    let cases = [
        ("nothing", off_look(), false),
        ("ambient occlusion", ao(false, false, 0.0), false),
        ("the same at half the size", ao(true, false, 0.0), false),
        ("with a thickness", ao(false, false, 0.15), false),
        ("the same at half the size", ao(true, false, 0.15), false),
        ("on the light around alone", ao(false, true, 0.0), false),
        ("contact shadows", contact, false),
        ("ten capsules", off_look(), true),
        ("bounced light", bounce, false),
    ];
    on_each_backend(|gpu, packs| {
        let mut d = Drawer::new(gpu, packs, table());
        let all: Vec<Capsule> = (0..10)
            .map(|k| LIMBS[k % LIMBS.len()])
            .map(|(a, b, radius)| Capsule {
                a,
                b,
                radius,
                soft: 0.15,
            })
            .collect();
        for size in [(1920, 1080), (3840, 2160)] {
            let shot = Shot { size, ..LOOK };
            let target = hdr_target(gpu, size.0, size.1);
            for (name, options, capsules) in cases {
                d.set.scene.capsules.clear();
                if capsules {
                    d.set.scene.capsules.extend(&all);
                }
                let mut ms: Vec<f64> = (0..FRAMES)
                    .map(|_| {
                        let frame = Frame3d {
                            scene: &d.set.scene,
                            list: &d.set.list,
                            view: shot.view(),
                            time: 0.0,
                            options,
                            palette: None,
                        };
                        let start = std::time::Instant::now();
                        draw_hdr(gpu, &mut d.renderer, &frame, &target);
                        start.elapsed().as_secs_f64() * 1000.0
                    })
                    .collect();
                ms.sort_by(f64::total_cmp);
                let (least, middle) = (ms[FRAMES / 10], ms[FRAMES / 2]);
                println!("{size:?} {name}: {least:.2} ms, median {middle:.2} ms");
            }
        }
    });
}
