// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/tests/officer.rs.
//! Reference numbers of the officer recipe in `examples/officer.rs`.

// The example is shared with this test; its `pub` items are its public face as an example.
#[allow(dead_code, unreachable_pub)]
#[path = "../examples/officer.rs"]
mod officer;

#[test]
fn officer_recipe_reference_numbers() {
    use officer::Event::*;
    use officer::*;
    let ev = run_scene(2100);
    let state = |t, officer, from, to| State {
        t,
        officer,
        from,
        to,
    };
    let want = vec![
        // t=1: officer 0 witnesses the crime: reports at once (reported was
        // 0) and starts the chase.
        RadioSent { t: 1, officer: 0 },
        state(1, 0, IDLE, CHASE),
        // Sight ticks of officer 0: (t+0)%4==0 -> 4, 8, ..., 40 seen. From
        // 44 on each sight tick adds 4: 44,48,...,76 are 9 misses = 36 >= 34
        // -> lost at 76 (8 misses = 32 is not enough). No stall: the
        // officer gains 8 per tick (> 0x80 in 85 ticks) or is closer than
        // 0x100.
        state(76, 0, CHASE, WALK),
        // Search centre = last seen place [4320, 4000] (actor at t=40).
        // Officer at t=76: x = 3000 + 16*75 = 4200, y = 4000. Step 0 of
        // agent 0 (heading 0) = [4320, 4256]; after one step (77) it is
        // 256 <= 0x180 away -> Look 51 (after a chase) -> 77+51 = 128.
        state(77, 0, WALK, LOOK),
        // t=103 = 1 + 102: call delivered. Officer 0 is busy; free are
        // 1, 2, 3. Distance (dx/16)^2+(dy/16)^2 to the call [4008, 4000]:
        // 1: 125^2, 2: 62^2, 3: 125^2 -> 2, then the tie 1 before 3.
        Helpers {
            t: 103,
            ids: [2, 1, 3],
        },
        state(103, 2, IDLE, WALK),
        state(103, 1, IDLE, WALK),
        state(103, 3, IDLE, WALK),
        state(128, 0, LOOK, WALK),
        // Step 1: [4320, 5280]; from y 4016 to 4896 (within 0x180) is
        // 880/16 = 55 ticks -> 128+55 = 183; look 51 -> 234.
        state(183, 0, WALK, LOOK),
        state(234, 0, LOOK, WALK),
        // Step 2: heading 0x20, sin = cos = 181, 9*256*181/256 = 1629 ->
        // [5949, 5629]; x from 4320 to 5565 needs ceil(1245/16) = 78 ->
        // 312; look 51 -> 363.
        state(312, 0, WALK, LOOK),
        state(363, 0, LOOK, WALK),
        // Step 3: heading -0x20 -> [4320-2172, 4000+2172] = [2148, 6172];
        // x from 5568 to 2532 needs ceil(3036/16) = 190 -> 553 (walk 190 <=
        // 340, search 425 <= 1020); look 51 -> 604, last step -> Idle.
        state(553, 0, WALK, LOOK),
        state(604, 0, LOOK, WALK),
        state(604, 0, WALK, IDLE),
        // Last refresh of the table at t=40 (helpers learning by radio do
        // not refresh it): forgotten at 40 + 2040 = 2080.
        Forgotten { t: 2080, id: ACTOR },
    ];
    let mine: Vec<_> = ev
        .iter()
        .copied()
        .filter(|e| !matches!(e, State { officer: 1..=3, t, .. } if *t != 103))
        .collect();
    assert_eq!(mine, want);
    // Only one call: the report timer (255) is due again at 256, but the
    // actor is out of sight by then.
    assert_eq!(
        ev.iter().filter(|e| matches!(e, RadioSent { .. })).count(),
        1
    );
    // Helper 2 (first picked): heading 2*0x62 = 0xc4, sin = -255, cos = 25,
    // so step 0 is [4320-255, 4000+25] = [4065, 4025] around the sender's
    // last seen place. From [4008, 3000] it needs dy <= 0x180: (1025-384)/16
    // -> 41 walking ticks, the first one in its own turn at 103 -> Look at
    // 143. It was sent, so it looks 170 -> Walk at 313.
    let helper2: Vec<_> = ev
        .iter()
        .copied()
        .filter(|e| matches!(e, State { officer: 2, .. }))
        .take(3)
        .collect();
    assert_eq!(
        helper2,
        vec![
            state(103, 2, IDLE, WALK),
            state(143, 2, WALK, LOOK),
            state(313, 2, LOOK, WALK),
        ]
    );
}

/// v2 has no "unseen" counter: "lost" is the age of the own fact, checked
/// only on sight ticks. v1 added `SIGHT_EVERY` to a counter on every missed
/// sight tick and cleared it on a sighting. Both give the same lost tick
/// whenever the target was seen on at least one sight tick (as in the scene:
/// the chase starts on the crime tick and the first sight tick sees it).
#[test]
fn lost_by_age_on_sight_ticks_equals_counter() {
    use knorke_ai::memory::{Evict, Fact, Knowledge};
    use knorke_types::Tick;
    const EVERY: u32 = 4;
    for limit in [1, 4, 5, 33, 34, 35, 36] {
        for me in 0..EVERY {
            for begin in 1..=8u32 {
                // First sight tick after the start: the target is seen there.
                let first = (begin + 1..).find(|t| (t + me) % EVERY == 0).unwrap();
                for visible_until in first..first + 3 * EVERY {
                    // v1: the counter.
                    let mut unseen = 0;
                    let mut by_counter = None;
                    // v2: the age of the own fact.
                    let mut known = Knowledge::new(1, Evict::Oldest).unwrap();
                    let fact = |t: u32| Fact {
                        subject: 7,
                        seen_at: Tick(u64::from(t)),
                        ..Fact::default()
                    };
                    known.learn(Tick(u64::from(begin)), fact(begin));
                    let mut by_age = None;
                    for t in begin + 1..begin + 200 {
                        if (t + me) % EVERY == 0 {
                            if t <= visible_until {
                                unseen = 0;
                                known.learn(Tick(u64::from(t)), fact(t));
                            } else {
                                unseen += EVERY;
                            }
                            let age = Tick(u64::from(t)).age(known.get(7, 0).unwrap().seen_at);
                            if by_age.is_none() && age >= u64::from(limit) {
                                by_age = Some(t);
                            }
                        }
                        if by_counter.is_none() && unseen >= limit {
                            by_counter = Some(t);
                        }
                    }
                    assert_eq!(
                        by_age, by_counter,
                        "limit {limit}, officer {me}, begin {begin}, visible until {visible_until}"
                    );
                }
            }
        }
    }
}

/// The second scene: the actor shows himself again at 100..=120, 200..=220,
/// 300..=320 and 450..=470 (sight ticks of officer 0 are multiples of 4).
#[test]
fn officer_gives_up_after_three_losses_in_a_row() {
    use officer::Event::*;
    use officer::*;
    let ev = run_lost_scene(600);
    let state = |t, from, to| State {
        t,
        officer: 0,
        from,
        to,
    };
    let mine: Vec<_> = ev
        .iter()
        .copied()
        .filter(|e| matches!(e, State { officer: 0, .. } | GaveUp { .. }))
        .take(10)
        .collect();
    assert_eq!(
        mine,
        vec![
            state(1, IDLE, CHASE),
            // Loss 1 at 76 (as in the first scene), searching.
            state(76, CHASE, WALK),
            state(77, WALK, LOOK),
            // Seen again on the sight tick 100: chased again; last seen at 120,
            // 156 - 120 = 36 >= 34: loss 2, 80 after the first (< 255).
            state(100, LOOK, CHASE),
            state(156, CHASE, WALK),
            state(157, WALK, LOOK),
            // Loss 3 at 256 (seen 200..=220): he gives up and ignores the actor
            // for 170 ticks, until 426.
            state(200, LOOK, CHASE),
            state(256, CHASE, WALK),
            GaveUp { t: 256, officer: 0 },
            state(257, WALK, LOOK),
        ]
    );
    // 300..=320: ignored, no chase. 452: the ignore is over and the streak was
    // reset, so he chases and reports again (the report timer, marked at 1, is
    // due); the next loss at 504 is loss 1 of a new streak.
    let chases: Vec<u64> = ev
        .iter()
        .filter_map(|e| match e {
            State {
                t,
                officer: 0,
                to: CHASE,
                ..
            } => Some(*t),
            _ => None,
        })
        .collect();
    assert_eq!(chases, vec![1, 100, 200, 452]);
    assert!(ev.contains(&RadioSent { t: 452, officer: 0 }));
    assert!(ev.contains(&state(504, CHASE, WALK)));
    assert_eq!(ev.iter().filter(|e| matches!(e, GaveUp { .. })).count(), 1);
}

/// A held target is kept 5 s against equal or lesser threats; the same target
/// is refreshed and keeps its greater threat.
#[test]
fn officer_keeps_his_target() {
    use knorke_ai::memory::{Evict, Fact, Knowledge};
    use knorke_types::Tick;
    use officer::*;
    let f = |subject, t, strength| Fact {
        subject,
        kind: 1,
        seen_at: Tick(t),
        strength,
        ..Fact::default()
    };
    let mut known = Knowledge::new(1, Evict::Oldest).unwrap();
    let held = |k: &Knowledge| k.iter().next().map(|f| (f.subject, f.strength));
    assert!(learn_target(&mut known, Tick(100), f(5, 100, THREAT_SHOT)));
    assert!(!learn_target(&mut known, Tick(101), f(6, 101, THREAT_SHOT)));
    assert!(learn_target(&mut known, Tick(102), f(5, 102, THREAT_HIT)));
    assert_eq!(held(&known), Some((5, THREAT_HIT)));
    // The same one again with a lesser threat keeps the greater.
    assert!(learn_target(&mut known, Tick(103), f(5, 103, THREAT_SHOT)));
    assert_eq!(held(&known), Some((5, THREAT_HIT)));
    assert!(!learn_target(
        &mut known,
        Tick(103 + 84),
        f(6, 187, THREAT_HIT)
    ));
    assert!(learn_target(
        &mut known,
        Tick(104),
        f(6, 104, THREAT_POLICE)
    ));
    assert_eq!(held(&known), Some((6, THREAT_POLICE)));
    assert!(learn_target(
        &mut known,
        Tick(104 + SUSPECT_HOLD as u64),
        f(7, 189, THREAT_SHOT)
    ));
    assert_eq!(held(&known), Some((7, THREAT_SHOT)));
}

/// Guards closer than 0xc00 and less than 0x200 up or down hear an alarm
/// (`police_guard_hears_alarm` of Syndicate's `tests/view_test.c` as values).
#[test]
fn guards_near_and_on_the_level_hear_an_alarm() {
    use officer::*;
    let r = GUARD_ALARM_RANGE;
    let h = GUARD_ALARM_HEIGHT;
    let at = [10_000, 10_000, 0x400];
    let guards = [
        (1, [at[0] + r - 1, at[1], at[2]]),
        (2, [at[0], at[1] + r, at[2]]),
        (3, [at[0] + 0x600, at[1] + 0x600, at[2]]),
        (4, [at[0] + 0x100, at[1], at[2] + h]),
        (5, [at[0] + 0x100, at[1], at[2] - (h - 1)]),
    ];
    let mut out = Vec::new();
    alarmed_guards(at, &guards, &mut out);
    assert_eq!(out, vec![1, 3, 5]);
}
