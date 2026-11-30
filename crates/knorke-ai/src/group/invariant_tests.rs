//! Invariants and inspection of the group types (ADR 0010, ADR 0007).

use super::test_support::*;
use super::*;
use crate::invariants::{CREW_INVALID, GROUP_MEMBERS_INVALID, KEEPER_INVALID, SQUAD_INVALID};
use crate::test_util::{field_names, run_check, run_check_at};
use knorke_types::{Seed, Tick};

/// The flank scene as a crew, every member walking one cell per tick toward its goal, for
/// ticks `0 ..= len`; `each` sees the crew and the tick after every tick.
fn run_flank(len: u64, mut each: impl FnMut(&Crew, Tick)) -> Crew {
    let mut crew = flank_crew(8, 0);
    let spots = flank_spots();
    let mut events = Vec::new();
    for t in 0..=len {
        for (id, ..) in MEMBERS {
            let g = crew.squad().group();
            let at = g.get(g.index(id).unwrap()).unwrap().pos;
            if let Some(to) = crew.keeper(id).and_then(|k| k.goal()).and_then(|g| g.pos) {
                let s = |a: i32, b: i32| a + (b - a).signum();
                assert!(crew.set_pos(id, [s(at[0], to[0]), s(at[1], to[1]), at[2]]));
            }
        }
        crew.tick(Tick(t), &[], &spots, Seed(SEED), &mut events)
            .unwrap();
        each(&crew, Tick(t));
    }
    crew
}

#[test]
fn a_running_crew_keeps_every_invariant() {
    let mut planned = 0;
    let crew = run_flank(80, |crew, now| {
        assert!(run_check_at(crew, now, CREW_INVALID, check_crew).is_empty());
        assert!(run_check_at(crew.squad(), now, SQUAD_INVALID, check_squad).is_empty());
        assert!(run_check(crew.squad().group(), GROUP_MEMBERS_INVALID, check_group).is_empty());
        for (id, ..) in MEMBERS {
            let k = *crew.keeper(id).unwrap();
            assert!(run_check_at(&k, now, KEEPER_INVALID, check_keeper).is_empty());
        }
        if crew.squad().active_plan().is_some() {
            planned += 1;
        }
    });
    assert!(planned > 0, "the scene ran a plan");
    assert!(
        crew.squad()
            .active
            .as_ref()
            .is_some_and(|a| !a.arrived.is_empty())
    );
}

#[test]
fn a_group_reports_overflow_and_repeated_ids() {
    let mut sq = squad_of(crate::memory::Metric::Chebyshev, &four());
    assert!(run_check(sq.group(), GROUP_MEMBERS_INVALID, check_group).is_empty());
    let first = sq.group.members[0];
    sq.group.members.push(first);
    sq.group.capacity = 4;
    let found = run_check(sq.group(), GROUP_MEMBERS_INVALID, check_group);
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_squad_reports_a_broken_plan() {
    let crew = run_flank(30, |_, _| {});
    let now = Tick(30);
    let mut sq = crew.squad().clone();
    let a = sq.active.as_mut().expect("a plan runs");
    let (member, goal) = a.plan.goals[0];
    a.plan.goals.push((member, goal)); // member twice
    a.plan.goals[1].1.plan = a.plan.id.wrapping_add(1); // goal of another plan
    a.plan.goals[2].1.slot = 200; // slot the tactic lacks
    let found = run_check_at(&sq, now, SQUAD_INVALID, check_squad);
    assert_eq!(found.len(), 3, "{found:?}");

    let mut sq = crew.squad().clone();
    sq.active.as_mut().unwrap().plan.tactic = 99;
    sq.channels.push(sq.channels[0]);
    sq.extra_columns = MAX_EXTRA_COLUMNS + 1;
    let found = run_check_at(&sq, now, SQUAD_INVALID, check_squad);
    assert_eq!(found.len(), 3, "{found:?}");

    // A plan made, a goal issued and the plan activated after `now`.
    let mut sq = crew.squad().clone();
    let a = sq.active.as_mut().unwrap();
    let later = now.next();
    a.plan.made_at = later;
    a.plan.goals[0].1.issued_at = later;
    a.since = later;
    let found = run_check_at(&sq, now, SQUAD_INVALID, check_squad);
    assert_eq!(found.len(), 3, "{found:?}");
    assert!(
        found.iter().all(|d| d.message.contains("after t30")),
        "{found:?}"
    );
}

#[test]
fn a_keeper_has_no_postpone_time_without_a_goal() {
    let mut k = GoalKeeper::new();
    k.goal_postponed(Tick(3)); // no goal: nothing happens
    assert!(run_check_at(&k, Tick(3), KEEPER_INVALID, check_keeper).is_empty());
    k.postponed_at = Some(Tick(3));
    assert_eq!(
        run_check_at(&k, Tick(3), KEEPER_INVALID, check_keeper).len(),
        1
    );
    // Without a goal and postponed after now.
    assert_eq!(
        run_check_at(&k, Tick(2), KEEPER_INVALID, check_keeper).len(),
        2
    );
}

#[test]
fn a_crew_reports_repeated_seats_and_a_hex_layout_without_hex() {
    let mut crew = flank_crew(8, 0);
    let first = crew.seats[0];
    crew.seats.push(first);
    crew.seats[1].keeper.postponed_at = Some(Tick(1));
    crew.hex = Some(knorke_grid::HexLayout::OddR);
    let found = run_check_at(&crew, Tick(1), CREW_INVALID, check_crew);
    // Seats over capacity, a seat twice, a keeper without goal, the hex layout.
    assert_eq!(found.len(), 4, "{found:?}");
}

#[test]
fn group_types_show_their_fields() {
    let crew = run_flank(30, |_, _| {});
    let sq = crew.squad();
    assert_eq!(
        field_names(sq),
        [
            "leader",
            "skill",
            "tactics",
            "signal_given",
            "orders",
            "dangers",
            "active",
            "group",
            "knowledge",
            "areas"
        ]
    );
    assert_eq!(
        field_names(sq.group()),
        ["len", "capacity", "active", "members"]
    );
    assert_eq!(
        field_names(sq.group().get(0).unwrap()),
        ["id", "pos", "roles", "skill", "state"]
    );
    let plan = sq.active_plan().unwrap();
    assert_eq!(
        field_names(plan),
        [
            "id",
            "tactic",
            "target",
            "made_at",
            "active_at",
            "goal_count",
            "goals"
        ]
    );
    assert_eq!(
        field_names(&plan.goals[0].1),
        ["plan", "slot", "kind", "pos", "target", "issued_at"]
    );
    assert_eq!(field_names(&GoalKeeper::new()), ["suspended"]);
    assert_eq!(
        field_names(crew.keeper(MEMBERS[0].0).unwrap()),
        ["suspended", "goal"]
    );
    assert_eq!(
        field_names(&crew),
        ["seats", "arrive_radius", "hex", "squad", "seat_list"]
    );
    assert_eq!(
        field_names(&crew.seats[0]),
        [
            "id", "paused", "start_at", "started", "arrived", "broken", "keeper"
        ]
    );
}
