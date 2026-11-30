// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/state.rs.
//! A state machine with timers and abort conditions.
//!
//! The game names its states by number (patrol 0, chase 1, search 2, ...)
//! and its conditions by bit (bit 0 "enemy seen", bit 1 "hit", ...). Every
//! tick it calls [`StateMachine::update`] with the time and the conditions
//! that hold now. The machine changes state when
//!
//! * a [`Transition`] matches: it starts in the current state (or in any
//!   state), its conditions hold and the state has run long enough, or
//! * the current state has run out of time (its timeout).
//!
//! Transitions are checked in the order they were added; the first that
//! matches wins, so put aborts ("dead", "under fire") first. A timeout is
//! checked after all transitions. At most one change per update.
//!
//! Time is the simulation [`Tick`]; durations (`after`, timeouts) are `u32`
//! ticks. Everything is deterministic: same ticks, same states.

use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Tick, Writer};

/// `from` of a transition that leaves any state (an abort). It does not
/// fire in its own target state, so an abort does not restart that state.
pub const ANY: u32 = u32::MAX;

/// A way from one state to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Transition {
    /// The state it leaves, or [`ANY`].
    pub from: u32,
    /// The state it enters.
    pub to: u32,
    /// Which condition bits are looked at.
    pub mask: u64,
    /// The values they must have: `flags & mask == value`.
    pub value: u64,
    /// Time the state must have run before this transition may fire (0:
    /// at once, e.g. aborts).
    pub after: u32,
}

impl Transition {
    /// From `from` to `to` when every bit of `when` is set.
    pub const fn new(from: u32, to: u32, when: u64) -> Self {
        Self {
            from,
            to,
            mask: when,
            value: when,
            after: 0,
        }
    }

    /// Also requires every bit of `unless` to be clear.
    pub const fn unless(mut self, unless: u64) -> Self {
        self.mask |= unless;
        self.value &= !unless;
        self
    }

    /// Only after the state has run `time`.
    pub const fn after(mut self, time: u32) -> Self {
        self.after = time;
        self
    }
}

/// Why the state changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reason {
    /// This transition (index in the order added) matched.
    Transition(usize),
    /// The state ran out of time.
    Timeout,
    /// The game set the state ([`StateMachine::set_state`]).
    Set,
}

/// A change of state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Change {
    /// The state left.
    pub from: u32,
    /// The state entered.
    pub to: u32,
    /// Why.
    pub reason: Reason,
}

/// What an update did, for debugging: the record of
/// [`StateMachine::update_traced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StateTrace {
    /// A transition or the timeout fired (the update's return value).
    Changed(Change),
    /// A transition of the current state whose conditions hold but whose
    /// `after` has not passed yet: why the machine does not switch. One per
    /// such transition checked before the one that fired.
    Waiting {
        /// Index of the transition in the order added.
        transition: usize,
        /// How long the current state has run.
        elapsed: u64,
        /// How long it must run first ([`Transition::after`]).
        after: u32,
    },
}

#[derive(Clone, Copy, Debug, Default)]
struct StateDef {
    /// 0: none.
    timeout: u32,
    next: u32,
}

/// Why [`StateMachine`] refused a setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UnknownState(pub u32);

impl std::fmt::Display for UnknownState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "no state {}", self.0)
    }
}

impl std::error::Error for UnknownState {}

/// States with timers and transitions; see the module docs.
#[derive(Clone, Debug)]
pub struct StateMachine {
    states: Vec<StateDef>,
    transitions: Vec<Transition>,
    current: u32,
    entered: Tick,
}

impl StateMachine {
    /// `states` states (0..states), starting in `initial` at [`Tick::ZERO`].
    pub fn new(states: u32, initial: u32) -> Result<Self, UnknownState> {
        if initial >= states {
            return Err(UnknownState(initial));
        }
        Ok(Self {
            states: vec![StateDef::default(); states as usize],
            transitions: Vec::new(),
            current: initial,
            entered: Tick::ZERO,
        })
    }

    fn check(&self, state: u32) -> Result<(), UnknownState> {
        if (state as usize) < self.states.len() {
            Ok(())
        } else {
            Err(UnknownState(state))
        }
    }

    /// After `time` in `state` the machine goes to `next` (time 0: never).
    pub fn set_timeout(&mut self, state: u32, time: u32, next: u32) -> Result<(), UnknownState> {
        self.check(state)?;
        self.check(next)?;
        self.states[state as usize] = StateDef {
            timeout: time,
            next,
        };
        Ok(())
    }

    /// Adds a transition and returns its index.
    pub fn add_transition(&mut self, t: Transition) -> Result<usize, UnknownState> {
        if t.from != ANY {
            self.check(t.from)?;
        }
        self.check(t.to)?;
        self.transitions.push(t);
        Ok(self.transitions.len() - 1)
    }

    /// The current state.
    pub fn state(&self) -> u32 {
        self.current
    }

    /// When the current state was entered.
    pub fn entered(&self) -> Tick {
        self.entered
    }

    /// How long the current state has run at `now` (0 if `now` is earlier).
    pub fn elapsed(&self, now: Tick) -> u64 {
        now.age(self.entered)
    }

    /// Puts the machine into `state` at `now` (also to start the clock).
    pub fn set_state(&mut self, state: u32, now: Tick) -> Result<Change, UnknownState> {
        self.check(state)?;
        let change = Change {
            from: self.current,
            to: state,
            reason: Reason::Set,
        };
        self.current = state;
        self.entered = now;
        Ok(change)
    }

    /// One tick: `flags` are the conditions that hold now. Returns the
    /// change, if any.
    pub fn update(&mut self, now: Tick, flags: u64) -> Option<Change> {
        self.update_traced(now, flags, &mut NoopSink)
    }

    /// [`StateMachine::update`] with a trace: each waiting transition
    /// ([`StateTrace::Waiting`]) checked before the one that fires, then the
    /// change ([`StateTrace::Changed`]).
    pub fn update_traced<S: Sink<StateTrace>>(
        &mut self,
        now: Tick,
        flags: u64,
        sink: &mut S,
    ) -> Option<Change> {
        let elapsed = self.elapsed(now);
        let ready = |t: &Transition| {
            (t.from == self.current || (t.from == ANY && t.to != self.current))
                && flags & t.mask == t.value
        };
        let fired = self
            .transitions
            .iter()
            .position(|t| ready(t) && elapsed >= u64::from(t.after));
        if sink.enabled() {
            let checked = fired.unwrap_or(self.transitions.len());
            for (transition, t) in self.transitions[..checked].iter().enumerate() {
                if ready(t) {
                    sink.emit(StateTrace::Waiting {
                        transition,
                        elapsed,
                        after: t.after,
                    });
                }
            }
        }
        let (to, reason) = match fired {
            Some(i) => (self.transitions[i].to, Reason::Transition(i)),
            None => {
                let s = self.states[self.current as usize];
                if s.timeout == 0 || elapsed < u64::from(s.timeout) {
                    return None;
                }
                (s.next, Reason::Timeout)
            }
        };
        let change = Change {
            from: self.current,
            to,
            reason,
        };
        self.current = to;
        self.entered = now;
        if sink.enabled() {
            sink.emit(StateTrace::Changed(change));
        }
        Some(change)
    }
}

// --- Snapshot (ADR 0010, ADR 0012) -------------------------------------------------------

// Field order pinned by `tests::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Transition { from, to, mask, value, after };
    StateDef { timeout, next };
}

/// The whole machine: its states and transitions (so a restored machine needs no setup
/// code) and where it stands. Restore rejects state numbers outside the machine.
impl SnapshotValue for StateMachine {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.states);
        w.put(&self.transitions);
        w.put(&self.current);
        w.put(&self.entered);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut m = StateMachine {
            states: Vec::new(),
            transitions: Vec::new(),
            current: 0,
            entered: Tick::ZERO,
        };
        m.get_into(r)?;
        Ok(m)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        r.get_into_vec(&mut self.states)?;
        r.get_into_vec(&mut self.transitions)?;
        self.current = r.get()?;
        self.entered = r.get()?;
        let n = self.states.len() as u64;
        let ok = |s: u32| u64::from(s) < n;
        let valid = ok(self.current)
            && self.states.iter().all(|d| ok(d.next))
            && self
                .transitions
                .iter()
                .all(|t| (t.from == ANY || ok(t.from)) && ok(t.to));
        if !valid {
            self.states.clear();
            self.transitions.clear();
            self.current = 0;
            return Err(SnapshotError::Invalid("knorke.ai: state out of range"));
        }
        Ok(())
    }
}

// --- Invariant and inspection (ADR 0010, ADR 0007) -----------------------------------------

/// Reports a machine that stands in, times out to or has a transition from or to a state it
/// does not have, or that entered its state after `now`
/// ([`STATE_INVALID`](crate::invariants::STATE_INVALID)). The setters refuse unknown states
/// and restore rejects them; the entry time is the `now` of the call that changed the state.
/// Register with `Invariants::add(STATE_INVALID, every, ...)`.
pub fn check_state_machine(m: &StateMachine, now: Tick, v: &mut Violations<'_>) {
    if m.entered > now {
        v.report(
            format!("state {} entered at {}, after {now}", m.current, m.entered),
            None,
        );
    }
    let n = m.states.len();
    let ok = |s: u32| (s as usize) < n;
    if !ok(m.current) {
        v.report(format!("current state {} of {n}", m.current), None);
    }
    for (i, d) in m.states.iter().enumerate() {
        if !ok(d.next) {
            v.report(
                format!("state {i} times out to state {} of {n}", d.next),
                None,
            );
        }
    }
    for (i, t) in m.transitions.iter().enumerate() {
        if !(t.from == ANY || ok(t.from)) || !ok(t.to) {
            v.report(
                format!("transition {i} goes {} -> {} of {n} states", t.from, t.to),
                None,
            );
        }
    }
}

/// The current state, when it was entered and how many states and transitions there are.
impl Inspect for StateMachine {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("state", self.current);
        v.field("entered", self.entered);
        v.field("states", self.states.len());
        v.field("transitions", self.transitions.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invariants::STATE_INVALID;
    use crate::test_util::{field_names, run_check_at};
    use knorke_observe::{Collector, Overflow};

    #[test]
    fn the_states_stay_in_the_machine() {
        let mut m = guard();
        m.update(Tick(2), SEEN).unwrap();
        assert!(run_check_at(&m, Tick(2), STATE_INVALID, check_state_machine).is_empty());

        m.current = 4;
        m.states[1].next = 9;
        m.transitions[0].to = 5;
        let found = run_check_at(&m, Tick(2), STATE_INVALID, check_state_machine);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].message.contains("current state 4"));
        // Checked a tick before the change: entered in the future.
        let found = run_check_at(&m, Tick(1), STATE_INVALID, check_state_machine);
        assert_eq!(found.len(), 4, "{found:?}");
        assert!(found[0].message.contains("entered at t2, after t1"));
    }

    #[test]
    fn a_machine_shows_its_fields() {
        assert_eq!(
            field_names(&guard()),
            ["state", "entered", "states", "transitions"]
        );
    }

    const PATROL: u32 = 0;
    const CHASE: u32 = 1;
    const SEARCH: u32 = 2;
    const DEAD: u32 = 3;
    const SEEN: u64 = 1;
    const KILLED: u64 = 2;

    fn guard() -> StateMachine {
        let mut m = StateMachine::new(4, PATROL).unwrap();
        // abort first: from any state
        m.add_transition(Transition::new(ANY, DEAD, KILLED))
            .unwrap();
        m.add_transition(Transition::new(PATROL, CHASE, SEEN))
            .unwrap();
        m.add_transition(Transition::new(CHASE, SEARCH, 0).unless(SEEN).after(10))
            .unwrap();
        m.add_transition(Transition::new(SEARCH, CHASE, SEEN))
            .unwrap();
        m.set_timeout(SEARCH, 100, PATROL).unwrap();
        m
    }

    #[test]
    fn a_guard_patrols_chases_searches_and_gives_up() {
        let mut m = guard();
        assert_eq!(m.update(Tick(1), 0), None);
        let c = m.update(Tick(2), SEEN).unwrap();
        assert_eq!(
            (c.from, c.to, c.reason),
            (PATROL, CHASE, Reason::Transition(1))
        );
        // lost sight, but chases at least 10 ticks
        assert_eq!(m.update(Tick(5), 0), None);
        assert_eq!(m.update(Tick(12), 0).map(|c| c.to), Some(SEARCH));
        // searches 100 ticks, then back on patrol
        assert_eq!(m.update(Tick(111), 0), None);
        let c = m.update(Tick(112), 0).unwrap();
        assert_eq!((c.to, c.reason), (PATROL, Reason::Timeout));
        assert_eq!(m.entered(), Tick(112));
    }

    #[test]
    fn aborts_win_and_time_runs_past_u32() {
        // Ticks are `u64`: a clock past `u32::MAX` keeps counting.
        let t0 = u64::from(u32::MAX) - 5;
        let mut m = guard();
        m.set_state(SEARCH, Tick(t0)).unwrap();
        // the abort comes before "seen again"
        let c = m.update(Tick(t0 + 9), SEEN | KILLED).unwrap();
        assert_eq!((c.to, c.reason), (DEAD, Reason::Transition(0)));
        assert_eq!(m.update(Tick(t0 + 10), KILLED), None); // stays dead, the clock is not restarted
        let mut m = guard();
        m.set_state(SEARCH, Tick(t0)).unwrap();
        assert_eq!(m.elapsed(Tick(t0 + 9)), 9);
        assert_eq!(m.elapsed(Tick(t0 - 1)), 0, "an earlier tick is age 0");
        assert_eq!(
            m.update(Tick(t0 + 100), 0).map(|c| c.reason),
            Some(Reason::Timeout)
        );
    }

    #[test]
    fn the_trace_tells_why_the_machine_waits() {
        let mut m = guard();
        m.update(Tick(2), SEEN).unwrap();
        let mut log = Collector::new(10, Overflow::DropNewest);
        assert_eq!(m.update_traced(Tick(5), 0, &mut log), None);
        let wait = StateTrace::Waiting {
            transition: 2,
            elapsed: 3,
            after: 10,
        };
        assert_eq!(log.records().map(|r| r.event).collect::<Vec<_>>(), [wait]);
        log.clear();
        let c = m.update_traced(Tick(12), 0, &mut log).unwrap();
        assert_eq!(
            log.records().map(|r| r.event).collect::<Vec<_>>(),
            [StateTrace::Changed(c)]
        );
        // a transition that fires first hides the waiting one behind it
        let mut m = guard();
        m.set_state(CHASE, Tick(0)).unwrap();
        log.clear();
        let c = m.update_traced(Tick(1), KILLED, &mut log).unwrap();
        assert_eq!(c.reason, Reason::Transition(0));
        assert_eq!(
            log.records().map(|r| r.event).collect::<Vec<_>>(),
            [StateTrace::Changed(c)]
        );
    }

    #[test]
    fn traced_updates_match_the_plain_ones_and_off_is_off() {
        let ticks = [
            (1, 0),
            (2, SEEN),
            (5, 0),
            (12, 0),
            (50, SEEN),
            (60, 0),
            (70, 0),
            (200, 0),
            (201, KILLED),
        ];
        let (mut plain, mut traced, mut silent) = (guard(), guard(), guard());
        let mut log = Collector::new(100, Overflow::DropNewest);
        let mut off = Collector::new(0, Overflow::DropNewest);
        for (now, flags) in ticks {
            let p = plain.update(Tick(now), flags);
            assert_eq!(p, traced.update_traced(Tick(now), flags, &mut log));
            assert_eq!(p, silent.update_traced(Tick(now), flags, &mut off));
            assert_eq!(
                (plain.state(), plain.entered()),
                (traced.state(), traced.entered())
            );
        }
        assert!(log.records().len() > 0);
        assert_eq!(off.offered(), 0);
    }

    #[test]
    fn unknown_states_are_refused() {
        assert_eq!(StateMachine::new(2, 2).unwrap_err(), UnknownState(2));
        let mut m = guard();
        assert!(m.add_transition(Transition::new(9, 0, 0)).is_err());
        assert!(m.add_transition(Transition::new(ANY, 9, 0)).is_err());
        assert!(m.set_timeout(0, 1, 9).is_err());
        assert!(m.set_state(4, Tick(0)).is_err());
    }

    /// Exact bytes of the plain machine values (see `knorke_types::assert_bytes!`).
    #[test]
    fn value_bytes_are_pinned() {
        knorke_types::assert_bytes!(
            Transition { from: 1, to: 2, mask: 3, value: 4, after: 5 } => "01000000020000000300000000000000040000000000000005000000",
            StateDef { timeout: 6, next: 7 } => "0600000007000000",
        );
    }
}
