//! Blackout in a window. Reach the core and get back to extraction. Move with WASD or
//! arrows, dash with Space, stun nearby sentries with E. Escape closes the window.
//! `--classic` opens the original yard.
//!
//! `cargo run -p knorke-stealth --features window,sdl-build-static --example stealth_yard -- [seconds] [--record <file>] [--replay <file>]`
//!
//! - `--features audio` adds the yard's sound (wind, steps, alarm, catch; see `sound.rs`).
//!   Without it, neither `knorke-audio-sdl` is built nor an audio device opened.
//! - `seconds` ends the run after that long (for smoke runs).
//! - `--record <file>` records the session; at the end it is replayed in memory with
//!   `verify` (result on stderr) and written to the file.
//! - `--replay <file>` opens no window: it reads the file, rejects one of another scene and
//!   checks it with `verify`.
//!
//! The game owns the loop: SDL events → [`session::Session`] (`InputState` → `Bindings` →
//! `Command::Step` → `Runtime::frame` with the host's real time) → `View::draw_into` the
//! swapchain texture → the host presents. Real time never reaches the simulation, only
//! commands per tick do.

// Shared with `tests/stealth_session.rs` and `tests/yard_assets.rs`; their `pub` items are
// their face there.
#[allow(unreachable_pub)]
mod assets;
mod hud;
#[allow(unreachable_pub)]
mod session;
#[cfg(feature = "audio")]
mod sound;

use std::path::{Path, PathBuf};

use knorke_gpu::kpak::{dir_source_checksum, repo_source_dirs};
use knorke_host::{Host, HostConfig, ShaderPackSpec};
use knorke_input::{Button, InputEvent, Scancode};
use knorke_integration::light2d::SHADER_PACKS;
use knorke_replay::{ReplayLog, verify};
use knorke_scene::Scene;
use knorke_stealth::view::{Look, PX, Pose, View};
use knorke_stealth::{Command, build, read_replay, replay_header};
use knorke_text::ui::MenuResult;
use knorke_types::Diagnostic;
use session::Session;

const YARD: &str = include_str!("../../scenes/guard_yard.json");
const BLACKOUT: &str = include_str!("../../scenes/blackout.json");
/// Window pixels per picture pixel.
const ZOOM: u32 = 4;

/// The packs the view needs ([`SHADER_PACKS`]), each checked against the shader sources of this
/// checkout as `cargo xtask shaders` sums them (`repo_source_dirs`). A shipped game would bake
/// the numbers in at build time instead.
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

/// What the command line asked for.
#[derive(Default)]
struct Args {
    limit_nanos: Option<u64>,
    record: Option<PathBuf>,
    replay: Option<PathBuf>,
    classic: bool,
}

fn args() -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut file = || {
            it.next()
                .map(PathBuf::from)
                .ok_or(format!("{arg} needs a file"))
        };
        match arg.as_str() {
            "--record" => out.record = Some(file()?),
            "--replay" => out.replay = Some(file()?),
            "--classic" => out.classic = true,
            s => {
                let secs: f64 = s.parse().map_err(|_| format!("unknown argument {s}"))?;
                out.limit_nanos = Some((secs * 1e9) as u64);
            }
        }
    }
    Ok(out)
}

fn shown(d: Diagnostic) -> String {
    format!("{}: {}", d.code, d.message)
}

/// Replays `log` on a fresh build of `scene`; the result goes to stderr.
fn check(scene: &Scene, log: &ReplayLog<Command>) -> Result<(), String> {
    let mut sim = build(scene).map_err(|found| format!("invalid scene: {found:#?}"))?;
    match verify(&mut sim, log) {
        Ok(report) => {
            eprintln!(
                "verify: ok, {} ticks replayed, {} checked, {} commands",
                report.ticks,
                report.checked,
                log.command_count()
            );
            Ok(())
        }
        Err(e) => Err(format!("verify failed: {e:?}")),
    }
}

fn main() -> Result<(), String> {
    let args = args()?;
    let scene = Scene::from_text(if args.classic { YARD } else { BLACKOUT }).map_err(shown)?;
    if let Some(path) = &args.replay {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        match read_replay(&bytes, &scene) {
            Ok(log) => return check(&scene, &log),
            Err(error) if !args.classic && error.code == knorke_game::REPLAY_SCENE => {
                let original = Scene::from_text(YARD).map_err(shown)?;
                return check(&original, &read_replay(&bytes, &original).map_err(shown)?);
            }
            Err(error) => return Err(shown(error)),
        }
    }

    let sim = build(&scene).map_err(|found| format!("invalid scene: {found:#?}"))?;
    // Before the window opens: a missing file ends the game here.
    let files = assets::load(&assets::folder(), &scene).map_err(shown)?;
    let [floor_light, floor_dark, wall, guard, intruder] = files.images.map(|i| i.rgba);
    let look = Look {
        floor: [floor_light, floor_dark],
        wall,
        guard,
        intruder,
    };
    let (w, h) = sim.world.size();
    let zoom = if args.classic { ZOOM } else { 3 };
    let host = Host::new(&HostConfig {
        title: if args.classic {
            "Knorke | Stealth-Hof"
        } else {
            "Knorke | Blackout"
        }
        .into(),
        width: w as u32 * PX * zoom,
        height: h as u32 * PX * zoom,
        shader_packs: pack_specs()?,
        ..HostConfig::default()
    })
    .map_err(shown)?;
    let packs = host.shader_packs().clone();
    let mut view = View::with_look(host.gpu(), packs, &scene, look).map_err(shown)?;
    let mut hud = hud::Hud::new(&files.font).map_err(shown)?;

    let mut game = Session::new(sim, args.record.is_some().then(|| replay_header(&scene)));
    #[cfg(feature = "audio")]
    let mut sound = {
        let (cfg, clips) = sound::Sound::device(files.sounds);
        sound::Sound::new(host.open_audio(cfg, clips).map_err(shown)?, &game.rt.sim)
    };
    let mut before = Pose::of(&game.rt.sim.world.actors);
    let mut total = 0u64;
    loop {
        let mut frame = host.begin_frame().map_err(shown)?;
        let mut quit = frame.quit()
            || frame.input().iter().any(|e| {
                *e == InputEvent::Button {
                    button: Button::Key(Scancode::ESCAPE),
                    down: true,
                }
            });
        let world = &game.rt.sim.world;
        let finished = world
            .raid
            .as_ref()
            .map_or_else(|| world.actors.caught(), |raid| raid.phase.finished());
        match hud.input(frame.input(), finished) {
            Some(MenuResult::Chosen(hud::RESTART)) => {
                // A fresh simulation from the same scene; a recording starts over with it.
                let sim = build(&scene).map_err(|found| format!("invalid scene: {found:#?}"))?;
                game = Session::new(sim, args.record.is_some().then(|| replay_header(&scene)));
                before = Pose::of(&game.rt.sim.world.actors);
                #[cfg(feature = "audio")]
                sound.restart(&game.rt.sim);
            }
            Some(_) => quit = true,
            None => {}
        }
        let elapsed = frame.elapsed_nanos();
        total += elapsed;
        let now = Pose::of(&game.rt.sim.world.actors);
        let due = game.frame(frame.input(), elapsed);
        if due.ticks > 0 {
            before = now;
            #[cfg(feature = "audio")]
            sound.update(&game.rt.sim);
        }
        let pose = Pose::blend(&before, &Pose::of(&game.rt.sim.world.actors), due.alpha);
        let size = view.size();
        let world = &game.rt.sim.world;
        if let Some(raid) = &world.raid {
            let tick = game.rt.next_tick();
            let last = knorke_types::Tick(tick.0.saturating_sub(1));
            let canvas = view
                .heist_hud(world, &pose, last, due.alpha)
                .map_err(shown)?;
            hud.draw_raid(canvas, size, raid, tick);
        } else {
            hud.draw(view.hud().map_err(shown)?, size);
        }
        if let Some(target) = frame.target() {
            view.draw_into(frame.commands(), target, &pose)
                .map_err(shown)?;
        }
        host.end_frame(frame).map_err(shown)?;
        if quit || args.limit_nanos.is_some_and(|l| total >= l) {
            break;
        }
    }
    #[cfg(feature = "audio")]
    drop(sound);
    drop(view);
    drop(host);

    if let (Some(path), Some(log)) = (&args.record, game.into_log()) {
        check(&scene, &log)?;
        let mut bytes = Vec::new();
        log.write(&mut bytes);
        std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        eprintln!("recorded {} bytes to {}", bytes.len(), path.display());
    }
    Ok(())
}
