//! Invariants (ADR 0010) and inspection (ADR 0007) of the group types. The codes live in
//! [`crate::invariants`].

use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::Tick;

use super::crew::{Crew, Seat};
use super::keeper::GoalKeeper;
use super::members::{Group, Member, MemberState};
use super::skill::MAX_SKILL_ROWS;
use super::squad::{Goal, MAX_EXTRA_COLUMNS, MAX_ROLE_COUNTS, Plan, Squad};
use super::tactic::GoalKind;
use crate::memory::{Metric, check_areas, check_inbox, check_knowledge, inspect_pos};

/// Reports `ids` that appear twice, as "`what` `id` twice". Quadratic in the (bounded)
/// count, no allocation.
fn report_repeated(ids: &[u32], what: &str, v: &mut Violations<'_>) {
    for (i, id) in ids.iter().enumerate() {
        if ids[..i].contains(id) {
            v.report(format!("{what} {id} twice"), None);
        }
    }
}

/// Reports a group over its capacity or with a member id twice
/// ([`GROUP_MEMBERS_INVALID`](crate::invariants::GROUP_MEMBERS_INVALID)); [`Group::add`]
/// refuses both. Quadratic in the (bounded) count. Register with
/// `Invariants::add(GROUP_MEMBERS_INVALID, every, ...)`.
pub fn check_group(g: &Group, v: &mut Violations<'_>) {
    if g.members.len() > g.capacity {
        v.report(
            format!("{} members, capacity {}", g.members.len(), g.capacity),
            None,
        );
    }
    for (i, m) in g.members.iter().enumerate() {
        if g.members[..i].iter().any(|o| o.id == m.id) {
            v.report(format!("member {} twice", m.id), None);
        }
    }
}

/// Reports a plan of `s` that names a missing tactic or slot, gives one member two goals,
/// carries a goal of another plan, or was made or issued a goal after `now`.
fn check_plan(s: &Squad, p: &Plan, which: &str, now: Tick, v: &mut Violations<'_>) {
    if p.made_at > now {
        v.report(
            format!("{which} plan {} made at {}, after {now}", p.id, p.made_at),
            None,
        );
    }
    if let Some((member, goal)) = p.goals.iter().find(|(_, g)| g.issued_at > now) {
        v.report(
            format!(
                "{which} plan {} issued member {member} a goal at {}, after {now}",
                p.id, goal.issued_at
            ),
            None,
        );
    }
    let Some(tactic) = s.tactics.get(p.tactic) else {
        v.report(
            format!(
                "{which} plan {} uses tactic {} of {}",
                p.id,
                p.tactic,
                s.tactics.len()
            ),
            None,
        );
        return;
    };
    for (k, (member, goal)) in p.goals.iter().enumerate() {
        if usize::from(goal.slot) >= tactic.slots.len() {
            v.report(
                format!(
                    "{which} plan {} gives member {member} slot {} of {}",
                    p.id,
                    goal.slot,
                    tactic.slots.len()
                ),
                None,
            );
        }
        if goal.plan != p.id {
            v.report(
                format!(
                    "{which} plan {} holds a goal of plan {} for member {member}",
                    p.id, goal.plan
                ),
                None,
            );
        }
        if p.goals[..k].iter().any(|(m, _)| m == member) {
            v.report(
                format!("{which} plan {} gives member {member} two goals", p.id),
                None,
            );
        }
    }
}

/// Reports a squad that breaks a rule of its own state
/// ([`SQUAD_INVALID`](crate::invariants::SQUAD_INVALID)): the group, the leader's knowledge,
/// areas and inbox as [`check_group`], [`check_knowledge`], [`check_areas`] and
/// [`check_inbox`] do; more danger reports than their capacity; a channel id twice; a skill
/// table, role list or column count out of range; a pending or active plan naming a missing
/// tactic or slot, giving one member two goals or holding a goal of another plan; a member
/// reported arrived or broken twice; a plan made, a goal issued, a plan activated or its
/// signal given after `now` (all stamped with the `now` of the call that did it; a pending
/// plan's `active_at` lies ahead by design, as do orders and reports on their way). Each
/// holds by construction (the setters refuse, the planner assigns each member once); restore
/// rejects most, not the goal-to-plan, arrived/broken and time rules. Register with
/// `Invariants::add(SQUAD_INVALID, every, ...)`.
pub fn check_squad(s: &Squad, now: Tick, v: &mut Violations<'_>) {
    check_group(&s.group, v);
    check_knowledge(&s.knowledge, v);
    check_areas(&s.areas, now, v);
    check_inbox(&s.inbox, v);
    if s.dangers.len() > s.dangers_cap {
        v.report(
            format!(
                "{} danger reports, capacity {}",
                s.dangers.len(),
                s.dangers_cap
            ),
            None,
        );
    }
    for (i, (id, _)) in s.channels.iter().enumerate() {
        if s.channels[..i].iter().any(|(o, _)| o == id) {
            v.report(format!("channel of member {id} twice"), None);
        }
    }
    if !(1..=MAX_SKILL_ROWS).contains(&usize::from(s.table.rows)) {
        v.report(format!("skill table with {} rows", s.table.rows), None);
    }
    if usize::from(s.roles.len) > MAX_ROLE_COUNTS {
        v.report(format!("{} role counts", s.roles.len), None);
    }
    if s.extra_columns > MAX_EXTRA_COLUMNS || s.rule_columns > MAX_EXTRA_COLUMNS {
        v.report(
            format!(
                "{} caller and {} rule columns, limit {MAX_EXTRA_COLUMNS}",
                s.extra_columns, s.rule_columns
            ),
            None,
        );
    }
    if let Some(p) = &s.pending {
        check_plan(s, p, "pending", now, v);
    }
    if let Some(a) = &s.active {
        check_plan(s, &a.plan, "active", now, v);
        if a.since > now || a.signal_at.is_some_and(|at| at > now) {
            v.report(
                format!(
                    "active plan {} active since {}, signal at {:?}, after {now}",
                    a.plan.id, a.since, a.signal_at
                ),
                None,
            );
        }
        report_repeated(&a.arrived, "arrived report of member", v);
        report_repeated(&a.broken, "broken report of member", v);
    }
}

/// Reports a keeper that holds a postpone time without a goal or after `now`
/// ([`KEEPER_INVALID`](crate::invariants::KEEPER_INVALID)): postponing needs a goal, clearing
/// the goal clears the time, and the time is the `now` of the call that postponed or
/// resumed. The goal's own `issued_at` is whatever the game handed over and not checked.
/// Register with `Invariants::add(KEEPER_INVALID, every, ...)`.
pub fn check_keeper(k: &GoalKeeper, now: Tick, v: &mut Violations<'_>) {
    keeper_violations(k, None, now, v);
}

/// "keeper" or "keeper of member `id`", formatted only into a violation's message.
struct Keeper(Option<u32>);

impl core::fmt::Display for Keeper {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.0 {
            Some(id) => write!(f, "keeper of member {id}"),
            None => f.write_str("keeper"),
        }
    }
}

fn keeper_violations(k: &GoalKeeper, seat: Option<u32>, now: Tick, v: &mut Violations<'_>) {
    let who = Keeper(seat);
    if let Some(at) = k.postponed_at {
        if k.goal.is_none() {
            v.report(format!("{who} postponed at {at} without a goal"), None);
        }
        if at > now {
            v.report(format!("{who} postponed at {at}, after {now}"), None);
        }
    }
}

/// Reports a crew that breaks a rule ([`CREW_INVALID`](crate::invariants::CREW_INVALID)):
/// its squad as [`check_squad`]; more seats than the group can hold or a seat id twice; a
/// keeper as [`check_keeper`]; a hex layout without [`Metric::Hex`]; a crew metric other
/// than the squad's. Seats follow the members at the next tick, so a seat for a member
/// removed since is no violation; a seat's start time lies ahead by design. Register with
/// `Invariants::add(CREW_INVALID, every, ...)`.
pub fn check_crew(c: &Crew, now: Tick, v: &mut Violations<'_>) {
    check_squad(&c.squad, now, v);
    if c.seats.len() > c.squad.group.capacity {
        v.report(
            format!(
                "{} seats, group capacity {}",
                c.seats.len(),
                c.squad.group.capacity
            ),
            None,
        );
    }
    for (i, seat) in c.seats.iter().enumerate() {
        if c.seats[..i].iter().any(|o| o.id == seat.id) {
            v.report(format!("seat of member {} twice", seat.id), None);
        }
        keeper_violations(&seat.keeper, Some(seat.id), now, v);
    }
    if c.hex.is_some() && c.squad.metric != Metric::Hex {
        v.report("hex layout without the hex metric", None);
    }
    if c.metric != c.squad.metric {
        v.report(
            format!(
                "crew metric {:?}, squad metric {:?}",
                c.metric, c.squad.metric
            ),
            None,
        );
    }
}

// --- Inspection --------------------------------------------------------------------------

fn state_name(s: MemberState) -> &'static str {
    match s {
        MemberState::Active => "active",
        MemberState::Suspended => "suspended",
        MemberState::Gone => "gone",
    }
}

fn kind_name(k: GoalKind) -> &'static str {
    match k {
        GoalKind::Move => "move",
        GoalKind::Hold => "hold",
        GoalKind::Attack => "attack",
        GoalKind::Wait => "wait",
        GoalKind::Retreat => "retreat",
        GoalKind::Custom(_) => "custom",
    }
}

/// Id, position, role bits, skill and state.
impl Inspect for Member {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("id", self.id);
        inspect_pos(v, "pos", self.pos);
        v.field("roles", self.roles);
        v.field("skill", self.skill);
        v.field("state", state_name(self.state));
    }
}

/// Count, capacity, active members and (in detail) every member.
impl Inspect for Group {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("len", self.members.len());
        v.field("capacity", self.capacity);
        v.field("active", self.active().count());
        if v.wants_detail() {
            v.list("members", &self.members);
        }
    }
}

/// Plan, slot, kind, the position and target if any, and when it was issued.
impl Inspect for Goal {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("plan", self.plan);
        v.field("slot", self.slot);
        v.field("kind", kind_name(self.kind));
        if let Some(p) = self.pos {
            inspect_pos(v, "pos", p);
        }
        if let Some(t) = self.target {
            v.field("target", t);
        }
        v.field("issued_at", self.issued_at);
    }
}

/// Id, tactic, target if any, when it was made and becomes active, the goal count and (in
/// detail) every goal with its member.
impl Inspect for Plan {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("id", self.id);
        v.field("tactic", self.tactic);
        if let Some(t) = self.target {
            v.field("target", t);
        }
        v.field("made_at", self.made_at);
        v.field("active_at", self.active_at);
        v.field("goal_count", self.goals.len());
        if v.wants_detail() {
            v.begin_list("goals");
            for (member, goal) in &self.goals {
                v.begin_object("");
                v.field("member", *member);
                goal.inspect(v);
                v.end();
            }
            v.end();
        }
    }
}

/// Whether it is suspended, the postpone time if any and the goal if any.
impl Inspect for GoalKeeper {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("suspended", self.suspended);
        if let Some(at) = self.postponed_at {
            v.field("postponed_at", at);
        }
        if let Some(goal) = &self.goal {
            v.object("goal", goal);
        }
    }
}

/// Acting leader, skill, tactic count, signal, orders and danger reports on their way, the
/// pending and active plan if any, and (in detail) the group, knowledge and areas.
impl Inspect for Squad {
    fn inspect(&self, v: &mut dyn Visitor) {
        if let Some(id) = self.leader() {
            v.field("leader", id);
        }
        v.field("skill", self.skill);
        v.field("tactics", self.tactics.len());
        v.field("signal_given", self.signal_given());
        v.field("orders", self.orders.len());
        v.field("dangers", self.dangers.len());
        if let Some(p) = &self.pending {
            v.object("pending", p);
        }
        if let Some(a) = &self.active {
            v.begin_object("active");
            a.plan.inspect(v);
            v.field("since", a.since);
            if let Some(at) = a.signal_at {
                v.field("signal_at", at);
            }
            v.field("arrived", a.arrived.len());
            v.field("broken", a.broken.len());
            v.end();
        }
        if v.wants_detail() {
            v.object("group", &self.group);
            v.object("knowledge", &self.knowledge);
            v.object("areas", &self.areas);
        }
    }
}

/// Id, whether the keeper is paused, what the crew already told (started, arrived, broken)
/// and the keeper.
impl Inspect for Seat {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("id", self.id);
        v.field("paused", self.paused);
        if let Some(at) = self.start_at {
            v.field("start_at", at);
        }
        v.field("started", self.started);
        v.field("arrived", self.arrived);
        v.field("broken", self.broken);
        v.object("keeper", &self.keeper);
    }
}

/// Seat count, arrive radius, whether a hex layout is used and (in detail) the squad and
/// every seat.
impl Inspect for Crew {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("seats", self.seats.len());
        v.field("arrive_radius", self.arrive_radius);
        v.field("hex", self.hex.is_some());
        if v.wants_detail() {
            v.object("squad", &self.squad);
            v.list("seat_list", &self.seats);
        }
    }
}
