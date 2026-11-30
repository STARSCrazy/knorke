//! [`DSTAR`] holds while the walker moves and the map changes, budgeted or not, and fires on
//! broken states; inspection lists the expected fields.

use super::*;
use crate::grid::{DenseGrid, GridGraph, Moves, Preset};
use crate::test_support::{Rng, assert_clean, assert_fires, names, random_grid};

type Planner = DStarLite<Cell, GridRules>;

fn check(d: &Planner, v: &mut Violations<'_>) {
    check_dstar(d, v);
}

/// A copy through the snapshot (a planner has no `Clone`).
fn copy(d: &Planner) -> Planner {
    let mut bytes = Vec::new();
    Writer::new(&mut bytes).put(d);
    Reader::new(&bytes).get().unwrap()
}

#[test]
fn dstar_invariant_holds_while_the_map_changes() {
    let mut rng = Rng(42);
    let mut d = Planner::new();
    assert_clean(&d, DSTAR, check);
    let mut changed = Vec::new();
    let mut path = Vec::new();
    for scenario in 0..30 {
        let rules = GridRules {
            moves: if scenario % 3 == 0 {
                Moves::Four
            } else {
                Moves::Eight
            },
            ..GridRules::preset(Preset::Octile)
        };
        let mut g = GridGraph::new(random_grid(&mut rng), rules, None);
        let mut start = rng.cell();
        let goal = rng.cell();
        g.map.set(start.x, start.y, 0);
        d.set_max_nodes(if scenario % 5 == 0 { 60 } else { usize::MAX });
        d.begin(start, goal, rules);
        assert_clean(&d, DSTAR, check);
        for _ in 0..15 {
            while d.compute(&mut g, 7) == DStarStatus::Running {
                assert_clean(&d, DSTAR, check);
            }
            assert_clean(&d, DSTAR, check);
            if d.path(&mut g, &mut path) && path.len() > 1 {
                start = path[1];
                d.move_start(start);
                assert_clean(&d, DSTAR, check);
            }
            let (x, y) = (rng.below(24) as i32, rng.below(24) as i32);
            if (x, y) == (start.x, start.y) {
                continue;
            }
            let open = g.map.open(x, y);
            g.map.set(x, y, if open { DenseGrid::BLOCKED } else { 0 });
            changed.clear();
            for dy in -1..=1 {
                for dx in -1..=1 {
                    changed.push(Cell::new(x + dx, y + dy, 0));
                }
            }
            d.nodes_changed(&mut g, changed.iter().copied());
            assert_clean(&d, DSTAR, check);
        }
    }
}

/// A finished plan across an open 10 x 10 map.
fn finished() -> Planner {
    let rules = GridRules::preset(Preset::Octile);
    let mut g = GridGraph::new(DenseGrid::new(10, 10), rules, None);
    let mut d = Planner::new();
    d.begin(Cell::new(0, 0, 0), Cell::new(9, 6, 0), rules);
    assert_eq!(d.compute(&mut g, usize::MAX), DStarStatus::Found);
    assert_clean(&d, DSTAR, check);
    d
}

#[test]
fn dstar_invariant_fires_on_broken_states() {
    let d = finished();

    let mut b = copy(&d);
    let i = b.records.iter().position(|r| r.g == r.rhs).unwrap();
    b.records[i].rhs = b.records[i].g.wrapping_add(1);
    assert_fires(&b, DSTAR, check, "not queued");

    let mut b = copy(&d);
    b.records[0].rhs = 5;
    assert_fires(&b, DSTAR, check, "first record");

    let mut b = copy(&d);
    b.status = DStarStatus::Idle;
    assert_fires(&b, DSTAR, check, "idle");

    let mut b = copy(&d);
    b.status = DStarStatus::Unreachable;
    assert_fires(&b, DSTAR, check, "start's cost");

    let mut b = copy(&d);
    b.heuristic = None;
    assert_fires(&b, DSTAR, check, "only in part");

    let mut b = copy(&d);
    b.records.swap(1, 2);
    assert_fires(&b, DSTAR, check, "index");
}

#[test]
fn inspect_lists_the_counters() {
    assert_eq!(
        names(&finished()),
        [
            "status",
            "known",
            "expanded",
            "open",
            "computes",
            "km",
            "cost",
            "max_nodes",
            "node_limit_hit",
        ]
    );
}
