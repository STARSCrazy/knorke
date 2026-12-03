//! The agent plane (plan section 8, ADR 0018): the operations an agent works a scene with.
//!
//! Each operation is a function over typed values; [`run`] is the command line on top of
//! them and answers with one JSON object. An MCP adapter would call the same functions.
//!
//! - [`discover`]: what exists, as JSON Schema generated from the Rust types.
//! - [`inspect`]: a scene in brief, or one entity in full.
//! - `validate`: `knorke_scene::Registry::validate` with the profile's registry.
//! - `mutate`: `knorke_scene::Scene::apply`: a change set, all or nothing, answered with its
//!   undo.
//! - [`execute`]: runs the scene headless for a number of ticks and reports what happened.
//!   The CLI can save that exact run with `--record`; `verify-replay` checks the saved ticks
//!   against a fresh simulation of the same scene.
//! - [`render`]: the same run, drawn after its last tick and written as a PNG (feature
//!   `gpu`).
//!
//! Every operation is generic over the game's [`Profile`] (ADR 0031): `run::<P>` is the whole
//! command line for the game `P`. The program `knorke` runs it for the built-in game
//! (`knorke_stealth::Stealth`); another game gets its own program with one line.

mod render;

pub use render::{DEFAULT_SHADERS, render};

use std::io::Write;
use std::path::Path;

use knorke_game::{Profile, Timed, read_replay, replay_header};
use knorke_replay::{
    NoRecord, RecordOptions, Recorder, Simulation, TickDriver, VerifyError, verify,
};
use knorke_runtime::{FixedStep, Runtime};
use knorke_scene::{ChangeSet, Scene, diagnostic_json, has_errors};
use knorke_types::{Diagnostic, DiagnosticCode, EventCursor, SnapshotBuf, Tick};
use serde_json::{Value, json};

/// A file could not be read or written.
pub const IO: DiagnosticCode = DiagnosticCode::new("knorke.agent.io");
/// A file that is not JSON of the expected shape.
pub const MALFORMED: DiagnosticCode = DiagnosticCode::new("knorke.agent.malformed");
/// The command line was not understood.
pub const USAGE: DiagnosticCode = DiagnosticCode::new("knorke.agent.usage");
/// `inspect` was asked for an entity the scene does not have.
pub const UNKNOWN_ENTITY: DiagnosticCode = DiagnosticCode::new("knorke.agent.unknown_entity");

/// A replay differs from the simulation or cannot restore its start state.
pub const REPLAY_VERIFY: DiagnosticCode = DiagnosticCode::new("knorke.agent.replay_verify");

/// The most ticks one `execute` runs.
pub const MAX_TICKS: u64 = 100_000;

const USAGE_TEXT: &str = "knorke discover | inspect <scene> [entity] | validate <scene> | \
    mutate <scene> <changes> [--undo <file>] | execute <scene> [--ticks <n>] [--orders <file>] \
    [--record <file>] | verify-replay <scene> <file> | \
    render <scene> --out <file.png> [--ticks <n>] [--orders <file>] [--shaders <dir>]";

/// One input of a run of the game `P`: its order at a tick (`{"tick": n, …}`).
pub type Order<P> = Timed<<P as Profile>::Order>;

/// What exists: the formats and component types of the game `P` as JSON Schema, and the
/// operations.
pub fn discover<P: Profile>() -> Value {
    let schema = |s: schemars::Schema| serde_json::to_value(s).unwrap_or(Value::Null);
    json!({
        "scene": schema(schemars::schema_for!(Scene)),
        "change_set": schema(schemars::schema_for!(ChangeSet)),
        "game": P::NAME,
        "orders": schema(schemars::schema_for!(Vec<Order<P>>)),
        "components": P::registry().schemas(),
        "operations": USAGE_TEXT,
    })
}

/// The scene in brief (entities with their component ids), or everything about `entity`.
///
/// # Errors
/// [`UNKNOWN_ENTITY`].
pub fn inspect(scene: &Scene, entity: Option<&str>) -> Result<Value, Diagnostic> {
    match entity {
        None => {
            let entities: serde_json::Map<String, Value> = scene
                .entities
                .iter()
                .map(|(name, e)| (name.clone(), json!(e.keys().collect::<Vec<_>>())))
                .collect();
            Ok(json!({ "revision": scene.revision, "entities": entities }))
        }
        Some(name) => match scene.entities.get(name) {
            Some(e) => Ok(json!({ "revision": scene.revision, "entity": name, "components": e })),
            None => Err(
                Diagnostic::error(UNKNOWN_ENTITY, format!("no entity named {name}"))
                    .at(format!("entities/{name}")),
            ),
        },
    }
}

/// The start of a headless run of `scene`: one tick per call.
fn start<P: Profile>(scene: &Scene) -> Result<Runtime<P::Sim>, Vec<Diagnostic>> {
    let sim = P::build(scene)?;
    Ok(Runtime::new(
        sim,
        NoRecord,
        FixedStep::new(1, 1),
        Tick::ZERO,
    ))
}

/// Runs the next tick with the orders that name it.
fn tick<P: Profile, D: TickDriver<P::Sim>>(rt: &mut Runtime<P::Sim, D>, orders: &[Order<P>]) {
    let now = rt.next_tick().0;
    for order in orders.iter().filter(|o| o.tick == now) {
        rt.submit(P::command(&order.order));
    }
    rt.tick();
}

/// Runs `scene` headless for `ticks` ticks with `orders` and reports the events, where
/// everyone ended up ([`Profile::report_state`]) and the checksum of the final state (equal
/// runs have equal checksums).
///
/// # Errors
/// What [`Profile::build`] reports for the scene.
pub fn execute<P: Profile>(
    scene: &Scene,
    orders: &[Order<P>],
    ticks: u64,
) -> Result<Value, Vec<Diagnostic>> {
    let mut rt = start::<P>(scene)?;
    Ok(execute_run::<P, _>(&mut rt, orders, ticks))
}

fn execute_run<P: Profile, D: TickDriver<P::Sim>>(
    rt: &mut Runtime<P::Sim, D>,
    orders: &[Order<P>],
    ticks: u64,
) -> Value {
    let mut cursor = EventCursor::default();
    let mut events = Vec::new();
    for t in 0..ticks.min(MAX_TICKS) {
        tick::<P, _>(rt, orders);
        P::report_events(&rt.sim, &mut cursor, t, &mut events);
    }
    let mut answer = json!({
        "ticks": rt.next_tick().0,
        "events": events,
        "checksum": state_checksum(&rt.sim),
    });
    if let (Value::Object(answer), Value::Object(report)) = (&mut answer, P::report_state(&rt.sim))
    {
        answer.extend(report);
    }
    answer
}

fn state_checksum(sim: &impl Simulation) -> String {
    let mut state = SnapshotBuf::new();
    sim.save(&mut state);
    format!("{:016x}", state.checksum().0)
}

fn execute_recorded<P: Profile>(
    scene: &Scene,
    orders: &[Order<P>],
    ticks: u64,
    path: &str,
) -> Result<Value, Vec<Diagnostic>> {
    let sim = P::build(scene)?;
    let recorder = Recorder::start(
        &sim,
        Tick::ZERO,
        replay_header::<P>(scene),
        RecordOptions::default(),
    );
    let mut rt = Runtime::new(sim, recorder, FixedStep::new(1, 1), Tick::ZERO);
    let mut answer = execute_run::<P, _>(&mut rt, orders, ticks);

    let mut bytes = Vec::new();
    rt.driver.into_log().write(&mut bytes);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|e| one(io_error(path, &e)))?;
    answer["replay"] = json!(path);
    Ok(answer)
}

fn verify_recorded<P: Profile>(scene: &Scene, path: &str) -> Result<Value, Vec<Diagnostic>> {
    let bytes = std::fs::read(path).map_err(|e| one(io_error(path, &e)))?;
    let log = read_replay::<P>(&bytes, scene).map_err(|d| one(d.at(path)))?;
    let mut sim = P::build(scene)?;
    let report = verify(&mut sim, &log).map_err(|e| {
        let message = match e {
            VerifyError::Restore(error) => format!("could not restore the recording: {error:?}"),
            VerifyError::Diverged(at) => format!(
                "replay diverged at tick {} in: {}",
                at.tick.0,
                at.sections.join(", "),
            ),
        };
        one(Diagnostic::error(REPLAY_VERIFY, message).at(path))
    })?;
    Ok(json!({
        "ticks": report.ticks, "checked": report.checked,
        "commands": log.command_count(), "checksum": state_checksum(&sim),
    }))
}

/// The [`IO`] diagnostic for `path`, shared by every read and write.
fn io_error(path: &str, e: &dyn core::fmt::Display) -> Diagnostic {
    Diagnostic::error(IO, format!("{path}: {e}")).at(path)
}

fn one(d: Diagnostic) -> Vec<Diagnostic> {
    vec![d]
}

fn read(path: &str) -> Result<String, Diagnostic> {
    std::fs::read_to_string(path).map_err(|e| io_error(path, &e))
}

fn read_scene(path: &str) -> Result<Scene, Diagnostic> {
    Scene::from_text(&read(path)?).map_err(|d| d.at(path))
}

fn read_json<T: serde::de::DeserializeOwned>(path: &str) -> Result<T, Diagnostic> {
    serde_json::from_str(&read(path)?)
        .map_err(|e| Diagnostic::error(MALFORMED, e.to_string()).at(path))
}

fn write(path: &str, text: &str) -> Result<(), Diagnostic> {
    std::fs::write(Path::new(path), text).map_err(|e| io_error(path, &e))
}

fn usage() -> Vec<Diagnostic> {
    vec![Diagnostic::error(USAGE, USAGE_TEXT)]
}

/// The value after `flag` in `args`, if the flag is there.
fn option<'a>(args: &'a [String], flag: &str) -> Result<Option<&'a str>, Vec<Diagnostic>> {
    match args.iter().position(|a| a == flag) {
        None => Ok(None),
        Some(i) => args.get(i + 1).map(|v| Some(v.as_str())).ok_or_else(usage),
    }
}

fn operate<P: Profile>(args: &[String]) -> Result<Value, Vec<Diagnostic>> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    match (arg(0), arg(1)) {
        (Some("discover"), None) => Ok(discover::<P>()),
        (Some("inspect"), Some(path)) => {
            inspect(&read_scene(path).map_err(one)?, arg(2)).map_err(one)
        }
        (Some("validate"), Some(path)) => {
            let scene = read_scene(path).map_err(one)?;
            let found = P::registry().validate(&scene);
            if has_errors(&found) {
                return Err(found);
            }
            let warnings: Vec<Value> = found.iter().map(diagnostic_json).collect();
            Ok(json!({ "revision": scene.revision, "warnings": warnings }))
        }
        (Some("mutate"), Some(path)) => {
            let changes = arg(2).ok_or_else(usage)?;
            let mut scene = read_scene(path).map_err(one)?;
            let set: ChangeSet = read_json(changes).map_err(one)?;
            let undo = scene.apply(&P::registry(), &set)?;
            write(path, &scene.to_text()).map_err(one)?;
            if let Some(file) = option(args, "--undo")? {
                let text = serde_json::to_string_pretty(&undo).unwrap_or_default();
                write(file, &(text + "\n")).map_err(one)?;
            }
            Ok(json!({ "revision": scene.revision, "undo": undo }))
        }
        (Some("verify-replay"), Some(scene)) => {
            verify_recorded::<P>(&read_scene(scene).map_err(one)?, arg(2).ok_or_else(usage)?)
        }
        (Some(op @ ("execute" | "render")), Some(path)) => {
            let scene = read_scene(path).map_err(one)?;
            let orders: Vec<Order<P>> = match option(args, "--orders")? {
                Some(file) => read_json(file).map_err(one)?,
                None => Vec::new(),
            };
            let ticks = option(args, "--ticks")?
                .map(|n| n.parse().map_err(|_| usage()))
                .transpose()?;
            if op == "execute" {
                let ticks = ticks.unwrap_or(60);
                if let Some(record) = option(args, "--record")? {
                    execute_recorded::<P>(&scene, &orders, ticks, record)
                } else {
                    execute::<P>(&scene, &orders, ticks)
                }
            } else {
                let out = option(args, "--out")?.ok_or_else(usage)?;
                let shaders = option(args, "--shaders")?;
                // Without `--ticks` the picture shows the scene as it starts.
                render::<P>(&scene, &orders, ticks.unwrap_or(0), shaders, out)
            }
        }
        _ => Err(usage()),
    }
}

/// The command line for the game `P`: runs the operation `args` name (without the program
/// name) and returns the exit code with the answer. The answer is `{"ok": true, ...}` with exit code 0, or
/// `{"ok": false, "diagnostics": [...]}` with exit code 1 (2 for a command line that was
/// not understood).
pub fn run<P: Profile>(args: &[String]) -> (i32, Value) {
    match operate::<P>(args) {
        Ok(Value::Object(mut answer)) => {
            answer.insert("ok".into(), Value::Bool(true));
            (0, Value::Object(answer))
        }
        Ok(other) => (0, json!({ "ok": true, "result": other })),
        Err(found) => {
            let code = if found.iter().any(|d| d.code == USAGE) {
                2
            } else {
                1
            };
            let diagnostics: Vec<Value> = found.iter().map(diagnostic_json).collect();
            (code, json!({ "ok": false, "diagnostics": diagnostics }))
        }
    }
}
