//! Materials of the GPU 3D renderer (3D-3 C7): a texture with a `Surface` mirrors the lights.
//! The CPU renderer has no materials, so there is no CPU picture to compare with; the test
//! checks what the shading must do on a floor under a lamp: a glossy floor shows a highlight a
//! rough one spreads out, a metal keeps no diffuse light, light levels keep the highlight, a
//! surface taken away gives the matte picture bit for bit, and both backends agree.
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
use knorke_render3d::{Frame3d, Options3d, Renderer3d, Surface};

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
