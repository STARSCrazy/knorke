//! The shooting range in a window. Walk with WASD, look with the mouse, shoot with the left
//! button; F switches the flashlight, N day and night. The first shot wakes the guards, who shoot back. R starts over, Escape closes the
//! window. F1 goes through the views of `Inspect` (depth, normals, light, texture levels) and
//! back to the picture, F2 holds the detail of the yard as picked from here, and lets it go.
//!
//! `cargo run -p knorke-range --features window,sdl-build-static --example shooting_range -- [seconds]`
//!
//! `seconds` ends the run after that long (for smoke runs). The shader pack comes from
//! `cargo xtask shaders` (`KNORKE_SHADER_DIR`, else `shaders/` next to the program).
//!
//! The guards are the built-in figures of boxes, unless the asset folder (`KNORKE_RANGE_ASSETS`,
//! else `assets/` in this crate) holds `models/guard.glb`: a skinned mesh in `knorke-mesh/2`
//! (ADR 0028), about 1.8 units tall, looking along +z, with animations named `idle`, `walk`,
//! `aim`, `fire`, `dead` and `run` (see `model.rs`). `models/motions.glb` beside it, a library
//! of motions, gives it better ones (see `motions.rs`).
//!
//! The game owns the loop: SDL events → one [`Command`] per tick → [`Sim::step`] →
//! [`View::draw_into`] the swapchain texture → the host presents. Real time never reaches the
//! game, only commands per tick do.

#[allow(dead_code, reason = "the trial clothes are for `figure_pictures`")]
mod dress;
mod model;
mod motions;

use std::path::{Path, PathBuf};

use knorke_assets::{Folder, MISSING};
use knorke_gpu::kpak::{dir_source_checksum, repo_source_dirs};
use knorke_host::{Host, HostConfig, ShaderPackSpec};
use knorke_input::{Button, InputEvent, InputState, MouseButton, Scancode};
use knorke_range::view::{Model, SHADER_PACKS, View};
use knorke_range::{BOARDS, Command, Player, Sim, TICKS_PER_SECOND};
use knorke_render3d::Inspect;
use knorke_replay::Simulation;
use knorke_runtime::FixedStep;
use knorke_types::{Diagnostic, Tick};

/// Radians per pixel of mouse movement.
const SENSITIVITY: f32 = 0.0022;

/// The packs the view needs, each checked against the shader sources of this checkout as
/// `cargo xtask shaders` sums them. A shipped game would bake the numbers in at build time.
fn pack_specs() -> Result<Vec<ShaderPackSpec>, String> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    SHADER_PACKS
        .iter()
        .map(|&name| {
            let sum =
                dir_source_checksum(&repo_source_dirs(&workspace, name)).map_err(|d| d.message)?;
            Ok(ShaderPackSpec {
                name,
                source_checksum: sum,
            })
        })
        .collect()
}

fn shown(d: Diagnostic) -> String {
    format!("{}: {}", d.code, d.message)
}

/// The guard from the asset folder, or the built-in one if the folder has none.
fn figure() -> Result<Model, String> {
    let root = std::env::var_os("KNORKE_RANGE_ASSETS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"),
        PathBuf::from,
    );
    let assets = Folder::new(root);
    match assets.mesh("models/guard") {
        Ok(mesh) => {
            for note in &mesh.notes {
                eprintln!("{}: {}", note.code, note.message);
            }
            let model = || {
                let mut model = model::model(&mesh)?;
                match assets.bytes("models/guard", "json") {
                    Ok(notes) => dress::wear(&mut model, &mesh, &notes)?,
                    Err(d) if d.code == MISSING => {}
                    Err(d) => return Err(shown(d)),
                }
                match assets.rig("models/motions") {
                    Ok(library) => motions::Library::new(&library, &mesh)?.teach(&mut model),
                    Err(d) if d.code == MISSING => {}
                    Err(d) => return Err(shown(d)),
                }
                Ok(model)
            };
            model().map_err(|e| format!("models/guard: {e}"))
        }
        Err(d) if d.code == MISSING => Ok(Model::guard()),
        Err(d) => Err(shown(d)),
    }
}

fn main() -> Result<(), String> {
    let limit_nanos = match std::env::args().nth(1) {
        Some(s) => {
            let secs: f64 = s.parse().map_err(|_| format!("unknown argument {s}"))?;
            Some((secs * 1e9) as u64)
        }
        None => None,
    };
    let host = Host::new(&HostConfig {
        title:
            "Knorke | Schießstand | WASD, Maus, F = Taschenlampe, N = Nacht, R = neu, Esc = Ende"
                .into(),
        shader_packs: pack_specs()?,
        ..HostConfig::default()
    })
    .map_err(shown)?;
    let mut view =
        View::with_figure(host.gpu(), host.shader_packs().clone(), figure()?).map_err(shown)?;
    host.capture_mouse(true).map_err(shown)?;

    let mut sim = Sim::new();
    let mut step = FixedStep::new(1_000_000_000 / TICKS_PER_SECOND, 4);
    let mut next = Tick::ZERO;
    let mut input = InputState::new();
    let mut before = sim.world.player;
    let mut announced = false;
    let mut total = 0u64;
    loop {
        let mut frame = host.begin_frame().map_err(shown)?;
        for &event in frame.input() {
            // a held key repeats its down
            if let InputEvent::Button { button, down: true } = event
                && !input.held(button)
            {
                if button == Button::Key(Scancode::F1) {
                    let next = view.inspect.map_or(0, |i| i as usize + 1);
                    view.inspect = Inspect::ALL.get(next).copied();
                } else if button == Button::Key(Scancode::F2) {
                    view.hold_detail = !view.hold_detail;
                } else if button == Button::Key(Scancode::F) {
                    view.flashlight = !view.flashlight;
                } else if button == Button::Key(Scancode::N) {
                    view.night = !view.night;
                }
            }
            input.apply(event);
        }
        let key = |k| input.held(Button::Key(k));
        let axis = |plus, minus| i8::from(key(plus)) - i8::from(key(minus));
        let quit = frame.quit() || key(Scancode::ESCAPE);
        let (walk, strafe) = (
            axis(Scancode::W, Scancode::S),
            axis(Scancode::D, Scancode::A),
        );
        let fire = input.held(Button::Mouse(MouseButton::Left));
        let look = |(dx, dy): (f32, f32)| (dx * SENSITIVITY, -dy * SENSITIVITY);

        total += frame.elapsed_nanos();
        // Every tick walks; only the first of a frame carries the mouse and the taps, which
        // is why the commands do not depend on the frame rate.
        for _ in 0..step.advance(frame.elapsed_nanos()) {
            let (turn, tilt) = look(input.motion());
            let command = Command {
                walk,
                strafe,
                turn,
                tilt,
                fire,
                reset: input.pressed(Button::Key(Scancode::R)),
            };
            before = sim.world.player;
            sim.step(next, &[command]);
            next = next.next();
            // Idempotent: the later ticks of this frame see no movement and no taps.
            input.end_tick();
        }
        let world = &sim.world;
        if world.finished > 0 && !announced {
            eprintln!(
                "all {} boards down in {:.1} s",
                BOARDS.len(),
                world.finished as f32 / TICKS_PER_SECOND as f32
            );
        }
        announced = world.finished > 0;

        // Where the body is between the last two ticks; the look runs ahead by the mouse
        // movement no tick has taken yet, so turning does not wait for the next tick.
        let (turn, tilt) = look(input.motion());
        let eye = Player {
            pos: before.pos.lerp(world.player.pos, step.alpha()),
            yaw: world.player.yaw + turn,
            pitch: world.player.pitch + tilt,
        };
        let now = next.0 as f32 - 1.0 + step.alpha();
        if let Some(target) = frame.target() {
            view.draw_into(frame.commands(), target, world, &eye, now)
                .map_err(shown)?;
        }
        host.end_frame(frame).map_err(shown)?;
        if quit || limit_nanos.is_some_and(|l| total >= l) {
            break;
        }
    }
    Ok(())
}
