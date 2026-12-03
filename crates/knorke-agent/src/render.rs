//! `render`: the scene after a number of ticks as a PNG. The game draws it
//! ([`Profile::render`]); this writes the file. A game without a picture, or a build without
//! one, answers `knorke.game.no_picture`.

use knorke_game::Profile;
use knorke_scene::Scene;
use knorke_types::Diagnostic;
use serde_json::Value;

use crate::{Order, io_error, one};

/// The directory with the SPIR-V shader packs when neither `--shaders` nor `KNORKE_SHADERS`
/// names one (`cargo xtask shaders` writes there).
pub const DEFAULT_SHADERS: &str = "target/shaders";

/// Runs `scene` for `ticks` ticks with `orders`, has the game draw it and writes the picture
/// to `out`.
///
/// # Errors
/// What the scene's validation reports, what [`Profile::render`] reports, or an I/O error.
pub fn render<P: Profile>(
    scene: &Scene,
    orders: &[Order<P>],
    ticks: u64,
    shaders: Option<&str>,
    out: &str,
) -> Result<Value, Vec<Diagnostic>> {
    // The simulation first: an invalid scene is reported without touching the GPU.
    let mut rt = crate::start::<P>(scene)?;
    for _ in 0..ticks.min(crate::MAX_TICKS) {
        crate::tick::<P, _>(&mut rt, orders);
    }
    let from_env = std::env::var("KNORKE_SHADERS").ok();
    let dir = std::path::Path::new(shaders.or(from_env.as_deref()).unwrap_or(DEFAULT_SHADERS));
    let (pixels, width, height) = P::render(&rt.sim, scene, dir)?;

    let io = |e: &dyn core::fmt::Display| one(io_error(out, e));
    let file = std::fs::File::create(out).map_err(|e| io(&e))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| io(&e))?;
    writer.write_image_data(&pixels).map_err(|e| io(&e))?;
    writer.finish().map_err(|e| io(&e))?;
    Ok(serde_json::json!({
        "picture": out, "width": width, "height": height, "tick": rt.next_tick().0,
        "checksum": crate::state_checksum(&rt.sim),
    }))
}
