//! `sx_nav_*` called as C calls it: rules, callbacks, a wall, two levels with a stair,
//! the end states of a search, `SX_OUT_TURNS`, and the same costs as the core directly.
// The test calls the `unsafe extern "C"` functions and implements C callbacks (ADR 0005).
#![allow(unsafe_code)]

mod support;

use std::ptr::{null, null_mut};

use knorke_nav::*;
use knorke_navigation::grid::{Cell, GridRules, Preset};
use knorke_navigation::nav::{Budget, Navigator, Output};
use knorke_navigation::topology::Topology;
use support::Grid;

const MAX: usize = 64;

/// Rules as Syndicate sets them: square grid, costs and capacity field by field.
fn rules() -> SxRules {
    SxRules {
        grid: GRID_SQUARE,
        flags: 0,
        cost_straight: 10,
        cost_diagonal: 14,
        node_capacity: 4096,
        smooth_max_extra: 0,
    }
}

/// One `sx_nav_find_path` on a fresh handle: the return value, the points written, the result.
fn find(
    grid: &mut Grid,
    start: SxPoint,
    goal: SxPoint,
    budget: i32,
    output: u32,
    max_points: i32,
) -> (i32, Vec<SxPoint>, SxResult) {
    let map = grid.map(true);
    let mut points = [SxPoint::default(); MAX];
    let mut result = SxResult::default();
    // SAFETY: valid rules, map, one goal, room for `max_points <= MAX` points.
    let n = unsafe {
        let nav = sx_nav_new(&rules());
        assert!(!nav.is_null());
        let n = sx_nav_find_path(
            nav,
            &map,
            start,
            &goal,
            1,
            budget,
            output,
            points.as_mut_ptr(),
            max_points,
            &mut result,
        );
        sx_nav_free(nav);
        n
    };
    (n, points[..n.max(0) as usize].to_vec(), result)
}

/// 10 x 6 cells, a wall at x = 5 from y = 0 to 4 on level 0 (gap at y = 5).
fn walled() -> Grid {
    let mut g = Grid::new(10, 6, 2);
    for y in 0..5 {
        g.block(5, y, 0);
    }
    g
}

#[test]
fn struct_sizes_match_the_header() {
    use std::mem::size_of;
    assert_eq!(size_of::<SxPoint>(), 12);
    assert_eq!(size_of::<SxRules>(), 24);
    assert_eq!(size_of::<SxResult>(), 20);
    assert_eq!(size_of::<SxMap>(), 5 * size_of::<usize>());
    assert_eq!(size_of::<SxConsideration>(), 16);
    assert_eq!(size_of::<SxCandidate>(), 8);
    assert_eq!(size_of::<SxChoice>(), 8);
    // 8 four-byte fields and `cooled` (36 up to version 17), then the version 18 fields.
    assert_eq!(size_of::<SxDecideTrace>(), 52);
    assert_eq!(std::mem::offset_of!(SxDecideTrace, cooled), 32);
    assert_eq!(std::mem::offset_of!(SxDecideTrace, change), 33);
    assert_eq!(std::mem::offset_of!(SxDecideTrace, has_previous), 34);
    assert_eq!(std::mem::offset_of!(SxDecideTrace, second), 36);
    assert_eq!(std::mem::offset_of!(SxDecideTrace, second_score), 40);
    assert_eq!(std::mem::offset_of!(SxDecideTrace, previous), 44);
    assert_eq!(size_of::<SxDecision>(), 36);
    assert_eq!(std::mem::offset_of!(SxDecision, previous), 24);
    assert_eq!(std::mem::offset_of!(SxDecision, has_previous), 32);
}

#[test]
fn version_and_default_rules_match_sagax() {
    assert_eq!(sx_api_version(), 20);
    let mut r = SxRules::default();
    // SAFETY: `r` is valid for writing; NULL is allowed and refused.
    unsafe {
        assert_eq!(sx_rules_default(GRID_SQUARE, PRESET_OCTILE, &mut r), 0);
        assert_eq!(sx_rules_default(GRID_SQUARE, 0, &mut r), ERROR_ARGUMENT);
        assert_eq!(sx_rules_default(9, PRESET_OCTILE, &mut r), ERROR_ARGUMENT);
        assert_eq!(
            sx_rules_default(GRID_SQUARE, PRESET_OCTILE, null_mut()),
            ERROR_ARGUMENT
        );
    }
    assert_eq!(
        r,
        SxRules {
            node_capacity: 32768,
            ..rules()
        }
    );
}

#[test]
fn invalid_rules_and_arguments_are_refused() {
    let mut grid = walled();
    let map = grid.map(false);
    let start = SxPoint::new(0, 0, 0);
    let mut points = [SxPoint::default(); 4];
    // SAFETY: every pointer is NULL or valid; the calls must refuse the bad ones.
    unsafe {
        assert!(sx_nav_new(null()).is_null());
        for bad in [
            SxRules {
                cost_straight: 0,
                ..rules()
            },
            SxRules {
                node_capacity: 0,
                ..rules()
            },
            SxRules { grid: 7, ..rules() },
            SxRules {
                smooth_max_extra: -1,
                ..rules()
            },
        ] {
            assert!(sx_nav_new(&bad).is_null(), "{bad:?}");
        }
        let nav = sx_nav_new(&rules());
        let call = |nav, map: *const SxMap, budget, output, points: *mut SxPoint, max| {
            sx_nav_find_path(
                nav,
                map,
                start,
                &start,
                1,
                budget,
                output,
                points,
                max,
                null_mut(),
            )
        };
        let p = points.as_mut_ptr();
        assert_eq!(call(null_mut(), &map, 0, OUT_CELLS, p, 4), ERROR_ARGUMENT);
        assert_eq!(call(nav, null(), 0, OUT_CELLS, p, 4), ERROR_ARGUMENT);
        let no_step = SxMap { step: None, ..map };
        assert_eq!(call(nav, &no_step, 0, OUT_CELLS, p, 4), ERROR_ARGUMENT);
        assert_eq!(call(nav, &map, -1, OUT_CELLS, p, 4), ERROR_ARGUMENT);
        assert_eq!(call(nav, &map, 0, 3, p, 4), ERROR_ARGUMENT);
        assert_eq!(call(nav, &map, 0, OUT_CELLS, null_mut(), 4), ERROR_ARGUMENT);
        assert_eq!(call(nav, &map, 0, OUT_CELLS, p, -1), ERROR_ARGUMENT);
        // No room is fine: nothing is written, the result still tells.
        assert_eq!(call(nav, &map, 0, OUT_CELLS, null_mut(), 0), 0);
        sx_nav_free(nav);
        sx_nav_free(null_mut());
    }
}

#[test]
fn way_around_the_wall_as_turns() {
    let mut grid = walled();
    let (start, goal) = (SxPoint::new(0, 0, 0), SxPoint::new(9, 0, 0));
    let (n, turns, r) = find(&mut grid, start, goal, 0, OUT_TURNS, MAX as i32);
    assert_eq!(r.status, FOUND);
    assert_eq!(n as usize, turns.len());
    assert_eq!((turns[0], turns[turns.len() - 1]), (start, goal));
    assert!(turns.len() >= 3, "{turns:?}");

    let (_, cells, cr) = find(&mut grid, start, goal, 0, OUT_CELLS, MAX as i32);
    assert_eq!((cr.cost, cr.cells), (r.cost, r.cells));
    assert_eq!(cells.len() as i32, r.cells);
    assert!(
        cells.iter().any(|c| (c.x, c.y) == (5, 5)),
        "through the gap"
    );
    // Every turn lies on the way, in order, and the way is straight between two turns.
    let mut at = 0;
    for pair in turns.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        assert!(dx == 0 || dy == 0 || dx.abs() == dy.abs(), "{a:?} -> {b:?}");
        at += cells[at..]
            .iter()
            .position(|&c| c == b)
            .expect("turn on the way");
    }
    assert_eq!(at, cells.len() - 1);

    // max_points counts the start: one point is the start alone, the result tells the rest.
    let (n, first, r1) = find(&mut grid, start, goal, 0, OUT_TURNS, 1);
    assert_eq!((n, first[0], r1.cells), (1, start, r.cells));
}

#[test]
fn stair_to_the_upper_level() {
    let mut grid = walled();
    grid.stair(SxPoint::new(3, 3, 0), SxPoint::new(4, 3, 1));
    let start = SxPoint::new(0, 0, 0);
    for goal in [SxPoint::new(8, 3, 1), SxPoint::new(8, 1, ANY_LEVEL)] {
        let (_, turns, r) = find(&mut grid, start, goal, 0, OUT_TURNS, MAX as i32);
        assert_eq!(r.status, FOUND, "{goal:?}");
        let last = turns[turns.len() - 1];
        assert_eq!((last.x, last.y), (goal.x, goal.y));
        // Level 1 has no wall: the way climbs the stair, and the level change is a turn.
        assert_eq!(last.level, 1);
        assert!(turns.contains(&SxPoint::new(3, 3, 0)), "{turns:?}");
        assert!(turns.contains(&SxPoint::new(4, 3, 1)), "{turns:?}");
    }
}

#[test]
fn partial_unreachable_and_budget() {
    // A full wall: the way ends at the closest cell before it.
    let mut grid = walled();
    grid.block(5, 5, 0);
    let (start, goal) = (SxPoint::new(0, 0, 0), SxPoint::new(9, 0, 0));
    let (n, way, r) = find(&mut grid, start, goal, 0, OUT_CELLS, MAX as i32);
    assert_eq!(r.status, PARTIAL);
    assert_eq!((way[0], way[n as usize - 1].x), (start, 4));

    // A walled-in start: only the start is written.
    let mut grid = Grid::new(10, 6, 1);
    for (x, y) in [(1, 0), (0, 1), (1, 1)] {
        grid.block(x, y, 0);
    }
    let (n, way, r) = find(&mut grid, start, goal, 0, OUT_TURNS, MAX as i32);
    assert_eq!((r.status, n, way[0]), (UNREACHABLE, 1, start));

    // Budget in cells: used up, the best way so far is written from the start.
    let mut grid = walled();
    let (n, way, r) = find(&mut grid, start, goal, 3, OUT_TURNS, MAX as i32);
    assert_eq!(r.status, RUNNING);
    assert!(n >= 1 && way[0] == start && r.expanded <= 3, "{r:?}");
}

#[test]
fn same_way_and_cost_as_the_core() {
    let mut grid = walled();
    grid.stair(SxPoint::new(3, 3, 0), SxPoint::new(4, 3, 1));
    for x in 1..9 {
        grid.set_extra(x, 2, 0, 7);
        grid.set_extra(x, 4, 1, 25);
    }
    let start = SxPoint::new(0, 0, 0);
    let mut nav = Navigator::new(Topology::Square(GridRules::preset(Preset::Octile)), 4096);
    for goal in [
        SxPoint::new(9, 0, 0),
        SxPoint::new(8, 5, 1),
        SxPoint::new(2, 5, ANY_LEVEL),
    ] {
        let goals = [Cell::new(goal.x, goal.y, goal.level)];
        let report = nav.find_path(&mut grid, Cell::new(0, 0, 0), &goals, Budget::UNLIMITED);
        for (output, core_output) in [(OUT_CELLS, Output::Cells), (OUT_TURNS, Output::Turns)] {
            let (_, way, r) = find(&mut grid, start, goal, 0, output, MAX as i32);
            assert_eq!(r.status, FOUND, "{goal:?}");
            assert_eq!(r.cost as u32, report.cost, "{goal:?}");
            assert_eq!(r.cells as usize, report.cells);
            let core: Vec<SxPoint> = nav
                .output(&mut grid, core_output)
                .iter()
                .map(|c| SxPoint::new(c.x, c.y, c.level))
                .collect();
            assert_eq!(way, core, "{goal:?}");
        }
    }
}

#[test]
fn components_say_unreachable_without_a_search() {
    // A full wall on level 0, a stair from the left part up to level 1.
    let mut grid = walled();
    grid.block(5, 5, 0);
    let (left, right) = (SxPoint::new(0, 0, 0), SxPoint::new(9, 0, 0));
    // SAFETY: valid sizes, rules and map; the handle is freed once; NULL is refused.
    unsafe {
        let c = sx_components_new(10, 6, 2);
        assert!(!c.is_null());
        let map = grid.map(true);
        assert_eq!(sx_components_build(c, &rules(), &map), 0);
        assert_eq!(sx_components_may_reach(c, left, right), 0);
        assert_eq!(
            find(&mut grid, left, right, 0, OUT_CELLS, MAX as i32)
                .2
                .status,
            PARTIAL
        );
        assert_eq!(sx_components_may_reach(c, left, SxPoint::new(4, 5, 0)), 1);
        assert_eq!(sx_components_may_reach(c, left, SxPoint::new(10, 0, 0)), 0);
        assert_eq!(sx_components_part(c, left), 0);
        assert_eq!(
            sx_components_part(c, SxPoint::new(0, 0, 2)),
            i64::from(ERROR_ARGUMENT)
        );
        // A stair joins both sides over level 1.
        grid.stair(SxPoint::new(3, 3, 0), SxPoint::new(4, 3, 1));
        grid.stair(SxPoint::new(7, 3, 1), SxPoint::new(8, 3, 0));
        let map = grid.map(true);
        assert_eq!(sx_components_build(c, &rules(), &map), 0);
        assert_eq!(sx_components_may_reach(c, left, right), 1);
        assert_eq!(
            sx_components_may_reach(c, left, SxPoint::new(9, 5, ANY_LEVEL)),
            1
        );
        assert_eq!(
            find(&mut grid, left, right, 0, OUT_CELLS, MAX as i32)
                .2
                .status,
            FOUND
        );
        assert_eq!(sx_components_build(c, null(), &map), ERROR_ARGUMENT);
        assert_eq!(
            sx_components_build(null_mut(), &rules(), &map),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_components_may_reach(null_mut(), left, right),
            ERROR_ARGUMENT
        );
        sx_components_free(c);
        assert!(sx_components_new(0, 6, 1).is_null());
        assert!(sx_components_new(65536, 65536, 2).is_null());
    }
}
