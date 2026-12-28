//! Tools of the GPU 3D renderer: pipelines built ahead of the first picture, the list of its memory
//! and stills, the mean of many samples of one frame.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]
#![allow(clippy::disallowed_methods, reason = "measures what it prints")]

mod common;

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, ShaderPacks, global_live_gpu_objects};
use knorke_lighting::{PointLight, Sun};
use knorke_math::{Srgba8, Vec2};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{
    BLEND_ADD, BLEND_ALPHA, Camera, DrawItem, DrawList, Mesh, MeshDraw, Palette, Scene3d, Vec3,
    Vertex,
};
use knorke_render3d::{
    Air, AmbientOcclusion, Bounce, Clouds, Exposure, Film, Flare, Focus, Frame3d, Memory3d, Mist,
    Options3d, Outlines, Probe, Renderer3d, Room, Still, Stills,
};
use knorke_scene3d::look::Look;
use knorke_scene3d::textures::Glow;
use knorke_scene3d::{
    Capsule, Crowd, FogBank, Heights, Layers, Placement, Ribbon, RibbonPoint, Sea, Skin, Sky,
    Stain, Swarm, Terrain,
};

use common::render3d::{draw_hdr, encode, hdr_target};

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
        ..Default::default()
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

/// `yard` with one of everything that has pipelines or buffers of its own.
fn full() -> (Scene3d, DrawList) {
    let (mut scene, mut list) = yard();
    let at = Vec3::new;
    let solid = MeshDraw::new(0, 1.0, false);
    let blade = board(at(0., 0., 0.), at(0.1, 0., 0.), at(0., 0.4, 0.));
    let blade = scene.meshes.insert(blade);
    let grass = Crowd::new(blade, [Placement::new(at(-2., 0., 1.))]);
    list.push(DrawItem::Crowd(scene.crowds.insert(grass), solid));
    let swarm = Swarm {
        count: 20,
        at: at(0., 1., 0.),
        ..Swarm::default()
    };
    list.push(DrawItem::Swarm(scene.swarms.insert(swarm)));
    let points = [-1.0, 1.0].map(|x| RibbonPoint {
        at: at(x, 1.5, -1.),
        width: 0.2,
        color: Srgba8::WHITE,
    });
    let ribbon = Ribbon {
        points: points.to_vec(),
        ..Ribbon::default()
    };
    list.push(DrawItem::Ribbon(scene.ribbons.insert(ribbon)));
    let hill = Heights::new(Vec2::new(-8.0, -20.0), 4.0, [5, 5], |_, _| 0.1);
    let shares = scene.textures.add(hill.paint(|_, _| [1.0; 4]));
    let layers = Layers {
        textures: [0; 4],
        repeat: [1.0; 2],
    };
    assert!(scene.textures.set_layers(shares, Some(layers)));
    let hill = Terrain::new(&hill, 4, &mut scene.meshes);
    let how = MeshDraw::new(shares, 1.0, false);
    hill.draw(&mut list, at(0., 1.4, 4.), 100.0, how);
    for k in 0..20 {
        scene.lights.create(PointLight {
            pos: at(0.3 * k as f32 - 3.0, 1.0, -1.0),
            radius: 1.0,
            ..PointLight::default()
        });
    }
    scene.fogs.push(FogBank::default());
    let glow = Glow {
        map: None,
        strength: 0.5,
    };
    assert!(scene.textures.set_glow(0, Some(glow)));
    let pane = board(at(-0.5, 0.2, 1.), at(0.8, 0., 0.), at(0., 0.8, 0.));
    let glass = MeshDraw {
        blend: BLEND_ALPHA,
        bend: 0.5,
        ..solid
    };
    list.push(DrawItem::Mesh(scene.meshes.insert(pane), glass));
    scene.capsules.push(Capsule {
        a: at(-1., 0.3, 0.),
        b: at(-1., 1., 0.),
        radius: 0.2,
        soft: 0.0,
    });
    (scene, list)
}

fn view() -> View {
    let camera = Camera {
        position: Vec3::new(0.0, 1.4, 4.0),
        pitch: -0.15,
        yaw: 0.2,
        ..Camera::default()
    };
    View::new(&camera, W, H, 0.0)
}

/// Everything over the picture that has a pipeline of its own.
fn all() -> Options3d {
    Options3d {
        lighting: true,
        shadow_half: 6.0,
        shadow_near: 2.0,
        shadow_cascades: 2,
        many_lights: true,
        ambient_occlusion: Some(AmbientOcclusion::default()),
        mist: Some(Mist::default()),
        sea: Some(Sea::default()),
        sky: Some(Sky {
            air: Some(Air::default()),
            thick: Some(Clouds::default()),
            ..Sky::default()
        }),
        contact_shadows: Some(0.3),
        bounce: Some(Bounce::default()),
        flare: Some(Flare::default()),
        motion_blur: 0.5,
        smooth_edges: true,
        exposure: Some(Exposure::default()),
        focus: Some(Focus {
            distance: 4.0,
            blur: 0.02,
            near: 1.0,
        }),
        film: Some(Film {
            rim: 0.3,
            grain: 0.05,
            fringe: 0.002,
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
    let (scene, list) = full();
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
    let (mut scene, list) = full();
    let palette = palette();
    let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    assert!(r.memory().is_empty());
    // the pipelines count as objects too
    r.warm(&all(), target.desc().format, usize::MAX)
        .expect("warm");
    let before = global_live_gpu_objects();
    // a closure would borrow every scene for as long
    fn framed<'a>(
        scene: &'a Scene3d,
        (list, palette): (&'a DrawList, Option<&'a Palette>),
    ) -> Frame3d<'a> {
        Frame3d {
            scene,
            list,
            view: view(),
            time: 0.0,
            options: all(),
            palette,
        }
    }
    let with = (&list, palette.as_ref());
    let room = Room {
        lo: Vec3::new(-1.0, 0.0, -1.0),
        hi: Vec3::new(1.0, 2.0, 1.0),
        soft: 0.5,
    };
    let screen = Texture::from_rgba(4, 4, &[255; 64]).unwrap();
    let screen = scene.textures.add(screen);
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    r.take_probe(&mut cmd, &framed(&scene, with), 32)
        .expect("probe");
    r.take_room(&mut cmd, &framed(&scene, with), 0, room)
        .expect("room");
    r.prepare(&framed(&scene, with), target.texture_ref())
        .expect("prepare");
    r.draw_into_texture(&mut cmd, screen, target.texture_ref())
        .expect("a picture in a texture");
    cmd.submit_and_wait().unwrap();
    draw_hdr(gpu, &mut r, &framed(&scene, with), &target);
    // the wall and the posed board move, so their last vertices are kept
    let [wall, board] = [1, 2].map(|k| match list.items()[k] {
        DrawItem::Mesh(mesh, _) => mesh,
        _ => unreachable!(),
    });
    let wall = scene.meshes.get_mut(wall).unwrap();
    let again = wall.vertices().to_vec();
    wall.set_vertices(&again);
    let pose = [[[0.0, 0.0, 0.0, 1.0], [0.1, 0.0, 0.0, 0.0]]];
    scene.meshes.get_mut(board).unwrap().set_pose(pose);
    draw_hdr(gpu, &mut r, &framed(&scene, with), &target);
    let memory = r.memory();
    // a buffer that the host writes has a transfer buffer besides, the air's tables have only that
    let objects = |m: &Memory3d| u32::from(m.bytes > 0) + u32::from(m.staging > 0);
    let listed: u32 = memory.iter().map(objects).sum();
    // two samplers of the probe hold no memory
    assert_eq!(global_live_gpu_objects() - before, listed + 2);

    assert!(memory.is_sorted_by(|a, b| a.bytes >= b.bytes));
    let one = |name| {
        let mut named = memory.iter().filter(|m| m.name == name);
        let first = *named.next().unwrap_or_else(|| panic!("no {name}"));
        assert!(named.next().is_none(), "two {name}");
        first
    };
    assert_eq!(one("depth").bytes, 320 * 200 * 4);
    assert_eq!(one("picture before the look pass").bytes, 320 * 200 * 8);
    assert_eq!(one("ways").bytes, 320 * 200 * 4);
    assert_eq!(memory.iter().filter(|m| m.name == "posed mesh").count(), 2);
    let texture = one("sun shadow map").texture.expect("a texture");
    assert_eq!(
        (texture.width, one("sun shadow map").bytes),
        // the wide map and the two finer ones beside it
        (3 * 512, 3 * 512 * 512 * 4)
    );
    for m in &memory {
        println!("{:>9} {:>8} {}", m.bytes, m.staging, m.name);
    }
}

/// The picture for a look, if `KNORKE_LOOK` is set: `target/look/<name>.png` of the workspace.
fn look(name: &str, w: usize, h: usize, rgba: &[u8]) {
    if std::env::var_os("KNORKE_LOOK").is_some() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/look");
        std::fs::create_dir_all(&folder).unwrap();
        common::save_png(&folder.join(format!("{name}.png")), w, h, rgba, 1);
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    let half = |b: &[u8; 2]| half_to_f32(u16::from_le_bytes(*b));
    bytes.as_chunks::<2>().0.iter().map(half).collect()
}

#[test]
fn a_still_is_the_mean_of_its_samples() {
    on_both(stilled);
}

fn stilled<'d>(gpu: Gpu<'d>, packs: &ShaderPacks) {
    let target = hdr_target(gpu, W, H);
    let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let mut stills = Stills::new(gpu, packs.clone()).expect("stills");
    let size = (W as u32, H as u32);
    let (mut scene, list) = yard();
    let options = Options3d {
        lighting: true,
        shadow_half: 6.0,
        shadow_soft: 0.02,
        look: Look {
            sky: Some(([20.0, 60.0, 160.0], 0.9)),
            grade: None,
        },
        ..Options3d::default()
    };
    // the posed board flies up: a metre in the time the shutter is open at most
    let fly = |scene: &mut Scene3d, y: f32| {
        let DrawItem::Mesh(board, _) = list.items()[2] else {
            unreachable!()
        };
        let pose = [[[0.0, 0.0, 0.0, 1.0], [0.0, y, 0.0, 0.0]]];
        scene.meshes.get_mut(board).unwrap().set_pose(pose);
    };
    let mut take = |still: Still| {
        stills.begin(size.0, size.1).expect("begin");
        let mut sum = vec![0.0_f64; W * H * 4];
        for k in 0..still.samples {
            fly(&mut scene, still.time(k) as f32);
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: still.view(k, &view()),
                time: 0.0,
                options,
                palette: None,
            };
            let picture = stills.picture().expect("picture");
            r.prepare(&frame, picture).expect("prepare");
            let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
            r.record(&mut cmd, picture).expect("record");
            stills.add(&mut cmd).expect("add");
            cmd.submit_and_wait().unwrap();
            let sample = floats(&read_texture(gpu, stills.picture().unwrap()));
            for (s, v) in sum.iter_mut().zip(sample) {
                *s += f64::from(v);
            }
        }
        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        stills.mean(&mut cmd, target.texture_ref()).expect("mean");
        cmd.submit_and_wait().unwrap();
        (sum, read_texture(gpu, target.texture_ref()))
    };
    let one = Still {
        samples: 1,
        ..Still::default()
    };
    let (_, single) = take(one);
    let sharp = Still { samples: 16, ..one };
    let (sum, smooth) = take(sharp);
    for (s, v) in sum.iter().zip(floats(&smooth)) {
        let mean = (s / 16.0) as f32;
        assert!((v - mean).abs() <= 1e-3 * mean.max(1e-3), "{v} {mean}");
    }
    let (_, lens) = take(Still {
        samples: 32,
        aperture: 0.08,
        focus: 4.0,
        ..one
    });
    let (_, blurred) = take(Still {
        samples: 32,
        shutter: 0.5,
        ..one
    });
    for (name, picture) in [
        ("still_1", &single),
        ("still_16", &smooth),
        ("still_lens", &lens),
        ("still_shutter", &blurred),
    ] {
        look(name, W, H, &encode(picture));
    }

    // a sample alone is the frame itself, to the bit
    let mut plain = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let (still_scene, still_list) = yard();
    let frame = Frame3d {
        scene: &still_scene,
        list: &still_list,
        view: view(),
        time: 0.0,
        options,
        palette: None,
    };
    draw_hdr(gpu, &mut plain, &frame, &target);
    assert!(read_texture(gpu, target.texture_ref()) == single);

    // Along the wall's slanting upper edge a pixel is wall or sky in one sample; the sixteen
    // give the share of each, in as many steps.
    let shares = |picture: &[u8]| {
        let f = floats(picture);
        let mut shares = BTreeSet::new();
        for x in W / 4..3 * W / 4 {
            let red = |y: usize| f[4 * (y * W + x)];
            let jump = |y: usize| (red(y + 1) - red(y)).abs();
            let at = (2..H / 2)
                .max_by(|&a, &b| jump(a).total_cmp(&jump(b)))
                .unwrap();
            let (sky, wall) = (red(at - 2), red(at + 3));
            let share = |y| (16.0 * (red(y) - sky) / (wall - sky)).round() as i32;
            shares.extend((at - 1..at + 3).map(share).filter(|s| (1..16).contains(s)));
        }
        shares.len()
    };
    let (one, many) = (shares(&single), shares(&smooth));
    println!("steps between wall and sky: {one} in one sample, {many} in 16");
    // the sky's gradient and the wall's pattern make a few by themselves
    assert!(one <= 5 && many >= 12, "{one} {many}");
}
