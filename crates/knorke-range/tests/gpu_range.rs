//! The picture of the shooting range: a felled board, a bullet mark and the flash of a shot
//! show, on every backend. There is no reference picture; the test compares pictures of two
//! games that differ in one thing.
//!
//! Needs a GPU device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`). `KNORKE_SAVE=1` writes the pictures to the target's tmp folder.
#![cfg(feature = "view")]

use knorke_animation::{Binding, Clip, Fabric, Form, Joint, Key, Mood, Track, Xform};
use knorke_figure::model::{Loose, Model, ModelPart};
use knorke_figure::{FIGURE, motions};
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture, texture};
use knorke_gpu::{CommandBuffer, Gpu, Texture};
use knorke_math::linear_to_srgb;
use knorke_math::{Quat, Vec2, Vec3};
use knorke_range::view::View;
use knorke_range::{Command, Sim};
use knorke_render3d::Inspect;
use knorke_replay::Simulation;
use knorke_types::{Serial, Tick};

const W: usize = 640;
const H: usize = 360;

/// The picture of `sim` at `now` as RGBA8 sRGB. Drawn a few times first, so the yard's detail
/// has streamed in.
fn picture<'d>(
    gpu: Gpu<'d>,
    view: &mut View<'d>,
    target: &Texture<'d>,
    sim: &Sim,
    now: f32,
    name: &str,
) -> Vec<u8> {
    for _ in 0..12 {
        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        view.draw_into(
            &Serial,
            &mut cmd,
            target.texture_ref(),
            &sim.world,
            &sim.world.player,
            now,
        )
        .expect("draw");
        cmd.submit_and_wait().unwrap();
    }
    let rgba: Vec<u8> = read_texture(gpu, target.texture_ref())
        .as_chunks::<8>()
        .0
        .iter()
        .flat_map(|px| {
            let c = |i: usize| {
                let v = half_to_f32(u16::from_le_bytes([px[2 * i], px[2 * i + 1]]));
                (linear_to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u8
            };
            [c(0), c(1), c(2), 255]
        })
        .collect();
    if std::env::var_os("KNORKE_SAVE").is_some() {
        let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.png"));
        let file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let mut enc = png::Encoder::new(file, target.desc().width, target.desc().height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        println!("saved {}", path.display());
    }
    rgba
}

/// Pixels that differ clearly, and the sum of `a`'s channels minus `b`'s over them.
fn changed(a: &[u8], b: &[u8]) -> (usize, i64) {
    let px = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
    px.fold((0, 0), |(n, sum), (p, q)| {
        let d: i64 = (0..3).map(|i| i64::from(p[i]) - i64::from(q[i])).sum();
        if (0..3).any(|i| p[i].abs_diff(q[i]) > 24) {
            (n + 1, sum + d)
        } else {
            (n, sum)
        }
    })
}

fn run(sim: &mut Sim, first: u64, ticks: u64, fire: bool) -> u64 {
    for t in first..first + ticks {
        let command = Command {
            fire: fire && t == first,
            ..Command::default()
        };
        sim.step(Tick(t), &[command]);
    }
    first + ticks
}

#[test]
fn boards_marks_and_flash_show() {
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut view = View::new(gpu, packs.clone()).expect("view");
        // in the haze the far guards stand out less than this test asks for
        view.mist = None;
        let mut shot = |sim: &Sim, now: f32, name: &str| {
            picture(
                gpu,
                &mut view,
                &target,
                sim,
                now,
                &format!("range_{name}_{api}"),
            )
        };

        // The start: boards ahead, the yard around them, not one flat colour.
        let mut sim = Sim::new();
        let start = shot(&sim, 0.0, "start");
        let first = &start[..4];
        assert!(start.as_chunks::<4>().0.iter().any(|p| p != first));
        // The floor mirrors what the probe saw of the yard: the brown wall in the stretch before
        // it, the blue sky near the player. Mean of red minus blue over a patch.
        let warmth = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
            let n = (xs.len() * ys.len()) as i64;
            let px = ys.flat_map(|y| xs.clone().map(move |x| 4 * (y * W + x)));
            px.map(|i| i64::from(start[i]) - i64::from(start[i + 2]))
                .sum::<i64>()
                / n
        };
        let (wall, sky) = (warmth(260..380, 215..235), warmth(40..200, 300..350));
        assert!(
            wall > 0 && sky < -10,
            "the floor mirrors wall {wall}, sky {sky}"
        );

        // A shot straight ahead fells the first board; a second later it lies.
        let tick = run(&mut sim, 0, 60, true);
        assert_eq!(sim.world.down[0], 1);
        let felled = shot(&sim, 59.0, "felled");
        let (n, _) = changed(&start, &felled);
        assert!(n > 300, "the felled board changed {n} pixels");

        // The guards are awake now and have come nearer: with one moved out of sight the
        // picture differs where it stood.
        assert!(sim.world.guards.iter().all(|g| g.awake));
        let with = shot(&sim, 59.0, "guards");
        let mut fewer = sim.clone();
        fewer.world.guards[0].pos = Vec2::new(20.0, 26.0);
        let (n, _) = changed(&with, &shot(&fewer, 59.0, "fewer"));
        assert!(n > 20, "a guard covers {n} pixels");

        // A guard that dies falls over: lying, the picture differs from the moment it was hit
        // and from the one in which it stood.
        let mut dead = sim.clone();
        dead.world.guards[1].health = 0;
        let falling = shot(&dead, 59.0, "falling");
        let lying = shot(&dead, 99.0, "lying");
        let (n, _) = changed(&falling, &lying);
        assert!(n > 20, "falling moved {n} pixels");
        let (n, _) = changed(&with, &lying);
        assert!(n > 20, "a dead guard differs in {n} pixels");

        // Looking down at the floor: a shot leaves a small dark mark, a game without it none.
        sim.world.player.pitch = -0.45;
        let mut clean = sim.clone();
        let end = run(&mut sim, tick, 60, true);
        run(&mut clean, tick, 60, false);
        assert!(sim.world.impacts.last().unwrap().mark);
        let now = end as f32 - 1.0;
        // A look to the side, so the cross does not cover the mark.
        sim.world.player.yaw += 0.06;
        clean.world.player.yaw += 0.06;
        let marked = shot(&sim, now, "mark");
        let plain = shot(&clean, now, "plain");
        let (n, sum) = changed(&marked, &plain);
        assert!((8..4000).contains(&n) && sum < 0, "mark: {n} pixels, {sum}");

        // Right after the shot the flash and the sparks add light.
        let flash = shot(&sim, tick as f32 + 1.0, "flash");
        let (n, sum) = changed(&flash, &marked);
        assert!(n > 50 && sum > 0, "flash: {n} pixels, {sum}");
        api
    });
    println!("backends: {runs:?}");
}

/// A red post on one joint that tips over when it dies: a figure a host could have loaded.
fn post() -> Model {
    let corner = |x: f32, y: f32, z: f32| knorke_scene3d::Vertex {
        x,
        y,
        z,
        u: 0.5,
        v: 0.5,
    };
    let mut vertices = Vec::new();
    // Four sides, each seen from outside.
    for [(ax, az), (bx, bz)] in [
        [(-0.3, 0.3), (0.3, 0.3)],
        [(0.3, 0.3), (0.3, -0.3)],
        [(0.3, -0.3), (-0.3, -0.3)],
        [(-0.3, -0.3), (-0.3, 0.3)],
    ] {
        let (a, b) = (corner(ax, 0.0, az), corner(bx, 0.0, bz));
        let (c, d) = (corner(bx, 2.4, bz), corner(ax, 2.4, az));
        vertices.extend([a, c, b, a, d, c]);
    }
    let fall = Clip {
        duration: 0.5,
        looped: false,
        tracks: vec![Track {
            joint: 0,
            keys: vec![Key {
                time: 0.0,
                xform: Xform::new(
                    Vec3::new(0.0, 0.3, 0.0),
                    Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -1.5),
                ),
            }],
        }],
    };
    Model {
        joints: vec![Joint {
            parent: None,
            rest: Xform::IDENTITY,
        }],
        clips: [None, None, None, None, Some(fall), None],
        more: Vec::new(),
        paces: [0.0; 2],
        parts: vec![ModelPart {
            bindings: vec![Binding::rigid(0); vertices.len()],
            vertices,
            normals: Vec::new(),
            texture: knorke_scene3d::Texture::from_rgba(1, 1, &[220, 30, 20, 255]).unwrap(),
            strands: Vec::new(),
            hairs: None,
            wet: (Vec::new(), 0.0),
            long: false,
            relief: None,
            maps: knorke_assets::Maps::default(),
            surface: None,
            loose: None,
            forms: Vec::new(),
        }],
        muzzle: Some(0),
        look: None,
        chains: Vec::new(),
        softs: Vec::new(),
        support: 0.0,
        glow: None,
        limbs: None,
        digits: Default::default(),
        capsules: Vec::new(),
    }
}

#[test]
fn another_figure_replaces_the_guards() {
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut sim = Sim::new();
        run(&mut sim, 0, 60, true);
        let mut guards = View::new(gpu, packs.clone()).expect("view");
        let built_in = picture(
            gpu,
            &mut guards,
            &target,
            &sim,
            59.0,
            &format!("range_builtin_{api}"),
        );
        drop(guards);

        let mut posts = View::with_figure(gpu, packs.clone(), post()).expect("view");
        let mut shot = |sim: &Sim, now: f32, name: &str| {
            picture(
                gpu,
                &mut posts,
                &target,
                sim,
                now,
                &format!("range_{name}_{api}"),
            )
        };
        let standing = shot(&sim, 59.0, "posts");
        let (n, sum) = changed(&standing, &built_in);
        // The posts are taller than the guards and red.
        assert!(n > 100, "the posts change {n} pixels");
        let red = |p: &[u8]| -> i64 {
            p.as_chunks::<4>()
                .0
                .iter()
                .filter(|c| c[0] > 150 && c[1] < 90 && c[2] < 90)
                .count() as i64
        };
        assert!(
            red(&standing) > red(&built_in) + 100,
            "red: {} then {}, {sum}",
            red(&built_in),
            red(&standing)
        );
        // Its own clip plays: a dead post lies.
        let mut dead = sim.clone();
        dead.world.guards[1].health = 0;
        shot(&dead, 59.0, "post_falling");
        let (n, _) = changed(&standing, &shot(&dead, 99.0, "post_lying"));
        assert!(n > 20, "a fallen post differs in {n} pixels");
        drop(posts);

        // A part on a joint the model does not have is refused before anything is drawn.
        let mut broken = post();
        broken.parts[0].bindings[0] = Binding::rigid(3);
        let refused = View::with_figure(gpu, packs.clone(), broken)
            .err()
            .expect("refused");
        assert_eq!(refused.code, FIGURE);
        api
    });
    println!("backends: {runs:?}");
}

/// The top of the post is a face: it opens the mouth nearby and stays stiff from afar.
#[test]
fn a_face_moves_nearby_only() {
    let model = || {
        let mut model = post();
        let part = &mut model.parts[0];
        part.normals = vec![Vec3::new(0.0, 0.0, 1.0); part.vertices.len()];
        let top = (0..).zip(&part.vertices).filter(|(_, v)| v.y > 1.0);
        part.forms = vec![Form {
            name: "jawOpen".into(),
            moves: top.map(|(i, _)| (i, Vec3::new(0.0, 9.0, 0.0))).collect(),
        }];
        model
    };
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let grown = |away: f32| {
            let mut sim = Sim::new();
            sim.world.player.yaw = 0.0;
            sim.world.guards[0].pos = sim.world.player.pos + Vec2::new(0.0, -away);
            let mut view = View::with_figure(gpu, packs.clone(), model()).expect("view");
            let mut shot = |now, name: &str| {
                let name = format!("face_{name}_{away}_{api}");
                picture(gpu, &mut view, &target, &sim, now, &name)
            };
            let calm = shot(6.0, "calm");
            view.feel(0, Some(Mood::Pain));
            let mut last = Vec::new();
            for t in 2..12 {
                let name = format!("face_pain_{away}_{api}");
                last = picture(gpu, &mut view, &target, &sim, 6.0 * t as f32, &name);
            }
            changed(&calm, &last).0
        };
        let (near, far) = (grown(6.0), grown(10.0));
        assert!(
            near > 100 && far * 5 < near,
            "{near} pixels near, {far} far"
        );
        api
    });
    println!("backends: {runs:?}");
}

/// A green flag at the post: loose cloth of a model shows, moves with the wind and hangs without.
#[test]
fn a_flag_on_the_post_blows_in_the_wind() {
    let flag = || {
        let mut model = post();
        let at = |u: usize, v: usize| Vec3::new(0.35 + 0.1 * u as f32, 2.3 - 0.1 * v as f32, 0.0);
        let mut vertices = Vec::new();
        let mut freedom = Vec::new();
        for (u, v) in (0..8).flat_map(|u| (0..8).map(move |v| (u, v))) {
            for (u, v) in
                [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)].map(|(a, b)| (u + a, v + b))
            {
                let Vec3 { x, y, z } = at(u, v);
                vertices.push(knorke_scene3d::Vertex {
                    x,
                    y,
                    z,
                    u: 0.5,
                    v: 0.5,
                });
                freedom.push(if v == 0 { 0.0 } else { f32::INFINITY });
            }
        }
        model.parts.push(ModelPart {
            bindings: vec![Binding::rigid(0); vertices.len()],
            vertices,
            normals: Vec::new(),
            texture: knorke_scene3d::Texture::from_rgba(1, 1, &[20, 200, 40, 255]).unwrap(),
            strands: Vec::new(),
            hairs: None,
            wet: (Vec::new(), 0.0),
            long: false,
            relief: None,
            maps: knorke_assets::Maps::default(),
            surface: None,
            loose: Some(Loose {
                freedom,
                fabric: Fabric::default(),
                cut: Vec::new(),
                sag: Vec::new(),
                outer: Vec::new(),
            }),
            forms: Vec::new(),
        });
        model
    };
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut sim = Sim::new();
        sim.world.guards[0].pos = sim.world.player.pos + Vec2::new(0.0, -4.0);
        sim.world.player.yaw = 0.0;
        let mut view = View::with_figure(gpu, packs.clone(), flag()).expect("view");
        let mut after = |ticks: std::ops::Range<u32>, name: &str| {
            let mut last = Vec::new();
            for t in ticks.step_by(6) {
                last = picture(
                    gpu,
                    &mut view,
                    &target,
                    &sim,
                    t as f32,
                    &format!("flag_{name}_{api}"),
                );
            }
            last
        };
        let hanging = after(6..60, "hangs");
        let green = |p: &[u8]| {
            let is = |c: &&[u8; 4]| c[1] > 60 && c[0] < c[1] / 2 && c[2] < c[1] / 2;
            p.as_chunks::<4>().0.iter().filter(is).count()
        };
        assert!(green(&hanging) > 50, "{} green pixels", green(&hanging));
        let (still, _) = changed(&hanging, &after(60..66, "still"));
        // against its face: along the flat cloth there is nothing to push
        view.wind = Vec3::new(5.0, 0.0, 6.0);
        let mut blown = Vec::new();
        for t in (66..120).step_by(6) {
            blown = picture(
                gpu,
                &mut view,
                &target,
                &sim,
                t as f32,
                &format!("flag_blown_{api}"),
            );
        }
        let (moved, _) = changed(&hanging, &blown);
        assert!(
            moved > still + 50,
            "wind changes {moved} pixels, a moment {still}"
        );
        api
    });
    println!("backends: {runs:?}");
}

/// At night the flashlight brightens what lies ahead and nothing beside it; by day everything is
/// as before the night.
#[test]
fn the_flashlight_shines_ahead_at_night() {
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut view = View::new(gpu, packs.clone()).expect("view");
        let sim = Sim::new();
        let mut shot = |night, flashlight, name: &str| {
            (view.night, view.flashlight) = (night, flashlight);
            let name = format!("range_{name}_{api}");
            picture(gpu, &mut view, &target, &sim, 0.0, &name)
        };
        let day = shot(false, false, "day");
        let night = shot(true, false, "night");
        let lamp = shot(true, true, "flashlight");
        let (n, sum) = changed(&day, &night);
        assert!(n > W * H / 2 && sum > 0, "the night is darker: {n}, {sum}");
        let (n, sum) = changed(&lamp, &night);
        assert!(n > W * H / 60 && sum > 0, "the lamp shines: {n}, {sum}");
        // The lamp also picks finer detail for the yard's shadows, so single pixels may differ.
        let sides = |p: &[u8]| -> Vec<u8> {
            let px = p.as_chunks::<4>().0.iter().enumerate();
            px.filter(|(i, _)| !(W / 8..W - W / 8).contains(&(i % W)))
                .flat_map(|(_, p)| *p)
                .collect()
        };
        let (n, _) = changed(&sides(&lamp), &sides(&night));
        assert!(n * 1000 < W * H / 4, "light at the sides: {n}");
        let mut again = || {
            shot(true, false, "night_again");
            shot(false, false, "day_again")
        };
        let (second, third) = (again(), again());
        // The first probe was taken before the yard's detail had streamed in, the later ones see
        // all of it: a little off the first day, then the same each time.
        let (n, _) = changed(&day, &second);
        assert!(n * 100 < W * H, "the day comes back: {n}");
        assert!(second == third, "and stays");
    });
    println!("backends: {runs:?}");
}

/// Dread takes the light and puts lamps in the mist; without it the night is as it was.
#[test]
fn dread_darkens_the_yard_and_goes_again() {
    on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut view = View::new(gpu, packs.clone()).expect("view");
        // both take many pictures: the eye gets used to the dark, the light of places is taken
        (view.exposure, view.places) = (None, false);
        let sim = Sim::new();
        let mut shot = |night, dread| {
            (view.night, view.dread) = (night, dread);
            let name = format!("range_dread_{night}_{dread}_{api}");
            // twice: the floor mirrors the picture before
            picture(gpu, &mut view, &target, &sim, 0.0, &name);
            picture(gpu, &mut view, &target, &sim, 0.0, &name)
        };
        shot(false, 0.0);
        let day = shot(false, 0.0);
        let steps = [shot(false, 0.5), shot(false, 1.0)];
        let light = |p: &[u8]| p.iter().map(|&v| u64::from(v)).sum::<u64>();
        let [some, all] = [&steps[0], &steps[1]].map(|p| light(p));
        assert!(light(&day) > some && some > all, "{some} half way, {all}");
        assert!(shot(false, 0.0) == day, "nothing stays of it");
    });
}

/// Held straight ahead the flashlight would miss a face an arm's length away: it turns towards it.
#[test]
fn the_flashlight_finds_a_face_near_by() {
    on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let puppet = motions::mannequin()
            .and_then(|m| Model::from_mesh(&m))
            .expect("puppet");
        let mut sim = Sim::new();
        sim.world.player.yaw = 0.0;
        sim.world.guards[0].pos = sim.world.player.pos + Vec2::new(0.0, -0.7);
        let mut view = View::with_figure(gpu, packs.clone(), puppet).expect("view");
        view.night = true;
        let mut middle = |flashlight| {
            view.flashlight = flashlight;
            let mut last = Vec::new();
            for t in 1..3 {
                let name = format!("range_near_{flashlight}_{api}");
                last = picture(gpu, &mut view, &target, &sim, t as f32, &name);
            }
            assert!(view.head(0).is_some());
            last[4 * (H / 2 * W + W / 2 - W / 32)]
        };
        let (dark, lit) = (middle(false), middle(true));
        assert!(lit > dark + 60, "{dark} without, {lit} with the lamp");
    });
}

/// Held, the yard keeps the detail of the place it was picked from: seen from elsewhere the
/// picture is another one, let go the usual one again.
#[test]
fn held_detail_stays_with_the_place_it_was_picked_from() {
    let runs = on_each_backend(|gpu, packs| {
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut view = View::new(gpu, packs.clone()).expect("view");
        view.inspect = Some(Inspect::Normals);
        let far = Sim::new();
        let mut near = Sim::new();
        near.world.player.pos = Vec2::new(-20.0, -20.0);
        near.world.player.yaw = -0.9;
        let mut shot = |hold: bool, sim: &Sim, name: &str| {
            view.hold_detail = hold;
            // the detail streams in over some frames
            for _ in 0..4 {
                picture(gpu, &mut view, &target, sim, 0.0, name);
            }
            picture(gpu, &mut view, &target, sim, 0.0, name)
        };
        shot(false, &far, "range_hold_from");
        shot(true, &far, "range_hold_from");
        let held = shot(true, &near, "range_hold_held");
        let free = shot(false, &near, "range_hold_free");
        let (n, _) = changed(&held, &free);
        assert!(n > 1000, "held detail differs in {n} pixels");
    });
    println!("backends: {}", runs.len());
}

/// The ambient occlusion only darkens, and a good part of the yard: reliefs, folds of the
/// pillars, corners, the ground at boards and guards.
#[test]
fn corners_are_shaded() {
    let runs = on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut view = View::new(gpu, packs.clone()).expect("view");
        // both change from one picture to the next
        (view.reflections, view.places) = (false, false);
        let shade = view.ambient_occlusion;
        assert!(shade.is_some(), "on unless the host turns it off");
        let mut sim = Sim::new();
        // the start, and a guard before the pillars
        let start = sim.world.player.pos;
        let places = [
            (start, sim.world.player.yaw, 0.0),
            (Vec2::new(-15.5, -8.5), -1.03, -0.25),
        ];
        for (k, (pos, yaw, pitch)) in places.into_iter().enumerate() {
            let player = &mut sim.world.player;
            (player.pos, player.yaw, player.pitch) = (pos, yaw, pitch);
            let mut shot = |on: bool| {
                view.ambient_occlusion = shade.filter(|_| on);
                let name = format!("range_ao{k}_{}_{api}", if on { "on" } else { "off" });
                picture(gpu, &mut view, &target, &sim, 0.0, &name)
            };
            let (plain, shaded) = (shot(false), shot(true));
            let mut darker = 0;
            for (a, b) in shaded
                .as_chunks::<4>()
                .0
                .iter()
                .zip(plain.as_chunks::<4>().0)
            {
                assert!(
                    (0..3).all(|i| a[i] <= b[i].saturating_add(1)),
                    "place {k}: {b:?} became brighter, {a:?}"
                );
                darker += usize::from((0..3).any(|i| a[i] < b[i]));
            }
            assert!(darker > W * H / 10, "place {k}: {darker} pixels are darker");
        }
        api
    });
    println!("backends: {runs:?}");
}

/// The beach takes the yard's place: sea on the horizon, sand before the feet.
#[test]
fn the_beach_shows_sea_and_sand() {
    on_each_backend(|gpu, packs| {
        let api = format!("{:?}", packs.format().unwrap());
        let target = texture(
            gpu,
            (W as u32, H as u32),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
            None,
        );
        let mut view = View::new(gpu, packs.clone()).expect("view");
        view.set_beach();
        let mut sim = Sim::new();
        // up on the dry sand, looking out to sea; eyes are at the yard's height over 0
        sim.world.player.pos = Vec2::new(0.0, 12.0);
        sim.world.player.yaw = 0.0;
        let shown = picture(
            gpu,
            &mut view,
            &target,
            &sim,
            300.0,
            &format!("beach_{api}"),
        );
        let mean = |from: usize, to: usize| {
            let px = shown[4 * W * from..4 * W * to].as_chunks::<4>().0;
            [0, 2].map(|c| px.iter().map(|p| i64::from(p[c])).sum::<i64>() / px.len() as i64)
        };
        let ([red, blue], [r, b]) = (mean(H / 2 + 3, H / 2 + 14), mean(H - 25, H - 5));
        assert!(blue > red + 25, "sea: {red} {blue}");
        assert!(r > b + 25 && r > 120, "sand: {r} {b}");
    });
}
