//! [`SEARCH_TREE`] holds on every state budgeted searches produce and fires on broken ones;
//! inspection lists the expected fields.

use super::*;
use crate::grid::{Cell, CellGoal, DenseGrid, GridGraph, GridRules, Preset};
use crate::test_support::{Rng, assert_clean, assert_fires, names, random_grid};

fn check(s: &Search<Cell>, v: &mut Violations<'_>) {
    check_search(s, v);
}

/// A copy through the snapshot (a search has no `Clone`).
pub(crate) fn copy(s: &Search<Cell>) -> Search<Cell> {
    let mut bytes = Vec::new();
    Writer::new(&mut bytes).put(s);
    Reader::new(&bytes).get().unwrap()
}

#[test]
fn search_tree_holds_during_budgeted_searches() {
    let mut rng = Rng(7);
    let rules = GridRules::preset(Preset::Octile);
    let mut s = Search::new();
    assert_clean(&s, SEARCH_TREE, check);
    for round in 0..40 {
        let mut g = GridGraph::new(random_grid(&mut rng), rules, None);
        let target = rng.cell();
        let goal = CellGoal::new(target.x, target.y, None, rules);
        let limits = Limits {
            max_nodes: if round % 4 == 0 { 50 } else { usize::MAX },
            max_cost: if round % 3 == 0 { 120 } else { Cost::MAX },
        };
        s.begin(rng.cell(), &goal, limits);
        assert_clean(&s, SEARCH_TREE, check);
        while s.advance(&mut g, &goal, 5, &mut NoopSink) == SearchStatus::Running {
            assert_clean(&s, SEARCH_TREE, check);
        }
        assert_clean(&s, SEARCH_TREE, check);
    }
    let mut g = GridGraph::new(DenseGrid::new(10, 10), rules, None);
    s.begin_many(
        [Cell::new(0, 0, 0), Cell::new(9, 9, 0), Cell::new(0, 0, 0)],
        &NoGoal,
        Limits::default(),
    );
    s.run(&mut g, &NoGoal);
    assert_eq!(s.status(), SearchStatus::Exhausted);
    assert_clean(&s, SEARCH_TREE, check);
    s.begin_many([], &NoGoal, Limits::default());
    assert_clean(&s, SEARCH_TREE, check);
}

/// A finished search over an open 10 x 10 map from one corner.
fn finished() -> Search<Cell> {
    let mut g = GridGraph::new(
        DenseGrid::new(10, 10),
        GridRules::preset(Preset::Octile),
        None,
    );
    let mut s = Search::new();
    s.begin(Cell::new(0, 0, 0), &NoGoal, Limits::default());
    s.run(&mut g, &NoGoal);
    assert_clean(&s, SEARCH_TREE, check);
    s
}

#[test]
fn search_tree_fires_on_broken_states() {
    let s = finished();

    let mut b = copy(&s);
    let child = b.records.iter().position(|r| r.parent != NONE).unwrap();
    let parent = b.records[child].parent as usize;
    b.records[parent].cost = b.records[child].cost + 1;
    assert_fires(&b, SEARCH_TREE, check, "has parent");

    let mut b = copy(&s);
    b.expanded += 1;
    assert_fires(&b, SEARCH_TREE, check, "counter says");

    let mut b = copy(&s);
    b.records[0].cost = 3;
    assert_fires(&b, SEARCH_TREE, check, "root record 0");

    let mut b = copy(&s);
    b.status = SearchStatus::Found;
    assert_fires(&b, SEARCH_TREE, check, "goal record");

    let mut b = copy(&s);
    b.status = SearchStatus::Running;
    assert_fires(&b, SEARCH_TREE, check, "open entries");

    let mut b = copy(&s);
    b.limits.max_cost = 5;
    assert_fires(&b, SEARCH_TREE, check, "cost limit");

    // the start (the best record) gets a child as parent: a cycle, with costs that stay legal
    let mut b = copy(&s);
    assert_eq!(b.best, 0);
    b.records[0].parent = 1;
    b.records[0].cost = b.records[1].cost;
    assert_fires(&b, SEARCH_TREE, check, "cycle");

    let mut b = copy(&s);
    b.records.swap(1, 2);
    assert_fires(&b, SEARCH_TREE, check, "index");
}

#[test]
fn inspect_lists_the_counters() {
    let s = finished();
    assert_eq!(
        names(&s),
        [
            "status",
            "number",
            "known",
            "expanded",
            "open",
            "max_nodes",
            "max_cost",
            "node_limit_hit",
            "cost_overflow",
            "goal_cost",
            "best_cost",
        ]
    );
}
