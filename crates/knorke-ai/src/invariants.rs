//! Invariants of the crate's state (ADR 0010): one stable code and one check per owner type.
//!
//! Every check reads one value and reports what breaks a rule its methods keep by
//! construction. A report means a bug, a corrupted snapshot or a hand-built value; a
//! correct program never reports. The host registers the checks it wants with
//! [`knorke_observe::Invariants::add`]:
//!
//! ```
//! use knorke_ai::invariants::{STATE_INVALID, check_state_machine};
//! use knorke_ai::state::StateMachine;
//! use knorke_observe::Invariants;
//! use knorke_types::{Diagnostic, Tick};
//!
//! let guards = vec![StateMachine::new(3, 0).unwrap()];
//! let mut inv = Invariants::<Vec<StateMachine>>::new();
//! inv.add(STATE_INVALID, 1, |guards, now, v| {
//!     guards.iter().for_each(|m| check_state_machine(m, now, v))
//! });
//! let mut found: Vec<Diagnostic> = Vec::new();
//! assert_eq!(inv.run(&guards, Tick(1), &mut found), 0);
//! ```
//!
//! The checks allocate only the message of a violation.
//!
//! **Time.** A check that takes `now` also reports a time stamp after `now` – but only for
//! stamps the type sets itself from the `now` of a call (a state entered, a timer started, an
//! area added, a message posted, a plan made, a goal postponed, a step begun). They hold when
//! the host calls with its current tick and runs the check with it, as
//! [`Invariants::run`](knorke_observe::Invariants::run) does. Stamps that are the game's data
//! are not checked: [`Fact::seen_at`](crate::memory::Fact::seen_at) and a message's
//! `seen_at` (when someone saw it; [`Tick::age`](knorke_types::Tick::age) reads a future one
//! as "just now" on purpose), a goal handed to a [`GoalKeeper`](crate::group::GoalKeeper),
//! the decider's own clock ([`Decider::set_now`](crate::Decider::set_now)). Due times lie
//! ahead by design: arrivals in an [`Inbox`](crate::memory::Inbox), orders and danger
//! reports on their way, a pending plan's `active_at`, a crew seat's start time.
//!
//! Plain values whose every bit pattern is valid ([`Progress`](crate::memory::Progress),
//! [`Interval`](crate::memory::Interval), [`Streak`](crate::memory::Streak),
//! [`Route`](crate::memory::Route)) have no check.
//!
//! The codes are part of the public contract: renaming one is a breaking change.

use knorke_types::DiagnosticCode;

pub use crate::decide::observe::check_decider;
pub use crate::group::{check_crew, check_group, check_keeper, check_squad};
pub use crate::memory::{
    check_alertness, check_areas, check_goal_guess, check_inbox, check_knowledge, check_outbox,
    check_timers,
};
pub use crate::mission::check_mission;
pub use crate::state::check_state_machine;

/// A [`Decider`](crate::Decider) remembers more than [`MEMORY_LIMIT`](crate::MEMORY_LIMIT)
/// actions or one recorded after `now` ([`check_decider`]).
pub const DECIDE_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.decide.invalid");
/// A [`StateMachine`](crate::state::StateMachine) stands in, times out to or has a
/// transition from or to a state it does not have, or entered its state after `now`
/// ([`check_state_machine`]).
pub const STATE_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.state.invalid");
/// An [`Alertness`](crate::memory::Alertness) is above its configured maximum, at a level
/// beyond its thresholds, or was updated or stimulated after `now` ([`check_alertness`]).
pub const ALERTNESS_INVALID: DiagnosticCode =
    DiagnosticCode::new("knorke.ai.memory.alertness.invalid");
/// A [`Knowledge`](crate::memory::Knowledge) holds more facts than its capacity or one
/// (subject, kind) twice ([`check_knowledge`]).
pub const KNOWLEDGE_INVALID: DiagnosticCode =
    DiagnosticCode::new("knorke.ai.memory.knowledge.invalid");
/// [`Timers`](crate::memory::Timers) hold more timers than their capacity, one id twice, or
/// a timer started after `now` ([`check_timers`]).
pub const TIMERS_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.memory.timers.invalid");
/// [`Areas`](crate::memory::Areas) hold more areas than their capacity or one added after
/// `now` ([`check_areas`]).
pub const AREAS_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.memory.areas.invalid");
/// An [`Outbox`](crate::memory::Outbox) or [`Inbox`](crate::memory::Inbox) holds more
/// messages than its capacity, or the outbox holds a post after `now` ([`check_outbox`],
/// [`check_inbox`]).
pub const MESSAGES_INVALID: DiagnosticCode =
    DiagnosticCode::new("knorke.ai.memory.messages.invalid");
/// The chances of a [`GoalGuess`](crate::memory::GoalGuess) do not add up to 1 (65536) over
/// its goals, or a goal beyond the count or ruled out by the prior has a chance
/// ([`check_goal_guess`]).
pub const GOAL_GUESS_CHANCES: DiagnosticCode =
    DiagnosticCode::new("knorke.ai.memory.goal_guess.chances");
/// A [`Group`](crate::group::Group) holds more members than its capacity or one id twice
/// ([`check_group`]).
pub const GROUP_MEMBERS_INVALID: DiagnosticCode =
    DiagnosticCode::new("knorke.ai.group.members.invalid");
/// A [`Squad`](crate::group::Squad) breaks a rule of its own state: group, memory or report
/// tables over capacity or with repeated ids, a plan naming a missing tactic or slot, a member
/// with two goals in one plan, a goal of another plan, settings out of range, or a plan made,
/// activated or signalled after `now` ([`check_squad`]).
pub const SQUAD_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.group.squad.invalid");
/// A [`GoalKeeper`](crate::group::GoalKeeper) holds a postpone time without a goal or after
/// `now` ([`check_keeper`]).
pub const KEEPER_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.group.keeper.invalid");
/// A [`Crew`](crate::group::Crew) breaks a rule of its squad, has more seats than members fit
/// or a seat twice, a keeper breaks its rule, or a hex layout runs without the hex metric
/// ([`check_crew`]).
pub const CREW_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.group.crew.invalid");
/// A [`Mission`](crate::mission::Mission) runs a step or search point outside its plan or
/// pattern, an activity without a plan, an option the decider does not have, holds more
/// than [`MAX_EVENTS`](crate::mission::MAX_EVENTS) events, or began its step or detour after
/// `now` ([`check_mission`]).
pub const MISSION_INVALID: DiagnosticCode = DiagnosticCode::new("knorke.ai.mission.invalid");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_distinct_and_prefixed() {
        let codes = [
            DECIDE_INVALID,
            STATE_INVALID,
            ALERTNESS_INVALID,
            KNOWLEDGE_INVALID,
            TIMERS_INVALID,
            AREAS_INVALID,
            MESSAGES_INVALID,
            GOAL_GUESS_CHANCES,
            GROUP_MEMBERS_INVALID,
            SQUAD_INVALID,
            KEEPER_INVALID,
            CREW_INVALID,
            MISSION_INVALID,
        ];
        for (i, c) in codes.iter().enumerate() {
            assert!(c.as_str().starts_with("knorke.ai."), "{}", c.as_str());
            assert!(codes[..i].iter().all(|o| o != c), "{} twice", c.as_str());
        }
    }
}
