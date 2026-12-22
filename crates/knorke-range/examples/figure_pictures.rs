//! A guard from a mesh file in the yard as pictures, without a window: standing, walking,
//! aiming and falling, from several sides. For checking a new `models/guard.glb`.
//!
//! `cargo run --release -p knorke-range --features view,sdl-build-static --example figure_pictures -- <asset folder> <folder>`
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`.

#[path = "shooting_range/model.rs"]
mod model;

use std::path::Path;

use knorke_assets::Folder;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture, vulkan_device_with_packs};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter};
use knorke_math::{Vec2, det, linear_to_srgb};
use knorke_range::view::View;
use knorke_range::{EYE, Player, Sim};

const W: u32 = 900;
const H: u32 = 900;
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
}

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

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (Some(assets), Some(folder)) = (args.next(), args.next()) else {
        return Err("usage: <asset folder> <folder>".into());
    };
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mesh = Folder::new(assets)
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
    let mut view = View::with_figure(gpu, packs, model::model(&mesh)?).map_err(|d| d.message)?;
    let target = texture(
        gpu,
        (W, H),
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
        None,
    );
    let mut now = 0.0;
    for (name, motion, seconds, around, distance, height) in SHOTS {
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
        let frames = 30 + (seconds * 30.0) as u32;
        for k in 0..frames {
            now += 2.0;
            let moving = k >= 30;
            let mut world = world.clone();
            if !moving {
                (world.guards[0].awake, world.guards[0].health) = (false, 2);
            } else if motion == Motion::Walk {
                world.guards[0].pos.y += 0.04 * (k - 30) as f32;
            }
            let at = world.guards[0].pos;
            let eye = Player {
                pos: at + Vec2::new(sin, cos) * distance,
                yaw: -around.to_radians(),
                pitch: det::atan2(height - EYE, distance),
            };
            let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(|d| d.message)?;
            view.draw_into(&mut cmd, target.texture_ref(), &world, &eye, now)
                .map_err(|d| d.message)?;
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
        let file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), W, H);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .and_then(|mut w| w.write_image_data(&rgb))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        println!("{}", path.display());
    }
    Ok(())
}
