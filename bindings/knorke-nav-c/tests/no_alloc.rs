//! `sx_nav_find_path` and `sx_decider_decide` allocate nothing once a handle has done one
//! call of the same size (header: "Memory"). Own test binary: it installs the counting
//! allocator.
// The test calls the `unsafe extern "C"` functions (ADR 0005).
#![allow(unsafe_code)]

mod support;

use std::ptr::{null, null_mut};

use knorke_contract_tests::counting_alloc::{Counting, thread_allocations};
use knorke_nav::*;
use support::Grid;

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn steady_state_calls_do_not_allocate() {
    let mut grid = Grid::new(40, 30, 2);
    for y in 0..29 {
        grid.block(20, y, 0);
    }
    grid.stair(SxPoint::new(5, 5, 0), SxPoint::new(6, 5, 1));
    let map = grid.map(true);
    let rules = SxRules {
        grid: GRID_SQUARE,
        flags: 0,
        cost_straight: 10,
        cost_diagonal: 14,
        node_capacity: 4096,
        smooth_max_extra: 0,
    };
    let start = SxPoint::new(0, 0, 0);
    let goals = [
        SxPoint::new(39, 0, 0),
        SxPoint::new(30, 20, 1),
        SxPoint::new(25, 3, ANY_LEVEL),
    ];
    let mut points = [SxPoint::default(); 128];
    let mut result = SxResult::default();
    // SAFETY: valid rules, map, goals and room for 128 points.
    unsafe {
        let nav = sx_nav_new(&rules);
        let mut search = |goal: &SxPoint, output| {
            sx_nav_find_path(
                nav,
                &map,
                start,
                goal,
                1,
                0,
                output,
                points.as_mut_ptr(),
                128,
                &mut result,
            )
        };
        // Warm-up: the core's goal list and the smoothing buffers grow once.
        for output in [OUT_CELLS, OUT_TURNS, OUT_SMOOTH] {
            assert!(search(&goals[0], output) > 0);
        }
        let before = thread_allocations();
        for goal in &goals {
            for output in [OUT_CELLS, OUT_TURNS, OUT_SMOOTH] {
                assert!(search(goal, output) > 0);
            }
        }
        assert_eq!(thread_allocations() - before, 0, "find_path allocated");
        sx_nav_free(nav);

        let d = sx_decider_new();
        for input in 0..2 {
            sx_decider_add_option(d, ONE);
            let c = SxConsideration {
                input,
                curve: 0,
                min: 0,
                max: 100,
            };
            sx_decider_add_consideration(d, input, &c);
        }
        let candidates = [
            SxCandidate {
                option: 0,
                target: 0,
            },
            SxCandidate {
                option: 1,
                target: 0,
            },
        ];
        let mut choice = SxChoice::default();
        let mut decide = |a: i32| {
            let inputs = [a, 50, a, 50];
            sx_decider_decide(
                d,
                candidates.as_ptr(),
                2,
                inputs.as_ptr(),
                2,
                0,
                0,
                0,
                null_mut(),
                &mut choice,
            )
        };
        // A group, the action before and the CHANGED records take part too.
        let grouped = SxConsideration {
            input: 0,
            curve: 0,
            min: 0,
            max: 100,
        };
        sx_decider_add_weighted(d, 0, &grouped, ONE, 0x100);
        sx_decider_add_weighted(d, 0, &grouped, ONE, 0x100);
        sx_decider_set_current(d, &candidates[1], 0);
        let mut seen = 0u32;
        sx_decider_set_trace(d, Some(count_decide), (&raw mut seen).cast());
        sx_decider_set_trace_changes(d, 1);
        decide(10);
        let before = thread_allocations();
        let mut out = SxDecision::default();
        for a in [20, 60, 90] {
            assert_eq!(decide(a), 1);
            sx_decider_last(d, &mut out);
        }
        assert_eq!(thread_allocations() - before, 0, "decide allocated");
        assert!(seen > 0);
        let places = [0, 0, 0, 4, 2, 1];
        let mut m = [0; 3];
        assert_eq!(sx_middle(places.as_ptr(), 2, m.as_mut_ptr()), 1);
        assert!(sx_leash(m[0], m[1], 9, 9, 8, 0) > 100);
        assert_eq!(thread_allocations() - before, 0, "leash allocated");
        sx_decider_free(d);
    }
}

/// The memory blocks allocate only in `sx_*_new` (header: "Memory"): learning, expiring,
/// posting, delivering, routing, timers, value structs and geometry allocate nothing,
/// with and without a trace.
#[test]
fn memory_calls_do_not_allocate() {
    unsafe extern "C" fn count_k(context: *mut std::ffi::c_void, _: *const SxKnowledgeTrace) {
        // SAFETY: the test passes a `u32` that outlives the calls.
        unsafe { *context.cast::<u32>() += 1 };
    }
    let mut traced = 0u32;
    let mut thresholds = [0; 8];
    thresholds[..2].copy_from_slice(&[10, 30]);
    let cfg = SxAlertConfig {
        max: 100,
        decay_per_tick: 1,
        hold: 5,
        hysteresis: 0,
        count: 2,
        thresholds,
        decay_every: 4,
    };
    let mut c = [SxNearby::default(); 16];
    for (i, n) in c.iter_mut().enumerate() {
        *n = SxNearby {
            id: i as u32,
            x: (i as i32 * 37) % 200,
            y: (i as i32 * 91) % 300,
        };
    }
    // SAFETY: valid handles, structs and buffers throughout.
    unsafe {
        let k = sx_knowledge_new(8, EVICT_OLDEST);
        let o = sx_outbox_new(4);
        let t = sx_timers_new(4);
        sx_knowledge_set_trace(k, Some(count_k), (&raw mut traced).cast());
        let mut removed = [SxFact::default(); 4];
        let mut msgs = [SxMessage::default(); 4];
        let mut ids = [0u32; 16];
        let mut point = [0i32; 3];
        let mut progress = SxProgress::default();
        let mut interval = SxInterval::default();
        let mut alert = SxAlertness::default();
        let before = thread_allocations();
        for now in 0..2000u32 {
            let fact = SxFact {
                subject: now % 11,
                seen_at: now,
                strength: now % 3,
                ..SxFact::default()
            };
            sx_knowledge_learn(k, now, &fact, null_mut());
            sx_knowledge_merge(k, now, &fact, null_mut());
            sx_knowledge_expire(k, now, 30, removed.as_mut_ptr(), 4);
            sx_knowledge_remove_subject(k, (now + 5) % 11);
            let msg = SxMessage {
                subject: now % 5,
                seen_at: now,
                ..SxMessage::default()
            };
            sx_outbox_post(o, now, &msg, 6, 2);
            sx_outbox_due(o, now, msgs.as_mut_ptr(), 4);
            for (rule, arg) in [(ROUTE_NEAREST, 3), (ROUTE_IN_RANGE, 9), (ROUTE_CLOSER, 9)] {
                sx_route(
                    rule,
                    arg,
                    50,
                    50,
                    c.as_ptr(),
                    16,
                    METRIC_EUCLID,
                    16,
                    ids.as_mut_ptr(),
                );
            }
            sx_timers_set(t, now % 7, now, 10);
            sx_timers_active(t, 3, now);
            sx_progress_update(&mut progress, (now % 50) as i32, now, 5);
            sx_interval_due(&mut interval, now, 9);
            sx_interval_mark(&mut interval, now);
            if now % 40 == 0 {
                sx_alertness_stimulus(&mut alert, 25, now, &cfg);
            }
            sx_alertness_update(&mut alert, now, &cfg, null_mut());
            sx_points_around(now, now % 4, 100, 100, 0, null(), point.as_mut_ptr());
            sx_sweep_heading(0, now, 20, null(), 0);
        }
        assert_eq!(thread_allocations() - before, 0, "memory calls allocated");
        assert!(traced > 0);
        sx_knowledge_free(k);
        sx_outbox_free(o);
        sx_timers_free(t);
    }
}

/// Counts decision trace records into the `u32` behind `context`.
unsafe extern "C" fn count_decide(context: *mut std::ffi::c_void, _: *const SxDecideTrace) {
    // SAFETY: the test passes a `u32` that outlives the calls.
    unsafe { *context.cast::<u32>() += 1 };
}
