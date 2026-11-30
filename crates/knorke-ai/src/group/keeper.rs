// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/group/keeper.rs.
//! What one member holds: its current goal, whether it is postponed or
//! suspended, and the inputs its own decider reads.

use super::squad::{Goal, plain_dist};
use crate::memory::{Distance, Metric, Pos};
use crate::{Candidate, Consideration, Curve, Decider};
use knorke_observe::{NoopSink, Sink};
use knorke_types::Tick;

/// Column of [`GoalKeeper::inputs`]: 1 with a goal, else 0.
pub const IN_HAS_GOAL: usize = 0;
/// Column: distance to the goal's position, or -1 without one.
pub const IN_DIST: usize = 1;
/// Column: ticks since the goal was issued (saturated).
pub const IN_AGE: usize = 2;
/// Column: 1 once the group signal was given, else 0.
pub const IN_SIGNAL: usize = 3;
/// Column: the member's discipline.
pub const IN_DISCIPLINE: usize = 4;
/// First column a member's own inputs may use after the five above.
pub const IN_EXTRA: usize = 5;
/// Distance at which the goal option of [`GoalKeeper::add_goal_option`]
/// scores 0.
pub const GOAL_OPTION_RANGE: i32 = 64;

/// The keeper's input columns by name (see [`GoalKeeper::inputs`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct KeeperInputs {
    /// 1 with a goal, else 0.
    pub has_goal: i32,
    /// Distance to the goal's position, or -1 without one.
    pub dist: i32,
    /// Ticks since the goal was issued (saturated).
    pub age: i32,
    /// 1 once the group signal was given, else 0.
    pub signal: i32,
    /// The member's discipline.
    pub discipline: i32,
}

impl KeeperInputs {
    /// The columns in order, as a row for a [`Decider`].
    pub const fn as_row(&self) -> [i32; 5] {
        [
            self.has_goal,
            self.dist,
            self.age,
            self.signal,
            self.discipline,
        ]
    }
}

impl From<[i32; 5]> for KeeperInputs {
    fn from(row: [i32; 5]) -> Self {
        Self {
            has_goal: row[IN_HAS_GOAL],
            dist: row[IN_DIST],
            age: row[IN_AGE],
            signal: row[IN_SIGNAL],
            discipline: row[IN_DISCIPLINE],
        }
    }
}

/// The trace record of [`GoalKeeper::broken_traced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeeperTrace {
    /// The goal was checked for giving up.
    Checked {
        /// Ticks since the goal was postponed (saturating); 0 when it is not.
        waited: u64,
        /// The give-up ticks it was checked against.
        limit: u32,
        /// The answer: true once `waited` reached `limit` (never while
        /// suspended).
        broken: bool,
    },
}

/// A member's current [`Goal`] with its postpone state.
///
/// A goal can be postponed (the member does something more urgent) and
/// resumed; once it stays postponed for `give_up_ticks` it counts as
/// [`broken`](Self::broken). While suspended the clock does not run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct GoalKeeper {
    pub(super) goal: Option<Goal>,
    pub(super) postponed_at: Option<Tick>,
    pub(super) suspended: bool,
}

impl GoalKeeper {
    /// An empty keeper: no goal.
    pub const fn new() -> Self {
        Self {
            goal: None,
            postponed_at: None,
            suspended: false,
        }
    }

    /// The current goal, if any.
    pub const fn goal(&self) -> Option<&Goal> {
        self.goal.as_ref()
    }

    /// Takes a new goal, replacing the old one and clearing the postpone
    /// state. `now` is unused by the state itself (the goal carries its own
    /// `issued_at`) and kept for symmetry with the other calls.
    pub fn set(&mut self, _now: Tick, goal: Goal) {
        self.goal = Some(goal);
        self.postponed_at = None;
    }

    /// Drops the goal and the postpone state.
    pub fn clear(&mut self) {
        self.goal = None;
        self.postponed_at = None;
    }

    /// The member turns to something else for now. Already postponed: the
    /// first postpone time stays. Without a goal: nothing happens.
    pub fn goal_postponed(&mut self, now: Tick) {
        if self.goal.is_some() && self.postponed_at.is_none() {
            self.postponed_at = Some(now);
        }
    }

    /// The member is back on its goal: the postpone clock is reset.
    pub fn goal_won(&mut self, _now: Tick) {
        self.postponed_at = None;
    }

    /// Adds the ready-made "keep my goal" option to a member's `decider` and
    /// returns its number. It scores `weight` times a step on
    /// [`IN_HAS_GOAL`] and a falling curve on [`IN_DIST`] (full at 0, 0 at
    /// [`GOAL_OPTION_RANGE`]). The member's rows start with the five
    /// keeper columns ([`KeeperInputs::as_row`]); its own inputs follow
    /// from [`IN_EXTRA`].
    pub fn add_goal_option(decider: &mut Decider, weight: u32) -> u32 {
        let option = decider.add_option(weight);
        // The option was just added, so both calls find it.
        let _ = decider.add_consideration(
            option,
            Consideration::new(IN_HAS_GOAL as u32, Curve::Step, 1, 1),
        );
        let _ = decider.add_consideration(
            option,
            Consideration::new(IN_DIST as u32, Curve::Inverse, 0, GOAL_OPTION_RANGE),
        );
        option
    }

    /// Tells `decider` that the goal option (`option`, from
    /// [`add_goal_option`](Self::add_goal_option)) is the action going on
    /// while a goal is held and not postponed: it gets `discipline` as its
    /// bonus. Otherwise no action is current.
    pub fn set_current(&self, decider: &mut Decider, option: u32, discipline: u32) {
        let current =
            (self.goal.is_some() && self.postponed_at.is_none()).then(|| Candidate::new(option, 0));
        decider.set_current(current, discipline);
    }

    /// The member is out of play: [`broken`](Self::broken) is never true.
    pub fn suspend(&mut self) {
        self.suspended = true;
    }

    /// The member is back in play; a postponed goal's clock restarts at
    /// `now`.
    pub fn unsuspend(&mut self, now: Tick) {
        self.suspended = false;
        if self.postponed_at.is_some() {
            self.postponed_at = Some(now);
        }
    }

    /// True once the goal has been postponed for at least `give_up_ticks`
    /// (saturating age); never while suspended.
    pub fn broken(&self, now: Tick, give_up_ticks: u32) -> bool {
        self.broken_traced(now, give_up_ticks, &mut NoopSink)
    }

    /// [`GoalKeeper::broken`] with a trace: one [`KeeperTrace::Checked`].
    pub fn broken_traced<S: Sink<KeeperTrace>>(
        &self,
        now: Tick,
        give_up_ticks: u32,
        sink: &mut S,
    ) -> bool {
        let waited = self.postponed_at.map_or(0, |at| now.age(at));
        let broken =
            self.postponed_at.is_some() && !self.suspended && waited >= u64::from(give_up_ticks);
        if sink.enabled() {
            sink.emit(KeeperTrace::Checked {
                waited,
                limit: give_up_ticks,
                broken,
            });
        }
        broken
    }

    /// The member's decider inputs:
    /// `[has_goal, dist_to_goal, goal_age, signal_given, discipline]`.
    ///
    /// `dist_to_goal` is the distance from `me` to the goal's position in
    /// `metric` (for [`Metric::Euclid`] the rounded-down root), or -1
    /// without a goal or a position. `goal_age` is the ticks since the goal
    /// was issued (saturated). `has_goal` and `signal_given` are 0 or 1.
    pub fn inputs(
        &self,
        now: Tick,
        me: Pos,
        metric: Metric,
        signal_given: bool,
        discipline: u32,
    ) -> [i32; 5] {
        self.inputs_with(now, me, metric, None, signal_given, discipline)
    }

    /// [`GoalKeeper::inputs`], `dist_to_goal` by the walking distance
    /// `walk` from `me` to the goal's position when there is one
    /// (`i32::MAX` when it cannot be reached); `None` is the metric's.
    pub fn inputs_with(
        &self,
        now: Tick,
        me: Pos,
        metric: Metric,
        walk: Option<&mut dyn Distance>,
        signal_given: bool,
        discipline: u32,
    ) -> [i32; 5] {
        let dist_to = |p: Pos| match walk {
            None => plain_dist(metric, me, p),
            Some(w) => w
                .distance(me, p)
                .map_or(i32::MAX, |c| i32::try_from(c).unwrap_or(i32::MAX)),
        };
        let (has, dist, age) = match &self.goal {
            Some(g) => (
                1,
                g.pos.map_or(-1, dist_to),
                i32::try_from(now.age(g.issued_at)).unwrap_or(i32::MAX),
            ),
            None => (0, -1, 0),
        };
        [
            has,
            dist,
            age,
            i32::from(signal_given),
            i32::try_from(discipline).unwrap_or(i32::MAX),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::group::{GoalKind, SkillTable, Start};
    use crate::{Candidate, Decider, ONE};

    fn goal(pos: Option<Pos>, issued_at: Tick) -> Goal {
        Goal {
            kind: GoalKind::Move,
            pos,
            unchecked: false,
            then_pos: None,
            then_unchecked: false,
            target: None,
            start: Start::Now,
            slot: 0,
            plan: 1,
            issued_at,
            start_delay: 0,
        }
    }

    #[test]
    fn goal_postponed_until_give_up() {
        let mut k = GoalKeeper::new();
        k.set(Tick(0), goal(Some([0, 0, 0]), Tick(0)));
        assert!(!k.broken(Tick(100), 10));
        k.goal_postponed(Tick(100));
        assert!(!k.broken(Tick(109), 10));
        assert!(k.broken(Tick(110), 10));
        k.goal_postponed(Tick(105)); // keeps the first time
        assert!(k.broken(Tick(110), 10));
    }

    #[test]
    fn goal_won_resets_postpone() {
        let mut k = GoalKeeper::new();
        k.set(Tick(0), goal(None, Tick(0)));
        k.goal_postponed(Tick(10));
        k.goal_won(Tick(15));
        assert!(!k.broken(Tick(1000), 10));
        k.goal_postponed(Tick(20));
        assert!(!k.broken(Tick(29), 10));
        assert!(k.broken(Tick(30), 10));
        k.set(Tick(30), goal(None, Tick(30)));
        assert!(!k.broken(Tick(1000), 10), "a new goal clears the postpone");
    }

    #[test]
    fn give_up_zero_breaks_at_once() {
        let mut k = GoalKeeper::new();
        k.set(Tick(0), goal(None, Tick(0)));
        assert!(!k.broken(Tick(5), 0), "not postponed: never broken");
        k.goal_postponed(Tick(5));
        assert!(k.broken(Tick(5), 0));
        k.suspend();
        assert!(!k.broken(Tick(5), 0));
    }

    #[test]
    fn suspended_never_broken() {
        let mut k = GoalKeeper::new();
        k.set(Tick(0), goal(None, Tick(0)));
        k.goal_postponed(Tick(0));
        k.suspend();
        assert!(!k.broken(Tick(1000), 10));
        k.unsuspend(Tick(1000));
        assert!(!k.broken(Tick(1009), 10));
        assert!(k.broken(Tick(1010), 10));
        let mut free = GoalKeeper::new();
        free.set(Tick(0), goal(None, Tick(0)));
        free.suspend();
        free.unsuspend(Tick(5));
        assert!(!free.broken(Tick(1000), 10), "not postponed stays so");
    }

    #[test]
    fn inputs_layout() {
        let mut k = GoalKeeper::new();
        assert_eq!(
            k.inputs(Tick(5), [0, 0, 0], Metric::Euclid, false, 7),
            [0, -1, 0, 0, 7]
        );
        k.set(Tick(10), goal(Some([3, 4, 0]), Tick(10)));
        assert_eq!(
            k.inputs(Tick(25), [0, 0, 0], Metric::Euclid, true, ONE),
            [1, 5, 15, 1, ONE as i32]
        );
        assert_eq!(
            k.inputs(Tick(25), [0, 0, 0], Metric::Manhattan, false, 0),
            [1, 7, 15, 0, 0]
        );
        k.set(Tick(10), goal(None, Tick(10)));
        assert_eq!(
            k.inputs(Tick(12), [0, 0, 0], Metric::Euclid, false, 0),
            [1, -1, 2, 0, 0]
        );
        k.clear();
        assert!(k.goal().is_none());
        let t = SkillTable::default();
        assert_eq!(t.hold_bonus_for(0), ONE / 8);
        assert_eq!(t.hold_bonus_for(200), ONE / 2);
        assert_eq!(t.hold_bonus_for(255), ONE / 2);
    }

    #[test]
    fn broken_traced_reports_each_check() {
        use knorke_observe::{Collector, Overflow};
        let mut k = GoalKeeper::new();
        k.set(Tick(0), goal(None, Tick(0)));
        let mut seen = Collector::new(8, Overflow::DropNewest);
        assert!(!k.broken_traced(Tick(5), 10, &mut seen));
        k.goal_postponed(Tick(5));
        assert_eq!(
            k.broken_traced(Tick(15), 10, &mut seen),
            k.broken(Tick(15), 10)
        );
        k.suspend();
        assert!(!k.broken_traced(Tick(20), 10, &mut seen));
        let checked = |waited, limit, broken| KeeperTrace::Checked {
            waited,
            limit,
            broken,
        };
        assert_eq!(
            seen.records().map(|r| r.event).collect::<Vec<_>>(),
            [
                checked(0, 10, false),
                checked(10, 10, true),
                checked(15, 10, false)
            ]
        );
        assert!(!k.broken_traced(Tick(20), 10, &mut NoopSink));
    }

    #[test]
    fn give_up_past_u32() {
        let t0 = u64::from(u32::MAX);
        let mut k = GoalKeeper::new();
        k.set(Tick(t0 - 5), goal(None, Tick(t0 - 5)));
        k.goal_postponed(Tick(t0 - 2));
        assert!(!k.broken(Tick(t0 + 5), 10)); // age 7
        assert!(k.broken(Tick(t0 + 8), 10)); // age 10
        assert_eq!(
            k.inputs(Tick(t0 + 5), [0, 0, 0], Metric::Euclid, false, 0)[2],
            10
        );
    }

    #[test]
    fn keeper_columns_are_named() {
        assert_eq!(
            [
                IN_HAS_GOAL,
                IN_DIST,
                IN_AGE,
                IN_SIGNAL,
                IN_DISCIPLINE,
                IN_EXTRA
            ],
            [0, 1, 2, 3, 4, 5]
        );
        let mut k = GoalKeeper::new();
        k.set(Tick(10), goal(Some([3, 4, 0]), Tick(10)));
        let row = k.inputs(Tick(25), [0, 0, 0], Metric::Euclid, true, ONE);
        let named = KeeperInputs::from(row);
        assert_eq!(named.as_row(), row);
        assert_eq!(
            (named.has_goal, named.dist, named.age, named.signal),
            (1, 5, 15, 1)
        );
        assert_eq!(named.discipline, ONE as i32);
    }

    fn goal_decider() -> Decider {
        let mut d = Decider::new();
        assert_eq!(GoalKeeper::add_goal_option(&mut d, ONE), 0);
        d
    }

    #[test]
    fn goal_option_scores_has_goal_and_closeness() {
        let d = goal_decider();
        let score = |row: [i32; 5]| d.score(Candidate::new(0, 0), &row).unwrap();
        assert_eq!(score([1, 0, 0, 0, 0]), ONE);
        assert_eq!(score([0, 0, 0, 0, 0]), 0);
        assert_eq!(score([1, GOAL_OPTION_RANGE, 0, 0, 0]), 0);
        assert!(score([1, 10, 0, 0, 0]) < ONE);
    }

    #[test]
    fn set_current_gives_discipline() {
        let mut d = goal_decider();
        let mut k = GoalKeeper::new();
        k.set(Tick(0), goal(Some([0, 0, 0]), Tick(0)));
        k.set_current(&mut d, 0, ONE / 2);
        let held = d.score(Candidate::new(0, 0), &[1, 0, 0, 0, 0]).unwrap();
        assert_eq!(held, 98302);
        k.goal_postponed(Tick(5));
        k.set_current(&mut d, 0, ONE / 2);
        let postponed = d.score(Candidate::new(0, 0), &[1, 0, 0, 0, 0]).unwrap();
        assert_eq!(postponed, 65535);
        k.clear();
        k.set_current(&mut d, 0, ONE / 2);
        assert_eq!(
            d.score(Candidate::new(0, 0), &[1, 0, 0, 0, 0]).unwrap(),
            65535
        );
    }
}
