//! A guard from a mesh file in the yard as pictures, without a window: standing, walking,
//! aiming and falling, from several sides. For checking a new `models/guard.glb`.
//!
//! `cargo run --release -p knorke-range --features view,sdl-build-static --example figure_pictures -- <asset folder> <folder> [rock|umhang|teile1|teile2] [motion…]`
//!
//! A `motion` is one of the library `models/motions.glb` (see `shooting_range/motions.rs`), as
//! `Crouch_Fwd_Loop`, or of the guard's own file: then there are four pictures of each in place of the usual ones.
//!
//! `film [n] [from]` gives every frame, or every `n`th from tick `from` on, of a walk through
//! the yard instead, 60 a second, as `film_0001.png`: walking, running, a jump, ducking,
//! climbing, a jump down, a blast and shoves from behind. It
//! needs the second library, `models/motions-2.glb`.
//!
//! `film 0 <from> <to>` saves nothing and prints what comes through the loose clothes between
//! those ticks instead (see `shooting_range/pierce.rs`), and the time a picture takes.
//!
//! `spiel <n> <nth> <x> <y> <z> <yaw> <script>` gives `n` pictures of the playground, one every
//! `nth` tick, with the figure starting there, looking `yaw` degrees from north to the right.
//! The script is a row of ticks and what to do, as `30w20.1e`: `w` `a` `s` `d` go, `W` run,
//! `j` jump, `e` hold, `b` ball, `B` bullet, `x` blast, `v` wind, `m` moon, `h` handstand, `k` a ball pressed into its
//! clothes, `.` nothing.
//!
//! With `rock` or `umhang` it gets clothes and long hair of cloth and swinging joints, more
//! pictures of the walk, a stop and wind, and the time a frame takes.
//!
//! `teile1` and `teile2` take the outfits of `shooting_range/wardrobe.rs` in place of the guard.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`.

#[path = "shooting_range/dress.rs"]
mod dress;
#[path = "shooting_range/model.rs"]
mod model;
#[path = "shooting_range/motions.rs"]
mod motions;
#[path = "shooting_range/moves.rs"]
mod moves;
#[path = "shooting_range/pierce.rs"]
mod pierce;
#[path = "shooting_range/playing.rs"]
mod playing;
#[allow(dead_code, reason = "keys and sticks are for `stroll`")]
#[path = "shooting_range/steer.rs"]
mod steer;
#[allow(dead_code, reason = "some of it is for `stroll`")]
#[path = "shooting_range/wardrobe.rs"]
mod wardrobe;

use std::path::Path;
use std::time::Instant;

use knorke_assets::{Folder, MISSING, Rig};
use knorke_exec::Rayon;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture, vulkan_device_with_packs};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter, Texture};
use knorke_math::{Vec2, Vec3, det, linear_to_srgb};
use knorke_range::play::{Play, Shot as Thrown, Wish as PlayWish};
use knorke_range::stroll::{CRATES, Stroll, Wish};
use knorke_range::view::THREADS;
use knorke_range::view::{Model, View};
use knorke_range::{EYE, Player, Sim};
use knorke_replay::Simulation;
use knorke_types::Tick;
use steer::Steer;

/// Width and height of a picture and of a film.
const PICTURE: (u32, u32) = (1600, 1600);
const FILM: (u32, u32) = (1280, 960);
/// Where the figure stands: open floor, the sun on its front.
const PLACE: Vec2 = Vec2::new(4.0, 8.0);

/// Name, motion, seconds into it, where the eye is around the figure (degrees from its front),
/// how far away and the height it looks at.
type Shot = (&'static str, Motion, f32, f32, f32, f32);

#[derive(Clone, Copy, PartialEq)]
enum Motion {
    Idle,
    Walk,
    Aim,
    Dead,
    /// A second of walking, then a stop.
    Stop,
    /// Standing in the wind.
    Wind,
    /// A motion of the library, on from the picture before.
    Named,
}

/// Speed of the air in [`Motion::Wind`].
const WIND: Vec3 = Vec3::new(3.5, 0.0, 2.0);

const SHOTS: [Shot; 14] = [
    ("idle_front", Motion::Idle, 1.0, 0.0, 2.6, 0.95),
    ("idle_side", Motion::Idle, 1.0, 90.0, 2.6, 0.95),
    ("idle_back", Motion::Idle, 1.0, 180.0, 2.6, 0.95),
    ("idle_face", Motion::Idle, 1.0, 20.0, 0.8, 1.62),
    ("walk_1", Motion::Walk, 1.1, 90.0, 2.6, 0.95),
    ("walk_2", Motion::Walk, 1.375, 90.0, 2.6, 0.95),
    ("walk_3", Motion::Walk, 1.65, 90.0, 2.6, 0.95),
    ("walk_4", Motion::Walk, 1.925, 45.0, 2.6, 0.95),
    ("aim_front", Motion::Aim, 3.0, 0.0, 2.4, 0.6),
    ("aim_quarter", Motion::Aim, 3.0, 45.0, 2.4, 0.6),
    ("aim_side", Motion::Aim, 3.0, 90.0, 2.4, 0.6),
    ("aim_back", Motion::Aim, 3.0, 180.0, 2.4, 0.6),
    ("aim_near", Motion::Aim, 3.0, 70.0, 1.3, 0.55),
    ("dead", Motion::Dead, 2.5, 90.0, 2.8, 0.2),
];

/// Clothes in motion.
const DRESSED: [Shot; 9] = [
    ("walk_front", Motion::Walk, 1.5, 20.0, 2.6, 0.95),
    ("walk_back", Motion::Walk, 1.5, 150.0, 2.6, 0.95),
    ("stop_1", Motion::Stop, 1.7, 90.0, 2.6, 0.95),
    ("stop_2", Motion::Stop, 1.9, 90.0, 2.6, 0.95),
    ("stop_3", Motion::Stop, 3.0, 90.0, 2.6, 0.95),
    ("wind_front", Motion::Wind, 2.0, 20.0, 2.6, 0.95),
    ("wind_back", Motion::Wind, 2.4, 160.0, 2.6, 0.95),
    ("near_shirt", Motion::Idle, 1.0, 25.0, 1.1, 1.25),
    ("near_hair", Motion::Idle, 1.0, 150.0, 1.0, 1.5),
];

#[allow(clippy::disallowed_methods)] // a tool: it reports the time a frame takes
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some(assets), Some(folder)) = (args.next(), args.next()) else {
        return Err("usage: <asset folder> <folder> [rock|umhang]".into());
    };
    let mut names: Vec<String> = args.collect();
    let is_outfit = |n: &String| dress::Outfit::named(n).is_some();
    let outfit = names
        .first()
        .is_some_and(is_outfit)
        .then(|| names.remove(0));
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let assets = Folder::new(assets);
    let parts = names.first().and_then(|n| n.strip_prefix("teile"));
    let parts = parts.and_then(|n| n.parse::<usize>().ok());
    let (mesh, notes) = if let Some(n) = parts {
        names.remove(0);
        let pieces = wardrobe::OUTFITS.get(n.wrapping_sub(1));
        let (mesh, notes) = wardrobe::clothed(&assets, pieces.ok_or("no such outfit")?)?;
        (mesh, Some(notes))
    } else {
        let mesh = assets.mesh("models/guard");
        let notes = assets.bytes("models/guard", "json").ok();
        let notes = notes.map(|n| dress::Notes::read(&n)).transpose()?;
        (
            mesh.map_err(|d| format!("{}: {}", d.code, d.message))?,
            notes,
        )
    };
    for note in &mesh.notes {
        println!("{}: {}", note.code, note.message);
    }
    for p in &mesh.parts {
        println!(
            "{}: {} points, {} triangles",
            p.name,
            p.positions.len(),
            p.indices.len() / 3
        );
    }
    let (device, packs) =
        vulkan_device_with_packs().ok_or("no Vulkan device or no shader packs")?;
    let counter = LiveCounter::new();
    let gpu = Gpu::new(&device, &counter);
    let library = match assets.rig("models/motions") {
        Err(d) if d.code != MISSING => return Err(format!("{}: {}", d.code, d.message)),
        library => library.ok(),
    };
    let library = library
        .as_ref()
        .map(|l| motions::Library::new(l, &mesh))
        .transpose()?;
    let second = match assets.rig("models/motions-2") {
        Err(d) if d.code != MISSING => return Err(format!("{}: {}", d.code, d.message)),
        second => second.ok(),
    };
    let second = second
        .as_ref()
        .map(|l| motions::Library::new(l, &mesh))
        .transpose()?;
    let motion = |name: &str| {
        let libraries = [&library, &second];
        libraries.into_iter().flatten().find_map(|l| l.clip(name))
    };
    let dressed = || -> Result<Model, String> {
        let mut figure = model::model(&mesh)?;
        if let Some(notes) = &notes {
            dress::wear(&mut figure, &mesh, notes)?;
        } else if let Some(name) = &outfit {
            let outfit = dress::Outfit::named(name).ok_or("clothes: rock or umhang")?;
            dress::dress(&mut figure, &mesh, outfit)?;
        }
        if let Some(library) = &library {
            library.teach(&mut figure);
        }
        Ok(figure)
    };
    let mut shots = SHOTS.to_vec();
    if outfit.is_some() || notes.is_some() {
        shots.extend(DRESSED);
    }
    let shots = shots.into_iter().map(|s| (s.0.to_string(), s)).collect();
    if names.first().is_some_and(|n| n == "film") {
        let nth = names.get(1).map_or(Ok(1), |n| n.parse());
        let nth = nth.map_err(|_| "film [every nth picture] [from tick]")?;
        let from = names.get(2).map_or(Ok(0), |n| n.parse());
        let from = from.map_err(|_| "film [every nth picture] [from tick] [nah]")?;
        let (Some(first), Some(second)) = (&library, &second) else {
            return Err("a film needs both libraries of motions".into());
        };
        let mut figure = dressed()?;
        let mut steer = Steer::new(&mut figure, [first, second])?;
        let skin = (nth == 0).then(|| pierce::Skin::new(&figure));
        let view = View::with_figure(gpu, packs, figure).map_err(|d| d.message)?;
        steer.near = names.get(3).is_some_and(|n| n == "nah");
        let to = names.get(3).and_then(|n| n.parse().ok()).unwrap_or(2800);
        return film(gpu, view, steer, folder, nth, from..to, skin);
    }
    if names.first().is_some_and(|n| n == "spiel") {
        let number = |i: usize| names.get(i).and_then(|n| n.parse::<f32>().ok());
        let all: Option<Vec<f32>> = (1..7).map(number).collect();
        let (Some(all), Some(script)) = (all, names.get(7)) else {
            return Err("spiel <n> <nth> <x> <y> <z> <yaw> <script>".into());
        };
        let (Some(first), Some(second)) = (&library, &second) else {
            return Err("the playground needs both libraries of motions".into());
        };
        let mut figure = dressed()?;
        let steer = Steer::new(&mut figure, [first, second])?;
        let view = View::with_figure(gpu, packs, figure).map_err(|d| d.message)?;
        let start = [all[2], all[3], all[4], all[5]];
        let counts = [all[0] as u32, all[1] as u32];
        return play_film(gpu, view, steer, folder, counts, start, script);
    }
    let mut series: Vec<(Model, Vec<(String, Shot)>)> = Vec::new();
    if names.is_empty() {
        series.push((dressed()?, shots));
    }
    for name in &names {
        let own = |rig: &Rig| {
            let clip = rig.clips.iter().find(|c| c.name == *name);
            clip.map(model::clip_of)
        };
        let clip = motion(name).or_else(|| mesh.rig.as_ref().and_then(own));
        let clip = clip.ok_or_else(|| format!("no motion `{name}`"))?;
        let quarter = clip.duration * 0.25;
        let shot = |i| {
            (
                format!("{name}_{i}"),
                ("", Motion::Named, quarter, 40.0, 2.8, 0.85),
            )
        };
        let mut figure = dressed()?;
        figure.clips[0] = Some(clip);
        series.push((figure, (1..=4).map(shot).collect()));
    }
    let mut now = 0.0;
    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let (mut times, mut whole) = (Vec::new(), Vec::new());
    let target = target(gpu, PICTURE);
    for (figure, shots) in series {
        let mut view = View::with_figure(gpu, packs.clone(), figure).map_err(|d| d.message)?;
        for (name, (_, motion, seconds, around, distance, height)) in shots {
            view.wind = if motion == Motion::Wind {
                WIND
            } else {
                Vec3::default()
            };
            let mut sim = Sim::new();
            let world = &mut sim.world;
            world.guards[0].pos = PLACE;
            world.guards[0].awake = motion == Motion::Aim;
            if motion == Motion::Dead {
                world.guards[0].health = 0;
            }
            // an awake guard looks at the player, a sleeping one the same way
            world.player.pos = PLACE + Vec2::new(0.0, 6.0);
            let (sin, cos) = det::sin_cos(around.to_radians());
            // a second standing still first, so every motion starts from its beginning
            let still = if motion == Motion::Named { 0 } else { 30 };
            let frames = still + (seconds * 30.0) as u32;
            for k in 0..frames {
                now += 2.0;
                let moving = k >= still;
                let mut world = world.clone();
                if !moving {
                    (world.guards[0].awake, world.guards[0].health) = (false, 2);
                } else if matches!(motion, Motion::Walk | Motion::Stop) {
                    let end = if motion == Motion::Stop { 45 } else { frames };
                    world.guards[0].pos.y += 0.04 * (k.min(30 + end) - 30) as f32;
                }
                let at = world.guards[0].pos;
                let eye = Player {
                    pos: at + Vec2::new(sin, cos) * distance,
                    yaw: -around.to_radians(),
                    pitch: det::atan2(height - EYE, distance),
                };
                let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(|d| d.message)?;
                let start = Instant::now();
                view.draw_into(&pool, &mut cmd, target.texture_ref(), &world, &eye, now)
                    .map_err(|d| d.message)?;
                times.push(start.elapsed().as_secs_f32() * 1000.0);
                cmd.submit_and_wait().map_err(|d| d.message)?;
                whole.push(start.elapsed().as_secs_f32() * 1000.0);
            }
            save(gpu, &target, &folder.join(format!("{name}.png")))?;
            println!("{name}");
        }
    }
    for (what, mut times) in [("CPU time", times), ("CPU and GPU time", whole)] {
        times.sort_by(f32::total_cmp);
        let at = |share: usize| times[(times.len() - 1) * share / 100];
        println!(
            "{what} of a picture: middle {:.2} ms, 95 % under {:.2} ms",
            at(50),
            at(95)
        );
    }
    Ok(())
}

fn target<'d>(gpu: Gpu<'d>, size: (u32, u32)) -> Texture<'d> {
    texture(
        gpu,
        size,
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
        None,
    )
}

/// What the player of the film does at tick `t`.
fn script(t: u32) -> Wish {
    let north = Vec2::new(0.0, -1.0);
    let go = match t {
        // round before the crates, onto them and off the far side
        60..150 => Vec2::new(-1.0, 0.0),
        150..260 => Vec2::new(1.0, -0.1),
        330..420 => Vec2::new(-0.75, -0.3),
        420..520 | 650..700 | 800..860 | 880..925 => north,
        1120..1180 => Vec2::new(-1.0, 1.0),
        // before the low crate, to fall onto it
        1860..2013 => Vec2::new(0.0, 1.0),
        _ => Vec2::ZERO,
    };
    Wish {
        go,
        run: (150..260).contains(&t) || (880..925).contains(&t),
        duck: (330..420).contains(&t),
        jump: matches!(t, 200 | 280 | 530 | 710 | 885 | 2440 | 2640),
        blast: t == 1190,
        shove: matches!(t, 1510 | 2035),
    }
}

/// Saves every `nth` picture from tick `from` on, or with a `skin` tells what comes through.
#[allow(clippy::disallowed_methods)] // a tool: it reports the time a picture takes
fn film<'d>(
    gpu: Gpu<'d>,
    mut view: View<'d>,
    mut steer: Steer,
    folder: &Path,
    nth: u32,
    ticks: std::ops::Range<u32>,
    mut skin: Option<pierce::Skin>,
) -> Result<(), String> {
    // nobody looks at it
    let target = target(gpu, if skin.is_some() { (64, 64) } else { FILM });
    // per hundred ticks and piece: the sum, and the worst picture
    let mut found: Vec<Vec<[f32; 3]>> = Vec::new();
    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let mut times = Vec::new();
    view.set_crates(&CRATES);
    let mut yard = Sim::new();
    yard.world.down.fill(1);
    let mut sim = Stroll::new();
    for t in 0..ticks.end {
        // at last up a low and a high crate
        if let Some((_, c)) = [(2400, 0), (2600, 1)].iter().find(|s| s.0 == t) {
            let c = CRATES[*c];
            sim.figure.pos = Vec3::new(c.at.x, 0.0, c.at.y + c.half.y + 0.5);
            sim.figure.yaw = core::f32::consts::PI;
            // from the side where no crate is
            steer.yaw = 1.2;
        }
        let before = sim.figure;
        sim.step(Tick(0), &[script(t)]);
        // slowly round the figure
        steer.turn(if t < 60 { 0.008 } else { 0.0015 }, 0.0);
        if steer.near {
            steer.face(&sim.figure);
        }
        view.wind = steer::gust(&sim.figure);
        if let Some(text) = steer::exclaims([&before, &sim.figure]) {
            view.say(0, text);
        }
        let head = view.head(0);
        let sight = &steer::yard_sight;
        view.led = Some(steer.led([&before, &sim.figure], 1.0, 1.0 / 60.0, head, sight));
        if t < ticks.start {
            continue;
        }
        let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(|d| d.message)?;
        let (world, now) = (&yard.world, 120.0 + t as f32);
        let start = Instant::now();
        view.draw_into(
            &pool,
            &mut cmd,
            target.texture_ref(),
            world,
            &world.player,
            now,
        )
        .map_err(|d| d.message)?;
        times.push(start.elapsed().as_secs_f32() * 1000.0);
        cmd.submit_and_wait().map_err(|d| d.message)?;
        if let Some(skin) = skin.as_mut().filter(|_| t % 10 == 0) {
            let pierced = skin.pierced(&view, view.palette());
            found.resize((t / 100 + 1) as usize, vec![[0.0; 3]; pierced.len()]);
            for (sum, p) in found[(t / 100) as usize].iter_mut().zip(pierced) {
                sum[0] += p.area / 10.0;
                sum[1] = det::max(sum[1], p.area);
                sum[2] += p.crossings as f32 / 10.0;
            }
        }
        if nth > 0 && t % nth == 0 {
            save(
                gpu,
                &target,
                &folder.join(format!("film_{:04}.png", t / nth)),
            )?;
        }
    }
    if skin.is_some() {
        println!("tick, per piece: cm² through in the middle and at worst, crossing triangles");
        let mut whole = vec![[0.0_f32; 3]; found.last().map_or(0, Vec::len)];
        let first = (ticks.start / 100) as usize;
        for (i, row) in found.iter().enumerate().skip(first) {
            print!("{:5}", i * 100);
            for (all, [area, worst, crossings]) in whole.iter_mut().zip(row) {
                print!(" | {area:7.1} {worst:7.1} {crossings:7.1}");
                all[0] += area / (found.len() - first) as f32;
                all[1] = det::max(all[1], *worst);
                all[2] += crossings / (found.len() - first) as f32;
            }
            println!();
        }
        println!("all: {whole:.1?}");
        times.sort_by(f32::total_cmp);
        let at = |share: usize| times[(times.len() - 1) * share / 100];
        println!(
            "CPU time of a picture: {:.2} ms, 95 % under {:.2} ms",
            at(50),
            at(95)
        );
    }
    Ok(())
}

/// `n` pictures of the playground, one every `nth` tick: the figure `at` looks `yaw` (degrees
/// from north to the right), as the camera does, and does what `script` says.
#[allow(clippy::disallowed_methods)] // a tool: it reports the time a tick takes
fn play_film<'d>(
    gpu: Gpu<'d>,
    mut view: View<'d>,
    mut steer: Steer,
    folder: &Path,
    [n, nth]: [u32; 2],
    [x, y, z, yaw]: [f32; 4],
    script: &str,
) -> Result<(), String> {
    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let target = target(gpu, FILM);
    view.set_stations(playing::signs()?);
    let yard = Sim::new();
    let mut play = Play::new();
    let yaw = yaw.to_radians();
    (play.figure.pos, play.figure.yaw) = (Vec3::new(x, y, z), core::f32::consts::PI - yaw);
    (steer.yaw, steer.pitch) = (yaw, -0.16);
    // as `30w20.1e`: for 30 ticks ahead, 20 nothing, one time the key
    let mut steps = Vec::new();
    let mut count = 0;
    for c in script.chars() {
        match c.to_digit(10) {
            Some(d) => count = 10 * count + d,
            None => steps.extend(std::iter::repeat_n(c, std::mem::take(&mut count) as usize)),
        }
    }
    let mut spent = [0.0_f32; 2];
    let mut pokes = 0.0_f32;
    for t in 0..n * nth {
        let mut w = PlayWish::default();
        let (ahead, right) = match steps.get(t as usize) {
            Some('w' | 'W') => (1.0, 0.0),
            Some('s') => (-1.0, 0.0),
            Some('a') => (0.0, -1.0),
            Some('d') => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        w.walk.go = steer.way(ahead, right);
        match steps.get(t as usize) {
            Some('W') => w.walk.run = true,
            Some('j') => w.walk.jump = true,
            Some('x') => w.walk.blast = true,
            Some('e') => w.hold = true,
            Some('b') => w.shot = Thrown::Ball,
            Some('B') => w.shot = Thrown::Bullet,
            Some('v') => w.wind = true,
            Some('m') => w.moon = true,
            Some('h') => steer.flips = !steer.flips,
            Some('k') => {
                // up and down and slowly around
                pokes += 1.0 / 60.0;
                let at = Vec2::new(0.13 * det::sin(1.7 * pokes), 0.2 * det::sin(1.1 * pokes));
                steer.poke = Some(at);
                steer.yaw += 0.006;
            }
            _ => {}
        }
        if w.shot != Thrown::None {
            steer.threw = steer::THROW;
        }
        w.aim = view
            .led
            .map_or(Vec3::default(), |l| steer.aim(&play, &l.camera));
        let before = play.figure;
        let start = Instant::now();
        play.step(Tick(u64::from(t)), &[w]);
        spent[0] += start.elapsed().as_secs_f32();
        let start = Instant::now();
        playing::show(&mut view, &mut steer, &play, &before, 1.0, 1.0 / 60.0);
        spent[1] += start.elapsed().as_secs_f32();
        let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(|d| d.message)?;
        let (world, now) = (&yard.world, 120.0 + t as f32);
        view.draw_into(
            &pool,
            &mut cmd,
            target.texture_ref(),
            world,
            &world.player,
            now,
        )
        .map_err(|d| d.message)?;
        cmd.submit_and_wait().map_err(|d| d.message)?;
        if t % nth == nth - 1 {
            save(
                gpu,
                &target,
                &folder.join(format!("film_{:04}.png", t / nth)),
            )?;
        }
    }
    let each = spent.map(|s| 1000.0 * s / (n * nth) as f32);
    println!(
        "per tick: {:.2} ms physics, {:.2} ms meshes",
        each[0], each[1]
    );
    Ok(())
}

fn save(gpu: Gpu<'_>, target: &Texture<'_>, path: &Path) -> Result<(), String> {
    let rgb: Vec<u8> = read_texture(gpu, target.texture_ref())
        .as_chunks::<8>()
        .0
        .iter()
        .flat_map(|p| {
            [0, 2, 4].map(|i| {
                let v = linear_to_srgb(half_to_f32(u16::from_le_bytes([p[i], p[i + 1]])));
                (v.clamp(0.0, 1.0) * 255.0).round() as u8
            })
        })
        .collect();
    let wrong = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::fs::File::create(path).map_err(|e| wrong(&e))?;
    let size = target.desc();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size.width, size.height);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(&rgb))
        .map_err(|e| wrong(&e))
}
