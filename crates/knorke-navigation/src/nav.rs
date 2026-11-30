// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-nav/src/nav.rs.
//! [`Navigator`]: the one object games and interfaces use for paths.
//!
//! It owns the rules (square or hex, costs), the search and all buffers. The
//! map is passed to each call, so a game can keep its own map and change it
//! between calls. Every call answers with a [`Report`]; ways are lists of
//! cells that always begin with the start.
//!
//! ```
//! use knorke_navigation::grid::{Cell, DenseGrid, GridRules, Preset};
//! use knorke_navigation::nav::{ANY_LEVEL, Budget, Navigator, Output, Status};
//! use knorke_navigation::topology::Topology;
//!
//! let mut map = DenseGrid::new(20, 10);
//! let mut nav = Navigator::new(Topology::Square(GridRules::preset(Preset::Octile)), 1000);
//! let report = nav.find_path(&mut map, Cell::new(0, 0, 0), &[Cell::new(15, 3, ANY_LEVEL)], Budget::UNLIMITED);
//! assert_eq!(report.status, Status::Found);
//! let corners = nav.output(&mut map, Output::Smooth);
//! assert_eq!(corners, [Cell::new(0, 0, 0), Cell::new(15, 3, 0)]);
//! ```
//!
//! Every call that decides something has a `_traced` form that reports what
//! it did as [`NavTrace`] records to a [`Sink`]; the plain call is the
//! traced one with [`NoopSink`] and costs nothing extra.
//!
//! ```
//! use knorke_observe::{Collector, Overflow};
//! use knorke_navigation::grid::{Cell, DenseGrid, GridRules, Preset};
//! use knorke_navigation::nav::{Budget, NavTrace, Navigator};
//! use knorke_navigation::search::SearchTrace;
//! use knorke_navigation::topology::Topology;
//!
//! let mut map = DenseGrid::new(10, 10);
//! let mut nav = Navigator::new(Topology::Square(GridRules::preset(Preset::Octile)), 1000);
//! let mut log = Collector::new(1000, Overflow::DropOldest);
//! let goal = [Cell::new(5, 0, 0)];
//! nav.find_path_traced(&mut map, Cell::new(0, 0, 0), &goal, Budget::UNLIMITED, &mut log);
//! let first = log.records().next().unwrap().event;
//! assert!(matches!(first, NavTrace::Search(SearchTrace::Started { .. })));
//! ```

use std::num::NonZeroUsize;

use knorke_observe::{Inspect, MapSink, NoopSink, Sink, Violations, Visitor};
use knorke_types::{DiagnosticCode, Reader, Snapshot, SnapshotError, SnapshotValue, Writer};

use crate::formation::{Formation, FormationTrace};
use crate::grid::{Cell, CellMap, Moves};
use crate::search::{Cost, Goal, Limits, NoGoal, Search, SearchStatus, SearchTrace, status_name};
use crate::smooth::SmoothTrace;
use crate::topology::Topology;

/// What a [`Navigator`] reports to the sink of a `_traced` call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavTrace {
    /// A step of a search: of a path, an area, or one of the two searches of
    /// a flee (the threats' search first, then the walker's). The `search`
    /// number counts every search of the navigator, from 1: no two share
    /// one.
    Search(SearchTrace<Cell>),
    /// A line test of the smoothing ([`Output::Smooth`]).
    Smooth(SmoothTrace<Cell>),
    /// A member placement of [`Navigator::formation_traced`].
    Formation(FormationTrace),
    /// The cell [`Navigator::flee_traced`] chose (the start when nothing is
    /// farther): `distance` is the threats' walk to it ([`Cost::MAX`] when no
    /// threat reaches it), `cost` the walker's.
    FleeBest {
        /// The chosen cell.
        cell: Cell,
        /// How far the nearest threat walks to it.
        distance: Cost,
        /// What the walker pays to get there.
        cost: Cost,
    },
}

/// Goal level meaning "any level" (no real level is negative: a step
/// answers -1 for "blocked").
pub const ANY_LEVEL: i32 = -1;

/// Above this many goals the search runs without an estimate (Dijkstra):
/// checking every goal per cell would cost more than it saves.
const MAX_ESTIMATED_GOALS: usize = 16;

/// The goals of a path search: reached at any of them.
struct Goals<'a> {
    cells: &'a [Cell],
    topology: Topology,
}

impl Goal<Cell> for Goals<'_> {
    fn is_goal(&self, node: Cell) -> bool {
        self.cells.iter().any(|g| {
            g.x == node.x && g.y == node.y && (g.level == ANY_LEVEL || g.level == node.level)
        })
    }

    fn estimate(&self, node: Cell) -> Cost {
        if self.cells.len() > MAX_ESTIMATED_GOALS {
            return 0;
        }
        // the estimate ignores levels: never more than the real cost
        self.cells
            .iter()
            .map(|g| {
                self.topology
                    .estimate(node, Cell::new(g.x, g.y, node.level))
            })
            .min()
            .unwrap_or(0)
    }
}

/// How much work one search call may do.
///
/// A plain `usize` is not accepted on purpose: a count of 0 (which C and JS
/// read as "unlimited") must not be possible by accident.
///
/// ```
/// use std::num::NonZeroUsize;
/// use knorke_navigation::Budget;
///
/// let limited = Budget::from(NonZeroUsize::new(500).unwrap());
/// assert_ne!(limited, Budget::UNLIMITED);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Budget {
    /// Run until the search ends.
    Unlimited,
    /// Expand at most this many cells, then stop with [`Status::Running`].
    Cells(NonZeroUsize),
}

impl Budget {
    /// Same as [`Budget::Unlimited`], for call sites.
    pub const UNLIMITED: Budget = Budget::Unlimited;

    fn cells(self) -> usize {
        match self {
            Budget::Unlimited => usize::MAX,
            Budget::Cells(n) => n.get(),
        }
    }
}

impl From<NonZeroUsize> for Budget {
    fn from(cells: NonZeroUsize) -> Self {
        Budget::Cells(cells)
    }
}

/// How a call ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Status {
    /// No search has run yet (or none that [`Navigator::continue_search`] can
    /// go on with). The status of a default [`Report`].
    #[default]
    Idle,
    /// The budget ran out; [`Navigator::continue_search`] goes on. A path call has
    /// already written the best way so far.
    Running,
    /// The goal was reached.
    Found,
    /// The goal cannot be reached; the way leads to the reachable cell
    /// closest to it.
    Partial,
    /// The goal cannot be reached and no cell is closer to it than the start.
    Unreachable,
    /// An area or field is complete.
    Done,
}

/// What a call did. `cells` counts the whole result (way or area), also
/// where an interface writes fewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Report {
    /// How the call ended.
    pub status: Status,
    /// Cost of the way (0 for areas).
    pub cost: Cost,
    /// Cells of the way (start included) or of the area.
    pub cells: usize,
    /// Cells expanded since the search began.
    pub expanded: usize,
    /// The node capacity was too small; the result may miss ways.
    pub node_limit_hit: bool,
}

/// What a way is given as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Output {
    /// Every cell.
    Cells,
    /// The start and every cell where the direction or level changes (the
    /// way is straight between them), ending at the last cell.
    Turns,
    /// The start and the corners of straight lines at any angle
    /// ([`Topology::smooth`]), ending at the last cell.
    Smooth,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Last {
    Nothing,
    Path,
    Area,
}

/// Path search, areas, smoothing and formations for one kind of grid.
pub struct Navigator {
    topology: Topology,
    capacity: usize,
    search: Search<Cell>,
    start: Cell,
    goals: Vec<Cell>,
    flee: Option<Search<Cell>>,
    searches: u32,
    last: Last,
    keep_first: bool,
    smooth_max_extra: Cost,
    path: Vec<Cell>,
    list: Vec<Cell>,
    scratch: Vec<Cell>,
    members: Vec<Vec<Cell>>,
}

impl Navigator {
    /// A navigator for `topology` that searches at most `capacity` cells per
    /// search (all memory for them is reserved now).
    pub fn new(topology: Topology, capacity: usize) -> Self {
        Self {
            topology,
            capacity,
            search: Search::with_capacity(capacity),
            start: Cell::new(0, 0, 0),
            goals: Vec::new(),
            flee: None,
            searches: 0,
            last: Last::Nothing,
            keep_first: false,
            smooth_max_extra: 0,
            path: Vec::with_capacity(capacity),
            list: Vec::with_capacity(capacity),
            scratch: Vec::with_capacity(capacity),
            members: Vec::new(),
        }
    }

    /// The number of the next search: one count for every search of the
    /// navigator, so the two searches of a flee never share one.
    fn next_number(&mut self) -> u32 {
        self.searches = self.searches.wrapping_add(1);
        self.searches
    }

    /// The rules.
    pub fn topology(&self) -> Topology {
        self.topology
    }

    /// With `true` the first cell after the start is always kept in
    /// [`Output::Turns`] and [`Output::Smooth`] (for walkers who do not stand
    /// in the middle of their start cell, see `start_step` of the maps).
    pub fn set_keep_first(&mut self, keep: bool) {
        self.keep_first = keep;
    }

    /// Smoothing may cross cells whose extra move cost is at most `max_extra`
    /// (default 0: only cells without extra cost).
    pub fn set_smooth_max_extra(&mut self, max_extra: Cost) {
        self.smooth_max_extra = max_extra;
    }

    /// Searches a way from `start` to the cheapest of `goals` (a goal on
    /// level [`ANY_LEVEL`] is reached on any level), expanding at most
    /// `budget` cells. Afterwards [`path`](Self::path) and
    /// [`output`](Self::output) give the way: to that goal, or to the
    /// reachable cell closest to one. Several goals, e.g. every exit of a
    /// map, cost one search; with more than 16 the closest-cell guess for a
    /// partial way is lost.
    ///
    /// `budget` is a [`Budget`]; a plain number is refused at compile time:
    ///
    /// ```compile_fail
    /// use knorke_navigation::grid::{Cell, DenseGrid, GridRules, Preset};
    /// use knorke_navigation::nav::Navigator;
    /// use knorke_navigation::topology::Topology;
    ///
    /// let mut map = DenseGrid::new(10, 10);
    /// let mut nav = Navigator::new(Topology::Square(GridRules::preset(Preset::Octile)), 100);
    /// let (s, g) = (Cell::new(0, 0, 0), [Cell::new(5, 5, 0)]);
    /// nav.find_path(&mut map, s, &g, 5usize);
    /// ```
    pub fn find_path<M: CellMap>(
        &mut self,
        map: &mut M,
        start: Cell,
        goals: &[Cell],
        budget: impl Into<Budget>,
    ) -> Report {
        self.find_path_traced(map, start, goals, budget, &mut NoopSink)
    }

    /// [`find_path`](Self::find_path) that reports every search step to
    /// `sink` ([`NavTrace::Search`]).
    pub fn find_path_traced<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        start: Cell,
        goals: &[Cell],
        budget: impl Into<Budget>,
        sink: &mut S,
    ) -> Report {
        self.goals.clear();
        self.goals.extend_from_slice(goals);
        let limits = Limits {
            max_nodes: self.capacity,
            ..Limits::default()
        };
        let number = self.next_number();
        let goal = Goals {
            cells: &self.goals,
            topology: self.topology,
        };
        self.search.begin(start, &goal, limits);
        self.search.set_number(number);
        self.start = start;
        self.last = Last::Path;
        self.run_path(map, budget.into(), sink)
    }

    /// Goes on with the last search for another `budget` cells (after
    /// [`Status::Running`]). Without a search to go on with the status is
    /// [`Status::Idle`].
    pub fn continue_search<M: CellMap>(
        &mut self,
        map: &mut M,
        budget: impl Into<Budget>,
    ) -> Report {
        self.continue_search_traced(map, budget, &mut NoopSink)
    }

    /// [`continue_search`](Self::continue_search) that reports every search
    /// step to `sink`.
    pub fn continue_search_traced<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        budget: impl Into<Budget>,
        sink: &mut S,
    ) -> Report {
        let budget = budget.into();
        match self.last {
            Last::Path => self.run_path(map, budget, sink),
            Last::Area => self.run_area(map, budget, sink),
            Last::Nothing => Report::default(),
        }
    }

    /// Every cell reachable from `start` at a cost of at most `max_cost`,
    /// expanding at most `budget` cells. Afterwards [`area`](Self::area)
    /// lists them and [`path_to`](Self::path_to) gives the way to each.
    pub fn reachable<M: CellMap>(
        &mut self,
        map: &mut M,
        start: Cell,
        max_cost: Cost,
        budget: impl Into<Budget>,
    ) -> Report {
        self.reachable_traced(map, start, max_cost, budget, &mut NoopSink)
    }

    /// [`reachable`](Self::reachable) that reports every search step to
    /// `sink`.
    pub fn reachable_traced<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        start: Cell,
        max_cost: Cost,
        budget: impl Into<Budget>,
        sink: &mut S,
    ) -> Report {
        let limits = Limits {
            max_nodes: self.capacity,
            max_cost,
        };
        let number = self.next_number();
        self.search.begin(start, &NoGoal, limits);
        self.search.set_number(number);
        self.start = start;
        self.last = Last::Area;
        self.path.clear();
        self.run_area(map, budget.into(), sink)
    }

    /// A way away from `threats`: to the cell, reachable from `start` at a
    /// cost of at most `max_cost`, that the nearest threat needs the longest
    /// walk to reach (cells no threat can reach count as farthest). Among
    /// equally far cells the cheaper one for the walker wins. Status
    /// [`Status::Found`], or [`Status::Unreachable`] (way: only the start)
    /// if no reachable cell is farther from the threats than the start.
    ///
    /// To flee *off the map* or to a refuge, use [`find_path`](Self::find_path)
    /// with every exit as a goal instead; to keep the way clear of the
    /// threats, give cells near them an extra move cost.
    ///
    /// The first call reserves a second search of the same capacity.
    pub fn flee<M: CellMap>(
        &mut self,
        map: &mut M,
        start: Cell,
        threats: &[Cell],
        max_cost: Cost,
    ) -> Report {
        self.flee_traced(map, start, threats, max_cost, &mut NoopSink)
    }

    /// [`flee`](Self::flee) that reports the steps of both searches (the
    /// threats' first, then the walker's) and the chosen cell
    /// ([`NavTrace::FleeBest`]) to `sink`.
    pub fn flee_traced<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        start: Cell,
        threats: &[Cell],
        max_cost: Cost,
        sink: &mut S,
    ) -> Report {
        // how far each cell is from the nearest threat, by the threats' walk
        let number = self.next_number();
        let capacity = self.capacity;
        let danger = self
            .flee
            .get_or_insert_with(|| Search::with_capacity(capacity));
        let limits = Limits {
            max_nodes: capacity,
            ..Limits::default()
        };
        danger.begin_many(threats.iter().copied(), &NoGoal, limits);
        danger.set_number(number);
        danger.advance(
            &mut self.topology.graph(&mut *map, None),
            &NoGoal,
            usize::MAX,
            &mut MapSink::new(&mut *sink, NavTrace::Search),
        );

        let area = self.reachable_traced(map, start, max_cost, Budget::UNLIMITED, &mut *sink);
        let Some(danger) = self.flee.as_ref() else {
            return Report::default();
        };
        let far = |cell| danger.settled_cost(cell).unwrap_or(Cost::MAX);
        let mut best = (start, far(start), 0);
        for (cell, cost) in self.search.settled() {
            let d = far(cell);
            if d > best.1 || (d == best.1 && d > far(start) && cost < best.2) {
                best = (cell, d, cost);
            }
        }
        let node_limit_hit = area.node_limit_hit || danger.node_limit_hit();
        if sink.enabled() {
            sink.emit(NavTrace::FleeBest {
                cell: best.0,
                distance: best.1,
                cost: best.2,
            });
        }
        self.last = Last::Nothing;
        let status = if best.0 == start {
            self.path.clear();
            self.path.push(start);
            Status::Unreachable
        } else {
            self.path_to(best.0);
            Status::Found
        };
        Report {
            status,
            cost: best.2,
            cells: self.path.len(),
            expanded: area.expanded,
            node_limit_hit,
        }
    }

    /// The cells of the last [`reachable`](Self::reachable) (or every cell a
    /// path search settled) with their cost from the start.
    pub fn area(&self) -> impl Iterator<Item = (Cell, Cost)> + '_ {
        self.search.settled()
    }

    /// Makes the way from the last search's start to `cell` the current way.
    /// Returns its cost, or `None` (way unchanged) if `cell` was not reached.
    pub fn path_to(&mut self, cell: Cell) -> Option<Cost> {
        let cost = self.search.settled_cost(cell)?;
        self.search.path_to(cell, &mut self.path);
        Some(cost)
    }

    /// The current way, every cell, start included.
    pub fn path(&self) -> &[Cell] {
        &self.path
    }

    /// The current way as `output`.
    pub fn output<M: CellMap>(&mut self, map: &mut M, output: Output) -> &[Cell] {
        self.output_traced(map, output, &mut NoopSink)
    }

    /// [`output`](Self::output) that reports each line test of
    /// [`Output::Smooth`] to `sink` ([`NavTrace::Smooth`]); the other
    /// outputs decide nothing and report nothing.
    pub fn output_traced<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        output: Output,
        sink: &mut S,
    ) -> &[Cell] {
        let way = WayOptions {
            keep_first: self.keep_first,
            smooth_max_extra: self.smooth_max_extra,
        };
        if output == Output::Cells {
            return &self.path;
        }
        write_way_traced(
            self.topology,
            map,
            &self.path,
            output,
            way,
            &mut self.scratch,
            &mut self.list,
            &mut MapSink::new(sink, NavTrace::Smooth),
        );
        &self.list
    }

    /// Places the members of `formation` along the current way (the
    /// leader's): `result[k][i]` is member `k`'s cell while the leader stands
    /// on `path()[i]`. See [`Topology::place_members`].
    pub fn formation<M: CellMap>(&mut self, map: &mut M, formation: &Formation) -> &[Vec<Cell>] {
        self.formation_traced(map, formation, &mut NoopSink)
    }

    /// [`formation`](Self::formation) that reports every placement to
    /// `sink` ([`NavTrace::Formation`]).
    pub fn formation_traced<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        formation: &Formation,
        sink: &mut S,
    ) -> &[Vec<Cell>] {
        self.topology.place_members_traced(
            map,
            &self.path,
            formation,
            &mut self.members,
            &mut MapSink::new(sink, NavTrace::Formation),
        );
        &self.members
    }

    /// The member cells of the last [`formation`](Self::formation).
    pub fn members(&self) -> &[Vec<Cell>] {
        &self.members
    }

    fn run_path<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        budget: Budget,
        sink: &mut S,
    ) -> Report {
        let goal = Goals {
            cells: &self.goals,
            topology: self.topology,
        };
        let mut graph = self.topology.graph(&mut *map, Some(self.start));
        let status = self.search.advance(
            &mut graph,
            &goal,
            budget.cells(),
            &mut MapSink::new(sink, NavTrace::Search),
        );
        self.search.best_path(&mut self.path);
        let status = match status {
            SearchStatus::Found => Status::Found,
            SearchStatus::Running => Status::Running,
            SearchStatus::Idle | SearchStatus::Exhausted if self.path.len() > 1 => Status::Partial,
            SearchStatus::Idle | SearchStatus::Exhausted => Status::Unreachable,
        };
        Report {
            status,
            cost: self.search.best().map_or(0, |(_, c)| c),
            cells: self.path.len(),
            expanded: self.search.expanded(),
            node_limit_hit: self.search.node_limit_hit(),
        }
    }

    fn run_area<M: CellMap, S: Sink<NavTrace> + ?Sized>(
        &mut self,
        map: &mut M,
        budget: Budget,
        sink: &mut S,
    ) -> Report {
        let mut graph = self.topology.graph(&mut *map, Some(self.start));
        let status = self.search.advance(
            &mut graph,
            &NoGoal,
            budget.cells(),
            &mut MapSink::new(sink, NavTrace::Search),
        );
        Report {
            status: if status == SearchStatus::Running {
                Status::Running
            } else {
                Status::Done
            },
            cost: 0,
            cells: self.search.settled().count(),
            expanded: self.search.expanded(),
            node_limit_hit: self.search.node_limit_hit(),
        }
    }
}

/// How [`write_way`] treats the start and smoothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WayOptions {
    /// Always keep the first cell after the start (see
    /// [`Navigator::set_keep_first`]).
    pub keep_first: bool,
    /// Largest extra move cost smoothing may cross.
    pub smooth_max_extra: Cost,
}

/// Writes `path` (start first) as `output` into `out`; the list always
/// begins with the start and ends at the last cell. `scratch` is reused
/// memory.
pub fn write_way<M: CellMap>(
    topology: Topology,
    map: &mut M,
    path: &[Cell],
    output: Output,
    options: WayOptions,
    scratch: &mut Vec<Cell>,
    out: &mut Vec<Cell>,
) {
    write_way_traced(
        topology,
        map,
        path,
        output,
        options,
        scratch,
        out,
        &mut NoopSink,
    );
}

/// [`write_way`] that reports each line test of [`Output::Smooth`] to
/// `sink`.
#[allow(clippy::too_many_arguments)]
pub fn write_way_traced<M: CellMap, S: Sink<SmoothTrace<Cell>> + ?Sized>(
    topology: Topology,
    map: &mut M,
    path: &[Cell],
    output: Output,
    options: WayOptions,
    scratch: &mut Vec<Cell>,
    out: &mut Vec<Cell>,
    sink: &mut S,
) {
    out.clear();
    match output {
        Output::Cells => out.extend_from_slice(path),
        Output::Turns => {
            topology.turning_points(path, options.keep_first, scratch);
            out.extend(path.first());
            out.extend_from_slice(scratch);
        }
        Output::Smooth => {
            let skip = usize::from(options.keep_first && path.len() > 2);
            topology.smooth_traced(map, &path[skip..], options.smooth_max_extra, scratch, sink);
            out.extend(path.first().filter(|_| skip == 1));
            out.extend_from_slice(scratch);
        }
    }
}

// --- Invariants and inspection (ADR 0007, ADR 0010) --------------------------------------

/// Code of the invariant [`check_navigator`].
pub const NAVIGATOR: DiagnosticCode = DiagnosticCode::new("knorke.navigation.navigator");

/// `true` if `b` is one move from `a` in `topology` (levels aside: stairs and bridges
/// change them freely).
fn one_move(topology: Topology, a: Cell, b: Cell) -> bool {
    match topology {
        Topology::Square(rules) => {
            let (dx, dy) = (
                i64::from(b.x) - i64::from(a.x),
                i64::from(b.y) - i64::from(a.y),
            );
            match rules.moves {
                Moves::Four => dx.abs() + dy.abs() == 1,
                Moves::Eight => dx.abs().max(dy.abs()) == 1,
            }
        }
        Topology::Hex { layout, .. } => layout.direction(a.x, a.y, b.x, b.y).is_some(),
    }
}

/// Invariant [`NAVIGATOR`]: the state of a [`Navigator`] is consistent, whatever the map.
///
/// * The current way ([`Navigator::path`]) is empty or begins at the last search's start,
///   and each of its cells is one move of the topology from the one before (4 or 8
///   directions on square grids, the 6 neighbours on hex grids; the level may change).
/// * The search and the flee search are valid search trees (see
///   [`check_search`](crate::search::check_search)); messages begin with `search:` and
///   `flee search:`.
/// * The search carries the navigator's latest search number.
///
/// Whether the cells are still passable is the map's matter: the map may change after a
/// search, so that is no invariant of the navigator. Register it with
/// `Invariants::add(NAVIGATOR, every, ...)`.
///
/// O(cells known to the searches), allocates only for the message of a violation.
pub fn check_navigator(nav: &Navigator, v: &mut Violations<'_>) {
    if let Some(&first) = nav.path.first()
        && first != nav.start
    {
        v.report(
            format!(
                "path begins at {first:?}, not at the search's start {:?}",
                nav.start
            ),
            None,
        );
    }
    if let Some(i) = nav
        .path
        .windows(2)
        .position(|w| !one_move(nav.topology, w[0], w[1]))
    {
        v.report(
            format!(
                "path step {i} from {:?} to {:?} is no move of {:?}",
                nav.path[i],
                nav.path[i + 1],
                nav.topology
            ),
            None,
        );
    }
    nav.search.check_tree("search", v);
    if let Some(flee) = &nav.flee {
        flee.check_tree("flee search", v);
    }
    if nav.search.number() != nav.searches {
        v.report(
            format!(
                "search number {} is not the navigator's latest number {}",
                nav.search.number(),
                nav.searches
            ),
            None,
        );
    }
}

/// Describes a cell as the current object's fields `x`, `y`, `level`.
fn inspect_cell(v: &mut dyn Visitor, cell: Cell) {
    v.field("x", cell.x);
    v.field("y", cell.y);
    v.field("level", cell.level);
}

/// The settings, the last call's start, goals and way, and the searches (`search`, and
/// `flee` once a flee ran). The way's cells are listed only for a visitor that
/// [wants detail](Visitor::wants_detail).
impl Inspect for Navigator {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field(
            "topology",
            match self.topology {
                Topology::Square(_) => "square",
                Topology::Hex { .. } => "hex",
            },
        );
        v.field("capacity", self.capacity);
        v.field("searches", self.searches);
        v.field(
            "last",
            match self.last {
                Last::Nothing => "nothing",
                Last::Path => "path",
                Last::Area => "area",
            },
        );
        v.field("status", status_name(self.search.status()));
        v.field("keep_first", self.keep_first);
        v.field("smooth_max_extra", self.smooth_max_extra);
        v.begin_object("start");
        inspect_cell(v, self.start);
        v.end();
        v.field("goals", self.goals.len());
        v.field("path_len", self.path.len());
        if v.wants_detail() {
            v.begin_list("path");
            for &cell in &self.path {
                v.begin_object("");
                inspect_cell(v, cell);
                v.end();
            }
            v.end();
        }
        v.object("search", &self.search);
        if let Some(flee) = &self.flee {
            v.object("flee", flee);
        }
    }
}

// --- Snapshot (ADR 0010, ADR 0012) -------------------------------------------------------

// Tags are pinned by `tests::last_bytes_are_pinned`.
knorke_types::by_tag! {
    Last, SnapshotError::Invalid("knorke.navigation: last result") => {
        0 => Nothing,
        1 => Path,
        2 => Area,
    };
}

/// Section `knorke.navigation`: the running or finished search (a search stopped by its
/// [`Budget`] continues after a restore), the flee search, the last results and the
/// settings changed after construction. The [`Topology`] and the capacity are fixed at
/// [`Navigator::new`] and not saved: restore into a navigator built with the same ones.
impl Snapshot for Navigator {
    const ID: &'static str = "knorke.navigation";
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.search);
        w.put(&self.start);
        w.put(&self.goals);
        w.put(&self.flee);
        w.put(&self.searches);
        w.put(&self.last);
        w.put(&self.keep_first);
        w.put(&self.smooth_max_extra);
        w.put(&self.path);
        w.put(&self.list);
        w.put(&self.members);
    }

    fn restore(&mut self, version: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        if version != Self::VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                id: Self::ID,
                version,
            });
        }
        self.search.get_into(r)?;
        self.start = r.get()?;
        r.get_into_vec(&mut self.goals)?;
        let capacity = self.capacity;
        if r.get::<bool>()? {
            self.flee
                .get_or_insert_with(|| Search::with_capacity(capacity))
                .get_into(r)?;
        } else {
            self.flee = None;
        }
        self.searches = r.get()?;
        self.last = r.get()?;
        self.keep_first = r.get()?;
        self.smooth_max_extra = r.get()?;
        r.get_into_vec(&mut self.path)?;
        r.get_into_vec(&mut self.list)?;
        r.get_into_vec(&mut self.members)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{DenseGrid, GridRules, Preset};
    use crate::hex::HexLayout;

    /// Exact bytes of the last-result marker (see `knorke_types::assert_bytes!`): a swapped
    /// tag fails here even though it round-trips.
    #[test]
    fn last_bytes_are_pinned() {
        knorke_types::assert_bytes!(
            Last::Nothing => "00",
            Last::Path => "01",
            Last::Area => "02",
        );
    }

    fn square() -> Navigator {
        Navigator::new(Topology::Square(GridRules::preset(Preset::Octile)), 10_000)
    }

    fn wall(map: &mut DenseGrid, x: i32, from: i32, to: i32) {
        for y in from..to {
            map.set(x, y, DenseGrid::BLOCKED);
        }
    }

    #[test]
    fn every_output_begins_with_the_start() {
        let mut map = DenseGrid::new(20, 20);
        wall(&mut map, 10, 0, 15);
        let mut nav = square();
        let start = Cell::new(2, 2, 0);
        let report = nav.find_path(&mut map, start, &[Cell::new(18, 2, 0)], Budget::UNLIMITED);
        assert_eq!(report.status, Status::Found);
        assert_eq!(report.cells, nav.path().len());
        for output in [Output::Cells, Output::Turns, Output::Smooth] {
            let list = nav.output(&mut map, output).to_vec();
            assert_eq!(list.first(), Some(&start), "{output:?}");
            assert_eq!(list.last(), Some(&Cell::new(18, 2, 0)), "{output:?}");
        }
        let smooth = nav.output(&mut map, Output::Smooth).len();
        let turns = nav.output(&mut map, Output::Turns).len();
        assert!(smooth <= turns && turns < report.cells);
    }

    #[test]
    fn small_budgets_end_like_one_big_one() {
        let mut map = DenseGrid::new(30, 30);
        wall(&mut map, 15, 0, 25);
        let (start, goal) = (Cell::new(1, 1, 0), Cell::new(28, 1, 0));
        let mut whole = square();
        let expected = whole.find_path(&mut map, start, &[goal], Budget::UNLIMITED);
        let mut nav = square();
        let mut report = nav.find_path(&mut map, start, &[goal], NonZeroUsize::new(7).unwrap());
        let mut calls = 1;
        while report.status == Status::Running {
            report = nav.continue_search(&mut map, NonZeroUsize::new(7).unwrap());
            calls += 1;
        }
        assert!(calls > 10);
        assert_eq!(report, expected);
        assert_eq!(nav.path(), whole.path());
    }

    #[test]
    fn blocked_goal_gives_partial_way_and_closed_start_unreachable() {
        let mut map = DenseGrid::new(20, 5);
        wall(&mut map, 10, 0, 5);
        let mut nav = square();
        let report = nav.find_path(
            &mut map,
            Cell::new(1, 2, 0),
            &[Cell::new(18, 2, 0)],
            Budget::UNLIMITED,
        );
        assert_eq!(report.status, Status::Partial);
        assert_eq!(nav.path().last(), Some(&Cell::new(9, 2, 0)));

        let mut boxed = DenseGrid::new(3, 3);
        for (x, y) in [
            (0, 0),
            (1, 0),
            (2, 0),
            (0, 1),
            (2, 1),
            (0, 2),
            (1, 2),
            (2, 2),
        ] {
            boxed.set(x, y, DenseGrid::BLOCKED);
        }
        let report = nav.find_path(
            &mut boxed,
            Cell::new(1, 1, 0),
            &[Cell::new(5, 5, 0)],
            Budget::UNLIMITED,
        );
        assert_eq!(report.status, Status::Unreachable);
        assert_eq!(nav.path(), [Cell::new(1, 1, 0)]);
    }

    #[test]
    fn flee_runs_away_and_exits_are_goals() {
        let mut map = DenseGrid::new(20, 5);
        let mut nav = square();
        let start = Cell::new(5, 2, 0);
        let report = nav.flee(&mut map, start, &[Cell::new(3, 2, 0)], 40);
        assert_eq!(report.status, Status::Found);
        let end = *nav.path().last().unwrap();
        assert!(end.x >= 9, "runs away from the threat, got {end:?}");
        assert_eq!(nav.path()[0], start);

        // cornered: nothing is farther than here
        let mut corner = DenseGrid::new(3, 1);
        let report = nav.flee(&mut corner, Cell::new(2, 0, 0), &[Cell::new(0, 0, 0)], 40);
        assert_eq!(report.status, Status::Unreachable);
        assert_eq!(nav.path(), [Cell::new(2, 0, 0)]);

        // two exits: the cheaper one wins
        let exits = [Cell::new(0, 2, ANY_LEVEL), Cell::new(19, 2, ANY_LEVEL)];
        let report = nav.find_path(&mut map, start, &exits, Budget::UNLIMITED);
        assert_eq!(report.status, Status::Found);
        assert_eq!(nav.path().last(), Some(&Cell::new(0, 2, 0)));
    }

    #[test]
    fn area_and_way_to_each_cell() {
        let mut map = DenseGrid::new(10, 10);
        let mut nav = square();
        let report = nav.reachable(&mut map, Cell::new(5, 5, 0), 20, Budget::UNLIMITED);
        assert_eq!(report.status, Status::Done);
        assert_eq!(report.cells, nav.area().count());
        assert!(nav.area().all(|(_, cost)| cost <= 20));
        assert_eq!(nav.path_to(Cell::new(7, 5, 0)), Some(20));
        assert_eq!(nav.path().len(), 3);
        assert_eq!(nav.path_to(Cell::new(9, 9, 0)), None);
        assert_eq!(nav.path().len(), 3);
    }

    #[test]
    fn hex_paths_and_formation() {
        let mut map = DenseGrid::new(20, 20);
        wall(&mut map, 10, 0, 15);
        for layout in [
            HexLayout::OddR,
            HexLayout::EvenR,
            HexLayout::OddQ,
            HexLayout::EvenQ,
        ] {
            let mut nav = Navigator::new(
                Topology::Hex {
                    layout,
                    step_cost: 10,
                },
                10_000,
            );
            let start = Cell::new(2, 2, 0);
            let report = nav.find_path(&mut map, start, &[Cell::new(18, 2, 0)], Budget::UNLIMITED);
            assert_eq!(report.status, Status::Found, "{layout:?}");
            let smooth = nav.output(&mut map, Output::Smooth).to_vec();
            assert_eq!(smooth.first(), Some(&start));
            let cells = nav.path().len();
            let members = nav.formation(&mut map, &Formation::wedge_hex(3));
            assert_eq!(members.len(), 3);
            assert!(members.iter().all(|m| m.len() == cells));
        }
    }

    #[test]
    fn square_only_map_runs_on_hex() {
        /// A 15 x 15 open map that implements only `CellMap`.
        struct Open;
        impl CellMap for Open {
            fn step(&mut self, from: Cell, dx: i32, dy: i32) -> Option<i32> {
                let (x, y) = (from.x + dx, from.y + dy);
                ((0..15).contains(&x) && (0..15).contains(&y)).then_some(from.level)
            }
        }
        for layout in [
            HexLayout::OddR,
            HexLayout::EvenR,
            HexLayout::OddQ,
            HexLayout::EvenQ,
        ] {
            let mut nav = Navigator::new(
                Topology::Hex {
                    layout,
                    step_cost: 1,
                },
                10_000,
            );
            let report = nav.find_path(
                &mut Open,
                Cell::new(2, 3, 0),
                &[Cell::new(12, 9, 0)],
                Budget::UNLIMITED,
            );
            assert_eq!(report.status, Status::Found, "{layout:?}");
            assert_eq!(
                report.cost as i32,
                layout.distance(2, 3, 12, 9),
                "{layout:?}"
            );
        }
    }

    #[test]
    fn tracing_reports_every_step_and_changes_nothing() {
        use knorke_observe::{Collector, Overflow};

        let mut map = DenseGrid::new(30, 30);
        wall(&mut map, 15, 0, 25);
        let (start, goal) = (Cell::new(1, 1, 0), Cell::new(28, 1, 0));
        let mut plain = square();
        let expected = plain.find_path(&mut map, start, &[goal], Budget::UNLIMITED);

        let mut log = Collector::new(100_000, Overflow::DropNewest);
        let mut nav = square();
        let fifty = NonZeroUsize::new(50).unwrap();
        let mut report = nav.find_path_traced(&mut map, start, &[goal], fifty, &mut log);
        while report.status == Status::Running {
            report = nav.continue_search_traced(&mut map, fifty, &mut log);
        }
        assert_eq!(report, expected);
        assert_eq!(nav.path(), plain.path());

        let events: Vec<_> = log
            .records()
            .map(|r| match r.event {
                NavTrace::Search(e) => e,
                other => panic!("{other:?}"),
            })
            .collect();
        let count = |f: fn(&SearchTrace<Cell>) -> bool| events.iter().filter(|e| f(e)).count();
        assert_eq!(count(|e| matches!(e, SearchTrace::Started { .. })), 1);
        assert_eq!(
            count(|e| matches!(e, SearchTrace::Expanded { .. })),
            report.expanded
        );
        assert!(count(|e| matches!(e, SearchTrace::Paused { .. })) > 5);
        assert_eq!(
            events.last(),
            Some(&SearchTrace::Finished {
                search: 1,
                status: SearchStatus::Found,
                expanded: report.expanded,
            })
        );
        assert!(matches!(events[0], SearchTrace::Started { start: s, .. } if s == start));

        // the way and its smoothing: the same lists, each line test reported
        log.clear();
        for output in [Output::Cells, Output::Turns, Output::Smooth] {
            let want = plain.output(&mut map, output).to_vec();
            assert_eq!(nav.output_traced(&mut map, output, &mut log), want);
        }
        assert!(log.records().len() > 0);
        assert!(
            log.records()
                .all(|r| matches!(r.event, NavTrace::Smooth(SmoothTrace::Shortcut { .. })))
        );
    }

    /// A sink that is off but counts what it is given anyway.
    struct Off(usize);

    impl Sink<NavTrace> for Off {
        fn enabled(&self) -> bool {
            false
        }

        fn emit(&mut self, _: NavTrace) {
            self.0 += 1;
        }
    }

    #[test]
    fn every_traced_call_matches_the_plain_one_and_off_is_off() {
        use knorke_observe::{Collector, Overflow};

        let mut map = DenseGrid::new(20, 20);
        wall(&mut map, 10, 0, 15);
        let hex = Topology::Hex {
            layout: HexLayout::OddQ,
            step_cost: 10,
        };
        for topology in [Topology::Square(GridRules::preset(Preset::Octile)), hex] {
            let mut plain = Navigator::new(topology, 10_000);
            let mut traced = Navigator::new(topology, 10_000);
            let mut off = Navigator::new(topology, 10_000);
            let mut log = Collector::new(100_000, Overflow::DropNewest);
            let mut silent = Off(0);
            let (start, goal) = (Cell::new(2, 2, 0), [Cell::new(18, 2, 0)]);
            let threats = [Cell::new(4, 2, 0)];
            let formation = Formation::block_of_four();

            let a = plain.find_path(&mut map, start, &goal, Budget::UNLIMITED);
            let b = traced.find_path_traced(&mut map, start, &goal, Budget::UNLIMITED, &mut log);
            let c = off.find_path_traced(&mut map, start, &goal, Budget::UNLIMITED, &mut silent);
            assert_eq!((a, b), (c, c), "{topology:?}");
            let a = plain.output(&mut map, Output::Smooth).to_vec();
            assert_eq!(traced.output_traced(&mut map, Output::Smooth, &mut log), a);
            assert_eq!(off.output_traced(&mut map, Output::Smooth, &mut silent), a);
            let a = plain.formation(&mut map, &formation).to_vec();
            assert_eq!(traced.formation_traced(&mut map, &formation, &mut log), a);
            assert_eq!(off.formation_traced(&mut map, &formation, &mut silent), a);

            let a = plain.reachable(&mut map, start, 40, Budget::UNLIMITED);
            let b = traced.reachable_traced(&mut map, start, 40, Budget::UNLIMITED, &mut log);
            let c = off.reachable_traced(&mut map, start, 40, Budget::UNLIMITED, &mut silent);
            assert_eq!((a, b), (c, c), "{topology:?}");
            assert!(plain.area().eq(traced.area()));
            let a = plain.continue_search(&mut map, Budget::UNLIMITED);
            let b = traced.continue_search_traced(&mut map, Budget::UNLIMITED, &mut log);
            assert_eq!(a, b);

            let a = plain.flee(&mut map, start, &threats, 60);
            log.clear();
            let b = traced.flee_traced(&mut map, start, &threats, 60, &mut log);
            let c = off.flee_traced(&mut map, start, &threats, 60, &mut silent);
            assert_eq!((a, b), (c, c), "{topology:?}");
            assert_eq!(plain.path(), traced.path());
            assert_eq!(silent.0, 0, "{topology:?}: a disabled sink gets nothing");

            // flee: the threats' search, the walker's, then the chosen cell
            let starts: Vec<Cell> = log
                .records()
                .filter_map(|r| match r.event {
                    NavTrace::Search(SearchTrace::Started { start, .. }) => Some(start),
                    _ => None,
                })
                .collect();
            assert_eq!(starts, [threats[0], start], "{topology:?}");
            let end = *traced.path().last().unwrap();
            let last = log.records().last().unwrap().event;
            let NavTrace::FleeBest { cell, cost, .. } = last else {
                panic!("{last:?}");
            };
            assert_eq!((cell, cost), (end, b.cost), "{topology:?}");
        }
    }

    #[test]
    fn every_search_of_a_navigator_has_its_own_number() {
        use knorke_observe::CallbackSink;

        let mut map = DenseGrid::new(20, 20);
        let mut nav = square();
        let mut numbers = Vec::new();
        let start = Cell::new(5, 5, 0);
        let threats = [Cell::new(3, 5, 0)];
        {
            let mut sink = CallbackSink(|e: NavTrace| {
                if let NavTrace::Search(SearchTrace::Started { search, .. }) = e {
                    numbers.push(search);
                }
            });
            nav.flee_traced(&mut map, start, &threats, 40, &mut sink);
        }
        // a fresh navigator's first flee: two searches, two numbers
        assert_eq!(numbers, [1, 2]);
        {
            let mut sink = CallbackSink(|e: NavTrace| {
                if let NavTrace::Search(SearchTrace::Started { search, .. }) = e {
                    numbers.push(search);
                }
            });
            let goal = [Cell::new(18, 18, 0)];
            nav.find_path_traced(&mut map, start, &goal, Budget::UNLIMITED, &mut sink);
            nav.reachable_traced(&mut map, start, 30, Budget::UNLIMITED, &mut sink);
            nav.flee_traced(&mut map, start, &threats, 40, &mut sink);
            // untraced searches count too
            nav.flee(&mut map, start, &threats, 40);
            nav.find_path_traced(&mut map, start, &goal, Budget::UNLIMITED, &mut sink);
        }
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 9]);
        assert!(numbers.windows(2).all(|w| w[0] < w[1]));
    }

    fn check(n: &Navigator, v: &mut Violations<'_>) {
        check_navigator(n, v);
    }

    #[test]
    fn navigator_invariant_holds_for_every_call_on_every_topology() {
        use crate::test_support::{Rng, assert_clean, random_grid};

        let mut rng = Rng(5);
        let four = GridRules {
            moves: Moves::Four,
            ..GridRules::preset(Preset::Octile)
        };
        for topology in [
            Topology::Square(GridRules::preset(Preset::Octile)),
            Topology::Square(four),
            Topology::Hex {
                layout: HexLayout::OddR,
                step_cost: 10,
            },
            Topology::Hex {
                layout: HexLayout::EvenQ,
                step_cost: 10,
            },
        ] {
            let mut nav = Navigator::new(topology, 300);
            assert_clean(&nav, NAVIGATOR, check);
            for _ in 0..15 {
                let mut map = random_grid(&mut rng);
                let (start, goal) = (rng.cell(), rng.cell());
                let seven = Budget::from(NonZeroUsize::new(7).unwrap());
                let mut report = nav.find_path(&mut map, start, &[goal], seven);
                assert_clean(&nav, NAVIGATOR, check);
                while report.status == Status::Running {
                    report = nav.continue_search(&mut map, seven);
                    assert_clean(&nav, NAVIGATOR, check);
                }
                nav.reachable(&mut map, start, 80, Budget::UNLIMITED);
                assert_clean(&nav, NAVIGATOR, check);
                if let Some((far, _)) = nav.area().last() {
                    nav.path_to(far);
                    assert_clean(&nav, NAVIGATOR, check);
                }
                nav.flee(&mut map, start, &[goal, rng.cell()], 60);
                assert_clean(&nav, NAVIGATOR, check);
            }
        }
    }

    #[test]
    fn navigator_invariant_fires_on_broken_states() {
        use crate::test_support::{assert_clean, assert_fires};

        let mut map = DenseGrid::new(10, 10);
        let mut nav = square();
        nav.find_path(
            &mut map,
            Cell::new(1, 1, 0),
            &[Cell::new(8, 1, 0)],
            Budget::UNLIMITED,
        );
        assert_clean(&nav, NAVIGATOR, check);
        nav.path[3].y += 2;
        assert_fires(&nav, NAVIGATOR, check, "no move");
        nav.path[0] = Cell::new(0, 0, 0);
        assert_fires(&nav, NAVIGATOR, check, "not at the search's start");
        nav.searches += 1;
        assert_fires(&nav, NAVIGATOR, check, "latest number");
        nav.search.bump_expanded_for_test();
        assert_fires(&nav, NAVIGATOR, check, "search: ");
        nav.flee(&mut map, Cell::new(5, 5, 0), &[Cell::new(4, 5, 0)], 40);
        assert_clean(&nav, NAVIGATOR, check);
        nav.flee.as_mut().unwrap().bump_expanded_for_test();
        assert_fires(&nav, NAVIGATOR, check, "flee search: ");
    }

    #[test]
    fn inspect_lists_settings_way_and_searches() {
        use crate::test_support::names;

        let mut map = DenseGrid::new(10, 10);
        let mut nav = square();
        nav.find_path(
            &mut map,
            Cell::new(1, 1, 0),
            &[Cell::new(8, 1, 0)],
            Budget::UNLIMITED,
        );
        let mut want = vec![
            "topology",
            "capacity",
            "searches",
            "last",
            "status",
            "keep_first",
            "smooth_max_extra",
            "start",
            "goals",
            "path_len",
            "path",
            "search",
        ];
        assert_eq!(names(&nav), want);
        nav.flee(&mut map, Cell::new(5, 5, 0), &[Cell::new(4, 5, 0)], 40);
        want.push("flee");
        assert_eq!(names(&nav), want);
    }

    #[test]
    fn continue_on_fresh_navigator_is_idle() {
        let mut map = DenseGrid::new(10, 10);
        let mut nav = square();
        let report = nav.continue_search(&mut map, Budget::UNLIMITED);
        assert_eq!(report.status, Status::Idle);
        assert_eq!(report, Report::default());
    }

    #[test]
    fn budget_cells_stops_and_continues() {
        let mut map = DenseGrid::new(30, 30);
        wall(&mut map, 15, 0, 25);
        let (start, goal) = (Cell::new(1, 1, 0), Cell::new(28, 1, 0));
        let mut whole = square();
        let expected = whole.find_path(&mut map, start, &[goal], Budget::UNLIMITED);
        let mut nav = square();
        let seven = Budget::from(NonZeroUsize::new(7).unwrap());
        let mut report = nav.find_path(&mut map, start, &[goal], seven);
        assert_eq!(report.status, Status::Running);
        while report.status == Status::Running {
            report = nav.continue_search(&mut map, seven);
        }
        assert_eq!(report.status, Status::Found);
        assert_eq!(report.cost, expected.cost);
    }
}
