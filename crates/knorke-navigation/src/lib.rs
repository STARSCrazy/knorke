// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-nav/src/lib.rs.
//! Path search for games.
//!
//! * [`nav::Navigator`] is the entry point: one object per kind of grid
//!   (square or hex) for paths, areas, smoothing and formations. Future C or
//!   WebAssembly bindings only translate to it.
//! * Tracing: every call that decides something has a `_traced` form that
//!   reports to a [`knorke_observe::Sink`] ([`nav::NavTrace`], [`SearchTrace`],
//!   [`smooth::SmoothTrace`], [`formation::FormationTrace`]); the plain call
//!   is the traced one with [`knorke_observe::NoopSink`] and costs nothing.
//! * [`Search`] is the one search core. With a [`Goal`] that estimates the
//!   remaining cost it is A*; with an estimate of 0 it is Dijkstra. It can be
//!   stopped after any number of expanded nodes and continued later, and it
//!   reports what it does through an [`knorke_observe::Sink`].
//! * [`Graph`] is how the search sees a map. The game keeps its own map and
//!   answers neighbour questions; nothing is copied.
//! * [`dstar`] keeps a path up to date while the map changes (D* Lite).
//! * [`flow`] serves many walkers with one search (flow fields).
//! * [`smooth`] straightens grid paths; [`formation`] moves groups.
//! * [`topology`] switches between square and hex at run time.
//! * [`components`] labels the connected parts of a map once, for a quick
//!   and sure "unreachable" before a search.
//! * [`grid`] adapts 2D grids with levels (stairs, bridges) to [`Graph`].
//!
//! Costs are non-negative integers ([`Cost`]). Sums that would overflow are
//! not followed and are reported ([`Search::cost_overflow`]).

mod open_list;
pub mod search;
mod table;

pub mod components;
pub mod dstar;
pub mod flow;
pub mod formation;
pub mod grid;
pub mod hex;
pub mod nav;
pub mod smooth;
pub mod topology;

#[cfg(test)]
mod test_support;

pub use nav::Budget;

pub use search::{
    Cost, Goal, Graph, Limits, NoGoal, PathResult, ReverseBuffers, Reversed, SEARCH_TREE, Search,
    SearchStatus, SearchTrace, check_search, find_path,
};

// Invariants (ADR 0010): one code and one check per state type; register them with
// `knorke_observe::Invariants::add(code, every, ...)`.
pub use dstar::{DSTAR, check_dstar};
pub use flow::{FLOW_FIELD, FlowStep, check_flow_field};
pub use nav::{NAVIGATOR, check_navigator};
