//! Invariants and inspection of the memory blocks (ADR 0010, ADR 0007).

use super::*;
use crate::invariants::{
    ALERTNESS_INVALID, AREAS_INVALID, GOAL_GUESS_CHANCES, KNOWLEDGE_INVALID, MESSAGES_INVALID,
    TIMERS_INVALID,
};
use crate::test_util::{field_names, run_check, run_check_at};
use knorke_types::Tick;

fn config() -> AlertConfig {
    let mut thresholds = [0; 8];
    thresholds[..3].copy_from_slice(&[10, 50, 90]);
    AlertConfig {
        max: 100,
        decay_per_tick: 2,
        hold: 5,
        hysteresis: 5,
        count: 3,
        thresholds,
    }
}

fn fact(subject: u32, kind: u32, seen_at: u64) -> Fact {
    Fact {
        subject,
        kind,
        seen_at: Tick(seen_at),
        ..Fact::default()
    }
}

fn check_alert(a: &Alertness, now: Tick) -> Vec<knorke_types::Diagnostic> {
    let cfg = config();
    run_check_at(a, now, ALERTNESS_INVALID, move |a, now, v| {
        check_alertness(a, &cfg, now, v)
    })
}

#[test]
fn alertness_stays_within_its_bounds() {
    let cfg = config();
    let mut a = Alertness::default();
    for now in (0..40).map(Tick) {
        a.stimulus(if now.0 % 3 == 0 { 70 } else { 0 }, now, &cfg);
        a.update(now, &cfg);
        assert!(check_alert(&a, now).is_empty());
    }
    assert_eq!(a.value(), 100, "capped at the maximum");
    // Checked before its last update: stamped in the future.
    assert_eq!(check_alert(&a, Tick(38)).len(), 1);

    a.value = 101;
    a.level = 4;
    assert_eq!(check_alert(&a, Tick(39)).len(), 2);
}

#[test]
fn timers_keep_capacity_unique_ids_and_the_clock() {
    let mut t = Timers::new(2).unwrap();
    for (id, now) in [(1, 0), (2, 1), (1, 2), (3, 3), (4, 4)] {
        t.set(id, Tick(now), 10);
    }
    assert_eq!(t.len(), 2);
    assert!(run_check_at(&t, Tick(4), TIMERS_INVALID, check_timers).is_empty());
    assert_eq!(
        run_check_at(&t, Tick(3), TIMERS_INVALID, check_timers).len(),
        1,
        "started after now"
    );

    let first = t.items[0];
    t.items.push(first);
    let found = run_check_at(&t, Tick(4), TIMERS_INVALID, check_timers);
    assert_eq!(found.len(), 2, "over capacity and an id twice: {found:?}");
}

#[test]
fn knowledge_keeps_capacity_and_unique_facts() {
    let mut k = Knowledge::new(3, Evict::Oldest).unwrap();
    for (i, s) in [1, 2, 1, 3, 4, 2].into_iter().enumerate() {
        let now = Tick(i as u64);
        k.learn(now, fact(s, 0, now.0));
        k.merge(now, fact(s, 1, now.0));
    }
    assert!(run_check(&k, KNOWLEDGE_INVALID, check_knowledge).is_empty());

    // Restore checks only the capacity: a snapshot with a fact twice comes through, and
    // the invariant reports it.
    let mut twice = Knowledge::new(3, Evict::Oldest).unwrap();
    twice.items.extend([fact(5, 1, 0), fact(5, 1, 3)]);
    let mut restored = Knowledge::new(3, Evict::Oldest).unwrap();
    crate::test_util::load_into(&mut restored, &crate::test_util::save(&twice)).unwrap();
    let found = run_check(&restored, KNOWLEDGE_INVALID, check_knowledge);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("subject 5 kind 1"));

    restored.capacity = 1;
    assert_eq!(
        run_check(&restored, KNOWLEDGE_INVALID, check_knowledge).len(),
        2
    );
}

#[test]
fn areas_keep_their_capacity_and_the_clock() {
    let mut a = Areas::new(2).unwrap();
    for i in 0..5 {
        a.add(
            Tick(i),
            Area {
                kind: 1,
                pos: [i as i32 * 10, 0, 0],
                radius: 2,
                lifetime: 100,
                ..Area::default()
            },
        );
    }
    assert!(run_check_at(&a, Tick(4), AREAS_INVALID, check_areas).is_empty());
    assert_eq!(
        run_check_at(&a, Tick(3), AREAS_INVALID, check_areas).len(),
        1
    );
    a.capacity = 1;
    assert_eq!(
        run_check_at(&a, Tick(4), AREAS_INVALID, check_areas).len(),
        1
    );
}

#[test]
fn messages_keep_their_capacity_and_the_clock() {
    let mut o = Outbox::new(2).unwrap();
    let mut i = Inbox::new(2).unwrap();
    for now in (0..5).map(Tick) {
        let _ = o.post(now, Message::default(), 3, 0);
        // Arrivals lie ahead by design.
        let _ = i.push(Message::default(), now.after(10));
    }
    assert!(run_check_at(&o, Tick(4), MESSAGES_INVALID, check_outbox).is_empty());
    assert!(run_check(&i, MESSAGES_INVALID, check_inbox).is_empty());
    assert_eq!(
        run_check_at(&o, Tick(0), MESSAGES_INVALID, check_outbox).len(),
        1,
        "posted after now"
    );
    o.capacity = 1;
    i.capacity = 1;
    assert_eq!(
        run_check_at(&o, Tick(4), MESSAGES_INVALID, check_outbox).len(),
        1
    );
    assert_eq!(run_check(&i, MESSAGES_INVALID, check_inbox).len(), 1);
}

#[test]
fn goal_guess_chances_add_up() {
    let mut g = GoalGuess::new(GoalGuessConfig::default(), 3);
    g.set_prior(&[1, 0, 3]);
    for step in 0..20 {
        let moved = [-1, 1, (step % 3) - 1];
        let options = [-1, 0, 1, -1, 0, 1, -1, 0, 1];
        g.observe(&moved, &options, 3).unwrap();
        assert!(run_check(&g, GOAL_GUESS_CHANCES, check_goal_guess).is_empty());
    }
    assert!(
        run_check(
            &GoalGuess::new(GoalGuessConfig::default(), 0),
            GOAL_GUESS_CHANCES,
            check_goal_guess
        )
        .is_empty()
    );

    // The goal the prior rules out gets a chance.
    g.chance[0] -= 1;
    g.chance[1] += 1;
    assert_eq!(run_check(&g, GOAL_GUESS_CHANCES, check_goal_guess).len(), 1);
}

#[test]
fn memory_blocks_show_their_fields() {
    let cfg = config();
    let mut a = Alertness::default();
    a.stimulus(20, Tick(1), &cfg);
    assert_eq!(field_names(&a), ["value", "level", "last", "last_stimulus"]);

    let mut t = Timers::new(2).unwrap();
    t.set(1, Tick(0), 5);
    assert_eq!(field_names(&t), ["len", "capacity", "timers"]);

    let mut k = Knowledge::new(2, Evict::Weakest).unwrap();
    k.learn(Tick(0), fact(1, 0, 0));
    assert_eq!(field_names(&k), ["len", "capacity", "evict", "facts"]);
    assert_eq!(
        field_names(&fact(1, 0, 0)),
        [
            "subject", "kind", "pos", "seen_at", "strength", "data", "source"
        ]
    );

    let mut areas = Areas::new(2).unwrap();
    areas.add(Tick(0), Area::default());
    assert_eq!(field_names(&areas), ["len", "capacity", "areas"]);
    let sourced = Area {
        has_source: 1,
        ..Area::default()
    };
    assert_eq!(
        field_names(&sourced),
        [
            "kind", "pos", "radius", "strength", "since", "lifetime", "data", "blocking", "source"
        ]
    );

    let mut o = Outbox::new(2).unwrap();
    assert_eq!(field_names(&o), ["pending", "capacity", "messages"]);
    o.post(Tick(3), Message::default(), 1, 0).unwrap();
    assert_eq!(
        field_names(&o),
        ["pending", "capacity", "last_post", "messages"]
    );
    let i = Inbox::new(2).unwrap();
    assert_eq!(field_names(&i), ["len", "capacity", "messages"]);

    let g = GoalGuess::new(GoalGuessConfig::default(), 2);
    assert_eq!(field_names(&g), ["goals", "best", "best_chance", "chances"]);
}
