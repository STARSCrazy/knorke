//! `sx_decider_*` called as C calls it: two options, the hold bonus against flicker, ranks,
//! the trace callback, and the same scores as the core directly.
// The test calls the `unsafe extern "C"` functions and implements a C callback (ADR 0005).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use knorke_ai::{Candidate, Consideration, Curve, Decider, Pick};
use knorke_nav::*;
use knorke_types::Seed;

const ATTACK: SxCandidate = SxCandidate {
    option: 0,
    target: 7,
};
const FLEE: SxCandidate = SxCandidate {
    option: 1,
    target: 0,
};

/// Attack grows with input 0, flee with input 1, both linear over 0..100.
fn two_options() -> *mut SxDecider {
    // SAFETY: a fresh handle and valid considerations.
    unsafe {
        let d = sx_decider_new();
        for input in 0..2 {
            assert_eq!(sx_decider_add_option(d, ONE), input as i32);
            let c = SxConsideration {
                input,
                curve: 0,
                min: 0,
                max: 100,
            };
            assert_eq!(sx_decider_add_consideration(d, input, &c), 0);
        }
        d
    }
}

/// One best-pick decision between attack and flee: (return, chosen index, scores).
fn decide(d: *mut SxDecider, attack: i32, flee: i32) -> (i32, i32, [u32; 2]) {
    let candidates = [ATTACK, FLEE];
    // Both candidates read the same row layout: [attack input, flee input].
    let inputs = [attack, flee, attack, flee];
    let mut scores = [0u32; 2];
    let mut choice = SxChoice::default();
    // SAFETY: 2 candidates, 2 * 2 inputs, room for 2 scores and one choice.
    let r = unsafe {
        sx_decider_decide(
            d,
            candidates.as_ptr(),
            2,
            inputs.as_ptr(),
            2,
            0,
            0,
            0,
            scores.as_mut_ptr(),
            &mut choice,
        )
    };
    (r, choice.candidate, scores)
}

unsafe extern "C" fn collect(ctx: *mut c_void, record: *const SxDecideTrace) {
    // SAFETY: `ctx` is the live Vec given to `sx_decider_set_trace`; `record` lives through
    // the call.
    unsafe { (*ctx.cast::<Vec<SxDecideTrace>>()).push(*record) };
}

#[test]
fn hold_bonus_keeps_the_current_action() {
    let d = two_options();
    assert_eq!(decide(d, 60, 50).1, 0, "attack scores higher");
    assert_eq!(decide(d, 50, 55).1, 1, "without a bonus flee wins narrowly");
    // SAFETY: live handle, valid candidate; NULL clears.
    unsafe { assert_eq!(sx_decider_set_current(d, &ATTACK, ONE / 5), 0) };
    let (r, chosen, scores) = decide(d, 50, 55);
    assert_eq!(
        (r, chosen),
        (1, 0),
        "20 % hold bonus keeps attacking: {scores:?}"
    );
    assert_eq!(decide(d, 50, 70).1, 1, "a clear lead still switches");
    // SAFETY: as above.
    unsafe { assert_eq!(sx_decider_set_current(d, null(), 0), 0) };
    assert_eq!(decide(d, 50, 55).1, 1);
    // Nothing scores: no choice.
    assert_eq!(decide(d, 0, 0), (0, -1, [0, 0]));
    // SAFETY: live handle, freed once.
    unsafe { sx_decider_free(d) };
}

#[test]
fn rank_trace_and_errors() {
    let d = two_options();
    let mut records: Vec<SxDecideTrace> = Vec::new();
    // SAFETY: live handle; `records` outlives the traced calls (trace removed below).
    unsafe {
        assert_eq!(sx_decider_set_rank(d, 1, 1), 0);
        assert_eq!(sx_decider_set_rank(d, 5, 1), ERROR_ARGUMENT);
        assert_eq!(
            sx_decider_set_trace(d, Some(collect), (&raw mut records).cast()),
            0
        );
    }
    // Flee has the higher rank: it wins with the lower score.
    let (_, chosen, scores) = decide(d, 90, 10);
    assert_eq!(chosen, 1);
    assert!(scores[0] > scores[1]);
    let kinds: Vec<u32> = records.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [
            DECIDE_TRACE_FACTOR,
            DECIDE_TRACE_SCORED,
            DECIDE_TRACE_FACTOR,
            DECIDE_TRACE_SCORED,
            DECIDE_TRACE_RANKED,
            DECIDE_TRACE_CHOSEN
        ]
    );
    assert_eq!((records[0].input, records[2].input), (90, 10));
    assert_eq!((records[4].rank, records[5].candidate), (1, 1));
    assert_eq!(records[5].score, scores[1]);

    // SAFETY: live handle, valid or NULL pointers; the bad ones are refused.
    unsafe {
        assert_eq!(sx_decider_set_trace(d, None, null_mut()), 0);
        decide(d, 1, 2);
        assert_eq!(records.len(), 6, "trace off");
        let c = SxConsideration {
            input: 0,
            curve: 0,
            min: 0,
            max: 1,
        };
        assert_eq!(sx_decider_add_consideration(d, 9, &c), ERROR_ARGUMENT);
        let bad_curve = SxConsideration { curve: 99, ..c };
        assert_eq!(
            sx_decider_add_consideration(d, 0, &bad_curve),
            ERROR_ARGUMENT
        );
        assert_eq!(sx_decider_add_consideration(d, 0, null()), ERROR_ARGUMENT);
        assert_eq!(sx_decider_add_option(null_mut(), ONE), ERROR_ARGUMENT);
        let unknown = [SxCandidate {
            option: 4,
            target: 0,
        }];
        let r = sx_decider_decide(
            d,
            unknown.as_ptr(),
            1,
            [0, 0].as_ptr(),
            2,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
        );
        assert_eq!(r, ERROR_ARGUMENT, "unknown option");
        let r = sx_decider_decide(
            d,
            [ATTACK].as_ptr(),
            1,
            null(),
            2,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
        );
        assert_eq!(r, ERROR_ARGUMENT, "inputs NULL");
        let r = sx_decider_decide(
            d,
            [FLEE].as_ptr(),
            1,
            [5].as_ptr(),
            1,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
        );
        assert_eq!(r, ERROR_ARGUMENT, "input 1 beyond a row of 1");
        let r = sx_decider_decide(
            d,
            [ATTACK].as_ptr(),
            1,
            [5].as_ptr(),
            1,
            3,
            0,
            0,
            null_mut(),
            null_mut(),
        );
        assert_eq!(r, ERROR_ARGUMENT, "unknown pick");
        sx_decider_free(d);
        sx_decider_free(null_mut());
    }
}

#[test]
fn same_scores_as_the_core() {
    let d = two_options();
    let mut core = Decider::new();
    for input in 0..2 {
        let option = core.add_option(ONE);
        assert!(core.add_consideration(option, Consideration::new(input, Curve::Linear, 0, 100)));
    }
    // SAFETY: live handle, valid candidate.
    unsafe { sx_decider_set_current(d, &FLEE, ONE / 3) };
    core.set_current(Some(Candidate::new(FLEE.option, FLEE.target)), ONE / 3);
    let candidates = [
        Candidate::new(ATTACK.option, ATTACK.target),
        Candidate::new(FLEE.option, FLEE.target),
    ];
    for (attack, flee) in [(10, 90), (33, 34), (100, 0), (57, 41)] {
        let mut expected = Vec::new();
        let choice = core
            .decide(
                &candidates,
                &[attack, flee, attack, flee],
                2,
                Pick::Best,
                Seed(0),
                &mut expected,
            )
            .unwrap();
        let (r, chosen, scores) = decide(d, attack, flee);
        assert_eq!(scores.as_slice(), expected.as_slice());
        assert_eq!(chosen, choice.map_or(-1, |c| c.candidate as i32));
        assert_eq!(r, i32::from(choice.is_some()));
    }
    // SAFETY: live handle, freed once.
    unsafe { sx_decider_free(d) };
}

/// What `sx_decider_last` reports.
fn last(d: *mut SxDecider) -> SxDecision {
    let mut out = SxDecision::default();
    // SAFETY: live handle, `out` valid for writing.
    assert_eq!(unsafe { sx_decider_last(d, &mut out) }, 0);
    out
}

#[test]
fn last_decision_tells_when_the_action_before_ends() {
    let d = two_options();
    assert_eq!(
        (last(d).change, last(d).candidate),
        (0, -1),
        "idle before any"
    );
    assert_eq!(decide(d, 60, 50).1, 0);
    let l = last(d);
    assert_eq!(
        (l.change, l.candidate, l.second, l.has_previous),
        (2, 0, 1, 0)
    );
    // The game passes what goes on now, every time; bonus 0 only informs.
    // SAFETY: live handle, valid candidate.
    unsafe { sx_decider_set_current(d, &ATTACK, 0) };
    decide(d, 60, 50);
    assert_eq!(last(d).change, 1, "kept");
    decide(d, 10, 50);
    let l = last(d);
    assert_eq!(
        (l.change, l.candidate, l.previous, l.has_previous),
        (3, 1, ATTACK, 1)
    );
    assert_eq!(
        (l.second, l.second_score),
        (0, Curve::Linear.apply(10, 0, 100))
    );
    // The same option on another target ends the action too.
    let other_target = SxCandidate {
        target: 8,
        ..ATTACK
    };
    // SAFETY: as above.
    unsafe { sx_decider_set_current(d, &other_target, 0) };
    decide(d, 60, 50);
    assert_eq!(last(d).change, 4);
    decide(d, 0, 0);
    let l = last(d);
    assert_eq!((l.change, l.candidate, l.second), (5, -1, -1), "stopped");
    // SAFETY: NULL pointers are refused; the handle is freed once.
    unsafe {
        assert_eq!(sx_decider_last(d, null_mut()), ERROR_ARGUMENT);
        assert_eq!(
            sx_decider_last(null_mut(), &mut SxDecision::default()),
            ERROR_ARGUMENT
        );
        sx_decider_free(d);
    }
}

#[test]
fn changed_records_only_when_asked_for() {
    let d = two_options();
    let mut records: Vec<SxDecideTrace> = Vec::new();
    // SAFETY: live handle; `records` outlives the traced calls.
    unsafe {
        sx_decider_set_trace(d, Some(collect), (&raw mut records).cast());
        sx_decider_set_current(d, &ATTACK, 0);
    }
    decide(d, 10, 50);
    assert!(
        records.iter().all(|r| r.kind != DECIDE_TRACE_CHANGED),
        "version 17 traces see only the old kinds"
    );
    records.clear();
    // SAFETY: as above.
    unsafe { assert_eq!(sx_decider_set_trace_changes(d, 1), 0) };
    decide(d, 10, 50);
    let r = *records.last().unwrap();
    assert_eq!(r.kind, DECIDE_TRACE_CHANGED);
    assert_eq!((r.change, r.has_previous, r.previous), (3, 1, ATTACK));
    assert_eq!((r.candidate, r.second, r.rank), (1, 0, 0));
    // The target alone changes: reported as well.
    records.clear();
    // SAFETY: as above.
    unsafe { sx_decider_set_current(d, &SxCandidate { target: 3, ..FLEE }, 0) };
    decide(d, 10, 50);
    assert_eq!(records.last().unwrap().change, 4);
    // SAFETY: as above.
    unsafe {
        assert_eq!(sx_decider_set_trace_changes(null_mut(), 1), ERROR_ARGUMENT);
        sx_decider_set_trace(d, None, null_mut());
        sx_decider_free(d);
    }
}

#[test]
fn groups_and_combine_match_the_core() {
    let half = SxConsideration {
        input: 0,
        curve: 0,
        min: 0,
        max: 100,
    };
    let other = SxConsideration { input: 1, ..half };
    let mut core = Decider::new();
    core.add_option(ONE);
    // SAFETY: a fresh handle; valid considerations; bad numbers are refused.
    let d = unsafe {
        let d = sx_decider_new();
        sx_decider_add_option(d, ONE);
        assert_eq!(sx_decider_add_weighted(d, 0, &half, ONE, 0x200 + 4), 0);
        assert_eq!(sx_decider_add_weighted(d, 0, &other, ONE, 0x200 + 4), 0);
        assert_eq!(sx_decider_add_weighted(d, 0, &half, ONE, 2), ERROR_ARGUMENT);
        assert_eq!(sx_decider_add_weighted(d, 1, &half, ONE, 0), ERROR_ARGUMENT);
        assert_eq!(
            sx_decider_add_weighted(d, 0, null(), ONE, 0),
            ERROR_ARGUMENT
        );
        assert_eq!(sx_decider_set_combine(d, ALL_OPTIONS, 5), 0);
        assert_eq!(sx_decider_set_combine(d, 0, COMBINE_FOLLOW), 0);
        assert_eq!(sx_decider_set_combine(d, 0, 3), 0);
        assert_eq!(sx_decider_set_combine(d, 0, 9), ERROR_ARGUMENT);
        assert_eq!(sx_decider_set_combine(d, 7, 3), ERROR_ARGUMENT);
        assert_eq!(
            sx_decider_set_combine(d, ALL_OPTIONS, COMBINE_FOLLOW),
            ERROR_ARGUMENT
        );
        d
    };
    for c in [half, other] {
        let c = Consideration::new(c.input, Curve::Linear, 0, 100);
        assert!(core.add_weighted(0, c, ONE, knorke_ai::Apply::Or(4)));
    }
    core.set_combine(knorke_ai::Combine::Maximum);
    assert!(core.set_option_combine(0, Some(knorke_ai::Combine::Average)));
    for (a, b) in [(50, 50), (0, 30), (100, 0), (0, 0)] {
        let candidates = [SxCandidate {
            option: 0,
            target: 0,
        }];
        let mut choice = SxChoice::default();
        // SAFETY: 1 candidate, a row of 2 inputs, one choice.
        unsafe {
            sx_decider_decide(
                d,
                candidates.as_ptr(),
                1,
                [a, b].as_ptr(),
                2,
                0,
                0,
                0,
                null_mut(),
                &mut choice,
            )
        };
        let want = core.score(Candidate::new(0, 0), &[a, b]).unwrap();
        assert_eq!(choice.score, want, "inputs {a} {b}");
    }
    // SAFETY: freed once.
    unsafe { sx_decider_free(d) };
}

#[test]
fn leash_and_middle() {
    let places = [0, 0, 0, 4, 2, 1, 2, -2, 2];
    let mut m = [9; 3];
    // SAFETY: 3 places of 3 integers, room for 3; the bad calls are refused.
    unsafe {
        assert_eq!(sx_middle(places.as_ptr(), 3, m.as_mut_ptr()), 1);
        assert_eq!(m, [2, 0, 1]);
        assert_eq!(sx_middle(null(), 0, m.as_mut_ptr()), 0);
        assert_eq!(m, [2, 0, 1], "untouched");
        assert_eq!(sx_middle(null(), 1, m.as_mut_ptr()), ERROR_ARGUMENT);
        assert_eq!(sx_middle(places.as_ptr(), 1, null_mut()), ERROR_ARGUMENT);
    }
    assert_eq!(sx_leash(0, 0, 3, 4, 10, 0), 50);
    assert_eq!(sx_leash(0, 0, 8, 1, 8, 2), 100);
    assert_eq!(sx_leash(0, 0, 8, 1, 8, 9), ERROR_ARGUMENT);
}

#[test]
fn line_of_fire_and_focus() {
    let places = [0, 900, 0, 300, -10, 0, 600, 0, 0];
    // SAFETY: 3 places of 3 integers and 3 ids; the bad calls are refused.
    unsafe {
        assert_eq!(
            sx_line_of_fire(0, 0, 1000, 0, places.as_ptr(), 3, 100, 0),
            1
        );
        assert_eq!(
            sx_line_of_fire(0, 0, 0, 1000, places.as_ptr(), 1, 100, 0),
            0
        );
        assert_eq!(
            sx_line_of_fire(0, 0, 1000, 0, places.as_ptr(), 1, 100, 0),
            -1
        );
        assert_eq!(
            sx_line_of_fire(0, 0, 1000, 0, null(), 1, 100, 0),
            ERROR_ARGUMENT
        );
        let ids = [7u32, 3, 0];
        assert_eq!(sx_focus(0, 0, ids.as_ptr(), places.as_ptr(), 3, 0, 2), 3);
        assert_eq!(sx_focus(0, 0, ids.as_ptr(), places.as_ptr(), 3, 7, 2), 7);
        assert_eq!(sx_focus(0, 0, ids.as_ptr(), places.as_ptr(), 3, 5, 2), 3);
        assert_eq!(sx_focus(0, 0, ids.as_ptr(), places.as_ptr(), 3, 0, 9), 0);
        assert_eq!(sx_focus(0, 0, null(), null(), 0, 7, 2), 0);
    }
}

#[test]
fn pace_of_a_group() {
    let places = [8, 0, 0, 5, 0, 0, 1, 0, 0];
    let mut out = [9u8; 3];
    // SAFETY: 3 places of 3 integers, room for 3; the bad calls are refused.
    unsafe {
        assert_eq!(
            sx_pace(100, 0, places.as_ptr(), 3, 5, 2, out.as_mut_ptr()),
            1
        );
        assert_eq!(out, [1, 0, 0]);
        assert_eq!(
            sx_pace(100, 0, places.as_ptr(), 3, 5, 9, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_pace(100, 0, null(), 3, 5, 2, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_pace(100, 0, places.as_ptr(), 65, 5, 2, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        assert_eq!(sx_pace(100, 0, null(), 0, 5, 2, null_mut()), 0);
    }
}
