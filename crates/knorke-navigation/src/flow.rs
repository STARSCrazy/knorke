// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-nav/src/flow.rs.
//! Flow fields: one search serves many walkers with the same goal.
//!
//! A flow field knows, for every node it reached, the cost of the cheapest
//! way to the nearest goal. A walker anywhere in the field asks for its next
//! step and needs no search of its own. That pays when many walkers head for
//! the same place (a crowd following its leader, guards converging on an
//! alarm, all enemies hunting the player).
//!
//! The field is built by searching outward *from* the goals along the
//! graph's moves. Costs to the goal are therefore exact when moves cost the
//! same in both directions (the usual case). Where they do not (one-way
//! drops, leave costs of zones), the next step still uses the real forward
//! moves, but the field's estimate of the remaining cost may be off.

use knorke_types::{DiagnosticCode, Reader, SnapshotError, SnapshotValue, Writer};
use std::hash::Hash;

use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};

use crate::search::{Cost, Graph, Limits, NoGoal, Search, SearchStatus, SearchTrace};

/// Distances to the nearest goal for every reachable node.
pub struct FlowField<N> {
    search: Search<N>,
    scratch: Vec<(N, Cost)>,
}

impl<N: Copy + Eq + Hash> Default for FlowField<N> {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl<N: Copy + Eq + Hash> FlowField<N> {
    /// An empty field with room for `nodes` nodes.
    pub fn with_capacity(nodes: usize) -> Self {
        Self {
            search: Search::with_capacity(nodes),
            scratch: Vec::with_capacity(16),
        }
    }

    /// Fills the field for `goals`, forgetting the previous one. `limits`
    /// bound memory and the largest cost kept (cells farther away are not in
    /// the field).
    pub fn build<G: Graph<Node = N>>(
        &mut self,
        graph: &mut G,
        goals: impl IntoIterator<Item = N>,
        limits: Limits,
    ) {
        self.build_traced(graph, goals, limits, &mut NoopSink);
    }

    /// As [`build`](Self::build), reporting every step to `sink` (costs are
    /// costs to the nearest goal). Each build is one search: its `search`
    /// number counts the builds of this field, from 1.
    pub fn build_traced<G: Graph<Node = N>, S: Sink<SearchTrace<N>> + ?Sized>(
        &mut self,
        graph: &mut G,
        goals: impl IntoIterator<Item = N>,
        limits: Limits,
        sink: &mut S,
    ) {
        self.search.begin_many(goals, &NoGoal, limits);
        self.search.advance(graph, &NoGoal, usize::MAX, sink);
    }

    /// Cost from `node` to the nearest goal, if the field reached it.
    pub fn cost(&self, node: N) -> Option<Cost> {
        self.search.settled_cost(node)
    }

    /// Cost from `node` to the nearest goal over `graph` (the forward
    /// moves): the field's cost if it holds `node`, else the cheapest first
    /// move into the field plus the field's cost from there. For a walker
    /// on a node no search enters (a blocked cell it stands on) in a field
    /// built over [`Reversed`](crate::Reversed) moves. `moves` is scratch.
    pub fn cost_from<G: Graph<Node = N>>(
        &self,
        graph: &mut G,
        node: N,
        moves: &mut Vec<(N, Cost)>,
    ) -> Option<Cost> {
        if let Some(c) = self.cost(node) {
            return Some(c);
        }
        moves.clear();
        graph.neighbors(node, moves);
        moves
            .iter()
            .filter_map(|&(next, c)| self.cost(next)?.checked_add(c))
            .min()
    }

    /// Number of nodes in the field.
    pub fn len(&self) -> usize {
        self.search.settled().count()
    }

    /// `true` if the field holds no node.
    pub fn is_empty(&self) -> bool {
        self.search.settled().next().is_none()
    }

    /// The best next node from `node` towards a goal: the neighbour closer to a
    /// goal with the smallest move cost plus remaining cost. `None` at a goal,
    /// outside the field or when stuck; [`step`](Self::step) tells these apart
    /// and lets a walker leave a node the field does not hold.
    pub fn next<G: Graph<Node = N>>(&mut self, graph: &mut G, node: N) -> Option<N> {
        match self.step(graph, node) {
            FlowStep::Next(n) if self.cost(node).is_some() => Some(n),
            _ => None,
        }
    }

    /// What a walker on `node` does next. A node the field does not hold (a
    /// cell blocked after the build, under a walker) still gets a
    /// [`FlowStep::Next`] to the open neighbour with the smallest move cost
    /// plus remaining cost, so a roadblock placed under a walker never traps
    /// it. [`FlowStep::NoRoute`] if no neighbour is in the field.
    pub fn step<G: Graph<Node = N>>(&mut self, graph: &mut G, node: N) -> FlowStep<N> {
        step_from(&self.search, graph, node, &mut self.scratch)
    }

    /// Follows the field from `from` to a goal and writes the nodes (both
    /// ends included) into `out`. Returns `false` if `from` is outside the
    /// field or the way got stuck.
    pub fn path<G: Graph<Node = N>>(&mut self, graph: &mut G, from: N, out: &mut Vec<N>) -> bool {
        out.clear();
        let Some(mut left) = self.cost(from) else {
            return false;
        };
        out.push(from);
        let mut node = from;
        loop {
            if left == 0 {
                return true;
            }
            let Some(next) = self.next(graph, node) else {
                return false;
            };
            out.push(next);
            node = next;
            left = self.cost(node).unwrap_or(0);
        }
    }

    /// Every node of the field with its cost to the nearest goal.
    pub fn nodes(&self) -> impl Iterator<Item = (N, Cost)> + '_ {
        self.search.settled()
    }
}

/// What a walker on a [`FlowField`] node does next, see [`FlowField::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowStep<N> {
    /// The walker stands on a goal.
    AtGoal,
    /// Move to this neighbour.
    Next(N),
    /// No neighbour leads closer to a goal: outside the field, or stuck.
    NoRoute,
}

/// The step of [`FlowField::step`] for the field in `search`. Inside the field
/// only neighbours closer to a goal count (no loops); outside it (a node the
/// field does not hold) any neighbour in the field does. `scratch` is reused
/// memory for the neighbours.
fn step_from<N: Copy + Eq + Hash, G: Graph<Node = N>>(
    search: &Search<N>,
    graph: &mut G,
    node: N,
    scratch: &mut Vec<(N, Cost)>,
) -> FlowStep<N> {
    let here = search.settled_cost(node);
    if here == Some(0) {
        return FlowStep::AtGoal;
    }
    scratch.clear();
    graph.neighbors(node, scratch);
    let mut best: Option<(u64, N)> = None;
    for &(next, step) in scratch.iter() {
        let Some(there) = search.settled_cost(next) else {
            continue;
        };
        if here.is_some_and(|h| there >= h) {
            continue; // never away from the goal: no loops
        }
        let total = u64::from(step) + u64::from(there);
        if best.is_none_or(|(b, _)| total < b) {
            best = Some((total, next));
        }
    }
    best.map_or(FlowStep::NoRoute, |(_, n)| FlowStep::Next(n))
}

/// Code of the invariant [`check_flow_field`].
pub const FLOW_FIELD: DiagnosticCode = DiagnosticCode::new("knorke.navigation.flow_field");

/// Invariant [`FLOW_FIELD`]: the search behind the field is a valid search tree (as
/// [`check_search`](crate::search::check_search): roots are the goals at cost 0, every
/// other node is reached from an expanded node that costs no more) and it is complete: the
/// field was never built (`Idle`) or its search ran out of nodes (`Exhausted`) with every
/// node it knows expanded, so [`FlowField::cost`] is final for all of them. Register it with
/// `Invariants::add(FLOW_FIELD, every, ...)`.
///
/// O(nodes), allocates only for the message of a violation.
pub fn check_flow_field<N: Copy + Eq + Hash>(field: &FlowField<N>, v: &mut Violations<'_>) {
    let s = &field.search;
    s.check_tree("flow field", v);
    if !matches!(s.status(), SearchStatus::Idle | SearchStatus::Exhausted) {
        v.report(
            format!(
                "flow field: search status {:?}, but a build runs to the end",
                s.status()
            ),
            None,
        );
    }
    let settled = s.settled().count();
    if settled != s.known() {
        v.report(
            format!(
                "flow field: {} of {} nodes are not expanded",
                s.known() - settled,
                s.known()
            ),
            None,
        );
    }
}

/// The size of the field and the search behind it (`search`).
impl<N: Copy + Eq + Hash> Inspect for FlowField<N> {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("nodes", self.len());
        v.object("search", &self.search);
    }
}

/// A filled field is the finished search behind it; the scratch buffer is not saved.
impl<N: Copy + Eq + Hash + SnapshotValue> SnapshotValue for FlowField<N> {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.search);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut f = FlowField::default();
        f.get_into(r)?;
        Ok(f)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.search.get_into(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Cell, CellGoal, DenseGrid, GridGraph, GridRules, Preset};
    use crate::search::find_path;

    #[test]
    fn every_walker_gets_a_cheapest_way() {
        let mut map = DenseGrid::new(30, 20);
        for y in 0..15 {
            map.set(15, y, DenseGrid::BLOCKED);
        }
        map.set(5, 5, 40);
        let rules = GridRules::preset(Preset::Octile);
        let mut g = GridGraph::new(map, rules, None);
        let goal = Cell::new(25, 3, 0);
        let mut field = FlowField::with_capacity(600);
        field.build(&mut g, [goal], Limits::default());

        let mut way = Vec::new();
        for start in [
            Cell::new(0, 0, 0),
            Cell::new(3, 19, 0),
            Cell::new(14, 2, 0),
            Cell::new(29, 19, 0),
        ] {
            let astar = find_path(
                &mut g,
                start,
                &CellGoal::new(25, 3, None, rules),
                Limits::default(),
                usize::MAX,
            );
            assert_eq!(
                field.cost(start),
                Some(astar.cost),
                "field cost from {start:?}"
            );
            assert!(field.path(&mut g, start, &mut way));
            assert_eq!(way.last(), Some(&goal));
            let mut sum = 0;
            for w in way.windows(2) {
                let mut nb = Vec::new();
                g.neighbors(w[0], &mut nb);
                sum += nb.iter().find(|(n, _)| *n == w[1]).expect("legal step").1;
            }
            assert_eq!(sum, astar.cost, "following the field costs the optimum");
        }
    }

    #[test]
    fn several_goals_lead_to_the_nearest() {
        let rules = GridRules::preset(Preset::Octile);
        let mut g = GridGraph::new(DenseGrid::new(20, 1), rules, None);
        let mut field = FlowField::default();
        field.build(
            &mut g,
            [Cell::new(0, 0, 0), Cell::new(19, 0, 0)],
            Limits::default(),
        );
        assert_eq!(field.cost(Cell::new(4, 0, 0)), Some(40));
        assert_eq!(field.cost(Cell::new(15, 0, 0)), Some(40));
        assert_eq!(
            field.next(&mut g, Cell::new(4, 0, 0)),
            Some(Cell::new(3, 0, 0))
        );
        assert_eq!(
            field.next(&mut g, Cell::new(15, 0, 0)),
            Some(Cell::new(16, 0, 0))
        );
        assert_eq!(field.next(&mut g, Cell::new(0, 0, 0)), None);
    }

    fn check(f: &FlowField<Cell>, v: &mut Violations<'_>) {
        check_flow_field(f, v);
    }

    #[test]
    fn flow_field_invariant_holds_after_builds_and_fires_when_incomplete() {
        use crate::test_support::{Rng, assert_clean, assert_fires, names, random_grid};

        let mut rng = Rng(11);
        let rules = GridRules::preset(Preset::Octile);
        let mut field = FlowField::default();
        assert_clean(&field, FLOW_FIELD, check);
        for round in 0..20 {
            let mut g = GridGraph::new(random_grid(&mut rng), rules, None);
            let limits = Limits {
                max_cost: if round % 2 == 0 { 100 } else { Cost::MAX },
                max_nodes: if round % 3 == 0 { 40 } else { usize::MAX },
            };
            field.build(&mut g, [rng.cell(), rng.cell()], limits);
            assert_clean(&field, FLOW_FIELD, check);
        }
        assert_eq!(names(&field), ["nodes", "search"]);

        let mut broken = FlowField {
            search: crate::search::invariants::copy(&field.search),
            scratch: Vec::new(),
        };
        broken.search.reopen_last_for_test();
        assert_fires(&broken, FLOW_FIELD, check, "not expanded");
        broken
            .search
            .set_status_for_test(crate::search::SearchStatus::Running);
        assert_fires(&broken, FLOW_FIELD, check, "runs to the end");
    }

    #[test]
    fn cells_outside_the_range_or_cut_off_are_not_in_the_field() {
        let rules = GridRules::preset(Preset::Octile);
        let mut map = DenseGrid::new(20, 3);
        for y in 0..3 {
            map.set(10, y, DenseGrid::BLOCKED);
        }
        let mut g = GridGraph::new(map, rules, None);
        let mut field = FlowField::default();
        field.build(
            &mut g,
            [Cell::new(0, 1, 0)],
            Limits {
                max_cost: 50,
                ..Limits::default()
            },
        );
        assert_eq!(field.cost(Cell::new(5, 1, 0)), Some(50));
        assert_eq!(field.cost(Cell::new(6, 1, 0)), None);
        field.build(&mut g, [Cell::new(0, 1, 0)], Limits::default());
        assert_eq!(field.cost(Cell::new(15, 1, 0)), None);
        let mut way = Vec::new();
        assert!(!field.path(&mut g, Cell::new(15, 1, 0), &mut way));
    }

    #[test]
    fn step_tells_goal_no_route_and_a_blocked_start_apart() {
        let rules = GridRules::preset(Preset::Octile);
        let mut map = DenseGrid::new(20, 3);
        for y in 0..3 {
            map.set(10, y, DenseGrid::BLOCKED);
        }
        let mut g = GridGraph::new(map, rules, None);
        let goal = Cell::new(0, 1, 0);
        let mut field = FlowField::default();
        field.build(&mut g, [goal], Limits::default());

        assert_eq!(field.step(&mut g, goal), FlowStep::AtGoal);
        assert_eq!(field.next(&mut g, goal), None);
        let FlowStep::Next(n) = field.step(&mut g, Cell::new(5, 1, 0)) else {
            panic!("a cell in the field has a next step");
        };
        assert_eq!(field.next(&mut g, Cell::new(5, 1, 0)), Some(n));
        // cut off by the wall: no route
        assert_eq!(field.step(&mut g, Cell::new(15, 1, 0)), FlowStep::NoRoute);

        // a roadblock under a walker: it steps off towards the goal
        g.map.set(5, 1, DenseGrid::BLOCKED);
        field.build(&mut g, [goal], Limits::default());
        let here = Cell::new(5, 1, 0);
        assert_eq!(field.next(&mut g, here), None, "next keeps its meaning");
        let FlowStep::Next(out) = field.step(&mut g, here) else {
            panic!("a blocked cell with open neighbours can be left");
        };
        assert!(field.cost(out).is_some_and(|c| c < 60));
        assert_ne!(out, here);
    }
}
