//! A guard from a mesh file in the yard as pictures, without a window: standing, walking,
//! aiming and falling, from several sides. For checking a new `models/guard.glb`.
//!
//! `cargo run --release -p knorke-range --features view,sdl-build-static --example figure_pictures -- <asset folder> <folder> [rock|umhang] [motion…]`
//!
//! A `motion` is one of the library `models/motions.glb` (see `shooting_range/motions.rs`), as
//! `Crouch_Fwd_Loop`, or of the guard's own file: then there are four pictures of each in place of the usual ones.
//!
//! With `rock` or `umhang` it gets clothes and long hair of cloth and swinging joints, more
//! pictures of the walk, a stop and wind, and the time a frame takes.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`.

#[path = "shooting_range/dress.rs"]
mod dress;
#[path = "shooting_range/model.rs"]
mod model;
#[path = "shooting_range/motions.rs"]
mod motions;

use std::path::Path;
use std::time::Instant;

use knorke_assets::{Folder, MISSING, Rig};
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture, vulkan_device_with_packs};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter};
use knorke_math::{Vec2, Vec3, det, linear_to_srgb};
use knorke_range::view::{Model, View};
use knorke_range::{EYE, Player, Sim};

const W: u32 = 1600;
const H: u32 = 1600;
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
    let mesh = assets
        .mesh("models/guard")
        .map_err(|d| format!("{}: {}", d.code, d.message))?;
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
    let notes = assets.bytes("models/guard", "json").ok();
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
    let mut series: Vec<(Model, Vec<(String, Shot)>)> = Vec::new();
    if names.is_empty() {
        series.push((dressed()?, shots));
    }
    for name in &names {
        let own = |rig: &Rig| {
            let clip = rig.clips.iter().find(|c| c.name == *name);
            clip.map(model::clip_of)
        };
        let clip = library.as_ref().and_then(|l| l.clip(name));
        let clip = clip.or_else(|| mesh.rig.as_ref().and_then(own));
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
    let target = texture(
        gpu,
        (W, H),
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
        None,
    );
    let mut now = 0.0;
    let mut times = Vec::new();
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
                view.draw_into(&mut cmd, target.texture_ref(), &world, &eye, now)
                    .map_err(|d| d.message)?;
                times.push(start.elapsed().as_secs_f32() * 1000.0);
                cmd.submit_and_wait().map_err(|d| d.message)?;
            }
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
            let path = folder.join(format!("{name}.png"));
            let file =
                std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), W, H);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header()
                .and_then(|mut w| w.write_image_data(&rgb))
                .map_err(|e| format!("{}: {e}", path.display()))?;
            println!("{}", path.display());
        }
    }
    times.sort_by(f32::total_cmp);
    let at = |share: usize| times[(times.len() - 1) * share / 100];
    println!(
        "CPU time of a picture: middle {:.2} ms, 95 % under {:.2} ms",
        at(50),
        at(95)
    );
    Ok(())
}
