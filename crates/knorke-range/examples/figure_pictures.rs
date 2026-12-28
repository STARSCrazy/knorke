//! A guard from a mesh file in the yard as pictures, without a window: standing, walking,
//! aiming and falling, from several sides. For checking a new `models/guard.glb`.
//!
//! `cargo run --release -p knorke-range --features view,sdl-build-static --example figure_pictures -- <asset folder> <folder> [rock|umhang|teile1…] [motion…]`
//!
//! A `motion` is one of the standard set (see `knorke_figure::motions`), as
//! `crouch-walk`, or of the guard's own file: then there are four pictures of each in place of the usual ones.
//! The name of a usual picture, as `idle_face`, gives only that one.
//!
//! With `night`, `dread` (`uneasy`: half of it) or `flashlight` among the words the usual pictures are taken in that light, with
//! `clear` without mist, with `plain` without a lens, with `dull` without reflections of what moves,
//! with `cards` without single hairs, with `unshaded` without shadows of single hairs, with `open` without ambient occlusion, with `same` with the same light everywhere, with `wet` in soaked clothes, with `slime` under slime, which is also what sprays then, with `haunted` the corner of the playground frightens
//! who comes there.
//!
//! `film [n] [from]` gives every frame, or every `n`th from tick `from` on, of a walk through
//! the yard instead, 60 a second, as `film_0001.png`: walking, running, a jump, ducking,
//! climbing, a jump down, a blast and shoves from behind.
//!
//! `film 0 <from> <to>` saves nothing and prints what comes through the loose clothes between
//! those ticks instead (see `shooting_range/pierce.rs`), and the time a picture takes.
//!
//! `spiel <n> <nth> <x> <y> <z> <yaw> <script>` gives `n` pictures of the playground, one every
//! `nth` tick, with the figure starting there, looking `yaw` degrees from north to the right.
//! The script is a row of ticks and what to do, as `30w20.1e`: `w` `a` `s` `d` go, `W` run,
//! `A` `S` `D` go without turning,
//! `j` jump, `e` hold, `b` ball, `B` bullet, `x` blast, `f` fist, `o` heavy ball, `c` car, `u` the camera
//! round (60 are half a turn), `v` wind, `m` moon, `h` handstand, `Y` the next posture of yoga, `E` the exercises, `F` from the
//! sweeps on, `z` from the finger tip on, `T` a hand to the next [`Spot`], `k` a ball pressed into its
//! clothes, `p` `q` `g` `l` `n` water at it (toy pistol, pumped toy gun, garden hose, fire hose,
//! water cannon), as capitals out of its own hands, `.` nothing.
//!
//! Use 1J for a standing side view to inspect head and shoulder motion.
//! Prefix the script with `cycle=9000:` to preview one isolated cycle after 9000 ticks.
//! For touch reactions use `i` for a full shot, `I` for a portrait, `t` to tickle, `r` for pain, `y` for a stroke.
//! In a folder whose name ends in `quer` or `vorn` the camera of that is at its side or before it.
//!
//! `strand <n> <nth> <x> <z> <yaw> <pitch> <script>` gives `n` pictures of the beach in the same way.
//!
//! With `rock` or `umhang` it gets clothes and long hair of cloth and swinging joints, more
//! pictures of the walk, a stop and wind, and the time a frame takes.
//!
//! `teile1` and so on take the outfits of `knorke_figure::wardrobe` in place of the guard,
//! `menue` before `spiel` opens the menu of the wardrobe. `teile=personen/mia/figur,kleidung/t_shirt` and so on these pieces.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`.

#[allow(dead_code, reason = "nobody presses keys here")]
#[path = "shooting_range/closet.rs"]
mod closet;
#[allow(dead_code, reason = "only for the wardrobe")]
#[path = "shooting_range/load.rs"]
mod load;
#[path = "shooting_range/pierce.rs"]
mod pierce;
#[path = "shooting_range/playing.rs"]
mod playing;

use std::path::Path;
use std::time::Instant;

use knorke_assets::{Folder, MISSING, Rig};
use knorke_exec::Rayon;
use knorke_figure::gait::Shoes;
use knorke_figure::model::{self, Model};
use knorke_figure::spots::Spot;
use knorke_figure::steer::{self, Steer};
use knorke_figure::{dress, motions, wardrobe};
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture, vulkan_device_with_packs};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter, Texture};
use knorke_math::{Vec2, Vec3, det, linear_to_srgb};
use knorke_range::arena;
use knorke_range::beach::Beach;
use knorke_range::nerves::Nerves;
use knorke_range::play::{HAUNTED, Play, Shot as Thrown, Spray, Strike, Wish as PlayWish};
use knorke_range::stroll::{CRATES, Stroll, Wish};
use knorke_range::view::THREADS;
use knorke_range::view::{Haunts, View, crate_block};
use knorke_range::{EYE, Player, Sim};
use knorke_replay::Simulation;
use knorke_touch::Person;
use knorke_types::{Diagnostic, Tick};

/// Width and height of a picture and of a film.
const PICTURE: (u32, u32) = (1600, 1600);
const FILM: (u32, u32) = (1280, 960);
const BEACH: (u32, u32) = (1920, 1080);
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

const SHOTS: [Shot; 20] = [
    ("idle_front", Motion::Idle, 1.0, 0.0, 2.6, 0.95),
    ("idle_side", Motion::Idle, 1.0, 90.0, 2.6, 0.95),
    ("idle_back", Motion::Idle, 1.0, 180.0, 2.6, 0.95),
    ("idle_face", Motion::Idle, 1.0, 20.0, 0.8, 1.62),
    ("idle_hair", Motion::Idle, 1.0, 100.0, 0.5, 1.62),
    ("idle_nape", Motion::Idle, 1.0, 170.0, 0.7, 1.55),
    ("head_front", Motion::Idle, 1.0, 0.0, 0.42, 1.68),
    ("head_side", Motion::Idle, 1.0, 65.0, 0.42, 1.68),
    ("head_shade", Motion::Idle, 1.0, -50.0, 0.42, 1.68),
    ("eyes", Motion::Idle, 1.0, 8.0, 0.24, 1.69),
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

fn told(d: Diagnostic) -> String {
    format!("{}: {}", d.code, d.message)
}

#[allow(clippy::disallowed_methods)] // a tool: it reports the time a frame takes
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some(assets), Some(folder)) = (args.next(), args.next()) else {
        return Err("usage: <asset folder> <folder> [rock|umhang]".into());
    };
    let mut names: Vec<String> = args.collect();
    let mut word = |w: &str| {
        let at = names.iter().position(|n| n == w);
        at.map(|i| names.remove(i)).is_some()
    };
    let (night, flashlight) = (word("night"), word("flashlight"));
    let half = word("uneasy");
    let dread = if word("dread") {
        1.0
    } else if half {
        0.5
    } else {
        0.0
    };
    let (clear, plain) = (word("clear"), word("plain"));
    let (dull, same) = (word("dull"), word("same"));
    let open = word("open");
    let hairs = if word("cards") { 0.0 } else { 1.0 };
    let shaded = !word("unshaded");
    let haunted = word("haunted");
    let slime = word("slime");
    let menu = word("menue");
    let wet = word("wet") || slime;
    let is_outfit = |n: &String| dress::Outfit::named(n).is_some();
    let outfit = names
        .first()
        .is_some_and(is_outfit)
        .then(|| names.remove(0));
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let assets = Folder::new(assets);
    let parts = names.first().and_then(|n| n.strip_prefix("teile"));
    // `teile=` and the pieces themselves, or the number of an outfit
    let listed = parts.and_then(|n| n.strip_prefix('='));
    let listed: Option<Vec<String>> = listed.map(|n| n.split(',').map(str::to_owned).collect());
    let parts = parts.and_then(|n| n.parse::<usize>().ok());
    let (mut mesh, notes) = if let Some(pieces) = listed {
        names.remove(0);
        let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
        let (mesh, notes) = wardrobe::clothed(&assets, &pieces).map_err(told)?;
        (mesh, Some(notes))
    } else if let Some(n) = parts {
        names.remove(0);
        let hair = names.iter().position(|n| n.starts_with("haare/"));
        let hair = hair.map(|i| names.remove(i));
        let pieces = wardrobe::outfits(&assets);
        let pieces = pieces.get(n.wrapping_sub(1)).ok_or("no such outfit")?;
        let pieces = pieces.1.iter().map(|&p| match &hair {
            Some(hair) if p.starts_with("haare/") => hair,
            _ => p,
        });
        let pieces: Vec<&str> = pieces.collect();
        let (mesh, notes) = wardrobe::clothed(&assets, &pieces).map_err(told)?;
        (mesh, Some(notes))
    } else {
        // without a guard the standard puppet
        let mesh = match assets.mesh("models/guard") {
            Err(d) if d.code == MISSING => motions::mannequin(),
            mesh => mesh,
        };
        let notes = assets.bytes("models/guard", "json").ok();
        let notes = notes.map(|n| dress::Notes::read(&n)).transpose();
        (mesh.map_err(told)?, notes.map_err(told)?)
    };
    load::finish_face(&mut mesh);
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
    let rig = motions::standard().map_err(told)?;
    let shoes = notes.as_ref().map_or(Shoes::default(), |n| n.shoes);
    let made = motions::made().map_err(told)?;
    let fits = |rig| motions::Library::new(rig, &mesh).map_err(told);
    let library = [
        fits(&rig)?.in_shoes(shoes),
        fits(&made)?.in_shoes(shoes).mended(),
    ];
    let motion = |name: &str| library.iter().find_map(|l| l.clip(name));
    let dressed = || -> Result<Model, String> {
        let mut figure = Model::from_mesh(&mesh).map_err(told)?;
        if let Some(notes) = &notes {
            dress::wear(&mut figure, &mesh, notes).map_err(told)?;
        } else if let Some(name) = &outfit {
            let outfit = dress::Outfit::named(name).ok_or("clothes: rock or umhang")?;
            dress::dress(&mut figure, &mesh, outfit).map_err(told)?;
        }
        library[0].teach(&mut figure);
        Ok(figure)
    };
    let mut shots = SHOTS.to_vec();
    if outfit.is_some() || notes.is_some() {
        shots.extend(DRESSED);
    }
    let usual = |name: &String| shots.iter().any(|s| s.0 == *name);
    let (some, names): (Vec<_>, Vec<_>) = names.iter().cloned().partition(usual);
    let all = some.is_empty() && names.is_empty();
    shots.retain(|s| all || some.iter().any(|n| n == s.0));
    let shots: Vec<_> = shots.into_iter().map(|s| (s.0.to_string(), s)).collect();
    if names.first().is_some_and(|n| n == "film") {
        let nth = names.get(1).map_or(Ok(1), |n| n.parse());
        let nth = nth.map_err(|_| "film [every nth picture] [from tick]")?;
        let from = names.get(2).map_or(Ok(0), |n| n.parse());
        let from = from.map_err(|_| "film [every nth picture] [from tick] [nah]")?;
        let mut figure = dressed()?;
        let mut steer = Steer::new(&mut figure, &library, &[]).map_err(told)?;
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
        let mut figure = dressed()?;
        let steer = Steer::new(&mut figure, &library, &[]).map_err(told)?;
        let mut view = View::with_figure(gpu, packs, figure).map_err(|d| d.message)?;
        (view.night, view.flashlight) = (night, flashlight);
        view.dread = dread;
        view.mist = view.mist.filter(|_| !clear);
        (view.reflections, view.places, view.hairs) = (!dull, !same, hairs);
        view.hair_shadows = shaded;
        view.ambient_occlusion = view.ambient_occlusion.filter(|_| !open);
        if plain {
            (view.exposure, view.focus) = (None, false);
        }
        let start = [all[2], all[3], all[4], all[5]];
        let counts = [all[0] as u32, all[1] as u32];
        let haunts = haunted.then(|| Haunts::new(vec![(HAUNTED, 1.0)]));
        return play_film(
            gpu,
            view,
            (steer, haunts),
            folder,
            counts,
            start,
            (script, slime, menu),
        );
    }
    if names.first().is_some_and(|n| n == "strand") {
        let number = |i: usize| names.get(i).and_then(|n| n.parse::<f32>().ok());
        let all: Option<Vec<f32>> = (1..7).map(number).collect();
        let all = all.ok_or("strand <n> <nth> <x> <z> <yaw> <pitch> <script>")?;
        let mut figure = dressed()?;
        let steer = Steer::new(&mut figure, &library, &[]).map_err(told)?;
        let view = View::with_figure(gpu, packs, figure).map_err(|d| d.message)?;
        let script = names.get(7).map_or("", String::as_str);
        return beach_film(gpu, view, steer, folder, &all, script);
    }
    let mut series: Vec<(Model, Vec<(String, Shot)>)> = Vec::new();
    if !shots.is_empty() {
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
        (view.night, view.flashlight) = (night, flashlight);
        view.dread = dread;
        view.mist = view.mist.filter(|_| !clear);
        (view.reflections, view.places, view.hairs) = (!dull, !same, hairs);
        view.hair_shadows = shaded;
        view.ambient_occlusion = view.ambient_occlusion.filter(|_| !open);
        if plain {
            (view.exposure, view.focus) = (None, false);
        }
        if wet {
            // the hair
            view.soak(0, Vec3::new(0.0, 1.65, 0.1), 0.002, slime);
            for (i, y) in [0.3, 0.6, 0.9, 1.15, 1.4].into_iter().enumerate() {
                let turn = if i % 2 == 0 { 0.17 } else { -0.17 };
                for at in [[0.0, 0.12], [0.0, -0.12], [turn, 0.0]] {
                    view.soak(0, Vec3::new(at[0], y, at[1]), 0.002, slime);
                }
            }
        }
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

/// How far back a camera sees between the crates of the yard.
fn yard_sight(middle: Vec3, back: Vec3, most: f32) -> f32 {
    let free = |far: f32| {
        let p = middle + back * far;
        let solid = |c| {
            let block = crate_block(c);
            let near = |v: f32, low: f32, high: f32| (low - 0.15..high + 0.15).contains(&v);
            near(p.x, block.low.x, block.high.x)
                && near(p.y, block.low.y, block.high.y)
                && near(p.z, block.low.z, block.high.z)
        };
        p.y > 0.15 && arena::clearance(p) > 0.1 && !CRATES.iter().any(solid)
    };
    let steps = (1..=34).map(|k| 0.1 * k as f32);
    let far = steps.take_while(|&far| far <= most && free(far)).last();
    far.unwrap_or(0.1)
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
        face: Vec2::ZERO,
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
        if let Some(text) = playing::exclaims([&before, &sim.figure]) {
            view.say(0, text);
        }
        let head = view.head(0);
        let sight = &yard_sight;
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
    (mut steer, mut haunts): (Steer, Option<Haunts>),
    folder: &Path,
    [n, nth]: [u32; 2],
    [x, y, z, yaw]: [f32; 4],
    (script, slime, menu): (&str, bool, bool),
) -> Result<(), String> {
    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let target = target(gpu, FILM);
    view.set_stations(playing::signs()?);
    let yard = Sim::new();
    let mut play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    #[cfg(feature = "sound")]
    if std::env::var_os("KNORKE_VOICE_BANKS").is_some()
        || std::env::var_os("KNORKE_REACTION").is_some()
    {
        let (banks, _) =
            knorke_range::view::sound::Banks::configured().map_err(|e| e.to_string())?;
        banks.bind(&mut nerves.performance);
    }
    let script = if let Some(spec) = script.strip_prefix("cycle=") {
        let (offset, keys) = spec.split_once(':').ok_or("cycle=<tick>:<keys>")?;
        nerves.preview_cycle(offset.parse().map_err(|_| "invalid cycle tick")?)?;
        keys
    } else {
        script
    };
    let yaw = yaw.to_radians();
    (play.figure.pos, play.figure.yaw) = (Vec3::new(x, y, z), core::f32::consts::PI - yaw);
    (steer.yaw, steer.pitch) = (yaw, -0.16);
    let mut menu = match menu {
        true => closet::Fitting::new(gpu).map_err(|d| d.message)?,
        false => None,
    };
    if let Some(menu) = &mut menu {
        menu.toggle();
        steer.face(&play.figure);
    }
    // `quer`, `vorn`: the camera from the side or from the front, with the same way to go
    let round = match folder.file_name().and_then(|n| n.to_str()) {
        Some(n) if n.ends_with("quer") => 1.45,
        Some(n) if n.ends_with("vorn") => 2.6,
        _ => 0.0,
    };
    let steps = steps_of(script);
    let mut spent = [0.0_f32; 2];
    let mut pokes = 0.0_f32;
    let mut touched = 0;
    let mut side_view = false;
    for t in 0..n * nth {
        let mut w = PlayWish {
            slime,
            ..PlayWish::default()
        };
        let (ahead, right) = match steps.get(t as usize) {
            Some('w' | 'W') => (1.0, 0.0),
            Some('s' | 'S') => (-1.0, 0.0),
            Some('a' | 'A') => (0.0, -1.0),
            Some('d' | 'D') => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        w.walk.go = steer.way(ahead, right);
        match steps.get(t as usize) {
            Some('W') => w.walk.run = true,
            Some('A' | 'S' | 'D') => w.walk.face = steer.way(1.0, 0.0),
            Some('j') => w.walk.jump = true,
            Some('x') => w.walk.blast = true,
            Some('e') => w.hold = true,
            Some('b') => w.shot = Thrown::Ball,
            Some('B') => w.shot = Thrown::Bullet,
            Some('u') => steer.yaw += core::f32::consts::PI / 60.0,
            Some(key @ ('i' | 'I' | 'J')) => {
                steer.face(&play.figure);
                side_view = *key == 'J';
                steer.near = *key == 'I' || side_view;
                if steer.near {
                    steer.yaw = 0.14 - play.figure.yaw;
                }
            }
            Some('f') => w.strike = Strike::Fist,
            Some('o') => w.strike = Strike::Ball,
            Some('c') => w.strike = Strike::Car,
            Some('v') => w.wind = true,
            Some('m') => w.moon = true,
            Some(c) if "pqglnPQGLN".contains(*c) => {
                let which = "pqgln".find(c.to_ascii_lowercase());
                w.spray = which.map_or(Spray::None, |i| Spray::ALL[i]);
                w.sprayed = c.is_ascii_lowercase();
            }
            Some('h') => steer.flips = !steer.flips,
            Some('Y') => steer.yoga = Some(steer.yoga.map_or(0, |i| i + 1)),
            Some('E') => steer.exercises = Some(0.0),
            // the sweeps among them
            Some('F') => steer.exercises = Some(76.8),
            Some('z') => steer.exercises = Some(98.8),
            Some('T') => {
                steer.touches = [None; 2];
                if let Some(&spot) = Spot::ALL.get(touched) {
                    steer.touches[spot.hand()] = Some(spot);
                }
                touched += 1;
            }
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
        w.aim = playing::aim(&view, &steer, &play);
        let before = play.figure;
        let start = Instant::now();
        play.step(Tick(u64::from(t)), &[w]);
        if let Some(&key) = steps.get(t as usize) {
            nerves.sample(key);
        }
        let reaction = nerves.step_play(&play, &view);
        spent[0] += start.elapsed().as_secs_f32();
        let start = Instant::now();
        if let Some(haunts) = &mut haunts {
            let at = play.figure.pos;
            view.dread = haunts.follow(Vec2::new(at.x, at.z), 1.0 / 60.0);
        }
        if let Some((figure, by)) = menu
            .as_mut()
            .and_then(closet::Fitting::ready)
            .transpose()
            .map_err(|d| d.message)?
        {
            view.change(figure).map_err(|d| d.message)?;
            steer = by.looking_like(&steer);
        }
        steer.yaw += round;
        playing::show(&mut view, &mut steer, &play, &before, 1.0, 1.0 / 60.0);
        steer.yaw -= round;
        view.gaze_target = None;
        if steer.near
            && let Some(led) = &mut view.led
        {
            // Keep the head tracker and perspective of the game, with a portrait lens.
            led.camera.fov_y = 32.0;
            // Keep the portrait camera as gaze target for both angles. Moving
            // the observer must not make the actor turn toward the side lens.
            if side_view {
                view.gaze_target = Some(led.camera.position);
                let yaw = 1.90 - play.figure.yaw;
                let (s, c) = det::sin_cos(yaw);
                led.camera.yaw = yaw;
                led.camera.pitch = -0.035;
                led.camera.fov_y = 37.;
                led.camera.position = play.figure.pos + Vec3::new(-3.4 * s, 1.01, 3.4 * c);
            }
        }
        playing::feels(&mut view, Some(&reaction));
        view.express(nerves.performance.expression);
        if let Some(led) = view.led.as_mut().filter(|_| menu.is_some()) {
            closet::Fitting::aside(led);
        }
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
        if let Some(menu) = &mut menu {
            menu.draw(&mut cmd, target.texture_ref())
                .map_err(|d| d.message)?;
        }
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

/// The steps of a script as `30w20.1e`: for 30 ticks ahead, 20 nothing, one time the key.
fn steps_of(script: &str) -> Vec<char> {
    let mut steps = Vec::new();
    let mut count = 0;
    for c in script.chars() {
        match c.to_digit(10) {
            Some(d) => count = 10 * count + d,
            None => steps.extend(std::iter::repeat_n(c, std::mem::take(&mut count) as usize)),
        }
    }
    steps
}

/// Pictures of the beach: how many, one every so many ticks, where the figure starts (x, z) and
/// which way the camera looks (degrees from north to the right, up).
#[allow(clippy::disallowed_methods)] // a tool: it reports the time a picture takes
fn beach_film<'d>(
    gpu: Gpu<'d>,
    mut view: View<'d>,
    mut steer: Steer,
    folder: &Path,
    all: &[f32],
    script: &str,
) -> Result<(), String> {
    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let target = target(gpu, BEACH);
    view.set_beach();
    let yard = Sim::new();
    let mut beach = Beach::at(Vec2::new(all[2], all[3]));
    (steer.yaw, steer.pitch) = (all[4].to_radians(), all[5].to_radians());
    let steps = steps_of(script);
    let (n, nth) = (all[0] as u32, all[1] as u32);
    let mut times = Vec::new();
    for t in 0..n * nth {
        let (ahead, right) = match steps.get(t as usize) {
            Some('w' | 'W' | 'c') => (1.0, 0.0),
            Some('s') => (-1.0, 0.0),
            Some('a') => (0.0, -1.0),
            Some('d') => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        let wish = Wish {
            go: steer.way(ahead, right),
            run: steps.get(t as usize) == Some(&'W'),
            // ducks or dives, `c` ahead and `q` where it is
            duck: matches!(steps.get(t as usize), Some('c' | 'q')),
            ..Wish::default()
        };
        let before = beach.figure;
        beach.step(Tick(120 + u64::from(t)), &[wish]);
        playing::on_the_beach(
            &mut view,
            &mut steer,
            &beach.sea(2.0 + f64::from(t) / 60.0),
            [&before, &beach.figure],
            1.0,
            1.0 / 60.0,
        );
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
        cmd.submit_and_wait().map_err(|d| d.message)?;
        times.push(start.elapsed().as_secs_f32() * 1000.0);
        if t % nth == nth - 1 {
            save(
                gpu,
                &target,
                &folder.join(format!("film_{:04}.png", t / nth)),
            )?;
        }
    }
    times.sort_by(f32::total_cmp);
    println!(
        "CPU and GPU time of a picture: {:.2} ms",
        times[times.len() / 2]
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
