// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/lib.rs.
//! Decisions for game AI: score every pair of option and target, then choose.
//!
//! This is "utility AI". A [`Decider`] holds the options a character has
//! (attack, flee, heal, ...). Each option has a weight and a list of
//! [`Consideration`]s. A consideration reads one raw number the game measured
//! for a candidate (distance, own health, enemies near, ...) and turns it
//! into a factor between 0 and 1 through a [`Curve`]. A [`pull`] sets how
//! much the factor counts. The factors of an option are put together by a
//! [`Combine`] (product by default); factors marked [`Apply::Multiply`] are
//! multiplied onto the result afterwards.
//!
//! A [`Candidate`] is one pair of option and target. The game fills one row
//! of raw inputs per candidate; [`Decider::decide`] scores all rows and
//! chooses one by [`Pick`]. Options can have a rank (emergency before
//! combat before idle), and the action going on now can get a bonus so a
//! character does not flip between two nearly equal actions.
//!
//! Everything is integer arithmetic: 0..1 is 0..[`ONE`] (65535). The same
//! inputs, options and seed give the same choice on every machine and in
//! every platform. There is no global random number
//! generator; the seed comes from the caller. On equal scores the candidate
//! with the smaller index wins.
//!
//! What happened can be followed factor by factor through a
//! [`knorke_observe::Sink`] of [`DecideTrace`] records.

mod decide;
mod diagnostics;
pub mod group;
pub mod invariants;
pub mod memory;
pub mod mission;
pub mod state;

pub use decide::*;

#[cfg(test)]
mod test_util;
