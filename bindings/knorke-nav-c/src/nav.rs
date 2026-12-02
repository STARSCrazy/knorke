//! `sx_nav_*`: path search on square and hex grids with levels, and (version 18)
//! `sx_components_*`, the connected parts of a map; see `knorke_nav.h`.
//! Origin: Sagax fab00c0, `crates/sagax-ffi/src/lib.rs` and `crates/sagax-abi/src/convert.rs`.

use std::ffi::c_void;
use std::num::NonZeroUsize;

use knorke_navigation::Cost;
use knorke_navigation::components::Components;
use knorke_navigation::grid::{Cell, CellMap, GridRules, Moves, Preset};
use knorke_navigation::hex::HexLayout;
use knorke_navigation::nav::{Budget, Navigator, Output, Report, Status};
use knorke_navigation::topology::Topology;

use crate::{ERROR_ARGUMENT, count_of, create, destroy, guarded, slice_mut, slice_of, to_i32};

/// `SX_GRID_SQUARE`.
pub const GRID_SQUARE: u32 = 0;
/// `SX_GRID_HEX_ODD_R`: pointy top, odd rows shifted right.
pub const GRID_HEX_ODD_R: u32 = 1;
/// `SX_GRID_HEX_EVEN_R`.
pub const GRID_HEX_EVEN_R: u32 = 2;
/// `SX_GRID_HEX_ODD_Q`: flat top, odd columns shifted down.
pub const GRID_HEX_ODD_Q: u32 = 3;
/// `SX_GRID_HEX_EVEN_Q`.
pub const GRID_HEX_EVEN_Q: u32 = 4;
/// `SX_FOUR_WAYS`: square, straight moves only.
pub const FOUR_WAYS: u32 = 1;
/// `SX_CUT_CORNERS`: square, diagonal past a blocked side neighbour.
pub const CUT_CORNERS: u32 = 2;
/// `SX_PRESET_OCTILE`: straight 10, diagonal 14.
pub const PRESET_OCTILE: u32 = 1;
/// `SX_PRESET_TABLETOP`: straight 1, diagonal 1.
pub const PRESET_TABLETOP: u32 = 2;
/// `SX_IDLE`.
pub const IDLE: i32 = 0;
/// `SX_RUNNING`: budget used up, best way so far written.
pub const RUNNING: i32 = 1;
/// `SX_FOUND`.
pub const FOUND: i32 = 2;
/// `SX_PARTIAL`: goal unreachable, way to the closest cell.
pub const PARTIAL: i32 = 3;
/// `SX_UNREACHABLE`: nothing closer than the start.
pub const UNREACHABLE: i32 = 4;
/// `SX_DONE`: area complete (not returned by this subset).
pub const DONE: i32 = 5;
/// `SX_OUT_CELLS`.
pub const OUT_CELLS: u32 = 0;
/// `SX_OUT_TURNS`.
pub const OUT_TURNS: u32 = 1;
/// `SX_OUT_SMOOTH`.
pub const OUT_SMOOTH: u32 = 2;
/// `SX_ANY_LEVEL`.
pub const ANY_LEVEL: i32 = knorke_navigation::nav::ANY_LEVEL;

/// `sx_step_fn`.
pub type StepFn = unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, i32) -> i32;
/// `sx_move_cost_fn`.
pub type MoveCostFn = unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, i32, i32) -> i32;
/// `sx_steps_fn`.
pub type StepsFn = unsafe extern "C" fn(*mut c_void, i32, i32, i32, i32, i32, *const i32, *mut i32);

/// `sx_point`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxPoint {
    /// Column.
    pub x: i32,
    /// Row.
    pub y: i32,
    /// Level.
    pub level: i32,
}

impl SxPoint {
    /// A point.
    pub const fn new(x: i32, y: i32, level: i32) -> Self {
        Self { x, y, level }
    }

    fn cell(self) -> Cell {
        Cell::new(self.x, self.y, self.level)
    }

    fn of(cell: Cell) -> Self {
        Self::new(cell.x, cell.y, cell.level)
    }
}

/// `sx_map`: the game's map as callbacks.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SxMap {
    /// Required: the level a move arrives on, or -1.
    pub step: Option<StepFn>,
    /// Moves off the start cell; NULL: `step`.
    pub start_step: Option<StepFn>,
    /// Extra move cost, -1 forbids; NULL: none.
    pub move_cost: Option<MoveCostFn>,
    /// All neighbours at once; NULL: `step` per neighbour.
    pub steps: Option<StepsFn>,
    /// Passed to all callbacks.
    pub context: *mut c_void,
}

/// `sx_rules`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxRules {
    /// `SX_GRID_*`.
    pub grid: u32,
    /// `SX_FOUR_WAYS`, `SX_CUT_CORNERS` (square only).
    pub flags: u32,
    /// Cost of a straight move (hex: of every move), > 0.
    pub cost_straight: i32,
    /// Cost of a diagonal move (square only), > 0.
    pub cost_diagonal: i32,
    /// Cells one search may touch, > 0; reserved by `sx_nav_new`.
    pub node_capacity: i32,
    /// Largest extra move cost smoothing may cross.
    pub smooth_max_extra: i32,
}

/// `sx_result`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxResult {
    /// `SX_IDLE` ... `SX_DONE`.
    pub status: i32,
    /// Cells of the whole way, start included, also when fewer were written.
    pub cells: i32,
    /// Cost of the way.
    pub cost: i32,
    /// Cells expanded since the search began.
    pub expanded: i32,
    /// 1 if `node_capacity` was too small.
    pub node_limit_hit: i32,
}

impl SxResult {
    fn of(report: Report) -> Self {
        Self {
            status: match report.status {
                Status::Idle => IDLE,
                Status::Running => RUNNING,
                Status::Found => FOUND,
                Status::Partial => PARTIAL,
                Status::Unreachable => UNREACHABLE,
                Status::Done => DONE,
            },
            cells: to_i32(report.cells),
            cost: to_i32(report.cost),
            expanded: to_i32(report.expanded),
            node_limit_hit: i32::from(report.node_limit_hit),
        }
    }
}

/// The game's map, seen through the callbacks of an `sx_map` (contract point 5).
struct CallbackMap {
    map: SxMap,
    step: StepFn,
}

impl CallbackMap {
    /// `None` for a NULL map or a NULL `step`.
    ///
    /// # Safety
    /// `map` is NULL or valid (contract point 2).
    unsafe fn new(map: *const SxMap) -> Option<Self> {
        // SAFETY: NULL or a valid `sx_map` (caller, point 2); copied out.
        let map = *unsafe { map.as_ref() }?;
        Some(Self {
            step: map.step?,
            map,
        })
    }

    fn call(&self, f: StepFn, from: Cell, dx: i32, dy: i32) -> Option<i32> {
        // SAFETY: the callbacks and context are valid for the call (contract point 5).
        let level = unsafe { f(self.map.context, from.x, from.y, from.level, dx, dy) };
        (level >= 0).then_some(level)
    }

    fn step_fn(&self, from_start: bool) -> StepFn {
        match self.map.start_step {
            Some(f) if from_start => f,
            _ => self.step,
        }
    }
}

impl CellMap for CallbackMap {
    fn step(&mut self, from: Cell, dx: i32, dy: i32) -> Option<i32> {
        self.call(self.step, from, dx, dy)
    }

    fn start_step(&mut self, from: Cell, dx: i32, dy: i32) -> Option<i32> {
        self.call(self.step_fn(true), from, dx, dy)
    }

    fn move_cost(&mut self, from: Cell, to: Cell) -> Option<Cost> {
        let Some(f) = self.map.move_cost else {
            return Some(0);
        };
        // SAFETY: the callbacks and context are valid for the call (contract point 5).
        let extra = unsafe {
            f(
                self.map.context,
                from.x,
                from.y,
                from.level,
                to.x,
                to.y,
                to.level,
            )
        };
        Cost::try_from(extra).ok()
    }

    /// One `steps` call for all neighbours when the game gives it; else `step` per offset.
    fn steps(
        &mut self,
        from: Cell,
        from_start: bool,
        offsets: &[(i32, i32)],
        out: &mut [Option<i32>],
    ) {
        // The core asks at most 8 neighbours; fixed arrays keep this call allocation free.
        let count = offsets.len().min(out.len()).min(8);
        let Some(f) = self.map.steps else {
            let step = self.step_fn(from_start);
            for (o, &(dx, dy)) in out.iter_mut().zip(&offsets[..count]) {
                *o = self.call(step, from, dx, dy);
            }
            return;
        };
        let mut flat = [0i32; 16];
        for (pair, &(dx, dy)) in flat
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(&offsets[..count])
        {
            *pair = [dx, dy];
        }
        let mut levels = [-1i32; 8];
        // SAFETY: valid callback (contract point 5); `flat` holds `count` pairs and
        // `levels` room for `count` answers, both live through the call.
        unsafe {
            f(
                self.map.context,
                from.x,
                from.y,
                from.level,
                i32::from(from_start),
                count as i32,
                flat.as_ptr(),
                levels.as_mut_ptr(),
            );
        }
        for (o, &level) in out.iter_mut().zip(&levels[..count]) {
            *o = (level >= 0).then_some(level);
        }
    }
}

/// The topology of valid rules; `None` for an unknown grid or a cost below 1.
fn topology(rules: &SxRules) -> Option<Topology> {
    let positive = |v: i32| Cost::try_from(v).ok().filter(|&c| c > 0);
    let straight = positive(rules.cost_straight)?;
    let layout = match rules.grid {
        GRID_SQUARE => {
            return Some(Topology::Square(GridRules {
                moves: if rules.flags & FOUR_WAYS != 0 {
                    Moves::Four
                } else {
                    Moves::Eight
                },
                cut_corners: rules.flags & CUT_CORNERS != 0,
                straight,
                diagonal: positive(rules.cost_diagonal)?,
            }));
        }
        GRID_HEX_ODD_R => HexLayout::OddR,
        GRID_HEX_EVEN_R => HexLayout::EvenR,
        GRID_HEX_ODD_Q => HexLayout::OddQ,
        GRID_HEX_EVEN_Q => HexLayout::EvenQ,
        _ => return None,
    };
    Some(Topology::Hex {
        layout,
        step_cost: straight,
    })
}

/// `sx_rules_default`: rules for `grid` with the costs of `preset`, no flags, node capacity
/// 32768, smoothing only over cells without extra cost. Returns 0, or `SX_ERROR_ARGUMENT`
/// for an unknown grid or preset or a NULL `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_rules_default(grid: u32, preset: u32, out: *mut SxRules) -> i32 {
    let preset = match preset {
        PRESET_OCTILE => Preset::Octile,
        PRESET_TABLETOP => Preset::Tabletop,
        _ => return ERROR_ARGUMENT,
    };
    let rules = SxRules {
        grid,
        flags: 0,
        cost_straight: to_i32(preset.straight()),
        cost_diagonal: to_i32(preset.diagonal()),
        node_capacity: 32768,
        smooth_max_extra: 0,
    };
    // SAFETY: NULL or valid for writing (contract point 3).
    let (Some(_), Some(out)) = (topology(&rules), unsafe { out.as_mut() }) else {
        return ERROR_ARGUMENT;
    };
    *out = rules;
    0
}

/// `sx_nav`: a navigator and a goal buffer, both reserved at creation.
pub struct SxNav {
    nav: Navigator,
    goals: Vec<Cell>,
}

/// Goals reserved up front; more grow the buffer once. 16 is where the core stops
/// estimating per goal, so hosts rarely pass more.
const RESERVED_GOALS: usize = 16;

/// `sx_nav_new`: NULL if the rules are NULL or invalid (unknown grid, cost or capacity
/// below 1, negative `smooth_max_extra`). Reserves the search for `node_capacity` cells.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_nav_new(rules: *const SxRules) -> *mut SxNav {
    // SAFETY: NULL or a valid `sx_rules` (contract point 2); copied out.
    let Some(rules) = (unsafe { rules.as_ref() }).copied() else {
        return std::ptr::null_mut();
    };
    create(|| {
        let topology = topology(&rules)?;
        let capacity = usize::try_from(rules.node_capacity)
            .ok()
            .filter(|&c| c > 0)?;
        let mut nav = Navigator::new(topology, capacity);
        nav.set_smooth_max_extra(Cost::try_from(rules.smooth_max_extra).ok()?);
        Some(SxNav {
            nav,
            goals: Vec::with_capacity(RESERVED_GOALS),
        })
    })
}

/// `sx_nav_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_nav_free(nav: *mut SxNav) {
    // SAFETY: NULL or from `sx_nav_new`, not used again (contract point 1).
    unsafe { destroy(nav) }
}

/// `sx_nav_find_path`: searches from `start` to the cheapest of `goal_count` goals, expanding
/// at most `budget` cells (0: unlimited), and writes the way as `output` into `points`
/// (start first; `max_points` counts the start). Returns the number of points written, or
/// `SX_ERROR_*`; how the search ended is in `result` (may be NULL).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_nav_find_path(
    nav: *mut SxNav,
    map: *const SxMap,
    start: SxPoint,
    goals: *const SxPoint,
    goal_count: i32,
    budget: i32,
    output: u32,
    points: *mut SxPoint,
    max_points: i32,
    result: *mut SxResult,
) -> i32 {
    // SAFETY: NULL or a live handle (contract point 1); NULL or a valid map (point 2).
    let (Some(s), Some(mut map)) = (unsafe { nav.as_mut() }, unsafe { CallbackMap::new(map) })
    else {
        return ERROR_ARGUMENT;
    };
    let budget = match budget {
        0 => Some(Budget::Unlimited),
        b => usize::try_from(b)
            .ok()
            .and_then(NonZeroUsize::new)
            .map(Budget::Cells),
    };
    let output = match output {
        OUT_CELLS => Some(Output::Cells),
        OUT_TURNS => Some(Output::Turns),
        OUT_SMOOTH => Some(Output::Smooth),
        _ => None,
    };
    let (Some(budget), Some(output), Some(goal_count), Some(max_points)) = (
        budget,
        output,
        count_of(goals, goal_count),
        count_of(points, max_points),
    ) else {
        return ERROR_ARGUMENT;
    };
    guarded(|| {
        // The goals are copied before `points` is borrowed, so the two never alias here.
        s.goals.clear();
        // SAFETY: `goal_count` points at `goals` (contract point 4).
        let given = unsafe { slice_of(goals, goal_count) };
        s.goals.extend(given.iter().map(|p| p.cell()));
        let report = s.nav.find_path(&mut map, start.cell(), &s.goals, budget);
        // SAFETY: NULL or valid for writing (contract point 3).
        if let Some(result) = unsafe { result.as_mut() } {
            *result = SxResult::of(report);
        }
        // With `start_step` the walker is off the cell's middle: keep the first move.
        s.nav.set_keep_first(map.map.start_step.is_some());
        let way = s.nav.output(&mut map, output);
        // SAFETY: room for `max_points` points, not overlapping the inputs (points 4, 6).
        let out = unsafe { slice_mut(points, max_points) };
        for (o, &cell) in out.iter_mut().zip(way) {
            *o = SxPoint::of(cell);
        }
        to_i32(way.len().min(max_points))
    })
}

/// `sx_components` (version 18): the connected parts of a bounded map.
pub type SxComponents = Components;

/// `sx_components_new` (version 18): NULL if a size is below 1 or the box holds more than
/// 2^32 - 1 cells. Reserves one label per cell.
#[unsafe(no_mangle)]
pub extern "C" fn sx_components_new(width: i32, height: i32, levels: i32) -> *mut SxComponents {
    create(|| Components::new(width, height, levels))
}

/// `sx_components_free` (version 18).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_components_free(components: *mut SxComponents) {
    // SAFETY: NULL or from `sx_components_new`, not used again (contract point 1).
    unsafe { destroy(components) }
}

/// `sx_components_build` (version 18): labels the parts by the moves of `map` under `rules`
/// (grid, flags, costs; `node_capacity` and `smooth_max_extra` are not used). Returns 0 or
/// `SX_ERROR_ARGUMENT`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_components_build(
    components: *mut SxComponents,
    rules: *const SxRules,
    map: *const SxMap,
) -> i32 {
    // SAFETY: NULL or a live handle (points 1, 6); NULL or valid rules and map (point 2).
    let (Some(c), Some(rules), Some(mut map)) = (
        unsafe { components.as_mut() },
        unsafe { rules.as_ref() },
        unsafe { CallbackMap::new(map) },
    ) else {
        return ERROR_ARGUMENT;
    };
    let Some(topology) = topology(rules) else {
        return ERROR_ARGUMENT;
    };
    guarded(|| {
        c.build(topology, &mut map);
        0
    })
}

/// `sx_components_may_reach` (version 18): 0 if `to` surely cannot be reached from `from`,
/// 1 if it may; `to.level` `SX_ANY_LEVEL` for any level.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_components_may_reach(
    components: *mut SxComponents,
    from: SxPoint,
    to: SxPoint,
) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(c) = (unsafe { components.as_ref() }) else {
        return ERROR_ARGUMENT;
    };
    i32::from(c.may_reach(from.cell(), to.cell()))
}

/// `sx_components_part` (version 18): the part of `cell` (equal numbers: the same part),
/// `SX_ERROR_ARGUMENT` for NULL or a cell outside the box.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_components_part(components: *mut SxComponents, cell: SxPoint) -> i64 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(c) = (unsafe { components.as_ref() }) else {
        return i64::from(ERROR_ARGUMENT);
    };
    c.part(cell.cell())
        .map_or(i64::from(ERROR_ARGUMENT), i64::from)
}
