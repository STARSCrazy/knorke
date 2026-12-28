//! One frame of the shooting range as files, without a window: the picture, every `Inspect`
//! view, the shadow maps and the map of the ambient occlusion, and the frame's counters on
//! the console. For agents and people who look for a mistake in the picture.
//!
//! `cargo run -p knorke-range --features view,sdl-build-static --example yard_pictures -- <folder> [night] [flashlight] [beach] [x z yaw pitch]`
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`.

use std::path::Path;

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture, vulkan_device_with_packs};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter, Texture};
use knorke_math::{Vec2, det, linear_to_srgb};
use knorke_range::Sim;
use knorke_range::view::View;
use knorke_render3d::{Inspect, Map};
use knorke_types::Serial;

const W: u32 = 1280;
const H: u32 = 720;

fn save(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    let shown = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let file = std::fs::File::create(path).map_err(|e| shown(&e))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .and_then(|mut w| w.write_image_data(rgb))
        .map_err(|e| shown(&e))?;
    println!("{}", path.display());
    Ok(())
}

/// The picture after drawing `frames` frames, as sRGB.
fn shot<'d>(
    gpu: Gpu<'d>,
    view: &mut View<'d>,
    target: &Texture<'d>,
    sim: &Sim,
    frames: u32,
) -> Result<Vec<u8>, String> {
    for _ in 0..frames {
        let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(|d| d.message)?;
        view.draw_into(
            &Serial,
            &mut cmd,
            target.texture_ref(),
            &sim.world,
            &sim.world.player,
            0.0,
        )
        .map_err(|d| d.message)?;
        cmd.submit_and_wait().map_err(|d| d.message)?;
    }
    let hdr = read_texture(gpu, target.texture_ref());
    let code = |b: &[u8]| {
        let v = linear_to_srgb(half_to_f32(u16::from_le_bytes([b[0], b[1]])));
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    let px = hdr.as_chunks::<8>().0.iter();
    Ok(px
        .flat_map(|p| [code(&p[..2]), code(&p[2..4]), code(&p[4..6])])
        .collect())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    let folder = args
        .next()
        .ok_or("usage: <folder> [night] [flashlight] [beach] [x z yaw pitch]")?;
    let night = args.next_if_eq("night").is_some();
    let flashlight = args.next_if_eq("flashlight").is_some();
    let beach = args.next_if_eq("beach").is_some();
    let place = args
        .map(|a| a.parse::<f32>().map_err(|e| format!("{a}: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let folder = Path::new(&folder);
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let (device, packs) =
        vulkan_device_with_packs().ok_or("no Vulkan device or no shader packs")?;
    let counter = LiveCounter::new();
    let gpu = Gpu::new(&device, &counter);

    let mut sim = Sim::new();
    let player = &mut sim.world.player;
    match place[..] {
        [] => {}
        [x, z, yaw, pitch] => {
            (player.pos, player.yaw, player.pitch) = (Vec2::new(x, z), yaw, pitch);
        }
        _ => return Err("the place is x z yaw pitch".into()),
    }
    let target = texture(
        gpu,
        (W, H),
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
        None,
    );
    let mut view = View::new(gpu, packs).map_err(|d| d.message)?;
    (view.night, view.flashlight) = (night, flashlight);
    if beach {
        view.set_beach();
    }
    // a few frames first, so the yard's detail has streamed in
    let picture = shot(gpu, &mut view, &target, &sim, 60)?;
    save(&folder.join("picture.png"), W, H, &picture)?;
    println!("{:#?}", view.renderer().stats());
    if let Some(map) = view.renderer().map(Map::Occlusion) {
        // twice the picture's size where that is drawn large and shrunk
        let bytes = read_texture(gpu, map);
        let grey: Vec<u8> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [255 - p[0]; 3])
            .collect();
        save(
            &folder.join("occlusion.png"),
            map.width(),
            map.height(),
            &grey,
        )?;
    }
    for (which, name) in [
        (Map::SunShadow, "sun_shadow.png"),
        (Map::PointShadows, "lamp_shadow.png"),
    ] {
        let Some(map) = view.renderer().map(which) else {
            continue;
        };
        let (w, h) = (map.width(), map.height());
        let bytes = read_texture(gpu, map);
        let depth: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&t| f32::from_le_bytes(t))
            .collect();
        // near white, far dark, nothing black
        let far = depth.iter().copied().fold(0.0, det::max);
        let hits = depth.iter().copied().filter(|&d| d < far);
        let (lo, hi) = hits.fold((far, 0.0f32), |(lo, hi), d| {
            (det::min(lo, d), det::max(hi, d))
        });
        let grey: Vec<u8> = depth
            .iter()
            .flat_map(|&d| {
                let near = 1.0 - (d - lo) / det::max(hi - lo, 1e-6);
                [if d < far {
                    40 + (near * 215.0) as u8
                } else {
                    0
                }; 3]
            })
            .collect();
        save(&folder.join(name), w, h, &grey)?;
    }
    for (i, name) in Inspect::ALL.into_iter().zip([
        "depth",
        "normals",
        "light",
        "texture_levels",
        "lamps",
        "surfaces",
        "geometry",
        "overdraw",
    ]) {
        view.inspect = Some(i);
        let picture = shot(gpu, &mut view, &target, &sim, 1)?;
        save(&folder.join(format!("{name}.png")), W, H, &picture)?;
    }
    Ok(())
}
