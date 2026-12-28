//! Tools of the GPU 3D renderer: its pipelines built ahead of the first picture.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use knorke_gpu::test_support::{on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, ShaderPacks, global_live_gpu_objects};
use knorke_lighting::Sun;
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{
    BLEND_ADD, BLEND_ALPHA, Camera, DrawItem, DrawList, Mesh, MeshDraw, Palette, Scene3d, Vec3,
    Vertex,
};
use knorke_render3d::{
    AmbientOcclusion, Exposure, Film, Focus, Frame3d, Mist, Options3d, Outlines, Probe, Renderer3d,
};
use knorke_scene3d::{Sea, Skin, Sky, Stain};

use common::render3d::{draw_hdr, hdr_target};

const W: usize = 320;
const H: usize = 200;

/// Two triangles from `at` along `right` and `up`, its front to the side they turn round to.
fn board(at: Vec3, right: Vec3, up: Vec3) -> Mesh {
    let corner = |u: f32, v: f32| {
        let p = at + right * u + up * v;
        Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u,
            v: 1.0 - v,
        }
    };
    let [a, b, c, d] = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].map(|(u, v)| corner(u, v));
    Mesh::new(&[a, d, c, a, c, b])
}

/// A sunlit floor with a wall, a posed board, two panes and a stain.
fn yard() -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    let mut list = DrawList::new();
    let texels = [
        200, 190, 180, 255, 90, 60, 50, 255, 90, 60, 50, 255, 200, 190, 180, 255,
    ];
    let texture = scene
        .textures
        .add(Texture::from_rgba(2, 2, &texels).unwrap());
    scene.lights.ambient = (Srgba8::WHITE, 0.2);
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(-0.4, -0.8, -1.0),
        color: Srgba8::WHITE,
        strength: 0.8,
        shadows: true,
    });
    let at = Vec3::new;
    let solid = MeshDraw::new(texture, 1.0, false);
    let floor = board(at(-4., 0., 3.), at(8., 0., 0.), at(0., 0., -6.));
    let wall = board(at(-4., 0., -3.), at(8., 0., 0.), at(0., 3., 0.));
    for mesh in [floor, wall] {
        list.push(DrawItem::Mesh(scene.meshes.insert(mesh), solid));
    }
    let body = board(at(-1.5, 0., 0.), at(1., 0., 0.), at(0., 1., 0.))
        .with_skin(Skin::new(vec![[0; 4]; 6], vec![[1.0, 0.0, 0.0, 0.0]; 6]));
    let body = scene.meshes.insert(body);
    let mut posed = Mesh::posed(body);
    posed.set_pose([[[0.0, 0.0, 0.0, 1.0], [0.0; 4]]]);
    list.push(DrawItem::Mesh(scene.meshes.insert(posed), solid));
    for (x, blend) in [(0.0, BLEND_ALPHA), (1.0, BLEND_ADD)] {
        let pane = board(at(x, 0., 0.5), at(0.8, 0., 0.), at(0., 1., 0.));
        let how = MeshDraw {
            blend,
            alpha: 0.5,
            ..solid
        };
        list.push(DrawItem::Mesh(scene.meshes.insert(pane), how));
    }
    scene.stains.push(Stain {
        at: at(0., 0., 1.),
        radius: 0.4,
        color: Srgba8::rgb(120, 20, 20),
        ..Stain::default()
    });
    (scene, list)
}

fn view() -> View {
    let camera = Camera {
        position: Vec3::new(0.0, 1.4, 4.0),
        pitch: -0.15,
        ..Camera::default()
    };
    View::new(&camera, W, H, 0.0)
}

/// Everything over the picture that has a pipeline of its own.
fn all() -> Options3d {
    Options3d {
        lighting: true,
        shadow_half: 6.0,
        ambient_occlusion: Some(AmbientOcclusion::default()),
        mist: Some(Mist::default()),
        sea: Some(Sea::default()),
        sky: Some(Sky::default()),
        exposure: Some(Exposure::default()),
        focus: Some(Focus {
            distance: 4.0,
            blur: 0.02,
        }),
        film: Some(Film {
            rim: 0.3,
            grain: 0.05,
        }),
        reflections: true,
        probe: Some(Probe {
            room: None,
            strength: 1.0,
        }),
        outlines: Some(Outlines::default()),
        quantize: true,
        ..Options3d::default()
    }
}

/// The tests of this file take turns: they count what the process holds on the GPU and measure.
static TURN: Mutex<()> = Mutex::new(());

fn on_both(test: impl for<'d> Fn(Gpu<'d>, &ShaderPacks)) {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let runs = on_each_backend(test);
    println!("backends: {}", runs.len());
}

fn palette() -> Option<Palette> {
    Palette::new(&[0, 0, 0, 90, 60, 50, 200, 190, 180, 255, 255, 255])
}

#[test]
fn a_warm_renderer_builds_no_pipeline_for_a_frame() {
    on_both(warmed);
}

fn warmed<'d>(gpu: Gpu<'d>, packs: &ShaderPacks) {
    let target = hdr_target(gpu, W, H);
    let format = target.desc().format;
    let (scene, list) = yard();
    let palette = palette();
    let frame = |options| Frame3d {
        scene: &scene,
        list: &list,
        view: view(),
        time: 0.0,
        options,
        palette: palette.as_ref(),
    };
    let first = |r: &mut Renderer3d<'d>, options: Options3d| {
        let start = Instant::now();
        if options.probe.is_some() {
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.take_probe(&mut cmd, &frame(options), 32).expect("probe");
            cmd.submit_and_wait().unwrap();
        }
        draw_hdr(gpu, r, &frame(options), &target);
        let took = start.elapsed();
        (took, read_texture(gpu, target.texture_ref()))
    };
    let new = || Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let mut r = new();
    assert_eq!(r.pipelines(), 0);
    let mut steps = 0;
    let start = Instant::now();
    let mut longest = start.elapsed();
    loop {
        let (step, before) = (Instant::now(), r.pipelines());
        let done = r.warm(&all(), format, 4).expect("warm");
        longest = longest.max(step.elapsed());
        assert!(r.pipelines() - before <= 4);
        if done {
            break;
        }
        assert!(r.pipelines() > before, "every call gets on");
        steps += 1;
    }
    let (warming, built) = (start.elapsed(), r.pipelines());
    assert!(steps >= built / 4 - 1, "{steps} steps for {built}");
    assert!(r.warm(&all(), format, 1).expect("warm") && r.pipelines() == built);

    let (warm, picture) = first(&mut r, all());
    assert_eq!(r.pipelines(), built, "nothing was left to build");

    let (cold, same) = first(&mut new(), all());
    assert!(same == picture, "the same picture");

    // warming in the middle of a game leaves its things alone
    let mut plain = new();
    let options = Options3d {
        lighting: true,
        ..Options3d::default()
    };
    let (_, before) = first(&mut plain, options);
    plain.warm(&all(), format, usize::MAX).expect("warm");
    assert!(first(&mut plain, options).1 == before);
    assert_eq!(plain.stats().mesh_uploads, 0);
    println!(
        "{built} pipelines in {warming:?}, at most {longest:?} for 4; first picture {warm:?}, of a new renderer {cold:?}"
    );
}

#[test]
fn the_memory_list_holds_every_texture_and_buffer() {
    on_both(listed);
}

fn listed<'d>(gpu: Gpu<'d>, packs: &ShaderPacks) {
    let target = hdr_target(gpu, W, H);
    let (scene, list) = yard();
    let palette = palette();
    let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    assert!(r.memory().is_empty());
    // the pipelines count as objects too
    r.warm(&all(), target.desc().format, usize::MAX)
        .expect("warm");
    let before = global_live_gpu_objects();
    let frame = Frame3d {
        scene: &scene,
        list: &list,
        view: view(),
        time: 0.0,
        options: all(),
        palette: palette.as_ref(),
    };
    draw_hdr(gpu, &mut r, &frame, &target);
    let memory = r.memory();
    // a buffer that the host writes has a transfer buffer besides
    let listed: u32 = memory.iter().map(|m| 1 + u32::from(m.staging > 0)).sum();
    assert_eq!(global_live_gpu_objects() - before, listed);

    assert!(memory.is_sorted_by(|a, b| a.bytes >= b.bytes));
    let one = |name| {
        let mut named = memory.iter().filter(|m| m.name == name);
        let first = *named.next().unwrap_or_else(|| panic!("no {name}"));
        assert!(named.next().is_none(), "two {name}");
        first
    };
    assert_eq!(one("depth").bytes, 320 * 200 * 4);
    assert_eq!(one("picture before the look pass").bytes, 320 * 200 * 8);
    let texture = one("sun shadow map").texture.expect("a texture");
    assert_eq!(
        (texture.width, one("sun shadow map").bytes),
        (512, 512 * 512 * 4)
    );
    for m in &memory {
        println!("{:>9} {:>8} {}", m.bytes, m.staging, m.name);
    }
}
