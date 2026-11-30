// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-nav/src/search.rs.
//! The search core shared by A* and Dijkstra.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::hash::Hash;

use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{
    DiagnosticCode, Reader, SnapshotError, SnapshotValue, Writer, by_fields, by_tag,
};

use crate::open_list;
use crate::table::NodeTable;

/// Cost of moving through a graph. Non-negative by type.
pub type Cost = u32;

/// How a search sees a map.
///
/// The game implements this over its own data; the search only asks for the
/// neighbours of one node at a time.
pub trait Graph {
    /// A node, e.g. a grid cell. Small and cheap to copy.
    type Node: Copy + Eq + Hash;

    /// Appends every node reachable in one move from `node`, with the cost of
    /// that move. `out` is empty when called; the search reuses its memory.
    fn neighbors(&mut self, node: Self::Node, out: &mut Vec<(Self::Node, Cost)>);
}

/// Where a search wants to go, and how far away that is.
pub trait Goal<N> {
    /// `true` for a node the search may end at.
    fn is_goal(&self, node: N) -> bool;

    /// A guess of the cost still needed from `node` to a goal.
    ///
    /// The search finds a cheapest path when the guess never exceeds the real
    /// cost and never drops by more than the cost of a move ("consistent").
    /// The built-in grid estimates have this property; for your own estimate
    /// that is your responsibility. Return 0 everywhere for Dijkstra.
    ///
    /// When the search cannot reach a goal, it reports the node with the
    /// smallest estimate as the best partial result.
    fn estimate(&self, node: N) -> Cost;
}

/// A goal that is never reached: the search settles every node it can reach
/// (within [`Limits::max_cost`]). Use it to ask "where can I get to?".
#[derive(Clone, Copy, Debug, Default)]
pub struct NoGoal;

impl<N> Goal<N> for NoGoal {
    #[inline]
    fn is_goal(&self, _node: N) -> bool {
        false
    }

    #[inline]
    fn estimate(&self, _node: N) -> Cost {
        0
    }
}

/// A graph with every move turned round: the neighbours of `node` are the
/// nodes that reach `node` in one move, each with the cost of that forward
/// move. A search (or a flow field) from a goal over the reversed graph
/// therefore finds the real cost of walking *to* the goal from every node,
/// also where moves cost differently in the two directions (one-way walls,
/// the cost of the cell entered, leave costs).
///
/// The graph only knows moves forward, so `candidates(node, out)` names the
/// nodes that might reach `node` (for a grid: its neighbours, on every level
/// a move could come from); each is asked for its moves and kept if one ends
/// at `node` (the cheapest, if several do). A candidate missing from the
/// list is a move the reversed graph does not see.
///
/// Only nodes a walker can be on count as predecessors: a candidate is kept
/// only if some node moves into it ([`enterable`](Self::enterable), asked
/// among its own candidates). So cells off the map or blocked, which many
/// maps let a walker *leave* but never enter, do not spread the search; a
/// walker that starts on such a cell takes its first move forward itself
/// (see [`FlowField::cost_from`](crate::flow::FlowField::cost_from)).
///
/// ```
/// use knorke_navigation::grid::{Cell, DenseGrid, GridGraph, GridRules, Preset};
/// use knorke_navigation::{Graph, Reversed};
///
/// let mut map = DenseGrid::new(3, 1);
/// map.set(1, 0, 90); // a swamp: entering it costs 90 extra
/// let graph = GridGraph::new(&mut map, GridRules::preset(Preset::Octile), None);
/// let mut back = Reversed::new(graph, |c: Cell, out: &mut Vec<Cell>| {
///     out.extend([Cell::new(c.x - 1, c.y, 0), Cell::new(c.x + 1, c.y, 0)]);
/// });
/// let mut moves = Vec::new();
/// back.neighbors(Cell::new(1, 0, 0), &mut moves);
/// // both neighbours walk into the swamp: 10 + 90 (the cells off the map,
/// // x -1 and 3, are no predecessors)
/// assert_eq!(moves, [(Cell::new(0, 0, 0), 100), (Cell::new(2, 0, 0), 100)]);
/// ```
pub struct Reversed<G: Graph, F> {
    /// The forward graph.
    pub graph: G,
    candidates: F,
    buffers: ReverseBuffers<G::Node>,
}

/// The working memory of a [`Reversed`] graph, to keep between uses
/// ([`Reversed::with_buffers`], [`Reversed::into_parts`]).
pub struct ReverseBuffers<N> {
    near: Vec<N>,
    probe: Vec<N>,
    moves: Vec<(N, Cost)>,
    own: Vec<(N, Cost)>,
}

impl<N> ReverseBuffers<N> {
    /// Buffers with room for `candidates` candidates of a node and `moves`
    /// moves of a node.
    pub fn with_capacity(candidates: usize, moves: usize) -> Self {
        Self {
            near: Vec::with_capacity(candidates),
            probe: Vec::with_capacity(candidates),
            moves: Vec::with_capacity(moves),
            own: Vec::with_capacity(moves),
        }
    }
}

impl<N> Default for ReverseBuffers<N> {
    fn default() -> Self {
        Self::with_capacity(0, 0)
    }
}

impl<G: Graph, F: FnMut(G::Node, &mut Vec<G::Node>)> Reversed<G, F> {
    /// `graph` turned round, with `candidates` naming the possible
    /// predecessors of a node.
    pub fn new(graph: G, candidates: F) -> Self {
        Self::with_buffers(graph, candidates, ReverseBuffers::default())
    }

    /// As [`new`](Self::new), reusing `buffers`, so nothing is allocated
    /// once they are large enough.
    pub fn with_buffers(graph: G, candidates: F, buffers: ReverseBuffers<G::Node>) -> Self {
        Self {
            graph,
            candidates,
            buffers,
        }
    }

    /// The forward graph and the buffers, given back.
    pub fn into_parts(self) -> (G, ReverseBuffers<G::Node>) {
        (self.graph, self.buffers)
    }

    /// `true` if some candidate of `node` moves into it.
    pub fn enterable(&mut self, node: G::Node) -> bool {
        self.enterable_except(node, None)
    }

    fn enterable_except(&mut self, node: G::Node, known: Option<G::Node>) -> bool {
        let b = &mut self.buffers;
        b.probe.clear();
        (self.candidates)(node, &mut b.probe);
        for i in 0..b.probe.len() {
            let q = b.probe[i];
            if Some(q) == known {
                continue;
            }
            b.moves.clear();
            self.graph.neighbors(q, &mut b.moves);
            if b.moves.iter().any(|&(to, _)| to == node) {
                return true;
            }
        }
        false
    }
}

impl<G: Graph, F: FnMut(G::Node, &mut Vec<G::Node>)> Graph for Reversed<G, F> {
    type Node = G::Node;

    fn neighbors(&mut self, node: G::Node, out: &mut Vec<(G::Node, Cost)>) {
        // `node`'s own moves: a candidate it moves into is enterable.
        self.buffers.own.clear();
        self.graph.neighbors(node, &mut self.buffers.own);
        self.buffers.near.clear();
        (self.candidates)(node, &mut self.buffers.near);
        for i in 0..self.buffers.near.len() {
            let p = self.buffers.near[i];
            self.buffers.moves.clear();
            self.graph.neighbors(p, &mut self.buffers.moves);
            let cheapest = self
                .buffers
                .moves
                .iter()
                .filter(|&&(to, _)| to == node)
                .map(|&(_, c)| c)
                .min();
            let Some(c) = cheapest else {
                continue;
            };
            // `node` itself was just checked: it is no way into `p` here.
            let entered = self.buffers.own.iter().any(|&(to, _)| to == p)
                || self.enterable_except(p, Some(node));
            if entered {
                out.push((p, c));
            }
        }
    }
}

/// Bounds of one search, fixed when it begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Nodes the search may get to know at most (memory bound). New nodes
    /// beyond it are ignored and [`Search::node_limit_hit`] is set.
    pub max_nodes: usize,
    /// Paths costing more than this are not followed.
    pub max_cost: Cost,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_nodes: usize::MAX,
            max_cost: Cost::MAX,
        }
    }
}

/// Where a search stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchStatus {
    /// Not begun yet.
    Idle,
    /// Can go on: call [`Search::advance`] again.
    Running,
    /// A goal was reached; the path to it is a cheapest one.
    Found,
    /// Every reachable node was expanded and none is a goal.
    Exhausted,
}

/// What a search reports to a diagnostic sink, in this order: `Started`, then
/// for each expanded node `Expanded` followed by its `Improved` neighbours,
/// `Paused` when an advance ends early, and `Finished` once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchTrace<N> {
    /// The search begins at `start`.
    Started {
        /// Number of the search within its [`Search`] (counts up from 1).
        search: u32,
        /// Start node.
        start: N,
        /// Estimate of the start.
        estimate: Cost,
    },
    /// `node` was taken from the open list; its cost is final.
    Expanded {
        /// Number of the search.
        search: u32,
        /// The node.
        node: N,
        /// Its cost from the start.
        cost: Cost,
        /// Its estimate to the goal.
        estimate: Cost,
    },
    /// `node` was reached more cheaply than before (`first` when it was new).
    Improved {
        /// Number of the search.
        search: u32,
        /// The node.
        node: N,
        /// The node it is reached from.
        parent: N,
        /// Its new cost from the start.
        cost: Cost,
        /// `true` when the node was seen for the first time.
        first: bool,
    },
    /// An advance used up its budget.
    Paused {
        /// Number of the search.
        search: u32,
        /// Nodes expanded so far.
        expanded: usize,
    },
    /// The search ended.
    Finished {
        /// Number of the search.
        search: u32,
        /// [`SearchStatus::Found`] or [`SearchStatus::Exhausted`].
        status: SearchStatus,
        /// Nodes expanded in total.
        expanded: usize,
    },
}

const NONE: u32 = u32::MAX;

#[derive(Clone, Copy)]
struct Record<N> {
    node: N,
    cost: Cost,
    estimate: Cost,
    parent: u32,
    closed: bool,
}

/// An entry of the open list, 16 bytes. Ordered so that the max-heap pops the
/// smallest total first; among equal totals the one nearer the goal (on open
/// ground many ways cost the same, and this avoids trying them all), then the
/// node seen first. The order is fully defined, so a search is reproducible.
/// Totals beyond `u32::MAX` count as equal (they only arise near overflow).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Open {
    /// total (saturated to 32 bits) in the high half, estimate in the low half
    key: u64,
    index: u32,
}

impl Ord for Open {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (other.key, other.index).cmp(&(self.key, self.index))
    }
}

impl PartialOrd for Open {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A search that keeps its state between calls.
///
/// Keep one `Search` and reuse it: after the first searches it needs no new
/// memory. The map must not change between [`begin`](Search::begin) and the
/// end of the search; begin again after a change.
pub struct Search<N> {
    index: NodeTable<N>,
    records: Vec<Record<N>>,
    open: BinaryHeap<Open>,
    scratch: Vec<(N, Cost)>,
    limits: Limits,
    status: SearchStatus,
    best: u32,
    goal: u32,
    expanded: usize,
    search_number: u32,
    started: bool,
    node_limit_hit: bool,
    cost_overflow: bool,
}

impl<N: Copy + Eq + Hash> Default for Search<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<N: Copy + Eq + Hash> Search<N> {
    /// An empty search.
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// An empty search with memory for `nodes` nodes reserved up front.
    pub fn with_capacity(nodes: usize) -> Self {
        Self {
            index: NodeTable::with_capacity(nodes),
            records: Vec::with_capacity(nodes),
            open: BinaryHeap::with_capacity(nodes),
            scratch: Vec::with_capacity(16),
            limits: Limits::default(),
            status: SearchStatus::Idle,
            best: NONE,
            goal: NONE,
            expanded: 0,
            search_number: 0,
            started: false,
            node_limit_hit: false,
            cost_overflow: false,
        }
    }

    /// Starts a new search from `start` and forgets the previous one.
    pub fn begin<G: Goal<N>>(&mut self, start: N, goal: &G, limits: Limits) {
        self.begin_many(std::iter::once(start), goal, limits);
    }

    /// Starts a new search from several nodes at once, all at cost 0 (e.g.
    /// every cell next to a target, or every goal of a flow field).
    /// Repeated nodes count once. Without any start the search is
    /// [`SearchStatus::Exhausted`] at once.
    pub fn begin_many<G: Goal<N>>(
        &mut self,
        starts: impl IntoIterator<Item = N>,
        goal: &G,
        limits: Limits,
    ) {
        self.index.clear();
        self.records.clear();
        self.open.clear();
        self.limits = limits;
        self.status = SearchStatus::Running;
        self.goal = NONE;
        self.expanded = 0;
        self.search_number = self.search_number.wrapping_add(1);
        self.started = false;
        self.node_limit_hit = false;
        self.cost_overflow = false;

        self.best = NONE;
        for start in starts {
            if self.index.get(&start).is_some() {
                continue;
            }
            let index = self.records.len() as u32;
            let estimate = goal.estimate(start);
            self.index.insert_new(start, index);
            self.records.push(Record {
                node: start,
                cost: 0,
                estimate,
                parent: NONE,
                closed: false,
            });
            if self.best == NONE || estimate < self.records[self.best as usize].estimate {
                self.best = index;
            }
            self.push_open(index, 0, estimate);
        }
        if self.records.is_empty() {
            self.status = SearchStatus::Exhausted;
        }
    }

    /// Expands at most `max_expansions` more nodes. Returns
    /// [`SearchStatus::Running`] if the search can go on.
    ///
    /// The result does not depend on how the work is split: many small
    /// advances end exactly like one big one.
    pub fn advance<G, Go, S>(
        &mut self,
        graph: &mut G,
        goal: &Go,
        max_expansions: usize,
        sink: &mut S,
    ) -> SearchStatus
    where
        G: Graph<Node = N>,
        Go: Goal<N>,
        S: Sink<SearchTrace<N>> + ?Sized,
    {
        if self.status != SearchStatus::Running {
            return self.status;
        }
        let search = self.search_number;
        if !self.started {
            self.started = true;
            if let (true, Some(&start)) = (sink.enabled(), self.records.first()) {
                sink.emit(SearchTrace::Started {
                    search,
                    start: start.node,
                    estimate: start.estimate,
                });
            }
        }

        let mut left = max_expansions;
        let mut neighbors = std::mem::take(&mut self.scratch);
        while left > 0 {
            let Some(top) = self.open.pop() else {
                break;
            };
            let current = top.index;
            let record = &mut self.records[current as usize];
            if record.closed {
                continue; // an older, worse entry of a node already expanded
            }
            record.closed = true;
            let Record {
                node,
                cost,
                estimate,
                ..
            } = *record;
            self.expanded += 1;
            left -= 1;
            if sink.enabled() {
                sink.emit(SearchTrace::Expanded {
                    search,
                    node,
                    cost,
                    estimate,
                });
            }

            let best = self.records[self.best as usize];
            if estimate < best.estimate || (estimate == best.estimate && cost < best.cost) {
                self.best = current;
            }
            if goal.is_goal(node) {
                self.goal = current;
                self.best = current;
                self.status = SearchStatus::Found;
                break;
            }

            neighbors.clear();
            graph.neighbors(node, &mut neighbors);
            for &(next, step) in &neighbors {
                let Some(next_cost) = cost.checked_add(step) else {
                    self.cost_overflow = true;
                    continue;
                };
                if next_cost > self.limits.max_cost {
                    continue;
                }
                let (index, first) = match self.index.get(&next) {
                    Some(index) => (index, false),
                    None => {
                        if self.records.len() >= self.limits.max_nodes
                            || self.records.len() >= NONE as usize
                        {
                            self.node_limit_hit = true;
                            continue;
                        }
                        let index = self.records.len() as u32;
                        self.index.insert_new(next, index);
                        self.records.push(Record {
                            node: next,
                            cost: Cost::MAX,
                            estimate: goal.estimate(next),
                            parent: NONE,
                            closed: false,
                        });
                        (index, true)
                    }
                };
                let record = &mut self.records[index as usize];
                if record.closed || (!first && next_cost >= record.cost) {
                    continue;
                }
                record.cost = next_cost;
                record.parent = current;
                let next_estimate = record.estimate;
                if sink.enabled() {
                    sink.emit(SearchTrace::Improved {
                        search,
                        node: next,
                        parent: node,
                        cost: next_cost,
                        first,
                    });
                }
                self.push_open(index, next_cost, next_estimate);
            }
        }
        self.scratch = neighbors;

        if self.status == SearchStatus::Running && self.open.is_empty() {
            self.status = SearchStatus::Exhausted;
        }
        if sink.enabled() {
            match self.status {
                SearchStatus::Running => sink.emit(SearchTrace::Paused {
                    search,
                    expanded: self.expanded,
                }),
                status => sink.emit(SearchTrace::Finished {
                    search,
                    status,
                    expanded: self.expanded,
                }),
            }
        }
        self.status
    }

    /// Runs the search to its end without diagnostics.
    pub fn run<G: Graph<Node = N>, Go: Goal<N>>(
        &mut self,
        graph: &mut G,
        goal: &Go,
    ) -> SearchStatus {
        self.advance(graph, goal, usize::MAX, &mut NoopSink)
    }

    #[inline]
    fn push_open(&mut self, index: u32, cost: Cost, estimate: Cost) {
        let total = cost.saturating_add(estimate);
        self.open.push(Open {
            key: u64::from(total) << 32 | u64::from(estimate),
            index,
        });
    }

    /// The number the current search reports in its [`SearchTrace`]
    /// records: each `begin*` counts up by one, from 1.
    pub fn number(&self) -> u32 {
        self.search_number
    }

    /// Gives the current search another number, for an owner that runs
    /// several searches and numbers them together (a
    /// [`Navigator`](crate::nav::Navigator)). Call it right after `begin*`;
    /// the next `begin*` counts on from `number`.
    pub fn set_number(&mut self, number: u32) {
        self.search_number = number;
    }

    /// Where the search stands.
    pub fn status(&self) -> SearchStatus {
        self.status
    }

    /// Nodes expanded so far.
    pub fn expanded(&self) -> usize {
        self.expanded
    }

    /// Nodes the search got to know (expanded or waiting).
    pub fn known(&self) -> usize {
        self.records.len()
    }

    /// `true` if new nodes were ignored because of [`Limits::max_nodes`].
    pub fn node_limit_hit(&self) -> bool {
        self.node_limit_hit
    }

    /// `true` if a path was not followed because its cost would overflow.
    pub fn cost_overflow(&self) -> bool {
        self.cost_overflow
    }

    /// The reached goal and its cost, once [`SearchStatus::Found`].
    pub fn goal(&self) -> Option<(N, Cost)> {
        self.record(self.goal).map(|r| (r.node, r.cost))
    }

    /// The best node so far: the goal if found, else the expanded node with
    /// the smallest estimate (among equals the cheapest), and its cost.
    pub fn best(&self) -> Option<(N, Cost)> {
        self.record(self.best).map(|r| (r.node, r.cost))
    }

    /// The final cost of an expanded node.
    pub fn settled_cost(&self, node: N) -> Option<Cost> {
        let index = self.index.get(&node)?;
        let record = self.records[index as usize];
        record.closed.then_some(record.cost)
    }

    /// Every expanded node with its final cost, in the order they were first
    /// seen. After a search with [`NoGoal`] these are all reachable nodes.
    pub fn settled(&self) -> impl Iterator<Item = (N, Cost)> + '_ {
        self.records
            .iter()
            .filter(|r| r.closed)
            .map(|r| (r.node, r.cost))
    }

    /// Writes the path from the start to `node` (both included) into `out`.
    /// Returns `false`, leaving `out` empty, if the node is unknown.
    pub fn path_to(&self, node: N, out: &mut Vec<N>) -> bool {
        out.clear();
        let Some(index) = self.index.get(&node) else {
            return false;
        };
        self.path_from_index(index, out);
        true
    }

    /// Writes the path to [`best`](Search::best) into `out`.
    pub fn best_path(&self, out: &mut Vec<N>) -> bool {
        out.clear();
        if self.best == NONE {
            return false;
        }
        self.path_from_index(self.best, out);
        true
    }

    fn path_from_index(&self, mut index: u32, out: &mut Vec<N>) {
        while index != NONE {
            let record = &self.records[index as usize];
            out.push(record.node);
            index = record.parent;
        }
        out.reverse();
    }

    fn record(&self, index: u32) -> Option<&Record<N>> {
        if index == NONE {
            None
        } else {
            self.records.get(index as usize)
        }
    }

    /// The checks of [`check_search`]; `what` names the search in the messages.
    pub(crate) fn check_tree(&self, what: &str, v: &mut Violations<'_>) {
        let len = self.records.len();
        let mut closed = 0usize;
        for (i, rec) in self.records.iter().enumerate() {
            closed += usize::from(rec.closed);
            if self.index.get(&rec.node) != Some(i as u32) {
                v.report(
                    format!("{what}: record {i} is not found under its node in the index"),
                    None,
                );
            }
            if rec.cost > self.limits.max_cost {
                v.report(
                    format!(
                        "{what}: record {i} costs {} above the cost limit {}",
                        rec.cost, self.limits.max_cost
                    ),
                    None,
                );
            }
            if rec.parent == NONE {
                if rec.cost != 0 {
                    v.report(
                        format!("{what}: root record {i} costs {} instead of 0", rec.cost),
                        None,
                    );
                }
                continue;
            }
            match self.records.get(rec.parent as usize) {
                Some(p) if rec.parent as usize != i && p.closed && p.cost <= rec.cost => {}
                Some(p) => v.report(
                    format!(
                        "{what}: record {i} (cost {}) has parent {} (cost {}, closed {}): \
                         a parent is another, expanded record that costs no more",
                        rec.cost, rec.parent, p.cost, p.closed
                    ),
                    None,
                ),
                None => v.report(
                    format!(
                        "{what}: record {i} has parent {} past the {len} records",
                        rec.parent
                    ),
                    None,
                ),
            }
        }
        if closed != self.expanded {
            v.report(
                format!(
                    "{what}: {closed} records are expanded but the counter says {}",
                    self.expanded
                ),
                None,
            );
        }
        if let Some(o) = self.open.iter().find(|o| o.index as usize >= len) {
            v.report(
                format!(
                    "{what}: open entry points at record {} past the {len} records",
                    o.index
                ),
                None,
            );
        }
        if (self.best == NONE) != (len == 0) || (self.best != NONE && self.best as usize >= len) {
            v.report(
                format!(
                    "{what}: best record {} does not fit {len} records",
                    self.best
                ),
                None,
            );
        }
        let goal_ok = match self.status {
            SearchStatus::Found => self.record(self.goal).is_some_and(|g| g.closed),
            _ => self.goal == NONE,
        };
        if !goal_ok {
            v.report(
                format!(
                    "{what}: status {:?} does not match goal record {}",
                    self.status, self.goal
                ),
                None,
            );
        }
        let status_ok = match self.status {
            SearchStatus::Idle => len == 0 && self.open.is_empty(),
            SearchStatus::Running => !self.open.is_empty(),
            SearchStatus::Exhausted => self.open.is_empty(),
            SearchStatus::Found => true,
        };
        if !status_ok {
            v.report(
                format!(
                    "{what}: status {:?} with {len} records and {} open entries",
                    self.status,
                    self.open.len()
                ),
                None,
            );
        }
        // The way to the best record ends at a root: no cycle in the parent links.
        let mut index = self.best;
        let mut steps = 0usize;
        while let Some(rec) = self.record(index) {
            if steps > len {
                v.report(
                    format!("{what}: the parent links from the best record form a cycle"),
                    None,
                );
                break;
            }
            steps += 1;
            index = rec.parent;
        }
    }
}

/// Corruptions for the invariant tests of the modules built on a search.
#[cfg(test)]
impl<N> Search<N> {
    /// Marks the last record as not expanded (and counts one expansion less).
    pub(crate) fn reopen_last_for_test(&mut self) {
        if let Some(r) = self.records.last_mut() {
            r.closed = false;
            self.expanded -= 1;
        }
    }

    /// Overwrites the status.
    pub(crate) fn set_status_for_test(&mut self, status: SearchStatus) {
        self.status = status;
    }

    /// Counts one expansion more than happened.
    pub(crate) fn bump_expanded_for_test(&mut self) {
        self.expanded += 1;
    }
}

/// Code of the invariant [`check_search`]: the records of a [`Search`] form a valid search
/// tree.
pub const SEARCH_TREE: DiagnosticCode = DiagnosticCode::new("knorke.navigation.search_tree");

/// Invariant [`SEARCH_TREE`]: what a [`Search`] knows is a valid search tree, whatever the
/// graph. Every record is found under its node in the index and costs at most
/// [`Limits::max_cost`]; a record without parent (a start) costs 0, every other one has an
/// expanded parent that costs no more (costs are non-negative); the number of expanded
/// records equals [`Search::expanded`]; open entries and the best record point at records;
/// the parent links from the best record end at a start; and the status matches the state
/// (`Found` with an expanded goal record, `Running` with open entries, `Exhausted` and
/// `Idle` without). Register it with `Invariants::add(SEARCH_TREE, every, ...)`.
///
/// O(records), allocates only for the message of a violation.
pub fn check_search<N: Copy + Eq + Hash>(search: &Search<N>, v: &mut Violations<'_>) {
    search.check_tree("search", v);
}

/// The counters and limits of a search, without its nodes (they are the game's type).
impl<N> Inspect for Search<N> {
    fn inspect(&self, v: &mut dyn Visitor) {
        let cost = |i: u32| {
            if i == NONE {
                None
            } else {
                self.records.get(i as usize).map(|r| r.cost)
            }
        };
        v.field("status", status_name(self.status));
        v.field("number", self.search_number);
        v.field("known", self.records.len());
        v.field("expanded", self.expanded);
        v.field("open", self.open.len());
        v.field("max_nodes", self.limits.max_nodes);
        v.field("max_cost", self.limits.max_cost);
        v.field("node_limit_hit", self.node_limit_hit);
        v.field("cost_overflow", self.cost_overflow);
        v.field("goal_cost", cost(self.goal).map_or(-1, i64::from));
        v.field("best_cost", cost(self.best).map_or(-1, i64::from));
    }
}

/// The name of a status for inspection.
pub(crate) fn status_name(status: SearchStatus) -> &'static str {
    match status {
        SearchStatus::Idle => "idle",
        SearchStatus::Running => "running",
        SearchStatus::Found => "found",
        SearchStatus::Exhausted => "exhausted",
    }
}

/// The outcome of [`find_path`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathResult<N> {
    /// [`SearchStatus::Found`], [`SearchStatus::Exhausted`], or
    /// [`SearchStatus::Running`] when the expansion budget ran out.
    pub status: SearchStatus,
    /// From the start (included) to the goal, or, if not reached, to the best
    /// node found.
    pub path: Vec<N>,
    /// Cost of `path`.
    pub cost: Cost,
    /// Nodes expanded.
    pub expanded: usize,
}

impl<N> PathResult<N> {
    /// `true` if `path` ends at a goal.
    pub fn reached(&self) -> bool {
        self.status == SearchStatus::Found
    }
}

/// One-shot convenience: searches from `start` to `goal`, expanding at most
/// `max_expansions` nodes. Allocates a fresh [`Search`]; keep your own for
/// repeated searches.
pub fn find_path<G, Go>(
    graph: &mut G,
    start: G::Node,
    goal: &Go,
    limits: Limits,
    max_expansions: usize,
) -> PathResult<G::Node>
where
    G: Graph,
    Go: Goal<G::Node>,
{
    let mut search = Search::new();
    search.begin(start, goal, limits);
    let status = search.advance(graph, goal, max_expansions, &mut NoopSink);
    let mut path = Vec::new();
    search.best_path(&mut path);
    let cost = search.best().map_or(0, |(_, c)| c);
    PathResult {
        status,
        path,
        cost,
        expanded: search.expanded(),
    }
}

// --- Snapshot (ADR 0010, ADR 0012) -------------------------------------------------------

// Plain values: tags and field order are pinned by `value_bytes::value_bytes_are_pinned`.
by_tag! {
    SearchStatus, SnapshotError::Invalid("knorke.navigation: search status") => {
        0 => Idle,
        1 => Running,
        2 => Found,
        3 => Exhausted,
    };
}

by_fields! {
    [N: SnapshotValue] Record<N> { node, cost, estimate, parent, closed }
}

by_fields! {
    Open { key, index };
}

impl SnapshotValue for Limits {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.max_nodes as u64));
        w.put(&self.max_cost);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let max_nodes = usize::try_from(r.get::<u64>()?)
            .map_err(|_| SnapshotError::Invalid("knorke.navigation: node limit"))?;
        Ok(Limits {
            max_nodes,
            max_cost: r.get()?,
        })
    }
}

/// The complete state of a search, so a search stopped by its budget continues after a
/// restore exactly as it would have. The node index is rebuilt from the records; the open
/// list is written in heap order and read back unchanged, so a restored search pops the
/// same nodes and saves the same bytes.
impl<N: Copy + Eq + Hash + SnapshotValue> SnapshotValue for Search<N> {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.records);
        open_list::put(&self.open, w);
        w.put(&self.limits);
        w.put(&self.status);
        w.put(&self.best);
        w.put(&self.goal);
        w.put(&(self.expanded as u64));
        w.put(&self.search_number);
        w.put(&self.started);
        w.put(&self.node_limit_hit);
        w.put(&self.cost_overflow);
    }

    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut s = Search::new();
        s.get_into(r)?;
        Ok(s)
    }

    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        const BAD: SnapshotError = SnapshotError::Invalid("knorke.navigation: search index");
        r.get_into_vec(&mut self.records)?;
        open_list::get_into(&mut self.open, r)?;
        self.limits = r.get()?;
        self.status = r.get()?;
        self.best = r.get()?;
        self.goal = r.get()?;
        self.expanded = usize::try_from(r.get::<u64>()?).map_err(|_| BAD)?;
        self.search_number = r.get()?;
        self.started = r.get()?;
        self.node_limit_hit = r.get()?;
        self.cost_overflow = r.get()?;
        let len = self.records.len();
        let ok = |i: u32| i == NONE || (i as usize) < len;
        let valid = len < NONE as usize
            && ok(self.best)
            && ok(self.goal)
            && self.records.iter().all(|rec| ok(rec.parent))
            && self.open.iter().all(|o| (o.index as usize) < len);
        if !valid {
            self.records.clear();
            self.open.clear();
            self.index.clear();
            return Err(BAD);
        }
        if !self.index.refill(self.records.iter().map(|rec| rec.node)) {
            self.records.clear();
            self.open.clear();
            self.index.clear();
            return Err(SnapshotError::Invalid(
                "knorke.navigation: repeated search node",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod invariants;
#[cfg(test)]
mod value_bytes;
