// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-nav/src/dstar.rs.
//! D* Lite: a path that is kept up to date while the map changes.
//!
//! A walker goes from a start to a goal; on the way doors close, cells get
//! blocked or cheaper. After a change, [`DStarLite`] repairs its earlier work
//! instead of searching again from scratch. This is the optimised D* Lite of
//! Koenig & Likhachev (2002) with the key modifier `km`.
//!
//! # How it works
//!
//! The search runs *backward*, from the goal towards the walker. Every node
//! keeps `g`, its known cost to the goal, and `rhs`, the one-step lookahead
//! `min over successors s' of c(node, s') + g(s')`. A node with `g != rhs` is
//! inconsistent and waits in the open list. [`DStarLite::compute`] works the
//! open list off until the walker's node is consistent and nothing cheaper is
//! waiting; then `g(start)` is the cheapest cost to the goal.
//!
//! # Graph requirement: symmetric neighbour relation
//!
//! The backward search needs the *predecessors* of a node (the nodes that can
//! move into it). [`Graph`] only lists successors, so D* Lite assumes:
//!
//! > if `b` is in `neighbors(a)`, then `a` is in `neighbors(b)`.
//!
//! Neighbours therefore double as predecessors. The move *costs* may differ
//! between the two directions (a [`DenseGrid`](crate::grid::DenseGrid) charges
//! the cost of the cell entered), because every `rhs` is recomputed from the
//! node's own successor list, never from a predecessor's cost.
//!
//! A [`DenseGrid`](crate::grid::DenseGrid) without zones and with walls set in
//! pairs ([`add_wall`](crate::grid::DenseGrid::add_wall)) fulfils this, with
//! one tolerated exception: a blocked cell still lists moves *out* of it,
//! while nobody can move in. That is harmless as long as the walker does not
//! stand on such a cell: nothing routes through it. (A plan *begun* on a
//! blocked cell reports [`DStarStatus::Unreachable`], whereas A* would leave
//! it; a walker whose cell gets blocked later keeps a correct plan, because
//! its node is re-evaluated at every [`compute`](DStarLite::compute).)
//! One-way edges (one-way doors, zone costs
//! that only appear on leaving) break the requirement and give wrong results.
//!
//! # Map changes
//!
//! The graph passed to the calls must always show the current map. After
//! changing it, call [`nodes_changed`](DStarLite::nodes_changed) with every
//! node whose outgoing moves changed (cost, added or removed); with the
//! symmetric relation that includes both ends of a changed move. For a grid
//! cell that gets blocked or unblocked: the cell and its 8 neighbours (the
//! diagonal between two neighbours may pass the cell's corner).
//!
//! # Estimates
//!
//! The keys need an estimate between two arbitrary nodes ([`Heuristic`]). It
//! must never exceed the real cost (admissible) and satisfy the triangle
//! inequality (consistent). Costs are added in `u64`; [`INFINITY`] stands for
//! "no path".

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::hash::Hash;

use crate::grid::{Cell, GridRules};
use crate::hex::HexLayout;
use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{
    DiagnosticCode, Reader, SnapshotError, SnapshotValue, Writer, by_fields, by_tag,
};

use crate::open_list;
use crate::search::{Cost, Graph, SearchStatus, SearchTrace};
use crate::table::NodeTable;

/// The cost of "no path" in `g`, `rhs` and the keys.
pub const INFINITY: u64 = u64::MAX;

/// An estimate of the cost between two arbitrary nodes.
///
/// It must never exceed the cheapest real cost from `from` to `to`, and
/// `estimate(a, c) <= cost(a, b) + estimate(b, c)` for every move `a -> b`
/// (consistent). Returning 0 everywhere is allowed (D* Lite then works like
/// an incremental Dijkstra).
pub trait Heuristic<N> {
    /// Estimated cost from `from` to `to`.
    fn estimate(&self, from: N, to: N) -> Cost;
}

/// Grid distance on open ground ([`GridRules::distance`]); levels are ignored,
/// which keeps the estimate a lower bound.
impl Heuristic<Cell> for GridRules {
    fn estimate(&self, from: Cell, to: Cell) -> Cost {
        self.distance(to.x.saturating_sub(from.x), to.y.saturating_sub(from.y))
    }
}

/// Hex distance times the cost of one step, for a
/// [`HexGraph`](crate::hex::HexGraph) with the same layout and step cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HexHeuristic {
    /// Row or column shift.
    pub layout: HexLayout,
    /// Cost of one step.
    pub step_cost: Cost,
}

impl Heuristic<Cell> for HexHeuristic {
    fn estimate(&self, from: Cell, to: Cell) -> Cost {
        let steps = self.layout.distance(from.x, from.y, to.x, to.y);
        Cost::try_from(steps)
            .unwrap_or(Cost::MAX)
            .saturating_mul(self.step_cost)
    }
}

/// Where a [`DStarLite`] stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DStarStatus {
    /// Not begun yet.
    Idle,
    /// The expansion budget ran out: call [`DStarLite::compute`] again.
    Running,
    /// The cheapest path from the current start to the goal is known.
    Found,
    /// The goal cannot be reached from the current start.
    Unreachable,
}

/// Priority of an open node: lexicographic `(k1, k2)`.
type Key = (u64, u64);

#[derive(Clone, Copy)]
struct Record<N> {
    node: N,
    g: u64,
    rhs: u64,
    /// The key of the node's valid open-list entry; `None` if not open.
    queued: Option<Key>,
}

/// An open-list entry; the max-heap pops the smallest key first, among equal
/// keys the node seen first. Entries whose key differs from the node's
/// `queued` are outdated and skipped (lazy deletion).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Entry {
    key: Key,
    index: u32,
}

impl Ord for Entry {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (other.key, other.index).cmp(&(self.key, self.index))
    }
}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Incremental path planning with D* Lite (see the [module docs](self)).
///
/// Keep one and reuse it: [`begin`](Self::begin) forgets the previous goal
/// but keeps the memory, so after warm-up only the node list and the open
/// list grow when a bigger area is searched.
pub struct DStarLite<N, H> {
    index: NodeTable<N>,
    records: Vec<Record<N>>,
    open: BinaryHeap<Entry>,
    /// Successors of the node whose `rhs` is recomputed.
    succ: Vec<(N, Cost)>,
    /// Predecessors of the expanded node.
    pred: Vec<(N, Cost)>,
    heuristic: Option<H>,
    start: Option<N>,
    goal: Option<N>,
    km: u64,
    computes: u64,
    status: DStarStatus,
    expanded: usize,
    max_nodes: usize,
    node_limit_hit: bool,
}

impl<N: Copy + Eq + Hash, H: Heuristic<N>> Default for DStarLite<N, H> {
    fn default() -> Self {
        Self::new()
    }
}

impl<N: Copy + Eq + Hash, H: Heuristic<N>> DStarLite<N, H> {
    /// An empty planner.
    pub fn new() -> Self {
        Self::with_capacity(0)
    }

    /// An empty planner with memory for `nodes` nodes reserved up front.
    pub fn with_capacity(nodes: usize) -> Self {
        Self {
            index: NodeTable::with_capacity(nodes),
            records: Vec::with_capacity(nodes),
            open: BinaryHeap::with_capacity(nodes),
            succ: Vec::with_capacity(16),
            pred: Vec::with_capacity(16),
            heuristic: None,
            start: None,
            goal: None,
            km: 0,
            computes: 0,
            status: DStarStatus::Idle,
            expanded: 0,
            max_nodes: usize::MAX,
            node_limit_hit: false,
        }
    }

    /// Plans anew from `start` to `goal` and forgets all earlier work.
    /// Nothing is searched yet; call [`compute`](Self::compute).
    pub fn begin(&mut self, start: N, goal: N, heuristic: H) {
        self.index.clear();
        self.records.clear();
        self.open.clear();
        self.heuristic = Some(heuristic);
        self.start = Some(start);
        self.goal = Some(goal);
        self.km = 0;
        self.status = DStarStatus::Running;
        self.expanded = 0;
        self.node_limit_hit = false;

        self.index.insert_new(goal, 0);
        self.records.push(Record {
            node: goal,
            g: INFINITY,
            rhs: 0,
            queued: None,
        });
        let key = self.key(&self.records[0]);
        self.records[0].queued = Some(key);
        self.open.push(Entry { key, index: 0 });
    }

    /// Works on the plan, expanding at most `max_expansions` nodes. Returns
    /// [`DStarStatus::Running`] if the budget ran out before the cost of the
    /// current start was settled.
    pub fn compute<G: Graph<Node = N>>(
        &mut self,
        graph: &mut G,
        max_expansions: usize,
    ) -> DStarStatus {
        self.compute_traced(graph, max_expansions, &mut NoopSink)
    }

    /// As [`compute`](Self::compute), reporting every expansion to `sink`
    /// (cost: to the goal as known now). Each call is one search: its
    /// `search` number counts the calls of this planner, from 1.
    pub fn compute_traced<G: Graph<Node = N>, S: Sink<SearchTrace<N>> + ?Sized>(
        &mut self,
        graph: &mut G,
        max_expansions: usize,
        sink: &mut S,
    ) -> DStarStatus {
        let Some(start) = self.start else {
            return DStarStatus::Idle;
        };
        self.computes += 1;
        let search = u32::try_from(self.computes).unwrap_or(u32::MAX);
        if sink.enabled() {
            sink.emit(SearchTrace::Started {
                search,
                start,
                estimate: 0,
            });
        }
        let mut succ = std::mem::take(&mut self.succ);
        let mut pred = std::mem::take(&mut self.pred);

        // Cheap safety net: the walker may stand where nobody can move in
        // (a blocked grid cell), so nothing else would refresh its rhs.
        self.update_vertex(graph, start, &mut succ);

        let mut left = max_expansions;
        let settled = loop {
            let Some(&top) = self.open.peek() else {
                break true;
            };
            let i = top.index as usize;
            let record = self.records[i];
            if record.queued != Some(top.key) {
                self.open.pop(); // outdated entry
                continue;
            }
            let (start_key, start_consistent) = match self.index.get(&start) {
                Some(s) => {
                    let s = &self.records[s as usize];
                    (self.key(s), s.g == s.rhs)
                }
                None => ((INFINITY, INFINITY), true),
            };
            if top.key >= start_key && start_consistent {
                break true;
            }
            if left == 0 {
                break false;
            }

            let new_key = self.key(&record);
            if top.key < new_key {
                // computed with an older start; re-queue with the current key
                self.open.pop();
                self.records[i].queued = Some(new_key);
                self.open.push(Entry {
                    key: new_key,
                    index: top.index,
                });
                continue;
            }

            self.open.pop();
            self.records[i].queued = None;
            left -= 1;
            self.expanded += 1;
            if sink.enabled() {
                let cost = record.g.min(record.rhs);
                sink.emit(SearchTrace::Expanded {
                    search,
                    node: record.node,
                    cost: Cost::try_from(cost).unwrap_or(Cost::MAX),
                    estimate: Cost::try_from(top.key.0.saturating_sub(cost)).unwrap_or(Cost::MAX),
                });
            }
            if record.g > record.rhs {
                self.records[i].g = record.rhs;
            } else {
                self.records[i].g = INFINITY;
                self.update_vertex(graph, record.node, &mut succ);
            }
            pred.clear();
            graph.neighbors(record.node, &mut pred);
            for &(p, _) in &pred {
                self.update_vertex(graph, p, &mut succ);
            }
        };

        self.succ = succ;
        self.pred = pred;
        self.status = if !settled {
            DStarStatus::Running
        } else if self.g(start) == INFINITY {
            DStarStatus::Unreachable
        } else {
            DStarStatus::Found
        };
        if sink.enabled() {
            sink.emit(match self.status {
                DStarStatus::Running => SearchTrace::Paused {
                    search,
                    expanded: self.expanded,
                },
                status => SearchTrace::Finished {
                    search,
                    status: if status == DStarStatus::Found {
                        SearchStatus::Found
                    } else {
                        SearchStatus::Exhausted
                    },
                    expanded: self.expanded,
                },
            });
        }
        self.status
    }

    /// The walker is now at `new_start`. Earlier work stays valid; call
    /// [`compute`](Self::compute) before asking for the cost or the path.
    pub fn move_start(&mut self, new_start: N) {
        let (Some(old), Some(h)) = (self.start, self.heuristic.as_ref()) else {
            return;
        };
        if old != new_start {
            self.km = self
                .km
                .saturating_add(u64::from(h.estimate(old, new_start)));
            self.start = Some(new_start);
            if self.status != DStarStatus::Idle {
                self.status = DStarStatus::Running;
            }
        }
    }

    /// Tells the planner that the outgoing moves of `nodes` changed; `graph`
    /// already shows the new map. List every node with a changed move (see
    /// the [module docs](self)); then call [`compute`](Self::compute).
    pub fn nodes_changed<G: Graph<Node = N>>(
        &mut self,
        graph: &mut G,
        nodes: impl IntoIterator<Item = N>,
    ) {
        if self.start.is_none() {
            return;
        }
        let mut succ = std::mem::take(&mut self.succ);
        for node in nodes {
            self.update_vertex(graph, node, &mut succ);
        }
        self.succ = succ;
        self.status = DStarStatus::Running;
    }

    /// Writes a cheapest path from the current start to the goal (both
    /// included) into `out`: from the start, repeatedly the neighbour with the
    /// smallest move cost plus `g`. Returns `false`, leaving `out` empty, if
    /// there is no known path. Valid after [`compute`](Self::compute) returned
    /// [`DStarStatus::Found`].
    pub fn path<G: Graph<Node = N>>(&mut self, graph: &mut G, out: &mut Vec<N>) -> bool {
        out.clear();
        let (Some(start), Some(goal)) = (self.start, self.goal) else {
            return false;
        };
        if self.g(start) == INFINITY {
            return false;
        }
        let mut succ = std::mem::take(&mut self.succ);
        let mut current = start;
        out.push(current);
        // a path never visits a node twice, so this bounds broken graphs
        let mut steps_left = self.records.len();
        let ok = loop {
            if current == goal {
                break true;
            }
            if steps_left == 0 {
                break false;
            }
            steps_left -= 1;
            succ.clear();
            graph.neighbors(current, &mut succ);
            let mut best = (INFINITY, current);
            for &(next, step) in &succ {
                let total = self.g(next).saturating_add(u64::from(step));
                if total < best.0 {
                    best = (total, next);
                }
            }
            if best.0 == INFINITY {
                break false;
            }
            current = best.1;
            out.push(current);
        };
        self.succ = succ;
        if !ok {
            out.clear();
        }
        ok
    }

    /// Where the planner stands.
    pub fn status(&self) -> DStarStatus {
        self.status
    }

    /// The cheapest cost from the current start to the goal, once
    /// [`compute`](Self::compute) returned [`DStarStatus::Found`]; `None` if
    /// unreachable (or nothing is known yet).
    pub fn cost(&self) -> Option<u64> {
        self.start.and_then(|s| self.cost_from(s))
    }

    /// The known cost (`g`) from `node` to the goal; `None` if infinite or
    /// unknown. Exact for the current start after a finished compute; for
    /// other nodes it may be outdated.
    pub fn cost_from(&self, node: N) -> Option<u64> {
        let g = self.g(node);
        (g != INFINITY).then_some(g)
    }

    /// Nodes expanded since [`begin`](Self::begin).
    pub fn expanded(&self) -> usize {
        self.expanded
    }

    /// Keeps at most `nodes` nodes (default: no limit). Beyond it new nodes
    /// are left out: the plan may then miss ways and report
    /// [`DStarStatus::Unreachable`]; [`node_limit_hit`](Self::node_limit_hit)
    /// tells.
    pub fn set_max_nodes(&mut self, nodes: usize) {
        self.max_nodes = nodes;
    }

    /// `true` if a node was left out because of [`set_max_nodes`](Self::set_max_nodes).
    pub fn node_limit_hit(&self) -> bool {
        self.node_limit_hit
    }

    /// Nodes the planner got to know.
    pub fn known(&self) -> usize {
        self.records.len()
    }

    /// The current start.
    pub fn start(&self) -> Option<N> {
        self.start
    }

    /// The goal.
    pub fn goal(&self) -> Option<N> {
        self.goal
    }

    #[inline]
    fn g(&self, node: N) -> u64 {
        self.index
            .get(&node)
            .map_or(INFINITY, |i| self.records[i as usize].g)
    }

    #[inline]
    fn key(&self, record: &Record<N>) -> Key {
        let m = record.g.min(record.rhs);
        if m == INFINITY {
            return (INFINITY, INFINITY);
        }
        let h = match (self.heuristic.as_ref(), self.start) {
            (Some(h), Some(start)) => u64::from(h.estimate(start, record.node)),
            _ => 0,
        };
        (m.saturating_add(h).saturating_add(self.km), m)
    }

    /// Recomputes `rhs` of `node` from its successors and (re)queues it if it
    /// is inconsistent.
    fn update_vertex<G: Graph<Node = N>>(
        &mut self,
        graph: &mut G,
        node: N,
        succ: &mut Vec<(N, Cost)>,
    ) {
        let index = if self.goal == Some(node) {
            match self.index.get(&node) {
                Some(i) => i as usize,
                None => return,
            }
        } else {
            succ.clear();
            graph.neighbors(node, succ);
            let mut rhs = INFINITY;
            for &(next, step) in succ.iter() {
                let g = self.g(next);
                if g != INFINITY {
                    rhs = rhs.min(g.saturating_add(u64::from(step)));
                }
            }
            match self.index.get(&node) {
                Some(i) => {
                    self.records[i as usize].rhs = rhs;
                    i as usize
                }
                None => {
                    if rhs == INFINITY {
                        return; // unknown nodes already count as g = rhs = INFINITY
                    }
                    if self.records.len() >= self.max_nodes.min(u32::MAX as usize) {
                        self.node_limit_hit = true;
                        return; // treated as unreachable: the plan may miss ways
                    }
                    let i = self.records.len();
                    self.index.insert_new(node, i as u32);
                    self.records.push(Record {
                        node,
                        g: INFINITY,
                        rhs,
                        queued: None,
                    });
                    i
                }
            }
        };
        let record = self.records[index];
        if record.g != record.rhs {
            let key = self.key(&record);
            if record.queued != Some(key) {
                self.records[index].queued = Some(key);
                self.open.push(Entry {
                    key,
                    index: index as u32,
                });
            }
        } else {
            self.records[index].queued = None;
        }
    }
}

// --- Invariants and inspection (ADR 0007, ADR 0010) --------------------------------------

/// Code of the invariant [`check_dstar`].
pub const DSTAR: DiagnosticCode = DiagnosticCode::new("knorke.navigation.dstar");

/// Invariant [`DSTAR`]: the bookkeeping of a [`DStarLite`] is consistent, whatever the
/// graph.
///
/// * Start, goal and heuristic are all set (after [`begin`](DStarLite::begin)) or none is,
///   and the status is `Idle` exactly when none is.
/// * The goal is the first record and its `rhs` is 0.
/// * Every record is found under its node in the index; open entries point at records.
/// * A record waits in the open list exactly when it is inconsistent (`g != rhs`), and no
///   more records wait than the open list has entries.
/// * `Found` means the start has a finite cost, `Unreachable` an infinite one.
///
/// The `rhs` values themselves depend on the graph and on the game reporting every change
/// ([`nodes_changed`](DStarLite::nodes_changed)), so they are not checked. Register it with
/// `Invariants::add(DSTAR, every, ...)`.
///
/// O(records), allocates only for the message of a violation.
pub fn check_dstar<N: Copy + Eq + Hash, H: Heuristic<N>>(
    dstar: &DStarLite<N, H>,
    v: &mut Violations<'_>,
) {
    let set = [
        dstar.start.is_some(),
        dstar.goal.is_some(),
        dstar.heuristic.is_some(),
    ];
    if set != [set[0]; 3] {
        v.report(
            format!("start, goal and heuristic are set only in part: {set:?}"),
            None,
        );
    }
    if (dstar.status == DStarStatus::Idle) == set[0] {
        v.report(
            format!(
                "status {:?} with start set {}: only a planner without start is idle",
                dstar.status, set[0]
            ),
            None,
        );
    }
    if let Some(goal) = dstar.goal {
        match dstar.records.first() {
            Some(r) if r.node == goal && r.rhs == 0 => {}
            Some(r) => v.report(
                format!(
                    "first record is not the goal with rhs 0 (goal {}, rhs {})",
                    r.node == goal,
                    r.rhs
                ),
                None,
            ),
            None => v.report("a goal is set but no record exists", None),
        }
    }
    let len = dstar.records.len();
    let mut queued = 0usize;
    for (i, r) in dstar.records.iter().enumerate() {
        if dstar.index.get(&r.node) != Some(i as u32) {
            v.report(
                format!("record {i} is not found under its node in the index"),
                None,
            );
        }
        queued += usize::from(r.queued.is_some());
        if r.queued.is_some() != (r.g != r.rhs) {
            v.report(
                format!(
                    "record {i} (g {}, rhs {}) is {}queued",
                    r.g,
                    r.rhs,
                    if r.queued.is_some() { "" } else { "not " }
                ),
                None,
            );
        }
    }
    if queued > dstar.open.len() {
        v.report(
            format!(
                "{queued} records wait but the open list has {} entries",
                dstar.open.len()
            ),
            None,
        );
    }
    if let Some(e) = dstar.open.iter().find(|e| e.index as usize >= len) {
        v.report(
            format!(
                "open entry points at record {} past the {len} records",
                e.index
            ),
            None,
        );
    }
    if let Some(start) = dstar.start {
        let g = dstar.g(start);
        let bad = match dstar.status {
            DStarStatus::Found => g == INFINITY,
            DStarStatus::Unreachable => g != INFINITY,
            _ => false,
        };
        if bad {
            v.report(
                format!("status {:?} but the start's cost is {g}", dstar.status),
                None,
            );
        }
    }
}

/// The plan's counters: status, known and expanded nodes, `km`, the start's cost (`-1` when
/// none is known) and the node limit. The nodes are the game's type and are not listed.
impl<N: Copy + Eq + Hash, H: Heuristic<N>> Inspect for DStarLite<N, H> {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field(
            "status",
            match self.status {
                DStarStatus::Idle => "idle",
                DStarStatus::Running => "running",
                DStarStatus::Found => "found",
                DStarStatus::Unreachable => "unreachable",
            },
        );
        v.field("known", self.records.len());
        v.field("expanded", self.expanded);
        v.field("open", self.open.len());
        v.field("computes", self.computes);
        v.field("km", self.km);
        v.field(
            "cost",
            self.cost()
                .map_or(-1, |c| i64::try_from(c).unwrap_or(i64::MAX)),
        );
        v.field("max_nodes", self.max_nodes);
        v.field("node_limit_hit", self.node_limit_hit);
    }
}

// --- Snapshot (ADR 0010, ADR 0012) -------------------------------------------------------

// Plain values: tags and field order are pinned by `value_bytes::value_bytes_are_pinned`.
by_fields! {
    HexHeuristic { layout, step_cost };
    Entry { key, index };
}

by_fields! {
    [N: SnapshotValue] Record<N> { node, g, rhs, queued }
}

by_tag! {
    DStarStatus, SnapshotError::Invalid("knorke.navigation: d* status") => {
        0 => Idle,
        1 => Running,
        2 => Found,
        3 => Unreachable,
    };
}

/// The complete plan, so a planner stopped by its expansion budget or told about map
/// changes continues after a restore exactly as it would have. The heuristic is saved with
/// it (it is part of the keys). The node index is rebuilt from the records; the open list
/// (including outdated entries) is written in heap order and read back unchanged. Restore
/// rejects open entries past the records, a node known twice and more records than a
/// `u32` index holds. The scratch lists are not saved.
impl<N: Copy + Eq + Hash + SnapshotValue, H: Heuristic<N> + SnapshotValue> SnapshotValue
    for DStarLite<N, H>
{
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.records);
        open_list::put(&self.open, w);
        w.put(&self.heuristic);
        w.put(&self.start);
        w.put(&self.goal);
        w.put(&self.km);
        w.put(&self.computes);
        w.put(&self.status);
        w.put(&(self.expanded as u64));
        w.put(&(self.max_nodes as u64));
        w.put(&self.node_limit_hit);
    }

    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut d = DStarLite::new();
        d.get_into(r)?;
        Ok(d)
    }

    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        const BAD: SnapshotError = SnapshotError::Invalid("knorke.navigation: d* index");
        let result = (|| {
            r.get_into_vec(&mut self.records)?;
            open_list::get_into(&mut self.open, r)?;
            self.heuristic = r.get()?;
            self.start = r.get()?;
            self.goal = r.get()?;
            self.km = r.get()?;
            self.computes = r.get()?;
            self.status = r.get()?;
            self.expanded = usize::try_from(r.get::<u64>()?).map_err(|_| BAD)?;
            // A limit beyond this platform's `usize` cannot be reached: no limit.
            self.max_nodes = usize::try_from(r.get::<u64>()?).unwrap_or(usize::MAX);
            self.node_limit_hit = r.get()?;
            let len = self.records.len();
            if len > u32::MAX as usize || self.open.iter().any(|e| e.index as usize >= len) {
                return Err(BAD);
            }
            if !self.index.refill(self.records.iter().map(|rec| rec.node)) {
                return Err(SnapshotError::Invalid(
                    "knorke.navigation: repeated d* node",
                ));
            }
            Ok(())
        })();
        if result.is_err() {
            self.index.clear();
            self.records.clear();
            self.open.clear();
            self.heuristic = None;
            self.start = None;
            self.goal = None;
            self.status = DStarStatus::Idle;
        }
        result
    }
}

#[cfg(test)]
mod invariants;
#[cfg(test)]
mod value_bytes;
