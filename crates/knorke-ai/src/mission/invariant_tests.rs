//! Invariant and inspection of [`Mission`] (ADR 0010, ADR 0007).

use super::*;
use crate::invariants::MISSION_INVALID;
use crate::memory::Evict;
use crate::mission::types::Step;
use crate::test_util::{field_names, run_check_at};

fn patrol() -> Mission {
    let mut m = Mission::new(MissionConfig::default(), Motive::guard_place([0, 0, 0])).unwrap();
    m.set_plan(&Plan::looping(&[
        Step::go_to([2, 0, 0]),
        Step::wait(3),
        Step::go_to([0, 0, 0]),
    ]))
    .unwrap();
    m
}

fn check(m: &Mission, now: u64) -> Vec<knorke_types::Diagnostic> {
    run_check_at(m, Tick(now), MISSION_INVALID, check_mission)
}

#[test]
fn a_running_mission_keeps_its_invariant() {
    let k = Knowledge::new(4, Evict::Oldest).unwrap();
    let mut m = patrol();
    assert!(check(&m, 0).is_empty());
    let mut pos = [0, 0, 0];
    for now in 0..30 {
        let action = m.tick(Tick(now), pos, &k, 0).action;
        if let Action::GoTo(t) = action {
            pos[0] += (t[0] - pos[0]).signum();
        }
        assert!(check(&m, now).is_empty());
    }
    // Checked before the running step began: begun after `now`.
    let begun = m.step.begun_at.0;
    assert!(begun > 0);
    assert_eq!(check(&m, begun - 1).len(), 1);

    // Without a plan: replans or holds, still valid.
    let mut idle = Mission::new(MissionConfig::default(), Motive::defeat_enemies()).unwrap();
    for now in 0..5 {
        idle.tick(Tick(now), [0, 0, 0], &k, 0);
        assert!(check(&idle, now).is_empty());
    }
}

#[test]
fn a_step_outside_the_plan_is_reported() {
    let mut m = patrol();
    m.activity = Activity::Plan;
    m.step.index = 3;
    let found = check(&m, 0);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].message.contains("step index"),
        "{}",
        found[0].message
    );

    let mut m = patrol();
    m.has_plan = false;
    assert_eq!(check(&m, 0).len(), 1);
}

#[test]
fn a_mission_shows_its_fields() {
    let m = Mission::new(MissionConfig::default(), Motive::reach([1, 2, 0])).unwrap();
    assert_eq!(
        field_names(&m),
        ["motive", "activity", "has_plan", "events"]
    );
    let k = Knowledge::new(4, Evict::Oldest).unwrap();
    let mut m = patrol();
    m.tick(Tick(0), [0, 0, 0], &k, 0);
    assert_eq!(
        field_names(&m),
        [
            "motive",
            "activity",
            "has_plan",
            "steps",
            "repeat",
            "step",
            "step_begun_at",
            "events"
        ]
    );
}
