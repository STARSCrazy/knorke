//! Acceptance of the registered `knorke` program, from an edited scene to evidence.
//! Headless simulation and replay run on every host; the picture is a separate strict
//! GPU test, never a successful skip.

use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const YARD: &str = include_str!("../../knorke-stealth/scenes/guard_yard.json");

struct Evidence {
    directory: PathBuf,
    result: Value,
}

impl Evidence {
    fn run(&self, args: &[&str], code: i32) -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_knorke"))
            .current_dir(&self.directory)
            .args(args)
            .output()
            .expect("start the knorke CLI");
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        let answer: Value = serde_json::from_slice(&out.stdout).expect("one JSON object on stdout");
        assert_eq!(answer["ok"], code == 0, "{answer:#}");
        answer
    }

    fn save(&self, file: &str, body: &Value) {
        std::fs::write(
            self.directory.join(file),
            serde_json::to_string_pretty(body).unwrap() + "\n",
        )
        .unwrap();
    }
}

fn accept(name: &str) -> Evidence {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if directory.exists() {
        std::fs::remove_dir_all(&directory).unwrap();
    }
    std::fs::create_dir_all(&directory).unwrap();
    for file in ["original.json", "yard.json"] {
        std::fs::write(directory.join(file), YARD).unwrap();
    }
    let mut evidence = Evidence {
        directory,
        result: Value::Null,
    };

    let guard = "knorke.stealth.guard/1";
    let discover = evidence.run(&["discover"], 0);
    assert_eq!(discover["game"], "stealth");
    assert!(discover["components"][guard].is_object());
    let original = evidence.run(&["inspect", "yard.json", "guard"], 0);
    assert_eq!(original["components"][guard]["post"], json!([3, 5]));

    // Add a gatekeeper near the gap from the established bold run. The new guard's
    // decisions are a visible result of the scene edit, not a change to the simulation code.
    evidence.save(
        "change.json",
        &json!({ "base_revision": original["revision"], "changes": [
            { "kind": "entity.create", "entity": "gatekeeper" },
            { "kind": "component.set", "entity": "gatekeeper",
              "component": guard, "value": { "post": [5, 1], "facing": "east" } },
        ] }),
    );
    let edit = evidence.run(
        &["mutate", "yard.json", "change.json", "--undo", "undo.json"],
        0,
    );
    let valid = evidence.run(&["validate", "yard.json"], 0);
    assert_eq!(edit["revision"], 1);
    assert_eq!(valid["revision"], edit["revision"]);
    assert_eq!(valid["warnings"], json!([]));
    let changed = evidence.run(&["inspect", "yard.json", "gatekeeper"], 0);
    assert_eq!(changed["components"][guard]["post"], json!([5, 1]));

    evidence.save(
        "orders.json",
        &json!([{ "tick": 2, "goto": [6, 5] }, { "tick": 18, "goto": [13, 8] }]),
    );
    let baseline = evidence.run(
        &[
            "execute",
            "original.json",
            "--ticks",
            "40",
            "--orders",
            "orders.json",
        ],
        0,
    );
    let run = evidence.run(
        &[
            "execute",
            "yard.json",
            "--ticks",
            "40",
            "--orders",
            "orders.json",
            "--record",
            "yard.replay",
        ],
        0,
    );
    assert_eq!(run["ticks"], 40);
    assert_ne!(baseline["checksum"], run["checksum"]);
    assert_eq!(
        &run["events"].as_array().unwrap()[..3],
        baseline["events"].as_array().unwrap()
    );
    assert_eq!(
        &run["events"].as_array().unwrap()[3..],
        &[
            json!({ "tick": 22, "kind": "spotted", "guard": "gatekeeper", "at": [7, 1] }),
            json!({ "tick": 22, "kind": "state", "guard": "gatekeeper", "from": "post",
                    "to": "chase", "reason": "intruder_seen" }),
            json!({ "tick": 23, "kind": "state", "guard": "gatekeeper", "from": "chase",
                    "to": "caught", "reason": "within_reach" }),
        ],
    );
    let replay = evidence.run(&["verify-replay", "yard.json", "yard.replay"], 0);
    assert_eq!(replay["ticks"], 40);
    assert_eq!(replay["checked"], 40);
    assert_eq!(replay["commands"], 2);
    assert_eq!(replay["checksum"], run["checksum"]);
    // The recording must bind to the edited scene, never the original or another map.
    let wrong = evidence.run(&["verify-replay", "original.json", "yard.replay"], 1);
    assert_eq!(wrong["diagnostics"][0]["code"], "knorke.game.replay_scene");
    evidence.save("execution.json", &run);
    evidence.save("verification.json", &replay);
    evidence.result = run;
    evidence
}

#[test]
fn edited_stealth_yard_runs_and_replays() {
    accept("stealth-acceptance");
}

#[cfg(feature = "gpu")]
#[test]
#[ignore = "requires shader packs and a Vulkan device; run explicitly for GPU acceptance"]
fn edited_stealth_yard_produces_a_screenshot_of_the_verified_run() {
    use std::fs::File;

    let evidence = accept("stealth-acceptance-gpu");
    let shaders = std::env::var("KNORKE_SHADERS")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/shaders").into());
    let picture = evidence.run(
        &[
            "render",
            "yard.json",
            "--ticks",
            "40",
            "--orders",
            "orders.json",
            "--out",
            "yard.png",
            "--shaders",
            &shaders,
        ],
        0,
    );
    assert_eq!(picture["tick"], evidence.result["ticks"]);
    assert_eq!(picture["checksum"], evidence.result["checksum"]);

    let mut png = png::Decoder::new(File::open(evidence.directory.join("yard.png")).unwrap())
        .read_info()
        .unwrap();
    let mut pixels = vec![0; png.output_buffer_size()];
    let info = png.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (256, 160));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let (pixels, remainder) = pixels[..info.buffer_size()].as_chunks::<4>();
    assert!(remainder.is_empty());
    assert!(pixels.iter().any(|p| p != &pixels[0]));
    evidence.save("picture.json", &picture);
}
