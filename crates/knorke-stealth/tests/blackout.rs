//! The heist's objectives and readable combat through the simulation entry point.

use knorke_game::Profile;
use knorke_replay::Simulation;
use knorke_scene::Scene;
use knorke_stealth::{Command, Dir, Stealth, build};
use knorke_types::Tick;
use serde_json::json;

fn scene(guard: bool) -> Scene {
    let mut scene = json!({
        "schema": "knorke.scene/1", "revision": 0,
        "entities": {
            "yard": {
                "knorke.stealth.yard/1": {"width": 9, "height": 6, "walls": [[5, 2]]},
                "knorke.stealth.heist/1": {"core": [4, 2], "exit": [1, 2]}
            },
            "intruder": {"knorke.stealth.intruder/1": {"start": [1, 2]}}
        }
    });
    if guard {
        scene["entities"]["guard"] = json!({
            "knorke.stealth.guard/1": {"post": [4, 3], "facing": "north"}
        });
    }
    Scene::from_text(&scene.to_string()).unwrap()
}

#[test]
fn extraction_requires_the_core_and_ends_the_run() {
    let mut game = build(&scene(false)).unwrap();
    assert_eq!(Stealth::report_state(&game)["heist"]["phase"], "infiltrate");
    for tick in 0..3 {
        game.step(Tick(tick), &[Command::Step(Dir::East)]);
    }
    assert_eq!(Stealth::report_state(&game)["heist"]["phase"], "extract");
    for tick in 3..6 {
        game.step(Tick(tick), &[Command::Step(Dir::West)]);
    }
    assert_eq!(Stealth::report_state(&game)["heist"]["phase"], "escaped");
    game.step(Tick(6), &[Command::Step(Dir::East)]);
    assert_eq!(Stealth::report_state(&game)["intruder"], json!([1, 2]));
}

#[test]
fn a_guard_marks_the_strike_before_it_deals_damage() {
    let mut game = build(&scene(true)).unwrap();
    for tick in 0..3 {
        game.step(Tick(tick), &[Command::Step(Dir::East)]);
    }
    game.step(Tick(3), &[]);
    let seen = Stealth::report_state(&game);
    assert_eq!(seen["heist"]["integrity"], 3);
    assert_eq!(seen["guards"][0]["strike"], json!([4, 2]));
    for tick in 4..8 {
        game.step(Tick(tick), &[]);
    }
    assert_eq!(Stealth::report_state(&game)["heist"]["integrity"], 2);
}
