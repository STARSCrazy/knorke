//! Sea and sky of the GPU 3D renderer (3D-3 C23): water from the shore to the horizon, sand that shows through it only
//! where it is shallow, dry land as without a sea, waves that run with the time of the frame.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::test_support::on_each_backend;
use knorke_math::{Srgba8, Vec2};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, Renderer3d, Sea, Shore, Sky};
use knorke_scene3d::light::Sun;
use knorke_scene3d::sea::{Moment, Swell};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;

const SHORE: Shore = Shore {
    at: Vec2::ZERO,
    out: Vec2::new(0.0, -1.0),
    slope: 0.06,
    breakers: 0.6,
    seconds: 6.5,
    runs: 2.5,
};

/// Red ground along [`SHORE`], 40 metres to each side, up the land and into the water.
fn coast() -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    scene.lights.ambient = (Srgba8::WHITE, 0.4);
    scene.lights.sun = Some(Sun {
        // low from the side: no glitter for who looks down
        dir: Vec3::new(0.8, -0.5, 0.2),
        color: Srgba8::WHITE,
        strength: 1.0,
        shadows: false,
        ..Default::default()
    });
    let red = Texture::from_rgba(1, 1, &[220, 60, 40, 255]).unwrap();
    let red = scene.textures.add(red);
    let at = |x: i32, z: i32| {
        let (x, z) = (x as f32, z as f32);
        Vertex {
            x,
            y: SHORE.ground(Vec2::new(x, z)),
            z,
            u: 0.0,
            v: 0.0,
        }
    };
    let mut ground = Vec::new();
    for z in -40..40 {
        for x in -40..40 {
            let [a, b, c, d] = [at(x, z), at(x, z + 1), at(x + 1, z + 1), at(x + 1, z)];
            ground.extend([a, b, c, a, c, d]);
        }
    }
    let mut list = DrawList::new();
    let mesh = scene.meshes.insert(Mesh::new(&ground));
    list.push(DrawItem::Mesh(mesh, MeshDraw::new(red, 1.0, false)));
    (scene, list)
}

/// Mean colour of the rows `from..to` of a picture.
fn rows(picture: &[u8], from: usize, to: usize) -> [f32; 3] {
    let px = picture[4 * W * from..4 * W * to].as_chunks::<4>().0;
    let n = px.len() as f32;
    [0, 1, 2].map(|c| px.iter().map(|p| f32::from(p[c])).sum::<f32>() / n)
}

#[test]
fn the_sea_runs_from_the_shore_to_the_horizon() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let (scene, list) = coast();
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let mut shot = |sea: Option<Sea>, sky: Option<Sky>, eye: Vec3, pitch: f32, time: f64| {
            let camera = Camera {
                position: eye,
                pitch,
                ..Camera::default()
            };
            let options = Options3d {
                background: Srgba8::rgb(200, 220, 240),
                lighting: true,
                sea,
                sky,
                ..Options3d::default()
            };
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&camera, W, H, 0.0),
                time,
                options,
                palette: None,
            };
            draw(gpu, &mut r, &frame, &target)
        };
        let wet_sea = Sea {
            shore: Some(SHORE),
            ..Sea::default()
        };
        let sea = Some(wet_sea);
        // from the beach over the water, the horizon in the middle
        let beach = Vec3::new(0.0, 2.5, 8.0);
        let dry = shot(None, None, beach, 0.0, 3.0);
        let wet = shot(sea, None, beach, 0.0, 3.0);
        let half = H / 2;
        assert!(
            wet[..4 * W * (half - 1)] == dry[..4 * W * (half - 1)],
            "the sky stays"
        );
        let ([r, _, b], [sky, ..]) = (rows(&wet, half + 2, half + 8), rows(&wet, 10, half - 5));
        assert!(
            b > r + 40.0 && r < sky - 40.0,
            "blue to the horizon: {r} {b}, sky {sky}"
        );
        assert!(
            shot(sea, None, beach, 0.0, 3.0) == wet,
            "the same time, the same sea"
        );
        assert!(shot(sea, None, beach, 0.0, 3.5) != wet, "it moves");

        // straight down: dry land, a hand deep, and where no ground shows
        let down = |shot: &[u8]| rows(shot, half - 20, half + 20);
        let over = |z| Vec3::new(0.0, 6.0, z);
        let pitch = -1.55;
        let land = shot(sea, None, over(20.0), pitch, 3.0);
        assert!(
            land == shot(None, None, over(20.0), pitch, 3.0),
            "land is land"
        );
        let shallow = down(&shot(sea, None, over(-5.0), pitch, 3.0));
        let deep_shot = shot(sea, None, over(-36.0), pitch, 3.0);
        let deep = down(&deep_shot);
        assert!(shallow[0] > 1.5 * deep[0], "{shallow:?} {deep:?}");
        let blue = |[r, _, b]: [f32; 3]| b / r;
        assert!(blue(deep) > 2.0 * blue(shallow), "{shallow:?} {deep:?}");
        // the very middle like the water around it: no hole below the eye
        let middle = 4 * (W * half + W / 2);
        let [r, _, b, _] = deep_shot[middle..middle + 4] else {
            unreachable!()
        };
        let there = f32::from(b) / f32::from(r);
        assert!(there > 0.8 * blue(deep), "{r} {b} in {deep:?}");

        // from under water: what is near still shows its red, far off there is only blue, and
        // straight up the bright sky
        let diver = Vec3::new(0.0, -0.9, -30.0);
        let under = shot(sea, None, diver, -0.5, 3.0);
        let (near, far) = (rows(&under, H - 20, H), rows(&under, 0, 20));
        assert!(blue(far) > 1.5 * blue(near), "{near:?} {far:?}");
        let up = down(&shot(sea, None, diver, 1.5, 3.0));
        assert!(up[0] > 1.3 * far[0], "{up:?} {far:?}");

        // with the lens half in the water: the sky above, water below
        let moment = Moment::new(&wet_sea, &Swell::new(wet_sea.wind, wet_sea.to), 3.0);
        let level = moment.at(Vec2::new(0.0, -30.0)).level;
        let split = shot(sea, None, Vec3::new(0.0, level, -30.0), 0.0, 3.0);
        let (top, low) = (rows(&split, 0, H / 4), rows(&split, H - H / 4, H));
        assert!(blue(low) > 1.5 * blue(top), "{top:?} {low:?}");

        // the open sea needs no ground, and the sky touches neither it nor the land
        let open = shot(
            Some(Sea::default()),
            None,
            Vec3::new(0.0, 5.0, 500.0),
            0.0,
            3.0,
        );
        assert!(rows(&open, H - 30, H)[2] > 1.3 * rows(&open, H - 30, H)[0]);
        let clouds = Sky {
            clouds: 0.8,
            ..Sky::default()
        };
        let cloudy = shot(None, Some(clouds), beach, 0.3, 3.0);
        let clear = shot(None, None, beach, 0.3, 3.0);
        assert!(cloudy != clear, "clouds");
        let ground = 4 * W * (H - 12);
        assert!(cloudy[ground..] == clear[ground..], "only the sky");
    });
}
