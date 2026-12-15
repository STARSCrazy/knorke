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
//! - `verify`: replays a recording (`execute --record`) on the scene it was made on and names
//!   the first diverging tick and sections.
//! - [`seek_state`]: the state of a recorded run at one tick, to look at around the tick
//!   `verify` names.
//! - [`minimize_orders`]: the fewest orders that still make a run produce a given code.
//! - [`render`]: the same run, drawn after its last tick and written as a PNG (feature
//!   `gpu`).
//!
//! Every operation is generic over the game's [`Profile`] (ADR 0031): `run::<P>` is the whole
//! command line for the game `P`. The program `knorke` runs it for the built-in game
//! (`knorke_stealth::Stealth`); another game gets its own program with one line.

mod render;

pub use render::{DEFAULT_SHADERS, render};

use std::path::Path;

use knorke_game::{Profile, Timed, read_replay, replay_header};
use knorke_replay::{
    RecordOptions, Recorder, ReplayLog, Simulation, VerifyError, ddmin, seek, verify,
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

/// The start state of a recording does not restore in this build (snapshot format changed?).
pub const REPLAY_RESTORE: DiagnosticCode = DiagnosticCode::new("knorke.agent.replay_restore");
/// A replay whose checksums differ from the run it was recorded from.
pub const REPLAY_DIVERGED: DiagnosticCode = DiagnosticCode::new("knorke.agent.replay_diverged");

/// `seek` was asked for a tick the recording does not cover.
pub const TICK_RANGE: DiagnosticCode = DiagnosticCode::new("knorke.agent.tick_range");
/// `minimize` was asked for a code the full run does not produce.
pub const NOT_REPRODUCED: DiagnosticCode = DiagnosticCode::new("knorke.agent.not_reproduced");

/// The most ticks one `execute` runs.
pub const MAX_TICKS: u64 = 100_000;

const USAGE_TEXT: &str = "knorke discover | inspect <scene> [entity] | validate <scene> | \
    mutate <scene> <changes> [--undo <file>] | execute <scene> [--ticks <n>] [--orders <file>] [--record <file>] | \
    verify <scene> <replay> | seek <scene> <replay> <tick> | \
    minimize <scene> <orders> --until <code> [--ticks <n>] | render <scene> --out <file.png> [--ticks <n>] [--orders <file>] [--shaders <dir>]";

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

type Command<P> = <<P as Profile>::Sim as Simulation>::Command;

/// The invariant findings of a run, capped so a long run stays small: the first finding of
/// each code, then one count of the rest.
#[derive(Default)]
struct Findings {
    first: Vec<Diagnostic>,
    more: Vec<(DiagnosticCode, u64)>,
}

impl Findings {
    fn add(&mut self, found: &mut Vec<Diagnostic>) {
        for d in found.drain(..) {
            match self.first.iter().position(|f| f.code == d.code) {
                None => {
                    self.more.push((d.code.clone(), 0));
                    self.first.push(d);
                }
                Some(i) => self.more[i].1 += 1,
            }
        }
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        for (code, n) in self.more.into_iter().filter(|(_, n)| *n > 0) {
            self.first.push(Diagnostic::error(
                code,
                format!("{n} more findings of this code"),
            ));
        }
        self.first
    }
}

/// Where a run stands after `ticks` ticks: the checksum of its state (equal runs have equal
/// checksums) and [`Profile::report_state`]. One shape for `execute` and `seek`.
fn state_json<P: Profile>(sim: &P::Sim, ticks: u64) -> Value {
    let mut state = SnapshotBuf::new();
    sim.save(&mut state);
    let mut answer = json!({
        "ticks": ticks,
        "checksum": format!("{:016x}", state.checksum().0),
    });
    if let (Value::Object(answer), Value::Object(report)) = (&mut answer, P::report_state(sim)) {
        answer.extend(report);
    }
    answer
}

/// The answer of [`execute`] and, if asked for, the recording of the run.
pub type Executed<P> = (Value, Option<ReplayLog<Command<P>>>);

/// A headless run, recorded or not (`None` is the plain `sim.step`).
type Run<P> = Runtime<<P as Profile>::Sim, Option<Recorder<Command<P>>>>;

/// The start of a headless run of `scene`: one tick per call; with `record` it is recorded
/// under the scene's replay header.
fn start<P: Profile>(scene: &Scene, record: bool) -> Result<Run<P>, Vec<Diagnostic>> {
    let sim = P::build(scene)?;
    let recorder = record.then(|| {
        Recorder::start(
            &sim,
            Tick::ZERO,
            replay_header::<P>(scene),
            RecordOptions::default(),
        )
    });
    Ok(Runtime::new(
        sim,
        recorder,
        FixedStep::new(1, 1),
        Tick::ZERO,
    ))
}

/// Runs the next tick with the orders that name it.
fn tick<P: Profile>(rt: &mut Run<P>, orders: &[Order<P>]) {
    let now = rt.next_tick().0;
    for order in orders.iter().filter(|o| o.tick == now) {
        rt.submit(P::command(&order.order));
    }
    rt.tick();
}

/// Runs `scene` headless for `ticks` ticks with `orders` and reports the events, where
/// everyone ended up ([`Profile::report_state`]) and the checksum of the final state (equal
/// runs have equal checksums). Violated invariants ([`Profile::check`]) come as `diagnostics`
/// (only when there are some). With `record` the run is also returned as a replay.
///
/// # Errors
/// What [`Profile::build`] reports for the scene.
pub fn execute<P: Profile>(
    scene: &Scene,
    orders: &[Order<P>],
    ticks: u64,
    record: bool,
) -> Result<Executed<P>, Vec<Diagnostic>> {
    let mut rt = start::<P>(scene, record)?;
    let mut cursor = EventCursor::default();
    let mut events = Vec::new();
    let mut found = Vec::new();
    let mut findings = Findings::default();
    for t in 0..ticks.min(MAX_TICKS) {
        tick::<P>(&mut rt, orders);
        P::report_events(&rt.sim, &mut cursor, t, &mut events);
        P::check(&mut rt.sim, Tick(t), &mut found);
        findings.add(&mut found);
    }
    let mut answer = state_json::<P>(&rt.sim, rt.next_tick().0);
    answer["events"] = json!(events);
    let found = findings.finish();
    if !found.is_empty() {
        answer["diagnostics"] = found.iter().map(diagnostic_json).collect();
    }
    Ok((answer, rt.driver.map(Recorder::into_log)))
}

/// Replays `log` on a fresh build of `scene` and compares every recorded checksum.
///
/// # Errors
/// [`REPLAY_RESTORE`], or [`REPLAY_DIVERGED`] at `tick/<n>` for the first tick whose state
/// differs, naming the differing sections; what [`Profile::build`] reports for the scene.
pub fn verify_replay<P: Profile>(
    scene: &Scene,
    log: &ReplayLog<Command<P>>,
) -> Result<Value, Vec<Diagnostic>> {
    let mut sim = P::build(scene)?;
    match verify(&mut sim, log) {
        Ok(r) => {
            Ok(json!({ "ticks": r.ticks, "checked": r.checked, "commands": log.command_count() }))
        }
        Err(VerifyError::Restore(e)) => Err(one(Diagnostic::error(
            REPLAY_RESTORE,
            format!(
                "the start state does not restore in this build (snapshot format changed?): {e:?}"
            ),
        ))),
        Err(VerifyError::Diverged(d)) => Err(one(Diagnostic::error(
            REPLAY_DIVERGED,
            format!(
                "state differs after tick {} in {}",
                d.tick.0,
                d.sections.join(", ")
            ),
        )
        .at(format!("tick/{}", d.tick.0)))),
    }
}

/// The state of the recorded run `log` of `scene` at the start of `tick` (after `tick`
/// ticks, so `0` is the scene as it starts), in the form `execute` reports its end state.
///
/// # Errors
/// [`TICK_RANGE`] outside the recording, [`REPLAY_RESTORE`]; what [`Profile::build`] reports
/// for the scene.
pub fn seek_state<P: Profile>(
    scene: &Scene,
    log: &ReplayLog<Command<P>>,
    tick: u64,
) -> Result<Value, Vec<Diagnostic>> {
    let (first, last) = (log.start().tick.0, log.end_tick().0);
    if !(first..=last).contains(&tick) {
        return Err(one(Diagnostic::error(
            TICK_RANGE,
            format!("the recording covers ticks {first} to {last}, not {tick}"),
        )
        .at(format!("tick/{tick}"))));
    }
    let mut sim = P::build(scene)?;
    seek(&mut sim, log, Tick(tick)).map_err(|e| {
        one(Diagnostic::error(
            REPLAY_RESTORE,
            format!("the keyframe does not restore in this build: {e:?}"),
        ))
    })?;
    Ok(state_json::<P>(&sim, tick))
}

/// Whether a run's answer holds `code`: as a finding or as the `kind` of an event.
fn has_code(answer: &Value, code: &str) -> bool {
    let any = |key: &str, field: &str| {
        answer[key]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x[field] == code))
    };
    any("diagnostics", "code") || any("events", "kind")
}

/// The fewest of `orders` (ddmin, 1-minimal, in their order) for which running `scene` for
/// `ticks` ticks still produces `code`, as a finding or as an event kind. The answer lists
/// the orders and the count before and after.
///
/// # Errors
/// [`NOT_REPRODUCED`] if the full list does not produce `code`; what [`execute`] reports.
pub fn minimize_orders<P: Profile>(
    scene: &Scene,
    orders: &[Order<P>],
    ticks: u64,
    code: &str,
) -> Result<Value, Vec<Diagnostic>> {
    let mut error = None;
    let mut fails = |subset: &[usize]| {
        let picked: Vec<Order<P>> = subset.iter().map(|&i| orders[i].clone()).collect();
        match execute::<P>(scene, &picked, ticks, false) {
            Ok((answer, _)) => has_code(&answer, code),
            Err(e) => {
                error = Some(e);
                false
            }
        }
    };
    let all: Vec<usize> = (0..orders.len()).collect();
    if !fails(&all) {
        return Err(error.unwrap_or_else(|| {
            one(Diagnostic::error(
                NOT_REPRODUCED,
                format!(
                    "running all {} orders for {ticks} ticks does not produce {code}",
                    orders.len()
                ),
            ))
        }));
    }
    let keep = ddmin(orders.len(), fails);
    Ok(json!({
        "code": code,
        "before": orders.len(),
        "after": keep.len(),
        "orders": keep.iter().map(|&i| &orders[i]).collect::<Vec<_>>(),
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
        (Some("verify"), Some(path)) => {
            let scene = read_scene(path).map_err(one)?;
            let file = arg(2).ok_or_else(usage)?;
            let bytes = std::fs::read(file).map_err(|e| one(io_error(file, &e)))?;
            let log = read_replay::<P>(&bytes, &scene).map_err(|d| one(d.at(file)))?;
            verify_replay::<P>(&scene, &log)
        }
        (Some("seek"), Some(path)) => {
            let scene = read_scene(path).map_err(one)?;
            let file = arg(2).ok_or_else(usage)?;
            let tick = arg(3).and_then(|t| t.parse().ok()).ok_or_else(usage)?;
            let bytes = std::fs::read(file).map_err(|e| one(io_error(file, &e)))?;
            let log = read_replay::<P>(&bytes, &scene).map_err(|d| one(d.at(file)))?;
            seek_state::<P>(&scene, &log, tick)
        }
        (Some("minimize"), Some(path)) => {
            let scene = read_scene(path).map_err(one)?;
            let orders: Vec<Order<P>> = read_json(arg(2).ok_or_else(usage)?).map_err(one)?;
            let code = option(args, "--until")?.ok_or_else(usage)?;
            let ticks = option(args, "--ticks")?
                .map(|n| n.parse().map_err(|_| usage()))
                .transpose()?;
            minimize_orders::<P>(&scene, &orders, ticks.unwrap_or(60), code)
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
                let record = option(args, "--record")?;
                let (mut answer, log) =
                    execute::<P>(&scene, &orders, ticks.unwrap_or(60), record.is_some())?;
                if let (Some(file), Some(log)) = (record, log) {
                    let mut bytes = Vec::new();
                    log.write(&mut bytes);
                    std::fs::write(file, &bytes).map_err(|e| one(io_error(file, &e)))?;
                    answer["replay"] = json!({ "file": file, "bytes": bytes.len() });
                }
                Ok(answer)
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
