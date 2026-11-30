// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/mission/runner.rs.
//! Running a plan: [`Mission`] and its tick.

use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Tick, Writer};

use super::rules::{BuiltInRules, FailCtx, MissionRules, PlanCtx};
use super::types::{
    Action, BreakReason, Fail, Leeway, MAX_EVENTS, MissionConfig, MissionError, MissionEvent,
    MissionTrace, Motive, MotiveKind, Plan, StepKind, Where,
};
use crate::memory::{Fact, Knowledge, Metric, Pos, dist_pos, limit, points_around};

#[path = "detour.rs"]
mod detour;
#[path = "replan.rs"]
mod replan;

use detour::DetourState;
pub use replan::{
    DEFAULT_PREFERENCE, DIST_CAP, IN_DIST, IN_EXTRA, IN_FEASIBLE, IN_KNOWN, IN_PREF, IN_WIDEN,
    KNOWN_CAP, WIDEN_PREFERENCE,
};
use replan::{MAX_BUILT_IN_STEPS, Replan};

#[cfg(test)]
#[path = "invariant_tests.rs"]
mod invariant_tests;
#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod snapshot_tests;

/// What one [`Mission::tick`] gives the game: the action to take now and
/// what happened on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output<'a> {
    /// What the character should do now.
    pub action: Action,
    events: &'a [MissionEvent],
}

impl<'a> Output<'a> {
    /// What happened during the tick, in order; at most [`MAX_EVENTS`].
    pub fn events(&self) -> &'a [MissionEvent] {
        self.events
    }
}

/// What the mission is doing at the moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Activity {
    /// No plan yet: the next tick replans (or holds where it stands).
    Idle,
    /// Running the plan at [`StepState::index`].
    Plan,
    /// The plan ended in a `Wander` step: wander until a condition of the
    /// plan fires or the game gives a new plan.
    Wander,
    /// A detour runs; what ran before waits in [`DetourState::resume`].
    Detour,
    /// The detour ended: walking back to the anchor before resuming.
    Returning,
}

/// The running step and what it keeps while it runs.
#[derive(Clone, Copy, Debug, Default)]
struct StepState {
    /// Index of the step in the plan.
    index: usize,
    /// When the step began.
    begun_at: Tick,
    /// Where the character stood when the step began (internal coordinates).
    here: Pos,
    /// The search point the step is going to (a counter, cycled).
    search_point: usize,
    /// The game called [`Mission::finish_step`].
    finished: bool,
}

/// What the tick sees: time, the character and what it knows.
#[derive(Clone, Copy)]
struct View<'k> {
    now: Tick,
    /// The character's position (internal coordinates).
    pos: Pos,
    knowledge: &'k Knowledge,
    flags: u64,
}

/// What a tick lends the mission: the game's rules and where trace events
/// go. Forwards the slots, so it is passed wherever the rules are.
struct Hooks<'a> {
    rules: &'a mut dyn MissionRules,
    trace: &'a mut dyn Sink<MissionTrace>,
}

impl MissionRules for Hooks<'_> {
    fn fail(&mut self, ctx: &FailCtx, id: u32) -> bool {
        self.rules.fail(ctx, id)
    }

    fn columns(&mut self, ctx: &PlanCtx, out: &mut [i32]) {
        self.rules.columns(ctx, out);
    }

    fn score(&mut self, ctx: &PlanCtx, built_in: u32) -> Option<u32> {
        self.rules.score(ctx, built_in)
    }
}

/// A character's mission: a motive and the plan it runs toward it.
///
/// Create it, give it a plan, tick it. Each [`Mission::tick`] runs the
/// current step of the plan from what the character knows and returns the
/// action to take. A step that is done hands over to the next step within
/// the same tick (at most one step change per tick); a looping plan starts
/// again after its last step.
///
/// The mission reads only what it is given: the character's position, its
/// [`Knowledge`] and the condition bits the game built from that knowledge.
///
/// **Hex:** with [`MissionConfig::hex_layout`] every position the game gives
/// or gets is in offset coordinates, including the fact positions in the
/// knowledge; the mission works in axial coordinates inside.
///
/// All storage is reserved in [`Mission::new`]; ticking allocates nothing.
/// A clone keeps the contents but not the reserved capacity, so a cloned
/// mission may allocate on its first ticks; make each character's mission
/// with [`Mission::new`] where that matters.
#[derive(Clone, Debug)]
pub struct Mission {
    config: MissionConfig,
    motive: Motive,
    leeway: Leeway,
    /// The plan storage (capacity `max_steps`, at least the longest
    /// built-in plan); valid while `has_plan`.
    plan: Plan,
    has_plan: bool,
    /// The decider option the running plan came from; `None` for a plan
    /// the game set and for holding after a fallback.
    running_option: Option<u32>,
    /// The plan is the `Hold(Here)` of a fallback: with
    /// [`Leeway::replan`] each tick looks for a plan again.
    fallback_hold: bool,
    /// The plan was just set: its first step begins at the next tick.
    pending_start: bool,
    activity: Activity,
    step: StepState,
    /// Where the character stood at the last tick (internal coordinates).
    last_pos: Option<Pos>,
    detour: DetourState,
    replan: Replan,
    events: Vec<MissionEvent>,
}

impl Mission {
    /// A mission for `motive`, without a plan. Errors on `max_steps` of 0
    /// ([`MissionError::ZeroCapacity`]), above 65536 (step numbers are
    /// `u16`; [`MissionError::TooManySteps`]), on `max_playbook` above
    /// 65535 ([`MissionError::TooManyPlans`]) or on a hex layout without
    /// [`Metric::Hex`].
    pub fn new(config: MissionConfig, motive: Motive) -> Result<Self, MissionError> {
        if config.max_steps == 0 {
            return Err(MissionError::ZeroCapacity);
        }
        if config.max_steps > usize::from(u16::MAX) + 1 {
            return Err(MissionError::TooManySteps);
        }
        if config.max_playbook > usize::from(u16::MAX) {
            return Err(MissionError::TooManyPlans);
        }
        if config.hex_layout.is_some() && config.metric != Metric::Hex {
            return Err(MissionError::HexNeedsHexMetric);
        }
        Ok(Self {
            plan: Plan::with_capacity(config.max_steps.max(MAX_BUILT_IN_STEPS)),
            replan: Replan::new(&config),
            config,
            motive,
            leeway: Leeway::default(),
            has_plan: false,
            running_option: None,
            fallback_hold: false,
            pending_start: false,
            activity: Activity::Idle,
            step: StepState::default(),
            last_pos: None,
            detour: DetourState::new(),
            events: Vec::with_capacity(MAX_EVENTS),
        })
    }

    /// The settings.
    pub fn config(&self) -> &MissionConfig {
        &self.config
    }

    /// Sets how freely the character acts.
    pub fn set_leeway(&mut self, leeway: Leeway) {
        self.leeway = leeway;
    }

    /// How freely the character acts.
    pub fn leeway(&self) -> Leeway {
        self.leeway
    }

    /// Sets the motive; the running plan stays.
    pub fn set_motive(&mut self, motive: Motive) {
        self.motive = motive;
    }

    /// The motive.
    pub fn motive(&self) -> Motive {
        self.motive
    }

    /// Copies `plan` into the mission; its first step begins at the next
    /// tick, whatever ran before. During a detour (or the walk back) the
    /// detour goes on and the new plan begins when the character resumes.
    /// Errors on an empty plan or one with more than `max_steps` steps (the
    /// mission keeps what it had).
    pub fn set_plan(&mut self, plan: &Plan) -> Result<(), MissionError> {
        let len = plan.steps().len();
        if len == 0 {
            return Err(MissionError::EmptyPlan);
        }
        if len > self.config.max_steps {
            return Err(MissionError::TooManySteps);
        }
        self.plan.copy_from(plan);
        self.has_plan = true;
        self.running_option = None;
        self.fallback_hold = false;
        self.pending_start = true;
        match self.activity {
            Activity::Detour | Activity::Returning => self.detour.resume = Activity::Plan,
            _ => self.activity = Activity::Plan,
        }
        self.step = StepState::default();
        Ok(())
    }

    /// The plan that runs, or ran last (also after it ended or broke): the
    /// one the game set, a playbook plan, a built-in plan, or the
    /// `Hold(Here)` of a fallback. `None` before the first.
    pub fn plan(&self) -> Option<&Plan> {
        self.has_plan.then_some(&self.plan)
    }

    /// Index of the step that runs, while a plan runs (not during a detour
    /// or the walk back).
    pub fn step_index(&self) -> Option<usize> {
        (self.activity == Activity::Plan).then_some(self.step.index)
    }

    /// Marks the running [`StepKind::Custom`] step as done; the plan moves
    /// on at the next tick. Other steps ignore it.
    pub fn finish_step(&mut self) {
        self.step.finished = true;
    }

    /// Runs one tick at time `now` for a character standing at `pos`, from
    /// what it knows (`knowledge`) and the game's condition bits for it
    /// (`flags`, built from that knowledge). [`Mission::tick_with`] with
    /// [`BuiltInRules`].
    pub fn tick(&mut self, now: Tick, pos: Pos, knowledge: &Knowledge, flags: u64) -> Output<'_> {
        self.tick_with(now, pos, knowledge, flags, &mut BuiltInRules)
    }

    /// [`Mission::tick`] with the game's rules (see [`MissionRules`] for
    /// the slots and their order).
    ///
    /// Each tick: the fail conditions of the running step, then those of
    /// the plan; a fail breaks the plan. Then the step: impossible (a
    /// position it needs is not known) breaks the plan or, with
    /// `skip_if_impossible`, counts as done; done emits
    /// [`MissionEvent::StepDone`] and the next step begins and gives the action.
    /// After the last step a looping plan emits [`MissionEvent::Looped`] and starts
    /// again; otherwise [`MissionEvent::PlanDone`], and the end counts as a break
    /// ([`BreakReason::PlanEnded`]). A plan that ends in a `Wander` step
    /// wanders instead (no replan) until a condition of the plan fires.
    /// `Call` and `Squad` steps emit [`MissionEvent::Call`] (with the character's
    /// position and motive) and [`MissionEvent::WantsSquad`] when the character may widen
    /// ([`Leeway::replan`] and [`Leeway::widen`]); else they only count as
    /// done.
    ///
    /// The plan end counts as a break for replanning, with one difference:
    /// widening plans (the built-in one and widening playbook slots) are
    /// candidates only on a real break (a fail condition or an impossible
    /// step), not at a plan end and not without a plan.
    ///
    /// **On a break** the tick emits [`MissionEvent::Broken`], then:
    ///
    /// - with [`Leeway::replan`]: every filled playbook slot (a widening one
    ///   only when the character may widen; a playbook plan that just ended
    ///   is no candidate), the default plan of the motive and, when the
    ///   character may widen, the built-in widening plan (a call for help,
    ///   then the default plan; for `Guard` and `Defeat`) are scored by the
    ///   [`Mission::decider`] and picked by [`MissionConfig::pick`] (seed:
    ///   `now` with the mission's id). The winner starts at its first step
    ///   at once, [`MissionEvent::Replanned`]. When every candidate scores 0: the
    ///   default plan if it is feasible, else `Hold(Here)`, both
    ///   [`MissionEvent::FellBack`]. A playbook plan that just broke is no
    ///   candidate on that tick either. While it holds after a fallback the
    ///   character looks again each tick (as at a plan end: no widening
    ///   plans) and takes the winner with [`MissionEvent::Replanned`]; when none
    ///   wins it holds on without another event (or, once the default plan
    ///   is feasible, falls back to it with [`MissionEvent::FellBack`]).
    /// - without: `Hold(Here)` where the character stands, [`MissionEvent::FellBack`].
    ///   A strict character always finishes the walk back to the anchor of
    ///   a detour before it resumes, so it holds at the anchor.
    ///
    /// The default plan, built from what the character knows at that
    /// moment: `Guard` follows its subject, or goes to its place and holds
    /// it; `Defeat` attacks its subject (or with none the nearest known
    /// enemy: [`MissionConfig::enemy_bits`], not defeated, lower id on equal
    /// distance) when seen within `lost_after` ticks, else searches its last
    /// known position for `lost_after` ticks within the motive's `radius`
    /// (0: no limit); `Reach` goes to its place,
    /// gives [`MissionConfig::reached_signal`] and holds there; `Custom` has
    /// none.
    ///
    /// Without a plan (none set yet) the tick does what a break does,
    /// without [`MissionEvent::Broken`].
    ///
    /// During a detour the detour runs instead and no fail condition is
    /// checked; a plan that broke meanwhile breaks on the resume. See
    /// [`Mission::detour`].
    pub fn tick_with(
        &mut self,
        now: Tick,
        pos: Pos,
        knowledge: &Knowledge,
        flags: u64,
        rules: &mut dyn MissionRules,
    ) -> Output<'_> {
        self.tick_traced(now, pos, knowledge, flags, rules, &mut NoopSink)
    }

    /// [`Mission::tick_with`] with a trace. Each replan scoring of the tick
    /// goes to `sink`: per candidate in option order its row
    /// ([`MissionTrace::Column`]), the decider's records of it
    /// ([`MissionTrace::Decide`]: factors and score) and its score after
    /// the game's slot ([`MissionTrace::Rescored`]), then the winner
    /// ([`MissionTrace::Picked`]). A tick may score twice (a character
    /// holding after a fallback looks again, then its plan breaks). Each
    /// step that begins gives [`MissionTrace::Begin`] with the position it
    /// goes for. A sink that is not [`Sink::enabled`] costs nothing beyond
    /// that check; the actions and events are the same with any sink.
    pub fn tick_traced<S: Sink<MissionTrace>>(
        &mut self,
        now: Tick,
        pos: Pos,
        knowledge: &Knowledge,
        flags: u64,
        rules: &mut dyn MissionRules,
        sink: &mut S,
    ) -> Output<'_> {
        let rules = &mut Hooks { rules, trace: sink };
        self.events.clear();
        let view = View {
            now,
            pos: self.pos_in(pos),
            knowledge,
            flags,
        };
        self.last_pos = Some(view.pos);
        if self.detour.announce {
            self.detour.announce = false;
            self.emit(MissionEvent::DetourStarted);
        }
        let action = match self.activity {
            Activity::Idle => self.replace_plan(view, None, false, rules),
            Activity::Wander => self.run_wander(view, rules),
            Activity::Plan => self.run_plan(view, rules),
            Activity::Detour => self.run_detour(view, rules),
            Activity::Returning => self.run_return(view, rules),
        };
        Output {
            action: self.action_out(action),
            events: &self.events,
        }
    }

    fn run_plan(&mut self, view: View<'_>, rules: &mut Hooks<'_>) -> Action {
        if self.pending_start {
            self.pending_start = false;
            self.begin(0, view, rules);
        }
        if self.fallback_hold
            && self.leeway.replan
            && let Some(action) = self.retry_fallback(view, rules)
        {
            return action;
        }
        let index = self.step.index;
        let step = self.plan.steps()[index];
        if let Some(fail) =
            self.first_fail(&step.fails, index, self.plan.fails(), None, view, rules)
        {
            return self.break_plan(BreakReason::Fail(fail), view, rules);
        }
        let Some(action) = self.step_action(step.kind, view) else {
            return if step.skip_if_impossible {
                self.advance(view, rules)
            } else {
                self.break_plan(BreakReason::Impossible, view, rules)
            };
        };
        if !self.step_done(step.kind, action, view) {
            return action;
        }
        let widen = self.leeway.replan && self.leeway.widen;
        match step.kind {
            StepKind::Wander => {
                self.emit(MissionEvent::StepDone(index as u16));
                self.emit(MissionEvent::PlanDone);
                self.activity = Activity::Wander;
                return Action::Wander;
            }
            StepKind::Signal(n) => self.emit(MissionEvent::Signal(n)),
            StepKind::Call { channel, kind } if widen => self.emit(MissionEvent::Call {
                channel,
                kind,
                pos: self.pos_out(view.pos),
                motive: self.motive,
            }),
            StepKind::Squad { tactic, target } if widen => {
                let pos = self.resolve(target, view).map(|p| self.pos_out(p));
                self.emit(MissionEvent::WantsSquad {
                    tactic,
                    target: pos,
                    subject: self.subject_of(target),
                });
            }
            _ => {}
        }
        self.advance(view, rules)
    }

    /// The plan ended in a `Wander` step: wander on until a condition of
    /// the plan fires.
    fn run_wander(&mut self, view: View<'_>, rules: &mut Hooks<'_>) -> Action {
        match self.first_fail(&[], 0, self.plan.fails(), None, view, rules) {
            Some(fail) => self.break_plan(BreakReason::Fail(fail), view, rules),
            None => Action::Wander,
        }
    }

    /// Ends the running step and begins the next; returns its action.
    fn advance(&mut self, view: View<'_>, rules: &mut Hooks<'_>) -> Action {
        self.emit(MissionEvent::StepDone(self.step.index as u16));
        let mut next = self.step.index + 1;
        if next == self.plan.steps().len() {
            if !self.plan.repeat {
                self.emit(MissionEvent::PlanDone);
                self.emit(MissionEvent::Broken(BreakReason::PlanEnded));
                let finished = self.running_option.filter(|&o| o < self.default_option());
                return self.replace_plan(view, finished, false, rules);
            }
            self.emit(MissionEvent::Looped);
            next = 0;
        }
        self.begin(next, view, rules);
        let kind = self.plan.steps()[next].kind;
        // The new step is checked from the next tick on; one that cannot
        // be done yet does nothing now.
        self.step_action(kind, view).unwrap_or(Action::None)
    }

    fn begin(&mut self, index: usize, view: View<'_>, rules: &mut Hooks<'_>) {
        self.step = StepState {
            index,
            begun_at: view.now,
            here: view.pos,
            search_point: 0,
            finished: false,
        };
        if rules.trace.enabled() {
            let at = match self.plan.steps()[index].kind {
                StepKind::GoTo(at)
                | StepKind::Hold(at)
                | StepKind::Search { centre: at, .. }
                | StepKind::Custom { at, .. }
                | StepKind::Squad { target: at, .. } => self.resolve(at, view),
                _ => None,
            };
            rules.trace.emit(MissionTrace::Begin {
                index,
                at: at.map(|p| self.pos_out(p)),
            });
        }
    }

    fn break_plan(&mut self, reason: BreakReason, view: View<'_>, rules: &mut Hooks<'_>) -> Action {
        self.emit(MissionEvent::Broken(reason));
        // The plan that broke is no candidate on this tick.
        let broken = self.running_option.filter(|&o| o < self.default_option());
        self.replace_plan(view, broken, true, rules)
    }

    /// The first fail condition that holds: those of step `index`
    /// (`step_fails`), then the plan's. [`Fail::Custom`] asks the rules;
    /// `candidate` is the option scored during a replan, `None` for the
    /// running plan.
    fn first_fail(
        &self,
        step_fails: &[Option<Fail>],
        index: usize,
        plan_fails: &[Option<Fail>],
        candidate: Option<u32>,
        view: View<'_>,
        rules: &mut Hooks<'_>,
    ) -> Option<Fail> {
        let step = step_fails.iter().flatten().map(|&f| (Some(index), f));
        let plan = plan_fails.iter().flatten().map(|&f| (None, f));
        step.chain(plan)
            .find(|&(step, f)| self.fails(f, step, candidate, view, rules))
            .map(|(_, f)| f)
    }

    fn fails(
        &self,
        fail: Fail,
        step: Option<usize>,
        candidate: Option<u32>,
        view: View<'_>,
        rules: &mut Hooks<'_>,
    ) -> bool {
        match fail {
            Fail::Unknown { subject } => self.fact(subject, view).is_none(),
            Fail::Defeated { subject } => {
                self.fact(subject, view).is_some_and(|f| self.defeated(f))
            }
            Fail::Fact {
                subject,
                kind,
                mask,
                value,
            } => view
                .knowledge
                .get(subject, kind)
                .is_some_and(|f| f.data & mask == value),
            Fail::Flags { mask, value } => view.flags & mask == value,
            Fail::Custom(id) => {
                let ctx = FailCtx {
                    now: view.now,
                    pos: self.pos_out(view.pos),
                    step,
                    candidate,
                    motive: self.motive,
                };
                rules.fail(&ctx, id)
            }
        }
    }

    /// The action of a step now (internal coordinates); `None` when the
    /// step cannot be done because a position it needs is not known.
    fn step_action(&mut self, kind: StepKind, view: View<'_>) -> Option<Action> {
        Some(match kind {
            StepKind::GoTo(at) => Action::GoTo(self.resolve(at, view)?),
            StepKind::Wait(_) | StepKind::Pause | StepKind::WaitFor { .. } => Action::Wait,
            StepKind::Follow(subject) => Action::Follow {
                subject,
                pos: self.subject_pos(subject, view)?,
            },
            StepKind::Search { centre, radius, .. } => {
                let centre = self.resolve(centre, view)?;
                let (i, point) = self.search_step(self.step.search_point, centre, radius, view.pos);
                self.step.search_point = i;
                Action::Search(point)
            }
            StepKind::Hold(at) => Action::Hold(self.resolve(at, view)?),
            // An attack on an unknown subject is done, not impossible.
            StepKind::Attack(subject) => match self.subject_pos(subject, view) {
                Some(pos) => Action::Attack { subject, pos },
                None => Action::None,
            },
            StepKind::Wander => Action::Wander,
            StepKind::Custom { kind, at, param } => Action::Custom {
                kind,
                pos: Some(self.resolve(at, view)?),
                param,
            },
            StepKind::Signal(_) | StepKind::Call { .. } | StepKind::Squad { .. } => Action::None,
        })
    }

    fn step_done(&self, kind: StepKind, action: Action, view: View<'_>) -> bool {
        let elapsed = view.now.age(self.step.begun_at);
        match kind {
            StepKind::GoTo(_) => match action {
                Action::GoTo(p) => self.arrived(view.pos, p),
                _ => false,
            },
            StepKind::Wait(ticks) | StepKind::Search { ticks, .. } => elapsed >= u64::from(ticks),
            StepKind::Pause => elapsed >= u64::from(self.config.pause_ticks),
            StepKind::Follow(_) | StepKind::Hold(_) => false,
            StepKind::WaitFor { subject, radius } => self
                .subject_pos(subject, view)
                .is_some_and(|p| self.within(view.pos, p, radius)),
            StepKind::Attack(subject) => self.fact(subject, view).is_none_or(|f| self.defeated(f)),
            StepKind::Custom { .. } => self.step.finished,
            // Call and Squad are done at once (with widening they give
            // their event first).
            StepKind::Wander
            | StepKind::Signal(_)
            | StepKind::Call { .. }
            | StepKind::Squad { .. } => true,
        }
    }

    /// The position `at` stands for now (internal coordinates).
    fn resolve(&self, at: Where, view: View<'_>) -> Option<Pos> {
        match at {
            Where::Fixed(p) => Some(self.pos_in(p)),
            Where::Subject(subject) => self.subject_pos(subject, view),
            Where::MotivePlace => self.motive.place.map(|p| self.pos_in(p)),
            Where::MotiveSubject => self
                .motive
                .subject
                .and_then(|subject| self.subject_pos(subject, view)),
            Where::Here => Some(self.step.here),
        }
    }

    fn fact<'k>(&self, subject: u32, view: View<'k>) -> Option<&'k Fact> {
        view.knowledge.get(subject, self.config.subject_kind)
    }

    /// Where the subject was last known (internal coordinates).
    fn subject_pos(&self, subject: u32, view: View<'_>) -> Option<Pos> {
        self.fact(subject, view).map(|f| self.pos_in(f.pos))
    }

    fn defeated(&self, fact: &Fact) -> bool {
        let bits = self.config.defeated_bits;
        bits != 0 && fact.data & bits == bits
    }

    /// Number of points in the search pattern.
    fn search_points(&self) -> usize {
        self.config.search.offsets.len() + 1
    }

    /// The point a search with counter `point` around `centre` goes to
    /// for a character standing at `at`, moving on to the next point once
    /// it is there. Returns the new counter and the point (internal
    /// coordinates).
    fn search_step(&self, point: usize, centre: Pos, radius: u32, at: Pos) -> (usize, Pos) {
        let (i, p) = self.search_point(point, centre, radius);
        if self.arrived(at, p) {
            self.search_point((i + 1) % self.search_points(), centre, radius)
        } else {
            (i, p)
        }
    }

    /// The search point from counter `start` on, around `centre` (internal
    /// coordinates), with the counter it was found at. Points farther than
    /// `radius` from the centre are skipped (the counter moves past them);
    /// `radius` 0 is no limit. When every point is skipped, the centre and
    /// `start`.
    fn search_point(&self, start: usize, centre: Pos, radius: u32) -> (usize, Pos) {
        let points = self.search_points();
        for j in 0..points {
            let i = (start + j) % points;
            let p = self.pattern_point(i, centre);
            if radius == 0 || self.within(centre, p, radius) {
                return (i, p);
            }
        }
        (start, centre)
    }

    /// Point `i` of the search pattern around `centre` (internal
    /// coordinates). With a hex layout the pattern, and its `min`/`max`
    /// bounds, work in offset coordinates.
    fn pattern_point(&self, i: usize, centre: Pos) -> Pos {
        let around = self.pos_out(centre);
        points_around(self.config.id, i, around, &self.config.search)
            .map_or(centre, |p| self.pos_in(p))
    }

    fn arrived(&self, at: Pos, spot: Pos) -> bool {
        self.within(at, spot, self.config.arrive_radius)
    }

    /// `at` and `spot` are on the same level and at most `radius` apart in
    /// the metric (Euclid compares squares).
    fn within(&self, at: Pos, spot: Pos, radius: u32) -> bool {
        if at[2] != spot[2] {
            return false;
        }
        let metric = self.config.metric;
        dist_pos(metric, at, spot) <= limit(metric, radius)
    }

    /// Capacities of all storage, to check that ticking allocates nothing.
    #[cfg(test)]
    pub(super) fn capacities(&self) -> Vec<usize> {
        let mut c = vec![self.events.capacity(), self.plan.capacity()];
        c.extend(self.replan.capacities());
        c
    }

    fn emit(&mut self, event: MissionEvent) {
        if self.events.len() < MAX_EVENTS {
            self.events.push(event);
        } else {
            debug_assert!(false, "more than MAX_EVENTS events in one tick");
        }
    }

    /// Reads the state [`SnapshotValue::put`] wrote; validation follows in `get_into`.
    fn read_state(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.motive = r.get()?;
        self.leeway = r.get()?;
        let plan_max = self.config.max_steps.max(MAX_BUILT_IN_STEPS);
        self.plan.get_into_bounded(r, plan_max)?;
        self.has_plan = r.get()?;
        self.running_option = r.get()?;
        self.fallback_hold = r.get()?;
        self.pending_start = r.get()?;
        self.activity = r.get()?;
        self.step = r.get()?;
        self.last_pos = r.get()?;
        self.detour = r.get()?;
        self.replan.get_into(r, &self.config)?;
        let n = r.get_len()?;
        if n > MAX_EVENTS {
            return Err(SnapshotError::Invalid("knorke.ai: mission too many events"));
        }
        self.events.clear();
        for _ in 0..n {
            self.events.push(r.get()?);
        }
        self.check()
    }

    /// The cross-field rules a restored mission must keep, or a later tick would panic.
    fn check(&self) -> Result<(), SnapshotError> {
        let bad = |what| Err(SnapshotError::Invalid(what));
        let steps = self.plan.steps().len();
        if self.has_plan && steps == 0 {
            return bad("knorke.ai: mission plan without steps");
        }
        let resume_ok = !matches!(self.detour.resume, Activity::Detour | Activity::Returning);
        if !resume_ok {
            return bad("knorke.ai: mission resume activity");
        }
        let ongoing = matches!(self.activity, Activity::Detour | Activity::Returning);
        let runs_plan =
            self.activity == Activity::Plan || (ongoing && self.detour.resume == Activity::Plan);
        let needs_plan = runs_plan || self.activity == Activity::Wander;
        if needs_plan && !self.has_plan {
            return bad("knorke.ai: mission activity without plan");
        }
        if runs_plan && self.step.index >= steps {
            return bad("knorke.ai: mission step index out of range");
        }
        let points = self.search_points();
        if self.step.search_point >= points
            || self.detour.search_point().is_some_and(|p| p >= points)
        {
            return bad("knorke.ai: mission search point out of range");
        }
        if self.running_option.is_some_and(|o| o > self.widen_option()) {
            return bad("knorke.ai: mission option out of range");
        }
        Ok(())
    }

    /// Back to the state of a new mission (playbook and decider stay as `Replan` left
    /// them on its own error path).
    fn clear_state(&mut self) {
        self.plan.set_steps(&[], false);
        self.has_plan = false;
        self.running_option = None;
        self.fallback_hold = false;
        self.pending_start = false;
        self.activity = Activity::Idle;
        self.step = StepState::default();
        self.last_pos = None;
        self.detour = DetourState::new();
        self.events.clear();
    }

    fn pos_in(&self, p: Pos) -> Pos {
        self.config.hex_layout.map_or(p, |l| l.to_axial_pos(p))
    }

    fn pos_out(&self, p: Pos) -> Pos {
        self.config.hex_layout.map_or(p, |l| l.from_axial_pos(p))
    }

    fn action_out(&self, action: Action) -> Action {
        match action {
            Action::GoTo(p) => Action::GoTo(self.pos_out(p)),
            Action::Hold(p) => Action::Hold(self.pos_out(p)),
            Action::Search(p) => Action::Search(self.pos_out(p)),
            Action::Flee(p) => Action::Flee(self.pos_out(p)),
            Action::Follow { subject, pos } => Action::Follow {
                subject,
                pos: self.pos_out(pos),
            },
            Action::Attack { subject, pos } => Action::Attack {
                subject,
                pos: self.pos_out(pos),
            },
            Action::Custom { kind, pos, param } => Action::Custom {
                kind,
                pos: pos.map(|p| self.pos_out(p)),
                param,
            },
            Action::None | Action::Wait | Action::Wander => action,
        }
    }
}

// --- Invariant and inspection (ADR 0010, ADR 0007) -----------------------------------------

/// Reports a mission that breaks a rule of its state
/// ([`MISSION_INVALID`](crate::invariants::MISSION_INVALID)): the cross-field rules restore
/// checks (a held plan has steps, the running step and the search counters lie in the plan
/// and the search pattern, an activity that needs a plan has one, the running option exists,
/// a detour resumes a plan, wandering or nothing), at most [`MAX_EVENTS`] events, and no step,
/// detour or lost-subject search begun after `now` (each is stamped with the `now` of the
/// tick that began it). Ticking keeps all of them. Register with
/// `Invariants::add(MISSION_INVALID, every, ...)`.
pub fn check_mission(m: &Mission, now: Tick, v: &mut Violations<'_>) {
    let (step, detour) = (m.step.begun_at, m.detour.latest_stamp());
    if step > now || detour > now {
        v.report(
            format!("step begun at {step}, detour at {detour}, after {now}"),
            None,
        );
    }
    match m.check() {
        Ok(()) => {}
        Err(SnapshotError::Invalid(what)) => v.report(what, None),
        Err(e) => v.report(format!("{e:?}"), None),
    }
    if m.events.len() > MAX_EVENTS {
        v.report(
            format!("{} events, limit {MAX_EVENTS}", m.events.len()),
            None,
        );
    }
}

/// Motive, activity, whether a plan is held, its step count and repeat flag, the running step
/// and option, and how many events the last tick had.
impl Inspect for Mission {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field(
            "motive",
            match self.motive.kind {
                MotiveKind::Guard => "guard",
                MotiveKind::Defeat => "defeat",
                MotiveKind::Reach => "reach",
                MotiveKind::Custom(_) => "custom",
            },
        );
        v.field(
            "activity",
            match self.activity {
                Activity::Idle => "idle",
                Activity::Plan => "plan",
                Activity::Wander => "wander",
                Activity::Detour => "detour",
                Activity::Returning => "returning",
            },
        );
        v.field("has_plan", self.has_plan);
        if self.has_plan {
            v.field("steps", self.plan.steps().len());
            v.field("repeat", self.plan.repeat);
        }
        if let Some(i) = self.step_index() {
            v.field("step", i);
            v.field("step_begun_at", self.step.begun_at);
        }
        if let Some(o) = self.running_option {
            v.field("option", o);
        }
        v.field("events", self.events.len());
    }
}

// --- Snapshot (ADR 0010, ADR 0012) -------------------------------------------------------

// Tags pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_tag! {
    Activity, SnapshotError::Invalid("knorke.ai: mission tag") => {
        0 => Idle,
        1 => Plan,
        2 => Wander,
        3 => Detour,
        4 => Returning,
    };
}

impl SnapshotValue for StepState {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.index as u64));
        w.put(&self.begun_at);
        w.put(&self.here);
        w.put(&(self.search_point as u64));
        w.put(&self.finished);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let bad = |_| SnapshotError::Invalid("knorke.ai: mission step index out of range");
        Ok(Self {
            index: usize::try_from(r.get::<u64>()?).map_err(bad)?,
            begun_at: r.get()?,
            here: r.get()?,
            search_point: usize::try_from(r.get::<u64>()?).map_err(bad)?,
            finished: r.get()?,
        })
    }
}

/// A mission is host-owned per figure: a value inside the host's section, without own
/// section or version (like [`Knowledge`]).
///
/// Saved: motive, leeway, the running plan with its flags (`has_plan`, the running
/// option, fallback hold, pending start), the activity, the step state, the last
/// position, the detour state, the playbook slots, the default and widening plans with
/// their flags, the decider and the events of the last tick. Not saved: the scratch rows,
/// scores, options and order of a replan (rebuilt at each replan) and the
/// [`MissionConfig`]: it is fixed at [`Mission::new`] and sets the capacities, so a
/// snapshot is restored with [`SnapshotValue::get_into`] into a mission made with the
/// same config, like a `Navigator`. Restore checks what the config bounds: the playbook
/// has `max_playbook` slots, no plan exceeds its capacity, the step index lies in the
/// plan, the search counters lie in the search pattern, at most [`MAX_EVENTS`] events,
/// valid enum tags and resume activity. It allocates nothing as all buffers were reserved
/// by [`Mission::new`]. On error the mission holds no plan (as a new mission; the playbook
/// is either restored or emptied) and the error is [`SnapshotError::Invalid`].
///
/// [`SnapshotValue::get`] restores into `Mission::new(MissionConfig::default(),
/// Motive::custom(0))`; it suits missions made with the default config only.
impl SnapshotValue for Mission {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.motive);
        w.put(&self.leeway);
        w.put(&self.plan);
        w.put(&self.has_plan);
        w.put(&self.running_option);
        w.put(&self.fallback_hold);
        w.put(&self.pending_start);
        w.put(&self.activity);
        w.put(&self.step);
        w.put(&self.last_pos);
        w.put(&self.detour);
        self.replan.put(w);
        w.put_slice(&self.events);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut m = Mission::new(MissionConfig::default(), Motive::custom(0))
            .map_err(|_| SnapshotError::Invalid("knorke.ai: mission config"))?;
        m.get_into(r)?;
        Ok(m)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let result = self.read_state(r);
        if result.is_err() {
            self.clear_state();
        }
        result
    }
}
