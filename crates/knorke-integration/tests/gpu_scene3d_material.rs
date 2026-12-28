//! Materials of the GPU 3D renderer (3D-3 C7): a texture with a `Surface` mirrors the lights.
//! The CPU renderer has no materials, so there is no CPU picture to compare with; the test
//! checks what the shading must do on a floor under a lamp: a glossy floor shows a highlight a
//! rough one spreads out, a metal keeps no diffuse light, light levels keep the highlight, a
//! surface taken away gives the matte picture bit for bit, and both backends agree.
//! With an `Environment` the floor is lit by the sky and not by the ground, and a glossy
//! floor mirrors the sky most where the eye looks along it.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`). `KNORKE_SAVE=1` writes the pictures to the target's tmp folder.
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::on_each_backend;
use knorke_lighting::PointLight;
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Environment, Frame3d, Options3d, Renderer3d, Surface};
use knorke_scene3d::Wet;
use knorke_scene3d::textures::Finish;

use common::render3d::{draw, hdr_target};

const W: usize = common::W;
const H: usize = common::H;

/// An orange floor under a white lamp, seen at a flat angle so the lamp mirrors in it.
fn scene() -> (Scene3d, DrawList, Camera, i32) {
    let mut scene = Scene3d::new();
    let tex = scene
        .textures
        .add(Texture::from_rgba(1, 1, &[0xb0, 0x60, 0x30, 255]).unwrap());
    let v = |x: f32, z: f32| Vertex {
        x,
        y: 0.0,
        z,
        u: 0.0,
        v: 0.0,
    };
    let (a, b, c, d) = (v(-4.0, -8.0), v(4.0, -8.0), v(4.0, 2.0), v(-4.0, 2.0));
    let floor = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
    scene.lights.ambient = (Srgba8::WHITE, 0.1);
    scene.lights.create(PointLight {
        pos: Vec3::new(0.0, 1.5, -4.0),
        color: Srgba8::WHITE,
        strength: 1.0,
        radius: 12.0,
        flicker: 0.0,
        seed: 0,
        shadows: false,
        ..Default::default()
    });
    let mut list = DrawList::new();
    list.push(DrawItem::Mesh(floor, MeshDraw::new(tex, 1.0, false)));
    let cam = Camera {
        position: Vec3::new(0.0, 1.5, 3.0),
        pitch: -0.3,
        ..Camera::default()
    };
    (scene, list, cam, tex)
}

/// Sum of the colour channels per pixel.
fn sums(rgba: &[u8]) -> Vec<i32> {
    let px = rgba.as_chunks::<4>().0.iter();
    px.map(|p| i32::from(p[0]) + i32::from(p[1]) + i32::from(p[2]))
        .collect()
}

#[test]
fn surfaces_mirror_the_lamp() {
    let runs = on_each_backend(|gpu, packs| {
        let (mut scene, list, cam, tex) = scene();
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |name: &str, surface: Option<Surface>, levels: u32| {
            assert!(scene.textures.set_surface(tex, surface));
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    lighting: true,
                    light_levels: levels,
                    ..Options3d::default()
                },
                palette: None,
            };
            let got = draw(gpu, &mut r, &frame, &target);
            if std::env::var_os("KNORKE_SAVE").is_some() {
                let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                common::save_png(&dir.join(format!("r3d_material_{name}.png")), W, H, &got, 4);
            }
            got
        };
        let s = |roughness, metallic| {
            Some(Surface {
                roughness,
                metallic,
                ..Surface::default()
            })
        };
        let matte = shot("matte", None, 0);
        let glossy = shot("glossy", s(0.3, 0.0), 0);
        let rough = shot("rough", s(0.8, 0.0), 0);
        let metal = shot("metal", s(0.3, 1.0), 0);
        let stepped = shot("stepped", s(0.3, 0.0), 4);
        let matte_stepped = shot("matte_stepped", None, 4);
        assert_eq!(
            shot("matte", None, 0),
            matte,
            "no surface: the matte picture"
        );

        let (m, g, ro, me) = (sums(&matte), sums(&glossy), sums(&rough), sums(&metal));
        let gain = |a: &[i32], b: &[i32]| a.iter().zip(b).map(|(a, b)| a - b).max().unwrap();
        let (glossy_peak, rough_peak) = (gain(&g, &m), gain(&ro, &m));
        assert!(glossy_peak >= 90, "a highlight: {glossy_peak}");
        assert!(
            (6..glossy_peak).contains(&rough_peak),
            "a rough floor spreads it out: {rough_peak} of {glossy_peak}"
        );
        for (name, with) in [("glossy", &g), ("rough", &ro)] {
            let lost = gain(&m, with);
            assert!(lost <= 1, "{name} only adds light: {lost}");
        }
        // under the lamp the matte floor is brightest (diffuse light); the metal has none there
        let under = (0..m.len()).max_by_key(|&k| m[k]).unwrap();
        let (dark, lit) = (me[under], m[under]);
        assert!(
            dark * 10 < lit * 7,
            "metal has no diffuse light: {dark} of {lit}"
        );
        assert!(gain(&me, &m) >= 90, "but the highlight");
        let stepped_peak = gain(&sums(&stepped), &sums(&matte_stepped));
        assert!(stepped_peak >= 90, "light levels keep it: {stepped_peak}");
        (glossy, metal, stepped)
    });
    if let [vulkan, d3d12] = &runs[..] {
        let pairs = [
            (&vulkan.0, &d3d12.0),
            (&vulkan.1, &d3d12.1),
            (&vulkan.2, &d3d12.2),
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

#[test]
fn the_environment_lights_and_mirrors() {
    let color = Srgba8::from_rgb_u32;
    let sky = Environment {
        zenith: color(0x40_70_ff),
        horizon: color(0xff_ff_ff),
        ground: color(0x00_00_00),
        strength: 1.0,
    };
    let runs = on_each_backend(|gpu, packs| {
        let (mut scene, list, cam, tex) = scene();
        // only the environment lights the floor
        scene.lights = Default::default();
        scene.lights.ambient = (Srgba8::WHITE, 0.1);
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |name: &str, surface: Option<Surface>, environment| {
            assert!(scene.textures.set_surface(tex, surface));
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    lighting: true,
                    environment,
                    ..Options3d::default()
                },
                palette: None,
            };
            let got = draw(gpu, &mut r, &frame, &target);
            if std::env::var_os("KNORKE_SAVE").is_some() {
                let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
                common::save_png(
                    &dir.join(format!("r3d_environment_{name}.png")),
                    W,
                    H,
                    &got,
                    4,
                );
            }
            got
        };
        let glossy = Some(Surface {
            roughness: 0.15,
            metallic: 0.0,
            ..Surface::default()
        });
        let total = |rgba: &[u8]| sums(rgba).iter().map(|&s| i64::from(s)).sum::<i64>();
        let ambient = shot("ambient", None, None);
        let lit = shot("sky", None, Some(sky));
        // the floor faces the sky: bright under it, dark with the colours swapped
        let swapped = Environment {
            zenith: sky.ground,
            horizon: sky.ground,
            ground: sky.zenith,
            ..sky
        };
        let below = shot("below", None, Some(swapped));
        // the pictures are sRGB: five times the light is about twice the value
        assert!(
            2 * total(&lit) > 3 * total(&ambient),
            "the sky lights the floor"
        );
        assert!(
            total(&lit) > 20 * total(&below).max(1),
            "the ground does not"
        );
        // off again: the ambient picture bit for bit
        assert_eq!(shot("ambient", None, None), ambient);

        // a glossy floor mirrors the sky; far away, seen along the floor, more than near the eye
        let mirror = shot("mirror", glossy, Some(sky));
        let (m, l) = (sums(&mirror), sums(&lit));
        let floor: Vec<usize> = (0..l.len()).filter(|&k| l[k] > 0).collect();
        let (far, near) = (floor[W / 2], floor[floor.len() - W / 2]);
        let gain = |k: usize| m[k] - l[k];
        assert!(floor.iter().all(|&k| gain(k) >= -1), "it only adds light");
        assert!(gain(far) >= 40, "the far floor mirrors: {}", gain(far));
        assert!(
            gain(far) > 2 * gain(near),
            "{} to {}",
            gain(far),
            gain(near)
        );
        (lit, mirror)
    });
    if let [vulkan, d3d12] = &runs[..] {
        for (k, (a, b)) in [(&vulkan.0, &d3d12.0), (&vulkan.1, &d3d12.1)]
            .into_iter()
            .enumerate()
        {
            let report = compare_rgba8(a, b, W as u32, H as u32, &[], &ParityBudget::LIT3D);
            let report = report.expect("same size");
            assert!(
                report.within(&ParityBudget::LIT3D),
                "picture {k}: Vulkan and D3D12 differ: {report:?}"
            );
        }
    }
}

/// A wall lit from the upper right, with a normal map of one direction. Red leans it along u,
/// green against v (up), as in glTF.
#[test]
fn a_normal_map_leans_the_surface() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // the light on the wall with the map's red and green, u from left to right or back
        let light = |red: u8, green: u8, mirrored: bool, behind: bool| {
            let mut scene = Scene3d::new();
            let gray = Texture::from_rgba(1, 1, &[128, 128, 128, 255]).unwrap();
            let gray = scene.textures.add(gray.smoothed());
            let map = Texture::from_rgba(1, 1, &[red, green, 230, 255]).unwrap();
            let map = scene.textures.add(map.smoothed());
            assert!(scene.textures.set_relief(gray, Some((map, 3))));
            let v = |x: f32, y: f32| Vertex {
                x,
                y,
                z: -4.0,
                u: if mirrored { 1.0 - x } else { x },
                v: 1.0 - y,
            };
            let (a, b, c, d) = (v(-3.0, 3.0), v(3.0, 3.0), v(3.0, -3.0), v(-3.0, -3.0));
            let (corners, out) = if behind {
                ([a, c, b, a, d, c], -1.0)
            } else {
                ([a, b, c, a, c, d], 1.0)
            };
            let wall = Mesh::new(&corners).with_vertex_normals(vec![Vec3::new(0.0, 0.0, out); 6]);
            let wall = scene.meshes.insert(wall);
            scene.lights.ambient = (Srgba8::WHITE, 0.05);
            scene.lights.create(PointLight {
                pos: Vec3::new(4.0, 4.0, 0.0),
                color: Srgba8::WHITE,
                strength: 1.0,
                radius: 20.0,
                flicker: 0.0,
                seed: 0,
                shadows: false,
                ..Default::default()
            });
            let mut list = DrawList::new();
            list.push(DrawItem::Mesh(wall, MeshDraw::new(gray, 1.0, false)));
            let cam = Camera::default();
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&cam, W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    lighting: true,
                    ..Options3d::default()
                },
                palette: None,
            };
            // a renderer of its own: it knows the textures of one scene
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let got = sums(&draw(gpu, &mut r, &frame, &target));
            got[H / 2 * W + W / 2]
        };
        let flat = light(128, 128, false, false);
        assert!(flat > 30, "the lamp reaches the wall: {flat}");
        let (more, less) = (flat + 10, flat - 10);
        assert!(light(200, 128, false, false) > more, "red leans it right");
        assert!(light(56, 128, false, false) < less, "or left");
        assert!(light(128, 200, false, false) > more, "green leans it up");
        assert!(light(128, 56, false, false) < less, "or down");
        assert!(light(200, 128, true, false) < less, "along u, not x");
        assert!(
            light(200, 128, false, true) < less,
            "pressed in from behind"
        );
        assert!(light(128, 200, false, true) < less, "also upwards");
    });
}

/// A wall of dark cloth on the left and a band on the right (`Finish::Reflector`, `Finish::Glow`): the one sends a
/// lamp's light back to the lamp only, the other shines without any.
#[test]
fn bands_send_light_back_or_shine() {
    let v = Vec3::new;
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // what cloth and band show, in the light of a lamp at `lamp`
        let shot = |finish: Finish, lamp: Option<Vec3>| {
            let mut scene = Scene3d::new();
            scene.lights.ambient = (Srgba8::WHITE, 0.0);
            let texels = [[90, 90, 90, 128], [20, 120, 160, 255]].concat();
            let texture = Texture::from_rgba(2, 1, &texels).unwrap().smoothed();
            let texture = scene.textures.add(texture);
            let surface = Surface {
                roughness: 0.8,
                metallic: 0.0,
                finish,
                ..Surface::default()
            };
            assert!(scene.textures.set_surface(texture, Some(surface)));
            if let Some(pos) = lamp {
                scene.lights.create(PointLight {
                    pos,
                    color: Srgba8::WHITE,
                    strength: 0.5,
                    radius: 20.0,
                    flicker: 0.0,
                    seed: 0,
                    shadows: false,
                    ..Default::default()
                });
            }
            let corner = |x: f32, y: f32| Vertex {
                x: 2.0 * x,
                y: 2.0 * y,
                z: -2.0,
                u: 0.5 + 0.5 * x,
                v: 0.5,
            };
            let [a, b, c, d] = [
                corner(-1.0, 1.0),
                corner(1.0, 1.0),
                corner(1.0, -1.0),
                corner(-1.0, -1.0),
            ];
            let mesh =
                Mesh::new(&[a, b, c, a, c, d]).with_vertex_normals(vec![v(0.0, 0.0, 1.0); 6]);
            let mesh = scene.meshes.insert(mesh);
            let mut list = DrawList::new();
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&Camera::default(), W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    lighting: true,
                    // must not take the cloth's alpha for holes
                    soft_cutouts: true,
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let picture = draw(gpu, &mut r, &frame, &target);
            // 60 degrees from top to bottom, the wall two metres away
            let at = |x: f32| {
                let x = W as f32 * 0.5 + x / 2.0 * (H as f32 * 0.5 * 3.0_f32.sqrt());
                let k = 4 * (H / 2 * W + x as usize);
                [picture[k], picture[k + 1], picture[k + 2]]
            };
            [at(-1.0), at(1.0)]
        };
        let beside = Some(v(4.0, 0.0, 0.0));
        let [cloth, band] = shot(Finish::Reflector, Some(v(0.0, 0.1, 0.0)));
        assert!(band[0] > 200, "the lamp beside the eye: {band:?}");
        assert!(cloth[0] < 100 && cloth[0] > 20, "cloth is cloth: {cloth:?}");
        let [_, band] = shot(Finish::Reflector, beside);
        assert!(band[0] < 60, "a lamp to the side: {band:?}");
        let [cloth, band] = shot(Finish::Glow, None);
        assert!(cloth[2] < 3, "cloth in the dark: {cloth:?}");
        assert!(
            band[2] > 160 && band[0] < 40,
            "a band in its colour: {band:?}"
        );
        let [_, band] = shot(Finish::Reflector, None);
        assert!(band[2] < 3, "no light, nothing to send back: {band:?}");

        // the threads of cloth catch light that grazes them; from in front it is duller than paint
        let [front, grazing] = [v(-1.0, 0.0, 0.0), v(-0.2, 0.0, -1.85)].map(|lamp| {
            let [plain, cloth] = [Finish::Plain, Finish::Cloth].map(|f| shot(f, Some(lamp))[0][0]);
            assert!(plain > 20 && cloth > 20, "{plain} {cloth}");
            f32::from(cloth) / f32::from(plain)
        });
        assert!(front < 0.95 && grazing > front + 0.03, "{front} {grazing}");
    });
}

/// A cloth without a surface of its own, wet from the middle down: darker there, unchanged above, and dry it is the
/// picture as before.
#[test]
fn wet_cloth_is_darker_as_far_up_as_it_is_wet() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        let tex = Texture::from_rgba(1, 1, &[180, 150, 120, 255]).unwrap();
        let tex = scene.textures.add(tex);
        scene.lights.ambient = (Srgba8::WHITE, 0.7);
        // in fine rows, for how wet it is goes from point to point
        let v = |x: i32, y: i32| Vertex {
            x: x as f32 * 2.0,
            y: y as f32 * 0.05,
            z: -3.0,
            u: 0.0,
            v: 0.0,
        };
        let rows = (-30..30).flat_map(|y| {
            let [a, b, c, d] = [v(-1, y), v(1, y), v(1, y + 1), v(-1, y + 1)];
            // its front faces the eye
            [a, c, b, a, d, c]
        });
        let rows: Vec<_> = rows.collect();
        let normals = vec![Vec3::new(0.0, 0.0, 1.0); rows.len()];
        let cloth = scene
            .meshes
            .insert(Mesh::new(&rows).with_vertex_normals(normals));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |wet: Wet| {
            let mut list = DrawList::new();
            let how = MeshDraw {
                wet,
                ..MeshDraw::new(tex, 1.0, false)
            };
            list.push(DrawItem::Mesh(cloth, how));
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
            draw(gpu, &mut r, &frame, &target)
        };
        let dry = shot(Wet::default());
        let wet = shot(Wet {
            to: 0.0,
            much: 1.0,
            ..Wet::default()
        });
        let damp = shot(Wet {
            to: 0.0,
            much: 0.3,
            ..Wet::default()
        });
        let light = |p: &[u8], y: usize| sums(p)[y * W + W / 2];
        let (above, below) = (H / 2 - H / 6, H / 2 + H / 6);
        assert_eq!(light(&wet, above), light(&dry, above));
        let [d, m, w] = [&dry, &damp, &wet].map(|p| light(p, below));
        assert!(w + 60 < d && w < m && m < d, "{d} dry, {m} damp, {w} wet");
        assert!(
            shot(Wet {
                to: 9.0,
                much: 0.0,
                ..Wet::default()
            }) == dry,
            "not wet at all"
        );
    });
}

/// The same GPU mesh may be drawn on actors with different expressions.
/// A face control must not change its shared texture or unrelated materials.
#[test]
fn face_response_is_per_draw_and_material() {
    use knorke_scene3d::FaceLight;
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 0.4);
        let mut texels = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                let d = (x - 32) * (x - 32) + (y - 32) * (y - 32);
                let v = if d < 25 { 18 } else { 160 };
                texels.extend_from_slice(&[v, v, v, 255]);
            }
        }
        let texture = scene
            .textures
            .add(Texture::from_rgba(64, 64, &texels).unwrap().smoothed());
        // a face keeps its normal map while it blushes
        let map = Texture::from_rgba(1, 1, &[200, 128, 230, 255]).unwrap();
        let map = scene.textures.add(map.smoothed());
        assert!(scene.textures.set_relief(texture, Some((map, 1))));
        scene.lights.create(PointLight {
            pos: Vec3::new(1., 0., 0.),
            color: Srgba8::WHITE,
            strength: 0.5,
            radius: 5.,
            flicker: 0.,
            seed: 0,
            shadows: false,
            cone: None,
            ..Default::default()
        });
        let corner = |u: f32, v: f32| Vertex {
            x: (u - 0.5) * 0.20,
            y: (0.5 - v) * 0.20,
            z: -0.22,
            u,
            v,
        };
        let [a, b, c, d] = [
            corner(0., 0.),
            corner(1., 0.),
            corner(1., 1.),
            corner(0., 1.),
        ];
        let mesh =
            Mesh::new(&[a, b, c, a, c, d]).with_vertex_normals(vec![Vec3::new(0., 0., 1.); 6]);
        let mesh = scene.meshes.insert(mesh);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |finish, face| {
            scene.textures.set_surface(
                texture,
                Some(Surface {
                    roughness: 0.5,
                    metallic: 0.,
                    finish,
                    ..Surface::default()
                }),
            );
            let mut list = DrawList::new();
            list.push(DrawItem::Mesh(
                mesh,
                MeshDraw {
                    face,
                    ..MeshDraw::new(texture, 1., false)
                },
            ));
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&Camera::default(), W, H, 0.),
                time: 0.,
                options: Options3d {
                    lighting: true,
                    ..Options3d::default()
                },
                palette: None,
            };
            draw(gpu, &mut r, &frame, &target)
        };
        let default = FaceLight::default();
        let flush = FaceLight {
            cheeks: [Vec3::new(a.x, a.y, a.z), Vec3::new(c.x, c.y, c.z)],
            flush: 1.,
            ..default
        };
        let pupil = FaceLight {
            pupil: 1.,
            ..default
        };
        let different = |a: &[u8], b: &[u8]| a.iter().zip(b).any(|(&s, &t)| s.abs_diff(t) > 3);
        let skin = shot(Finish::Skin, default);
        assert!(different(&skin, &shot(Finish::Skin, flush)));
        assert!(skin == shot(Finish::Skin, default));
        let eye = shot(Finish::Eye, default);
        assert!(different(&eye, &shot(Finish::Eye, pupil)));
        assert!(eye == shot(Finish::Eye, default));
        assert!(shot(Finish::Plain, default) == shot(Finish::Plain, flush));
    });
}
