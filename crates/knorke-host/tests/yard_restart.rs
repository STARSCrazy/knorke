//! ADR 0025 step 5: caught → menu → "Neustart" → playing on, without restarting the program.
//! The HUD's menu and the session loop are the example's own code; the new run is recorded
//! and verifies.

#[allow(dead_code, unreachable_pub)]
#[path = "../examples/stealth_yard/assets.rs"]
mod assets;
#[allow(dead_code, unreachable_pub)]
#[path = "../examples/stealth_yard/hud.rs"]
mod hud;
#[allow(dead_code, unreachable_pub)]
#[path = "../examples/stealth_yard/session.rs"]
mod session;

use knorke_input::{Button, InputEvent, Scancode};
use knorke_integration::stealth::{build, replay_header};
use knorke_replay::verify;
use knorke_scene::Scene;
use knorke_text::ui::MenuResult;
use session::{Session, TICKS_PER_SECOND};

const YARD: &str = include_str!("../../knorke-integration/scenes/guard_yard.json");
const TICK: u64 = 1_000_000_000 / TICKS_PER_SECOND;

fn key(k: Scancode, down: bool) -> InputEvent {
    InputEvent::Button {
        button: Button::Key(k),
        down,
    }
}

#[test]
fn caught_restart_and_play_on() {
    let scene = Scene::from_text(YARD).unwrap();
    let files = assets::load(&assets::folder(), &scene).unwrap();
    let mut hud = hud::Hud::new(&files.font).unwrap();
    let mut game = Session::new(build(&scene).unwrap(), Some(replay_header(&scene)));
    let start = game.rt.sim.world.actors.intruder;

    // Walk west past the wall, then north into the guard's view, until it catches the
    // intruder.
    game.frame(&[key(Scancode::LEFT, true)], TICK);
    for _ in 0..7 {
        game.frame(&[], TICK);
    }
    game.frame(&[key(Scancode::LEFT, false), key(Scancode::UP, true)], TICK);
    let mut ticks = 0;
    while !game.rt.sim.world.actors.caught() {
        assert!(
            ticks < 200,
            "never caught, intruder at {:?}",
            game.rt.sim.world.actors.intruder
        );
        game.frame(&[], TICK);
        ticks += 1;
    }
    game.frame(&[key(Scancode::UP, false)], TICK);

    // Not caught: no menu, keys do nothing. Caught: Down, Up, Enter chooses "Neustart".
    assert_eq!(hud.input(&[key(Scancode::RETURN, true)], false), None);
    assert_eq!(hud.input(&[key(Scancode::DOWN, true)], true), None);
    assert_eq!(hud.input(&[key(Scancode::UP, true)], true), None);
    let choice = hud.input(&[key(Scancode::RETURN, true)], true);
    assert_eq!(choice, Some(MenuResult::Chosen(hud::RESTART)));

    // What main.rs does on "Neustart": a fresh simulation from the same scene.
    game = Session::new(build(&scene).unwrap(), Some(replay_header(&scene)));
    assert!(!game.rt.sim.world.actors.caught());
    assert_eq!(game.rt.sim.world.actors.intruder, start);
    assert_eq!(hud.input(&[], false), None);

    // Playing on: the intruder walks again, and the new run's recording verifies.
    game.frame(&[key(Scancode::UP, true)], TICK);
    for _ in 0..3 {
        game.frame(&[], TICK);
    }
    assert_ne!(game.rt.sim.world.actors.intruder, start);
    let log = game.into_log().unwrap();
    verify(&mut build(&scene).unwrap(), &log).unwrap();
}
