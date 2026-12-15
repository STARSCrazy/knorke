//! The contract between a game and the tools that work it without knowing it (ADR 0031): the
//! agent plane (`knorke-agent`), replay tools, later an MCP adapter.
//!
//! - [`Profile`]: what a game crate implements: its scene rules, how a scene becomes a running
//!   [`Simulation`], what an agent's order means, and what to report after a run.
//! - [`Timed`]: one order at one tick, the line format of an order file.
//! - [`replay_header`], [`read_replay`]: a recording names the scene it was made on by a
//!   checksum of the scene's canonical text, so it is never replayed on another scene.
//!
//! The crate knows no domain module and no GPU: a game crate depends on it, not the other way
//! round.

use knorke_replay::{ReplayHeader, ReplayLog, Simulation};
use knorke_scene::{Registry, Scene};
use knorke_types::{Checksum, Diagnostic, DiagnosticCode, EventCursor, Tick};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A replay file that cannot be read.
pub const REPLAY_FILE: DiagnosticCode = DiagnosticCode::new("knorke.game.replay_file");
/// A replay file recorded on another scene or by another game.
pub const REPLAY_SCENE: DiagnosticCode = DiagnosticCode::new("knorke.game.replay_scene");
/// The game brings no picture of a run ([`Profile::render`] not provided).
pub const NO_PICTURE: DiagnosticCode = DiagnosticCode::new("knorke.game.no_picture");

/// A game as tools see it. Implemented by the game crate on a marker type.
pub trait Profile {
    /// The game's name, e.g. `stealth`; also the second part of its diagnostic codes
    /// (`knorke.stealth.*`, ADR 0030).
    const NAME: &'static str;

    /// The running game.
    type Sim: Simulation;

    /// One input of a run as an agent writes it (JSON with a schema). Semantic, not keys
    /// (ADR 0010, input boundary).
    type Order: Clone + Serialize + DeserializeOwned + JsonSchema;

    /// The component types a scene of this game may hold, with their rules.
    fn registry() -> Registry;

    /// The start of a run on a valid `scene`.
    ///
    /// # Errors
    /// What [`registry`](Self::registry) reports for the scene, if that includes an error.
    fn build(scene: &Scene) -> Result<Self::Sim, Vec<Diagnostic>>;

    /// The command an order gives; it enters the simulation at the order's tick.
    fn command(order: &Self::Order) -> <Self::Sim as Simulation>::Command;

    /// Appends what happened in the tick `tick` that `cursor` has not seen yet, as JSON
    /// objects (each with `"tick"` and `"kind"`). `cursor` belongs to the caller.
    fn report_events(sim: &Self::Sim, cursor: &mut EventCursor, tick: u64, out: &mut Vec<Value>);

    /// Where everyone stands, as one JSON object (merged into the answer of a run).
    fn report_state(sim: &Self::Sim) -> Value;

    /// Appends the findings of the game's invariants on `sim` after the tick `tick`
    /// (ADR 0010): a violation is an error with the invariant's stable code. It must not
    /// change anything that `step` or `save` observes (caches only), so a checked run equals
    /// an unchecked one. The default has none, which costs one empty call per tick of a
    /// headless run.
    fn check(sim: &mut Self::Sim, tick: Tick, out: &mut Vec<Diagnostic>) {
        let _ = (sim, tick, out);
    }

    /// The picture of `sim` as RGBA8 rows (`width * height * 4` bytes) with its size, drawn
    /// with the SPIR-V shader packs in `shaders`. Without a picture the game keeps this
    /// default, which answers [`NO_PICTURE`].
    ///
    /// # Errors
    /// [`NO_PICTURE`], or what the game reports (no device, missing packs).
    fn render(
        sim: &Self::Sim,
        scene: &Scene,
        shaders: &std::path::Path,
    ) -> Result<(Vec<u8>, u32, u32), Vec<Diagnostic>> {
        let _ = (sim, scene, shaders);
        Err(vec![Diagnostic::error(
            NO_PICTURE,
            format!("the game '{}' brings no picture", Self::NAME),
        )])
    }
}

/// One order at the tick it enters: `{"tick": 3, …the order's fields}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Timed<O> {
    /// The tick the command enters at.
    pub tick: u64,
    /// The order.
    #[serde(flatten)]
    pub order: O,
}

/// The head of a recording of a run of `P` on `scene`. It names game and scene by a checksum
/// of the scene's canonical text, so formatting does not matter but any change of content
/// does: a snapshot only fits the scene its simulation was built from.
pub fn replay_header<P: Profile>(scene: &Scene) -> ReplayHeader {
    ReplayHeader {
        app: format!(
            "knorke.{} scene {:016x}",
            P::NAME,
            Checksum::of(scene.to_text().as_bytes()).0
        ),
        ..ReplayHeader::default()
    }
}

/// Reads a recording written with [`ReplayLog::write`] and checks that it was made by `P` on
/// `scene`.
///
/// # Errors
/// [`REPLAY_FILE`] for bytes that are no replay of this format, [`REPLAY_SCENE`] for a
/// replay of another scene or game.
pub fn read_replay<P: Profile>(
    bytes: &[u8],
    scene: &Scene,
) -> Result<ReplayLog<<P::Sim as Simulation>::Command>, Diagnostic> {
    let log = ReplayLog::read(bytes)
        .map_err(|e| Diagnostic::error(REPLAY_FILE, format!("not a readable replay: {e:?}")))?;
    let want = replay_header::<P>(scene).app;
    if log.header.app != want {
        return Err(Diagnostic::error(
            REPLAY_SCENE,
            format!("recorded on '{}', this scene is '{want}'", log.header.app),
        ));
    }
    Ok(log)
}
