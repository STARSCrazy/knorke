//! `sx_nav_find_path` and `sx_decider_decide` allocate nothing once a handle has done one
//! call of the same size (header: "Memory"). Own test binary: it installs the counting
//! allocator.
// The test calls the `unsafe extern "C"` functions (ADR 0005).
#![allow(unsafe_code)]

mod support;

use std::ptr::null_mut;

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
        decide(10);
        let before = thread_allocations();
        for a in [20, 60, 90] {
            assert_eq!(decide(a), 1);
        }
        assert_eq!(thread_allocations() - before, 0, "decide allocated");
        sx_decider_free(d);
    }
}
