//! The command line end to end, the way an agent uses it: discover, inspect, break
//! something and read the diagnostics, mutate, execute, undo.

use knorke_stealth::Stealth;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const YARD: &str = include_str!("../../knorke-stealth/scenes/guard_yard.json");

/// A fresh directory for one test, with the yard in it.
fn workspace(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("yard.json"), YARD).unwrap();
    dir
}

fn knorke(args: &[&str]) -> (i32, Value) {
    knorke_agent::run::<Stealth>(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
}

fn path(dir: &Path, file: &str) -> String {
    dir.join(file).to_string_lossy().into_owned()
}

fn write(dir: &Path, file: &str, value: &Value) -> String {
    let p = path(dir, file);
    std::fs::write(&p, value.to_string()).unwrap();
    p
}

/// The script of the bold intruder from the runtime's guard scene.
fn bold() -> Value {
    json!([{ "tick": 2, "goto": [6, 5] }, { "tick": 18, "goto": [13, 8] }])
}

#[test]
fn discover_describes_components_from_their_types() {
    let (code, answer) = knorke(&["discover"]);
    assert_eq!(code, 0);
    let guard = &answer["components"]["knorke.stealth.guard/1"];
    assert_eq!(guard["properties"]["give_up_after"]["type"], "integer");
    assert_eq!(guard["required"], json!(["post"]));
    assert!(answer["components"]["knorke.stealth.lamp/1"].is_object());
    assert!(answer["change_set"]["properties"]["base_revision"].is_object());
}

#[test]
fn inspect_is_brief_unless_asked_for_one_entity() {
    let dir = workspace("inspect");
    let yard = path(&dir, "yard.json");
    let (_, brief) = knorke(&["inspect", &yard]);
    assert_eq!(
        brief["entities"]["guard"],
        json!(["knorke.stealth.guard/1", "knorke.stealth.lamp/1"])
    );
    let (_, full) = knorke(&["inspect", &yard, "guard"]);
    assert_eq!(
        full["components"]["knorke.stealth.guard/1"]["post"],
        json!([3, 5])
    );
    let (code, missing) = knorke(&["inspect", &yard, "ghost"]);
    assert_eq!(code, 1);
    assert_eq!(
        missing["diagnostics"][0]["code"],
        "knorke.agent.unknown_entity"
    );
}

#[test]
fn execute_reproduces_the_scripted_scene() {
    let dir = workspace("execute");
    let yard = path(&dir, "yard.json");
    let orders = write(&dir, "orders.json", &bold());
    let (code, first) = knorke(&["execute", &yard, "--ticks", "40", "--orders", &orders]);
    assert_eq!(code, 0, "{first:#}");
    assert_eq!(
        first["events"],
        json!([
            { "tick": 18, "kind": "spotted", "guard": "guard", "at": [7, 4] },
            { "tick": 18, "kind": "state", "guard": "guard", "from": "post", "to": "chase" },
            { "tick": 21, "kind": "state", "guard": "guard", "from": "chase", "to": "caught" },
        ])
    );
    assert_eq!(first["intruder"], json!([7, 1]));
    // Equal runs have equal checksums; another script does not.
    let (_, again) = knorke(&["execute", &yard, "--ticks", "40", "--orders", &orders]);
    assert_eq!(first["checksum"], again["checksum"]);
    let (_, idle) = knorke(&["execute", &yard, "--ticks", "40"]);
    assert_ne!(first["checksum"], idle["checksum"]);
    assert_eq!(idle["events"], json!([]));
}

#[test]
fn a_bad_change_is_refused_with_its_path_and_the_file_stays() {
    let dir = workspace("refuse");
    let yard = path(&dir, "yard.json");
    // The guard's post moved into the wall.
    let changes = write(
        &dir,
        "bad.json",
        &json!({ "base_revision": 0, "changes": [{
            "kind": "component.set", "entity": "guard",
            "component": "knorke.stealth.guard/1", "value": { "post": [8, 5] },
        }] }),
    );
    let (code, answer) = knorke(&["mutate", &yard, &changes]);
    assert_eq!(code, 1);
    assert_eq!(
        answer["diagnostics"],
        json!([{
            "severity": "error",
            "code": "knorke.stealth.in_wall",
            "message": "[8, 5] is inside a wall",
            "path": "entities/guard/components/knorke.stealth.guard/1/post",
        }])
    );
    assert_eq!(std::fs::read_to_string(&yard).unwrap(), YARD);
    let (code, _) = knorke(&["validate", &yard]);
    assert_eq!(code, 0);
}

#[test]
fn a_second_guard_changes_the_outcome_and_undo_restores_it() {
    let dir = workspace("mutate");
    let yard = path(&dir, "yard.json");
    let orders = write(&dir, "orders.json", &bold());
    let run_it = || knorke(&["execute", &yard, "--ticks", "40", "--orders", &orders]).1;
    let before = run_it();

    // A second guard near the gap the intruder comes through.
    let changes = write(
        &dir,
        "second_guard.json",
        &json!({ "base_revision": 0, "changes": [
            { "kind": "entity.create", "entity": "gatekeeper" },
            { "kind": "component.set", "entity": "gatekeeper",
              "component": "knorke.stealth.guard/1",
              "value": { "post": [5, 1], "facing": "east" } },
        ] }),
    );
    let undo = path(&dir, "undo.json");
    let (code, answer) = knorke(&["mutate", &yard, &changes, "--undo", &undo]);
    assert_eq!((code, &answer["revision"]), (0, &json!(1)), "{answer:#}");

    let after = run_it();
    assert_ne!(after["checksum"], before["checksum"]);
    // The first guard still makes the catch; the gatekeeper notices one tick later and
    // closes in as well.
    assert_eq!(
        after["events"].as_array().unwrap()[..3],
        before["events"].as_array().unwrap()[..]
    );
    assert_eq!(
        after["events"].as_array().unwrap()[3..],
        [
            json!({ "tick": 22, "kind": "spotted", "guard": "gatekeeper", "at": [7, 1] }),
            json!({ "tick": 22, "kind": "state", "guard": "gatekeeper", "from": "post", "to": "chase" }),
            json!({ "tick": 23, "kind": "state", "guard": "gatekeeper", "from": "chase", "to": "caught" }),
        ]
    );

    // The same change set again is stale; the undo file takes the scene back.
    let (code, stale) = knorke(&["mutate", &yard, &changes]);
    assert_eq!(code, 1);
    assert_eq!(
        stale["diagnostics"][0]["code"],
        "knorke.scene.revision_mismatch"
    );
    let (code, undone) = knorke(&["mutate", &yard, &undo]);
    assert_eq!((code, &undone["revision"]), (0, &json!(2)));
    let (_, brief) = knorke(&["inspect", &yard]);
    assert!(brief["entities"].get("gatekeeper").is_none());
    assert_eq!(run_it()["events"], before["events"]);
}

#[test]
fn a_wrong_command_line_says_how_and_a_missing_file_where() {
    let (code, answer) = knorke(&["explode"]);
    assert_eq!(code, 2);
    assert_eq!(answer["diagnostics"][0]["code"], "knorke.agent.usage");
    let (code, answer) = knorke(&["validate", "no/such/file.json"]);
    assert_eq!(code, 1);
    assert_eq!(answer["diagnostics"][0]["code"], "knorke.agent.io");
    assert_eq!(answer["diagnostics"][0]["path"], "no/such/file.json");
}

/// A picture of the scene, and a change to the lamp shows in it. Skips without a Vulkan
/// device or the shader packs unless `KNORKE_REQUIRE_GPU=1`.
#[cfg(feature = "gpu")]
#[test]
fn render_writes_a_picture_that_follows_the_scene() {
    let dir = workspace("render");
    let yard = path(&dir, "yard.json");
    let shaders = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/shaders");
    let picture = |name: &str| -> Option<Vec<u8>> {
        let out = path(&dir, name);
        let (code, answer) = knorke(&["render", &yard, "--out", &out, "--shaders", shaders]);
        if code != 0 {
            let reason = answer["diagnostics"][0]["code"]
                .as_str()
                .unwrap()
                .to_owned();
            let skippable = reason == "knorke.stealth.view.no_gpu"
                || reason == "knorke.stealth.view.no_shaders";
            let required = std::env::var_os("KNORKE_REQUIRE_GPU").is_some_and(|v| v == "1");
            assert!(skippable && !required, "render failed: {answer:#}");
            eprintln!("skipped: {reason}");
            return None;
        }
        assert_eq!(
            (&answer["width"], &answer["height"], &answer["tick"]),
            (&json!(256), &json!(160), &json!(0))
        );
        let mut reader = png::Decoder::new(std::fs::File::open(&out).unwrap())
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        reader.next_frame(&mut pixels).unwrap();
        Some(pixels)
    };
    // Red, green and blue in the middle of cell (x, y), 16 pixels per cell.
    let at = |pixels: &[u8], x: usize, y: usize| -> [u32; 3] {
        let i = ((y * 16 + 8) * 256 + x * 16 + 8) * 4;
        [0, 1, 2].map(|c| u32::from(pixels[i + c]))
    };
    let Some(warm) = picture("warm.png") else {
        return;
    };
    // The lamp lights the cell in front of the guard, not the one behind the wall.
    let (lit, shaded) = (at(&warm, 6, 5), at(&warm, 12, 5));
    assert!(lit[0] > 2 * shaded[0], "lit {lit:?}, shaded {shaded:?}");
    assert!(lit[0] > lit[2], "the lamp is warm: {lit:?}");

    // The agent turns the lamp blue; the next picture shows it.
    let changes = write(
        &dir,
        "blue.json",
        &json!({ "base_revision": 0, "changes": [{
            "kind": "component.set", "entity": "guard", "component": "knorke.stealth.lamp/1",
            "value": { "radius": 9.0, "inner_angle": 28.0, "outer_angle": 45.0,
                       "color": [0.3, 0.5, 1.0], "intensity": 1.6 },
        }] }),
    );
    assert_eq!(knorke(&["mutate", &yard, &changes]).0, 0);
    let blue = picture("blue.png").unwrap();
    let lit = at(&blue, 6, 5);
    assert!(lit[2] > lit[0], "the lamp is blue now: {lit:?}");
    assert_eq!(at(&blue, 12, 5), shaded, "behind the wall nothing changed");
}

#[cfg(not(feature = "gpu"))]
#[test]
fn render_without_a_picture_says_so() {
    let dir = workspace("render_off");
    let (yard, out) = (path(&dir, "yard.json"), path(&dir, "x.png"));
    let (code, answer) = knorke(&["render", &yard, "--out", &out]);
    assert_eq!(code, 1);
    assert_eq!(answer["diagnostics"][0]["code"], "knorke.game.no_picture");
}

/// A run of `scene` recorded under the header of `yard`: what a recording of another build
/// of the game looks like to `verify`.
fn forged_recording(yard: &str, scene: &str) -> Vec<u8> {
    use knorke_scene::Scene;
    use knorke_stealth::{Order, replay_header};
    let orders: Vec<knorke_agent::Order<Stealth>> = [(2, [6, 5]), (18, [13, 8])]
        .into_iter()
        .map(|(tick, goto)| knorke_game::Timed {
            tick,
            order: Order { goto },
        })
        .collect();
    let scene = Scene::from_text(scene).unwrap();
    let (_, log) = knorke_agent::execute::<Stealth>(&scene, &orders, 60, true).unwrap();
    let mut log = log.unwrap();
    log.header = replay_header(&Scene::from_text(yard).unwrap());
    let mut bytes = Vec::new();
    log.write(&mut bytes);
    bytes
}

#[test]
fn verify_accepts_its_own_recording_and_names_the_first_diverging_tick() {
    let dir = workspace("verify");
    let yard = path(&dir, "yard.json");
    let orders = write(&dir, "orders.json", &bold());
    let replay = path(&dir, "run.knrp");
    let (code, rec) = knorke(&[
        "execute", &yard, "--ticks", "40", "--orders", &orders, "--record", &replay,
    ]);
    assert_eq!(code, 0, "{rec:#}");
    assert!(rec["replay"]["bytes"].as_u64().unwrap() > 0);
    // Plain `execute` has no invariant findings to report.
    assert!(rec.get("diagnostics").is_none());
    let (code, ok) = knorke(&["verify", &yard, &replay]);
    assert_eq!(
        (code, &ok["ok"], &ok["ticks"]),
        (0, &json!(true), &json!(40)),
        "{ok:#}"
    );

    // Same scene id, other rules: a gap in the wall that the yard does not have. Its
    // recording does not verify against the yard as it is.
    let mut other: Value = serde_json::from_str(YARD).unwrap();
    other["entities"]["yard"]["knorke.stealth.yard/1"]["walls"]
        .as_array_mut()
        .unwrap()
        .retain(|w| *w != json!([8, 5]));
    let forged = forged_recording(YARD, &other.to_string());
    let bad = path(&dir, "forged.knrp");
    std::fs::write(&bad, forged).unwrap();
    let (code, answer) = knorke(&["verify", &yard, &bad]);
    assert_eq!(code, 1, "{answer:#}");
    let d = &answer["diagnostics"][0];
    assert_eq!(d["code"], "knorke.agent.replay_diverged");

    // The first tick after which the two scenes' runs differ, found independently: the
    // smallest run length whose final checksums differ ends with that tick.
    let other_file = write(&dir, "other.json", &other);
    let checksum = |scene: &str, n: u64| {
        knorke(&[
            "execute",
            scene,
            "--ticks",
            &n.to_string(),
            "--orders",
            &orders,
        ])
        .1["checksum"]
            .clone()
    };
    let n = (1..=60)
        .find(|&n| checksum(&yard, n) != checksum(&other_file, n))
        .expect("the gap changes the run");
    assert_eq!(d["path"], format!("tick/{}", n - 1), "{d}");
    assert!(
        d["message"]
            .as_str()
            .unwrap()
            .contains("knorke.stealth.actors"),
        "{d}"
    );
}

#[test]
fn verify_rejects_a_recording_of_another_scene() {
    let dir = workspace("verify_scene");
    let yard = path(&dir, "yard.json");
    let replay = path(&dir, "run.knrp");
    let (code, _) = knorke(&["execute", &yard, "--ticks", "5", "--record", &replay]);
    assert_eq!(code, 0);
    // One value of the scene changed.
    let mut other: Value = serde_json::from_str(YARD).unwrap();
    other["entities"]["guard"]["knorke.stealth.guard/1"]["give_up_after"] = json!(7);
    std::fs::write(path(&dir, "other.json"), other.to_string()).unwrap();
    let (code, answer) = knorke(&["verify", &path(&dir, "other.json"), &replay]);
    assert_eq!(code, 1);
    assert_eq!(answer["diagnostics"][0]["code"], "knorke.game.replay_scene");
}

#[test]
fn seek_shows_the_state_of_a_recording_at_any_tick() {
    let dir = workspace("seek");
    let yard = path(&dir, "yard.json");
    let orders = write(&dir, "orders.json", &bold());
    let replay = path(&dir, "run.knrp");
    knorke(&[
        "execute", &yard, "--ticks", "40", "--orders", &orders, "--record", &replay,
    ]);
    // Tick 0 is the scene as it starts, tick k a fresh run of k ticks.
    for k in [0, 1, 19, 40] {
        let n = k.to_string();
        let (code, at) = knorke(&["seek", &yard, &replay, &n]);
        assert_eq!(code, 0, "{at:#}");
        let (_, fresh) = knorke(&["execute", &yard, "--ticks", &n, "--orders", &orders]);
        assert_eq!(at["ticks"], k);
        for field in ["checksum", "intruder", "guards"] {
            assert_eq!(at[field], fresh[field], "{field} at tick {k}");
        }
    }
    let (code, late) = knorke(&["seek", &yard, &replay, "41"]);
    assert_eq!(code, 1);
    assert_eq!(late["diagnostics"][0]["code"], "knorke.agent.tick_range");
}

#[test]
fn minimize_shrinks_padded_orders_to_the_essential_ones() {
    let dir = workspace("minimize");
    let yard = path(&dir, "yard.json");
    let mut padded = bold().as_array().unwrap().clone();
    padded.extend([
        json!({ "tick": 25, "goto": [13, 8] }),
        json!({ "tick": 30, "goto": [6, 5] }),
        json!({ "tick": 35, "goto": [13, 8] }),
    ]);
    let orders = write(&dir, "padded.json", &json!(padded));
    let (code, min) = knorke(&[
        "minimize", &yard, &orders, "--until", "spotted", "--ticks", "40",
    ]);
    assert_eq!(code, 0, "{min:#}");
    // Walking to (6, 5) at tick 2 is enough to be spotted; the padding goes.
    assert_eq!((&min["before"], &min["after"]), (&json!(5), &json!(1)));
    assert_eq!(min["orders"], json!([{ "tick": 2, "goto": [6, 5] }]));
    // The minimal list alone still produces it.
    let small = write(&dir, "small.json", &min["orders"]);
    let (_, run) = knorke(&["execute", &yard, "--ticks", "40", "--orders", &small]);
    assert_eq!(run["events"][0]["kind"], "spotted");
    let (code, none) = knorke(&["minimize", &yard, &orders, "--until", "knorke.nothing"]);
    assert_eq!(code, 1);
    assert_eq!(
        none["diagnostics"][0]["code"],
        "knorke.agent.not_reproduced"
    );
}
