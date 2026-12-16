// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/mod.rs.
//! World memory: what a character knows, and for how long.
//!
//! The blocks, each usable alone:
//!
//! - [`Knowledge`]: a bounded table of [`Fact`]s keyed by subject and kind.
//! - [`Outbox`], [`Inbox`] and [`route`]: messages with a delay and a
//!   cooldown; [`route`] picks the recipients and [`arrival`] the time a
//!   message reaches one.
//! - [`Areas`]: places to stay out of or pay extra for.
//! - [`Progress`]: whether a chase still gets closer.
//! - [`Timers`]: ids that count as "on" for a while (ignore a target, no
//!   alarm again).
//! - [`Interval`]: "do this every N ticks".
//! - [`Rendezvous`]: a meeting point with a time limit; members wait for
//!   each other at most a while, then all start together.
//! - [`Streak`]: events about one subject in a row, each within a window of
//!   the last ("lost the same target three times lately").
//! - [`supersedes`]: whether a new fact takes the place of a held one (kept
//!   for a minimum time unless the new one is stronger).
//! - [`Alertness`]: a value with levels that rises and decays.
//! - [`GoalGuess`]: where the one I watch is heading, from the steps I saw
//!   (Bayes over candidate goals).
//! - [`in_line_of_fire`] and [`focus_target`]: who must not be shot at past a
//!   target, and one common target a group keeps while it moves; [`engage`]:
//!   fire at a hostile in reach or close in on it first.
//! - [`middle`] and [`leash`]: the middle of a group and how far a member
//!   strays from it (or any anchor), in percent of a leash, as a ready input
//!   for a decision.
//! - [`points_around`] and [`sweep_heading`]: spread points around a place
//!   and turn the view while looking around.
//!
//! The tables that store, drop or hand out something ([`Knowledge`],
//! [`Areas`], [`Timers`], [`Outbox`], [`Inbox`]) have a `*_traced` form of
//! each such call that tells what happened ([`KnowledgeTrace`],
//! [`AreasTrace`], [`TimersTrace`], [`MessageTrace`]), and so has
//! [`GoalGuess`] for its updates ([`GoalGuessTrace`]); the rest are plain
//! values whose results already say everything.
//!
//! Time is the simulation [`Tick`](knorke_types::Tick); ages are saturating
//! ([`Tick::age`](knorke_types::Tick::age)), so a time stamp from the future
//! reads as age 0. Durations and limits the game configures (hold, lifetime,
//! cooldown, delay, `max_age`) stay `u32` ticks. Everything is integer only
//! and deterministic.

mod alertness;
mod areas;
mod fire;
mod geometry;
mod goal_guess;
mod interval;
mod knowledge;
mod leash;
mod messages;
mod pace;
mod progress;
mod rendezvous;
mod route;
mod streak;
mod timers;

#[cfg(test)]
mod goal_guess_tests;
#[cfg(test)]
mod invariant_tests;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tests;

pub use alertness::{AlertConfig, Alertness, check_alertness};
pub use areas::{Area, Areas, AreasTrace, check_areas};
pub use fire::{Engage, Shot, engage, focus_target, in_line_of_fire};
pub use geometry::{LOOK_OFFSETS, PointPattern, Sine, points_around, sine, sweep_heading};
pub use goal_guess::{
    GOAL_COLUMNS, GoalGuess, GoalGuessConfig, GoalGuessTrace, MAX_GOALS, MAX_MOVES, StepError,
    check_goal_guess,
};
pub use interval::Interval;
pub use knowledge::{
    Evict, Fact, Knowledge, KnowledgeTrace, SOURCE_HEARD, SOURCE_OWN, SOURCE_TOLD, check_knowledge,
    supersedes,
};
pub use leash::{LEASH_END, leash, middle};
pub use messages::{
    Inbox, Message, MessageTrace, Outbox, Refused, arrival, check_inbox, check_outbox,
};
pub use pace::{Pace, pace};
pub use progress::Progress;
pub use rendezvous::{Go, Rendezvous};
pub use route::{Distance, Metric, Route, distance, route, route_into};
pub(crate) use route::{dist_pos, limit};
pub use streak::Streak;
pub use timers::{Timers, TimersTrace, check_timers};

pub use knorke_grid::Pos;

/// A memory was asked for with capacity 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ZeroCapacity;

impl std::fmt::Display for ZeroCapacity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "capacity must be at least 1")
    }
}

impl std::error::Error for ZeroCapacity {}

/// Restore of a bounded table: reads the capacity (u64) and the items into `items`, reusing
/// its buffer. A zero capacity or more items than it clears `items` and returns `bad`.
pub(crate) fn get_bounded<T: knorke_types::SnapshotValue>(
    r: &mut knorke_types::Reader<'_>,
    items: &mut Vec<T>,
    bad: knorke_types::SnapshotError,
) -> Result<usize, knorke_types::SnapshotError> {
    let capacity = usize::try_from(r.get::<u64>()?).map_err(|_| bad.clone())?;
    if let Err(e) = r.get_into_vec(items) {
        items.clear();
        return Err(e);
    }
    if capacity == 0 || items.len() > capacity {
        items.clear();
        return Err(bad);
    }
    Ok(capacity)
}

/// A position as a nested object `name` with fields `x`, `y` and `z` (for [`Inspect`]
/// impls).
///
/// [`Inspect`]: knorke_observe::Inspect
pub(crate) fn inspect_pos(v: &mut dyn knorke_observe::Visitor, name: &str, p: Pos) {
    v.begin_object(name);
    v.field("x", p[0]);
    v.field("y", p[1]);
    v.field("z", p[2]);
    v.end();
}
