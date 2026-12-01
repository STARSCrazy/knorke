//! A small game map answered through C-style callbacks, as Syndicate does, and through
//! `CellMap` for the same answers straight from Rust.
// Shared by several test binaries; each uses only part of it.
#![allow(dead_code)]

use std::ffi::c_void;

use knorke_nav::{SxMap, SxPoint};
use knorke_navigation::Cost;
use knorke_navigation::grid::{Cell, CellMap};

/// Cells on levels, blocked cells, stairs between two neighbours and extra move costs.
pub(crate) struct Grid {
    width: i32,
    height: i32,
    levels: i32,
    blocked: Vec<bool>,
    extra: Vec<i32>,
    /// A move from the first toward the second cell arrives on the second's level, and back.
    stairs: Vec<(SxPoint, SxPoint)>,
}

impl Grid {
    pub(crate) fn new(width: i32, height: i32, levels: i32) -> Self {
        let n = (width * height * levels) as usize;
        Self {
            width,
            height,
            levels,
            blocked: vec![false; n],
            extra: vec![0; n],
            stairs: Vec::new(),
        }
    }

    fn slot(&self, x: i32, y: i32, level: i32) -> Option<usize> {
        let inside = (0..self.width).contains(&x)
            && (0..self.height).contains(&y)
            && (0..self.levels).contains(&level);
        inside.then(|| ((level * self.height + y) * self.width + x) as usize)
    }

    pub(crate) fn block(&mut self, x: i32, y: i32, level: i32) {
        let i = self.slot(x, y, level).expect("cell on the grid");
        self.blocked[i] = true;
    }

    /// Extra cost of entering the cell.
    pub(crate) fn set_extra(&mut self, x: i32, y: i32, level: i32, cost: i32) {
        let i = self.slot(x, y, level).expect("cell on the grid");
        self.extra[i] = cost;
    }

    pub(crate) fn stair(&mut self, a: SxPoint, b: SxPoint) {
        self.stairs.push((a, b));
    }

    /// `sx_step_fn`'s answer: the level arrived on, or -1.
    pub(crate) fn answer(&self, x: i32, y: i32, level: i32, dx: i32, dy: i32) -> i32 {
        let (tx, ty) = (x + dx, y + dy);
        let from = SxPoint::new(x, y, level);
        let to_level = self
            .stairs
            .iter()
            .find_map(|&(a, b)| {
                if a == from && (b.x, b.y) == (tx, ty) {
                    Some(b.level)
                } else if b == from && (a.x, a.y) == (tx, ty) {
                    Some(a.level)
                } else {
                    None
                }
            })
            .unwrap_or(level);
        match self.slot(tx, ty, to_level) {
            Some(i) if !self.blocked[i] => to_level,
            _ => -1,
        }
    }

    fn extra_into(&self, x: i32, y: i32, level: i32) -> i32 {
        self.slot(x, y, level).map_or(-1, |i| self.extra[i])
    }

    /// The `sx_map` of this grid; valid while the grid lives and does not move.
    pub(crate) fn map(&mut self, with_costs: bool) -> SxMap {
        SxMap {
            step: Some(step),
            start_step: None,
            move_cost: with_costs.then_some(move_cost as knorke_nav::MoveCostFn),
            steps: None,
            context: (self as *mut Self).cast::<c_void>(),
        }
    }
}

/// `sx_step_fn` over a [`Grid`].
unsafe extern "C" fn step(ctx: *mut c_void, x: i32, y: i32, level: i32, dx: i32, dy: i32) -> i32 {
    // SAFETY: `ctx` is the live grid `Grid::map` was made from.
    let grid = unsafe { &*ctx.cast::<Grid>() };
    grid.answer(x, y, level, dx, dy)
}

/// `sx_move_cost_fn` over a [`Grid`]: the extra cost of the cell entered.
unsafe extern "C" fn move_cost(
    ctx: *mut c_void,
    _x: i32,
    _y: i32,
    _level: i32,
    to_x: i32,
    to_y: i32,
    to_level: i32,
) -> i32 {
    // SAFETY: `ctx` is the live grid `Grid::map` was made from.
    let grid = unsafe { &*ctx.cast::<Grid>() };
    grid.extra_into(to_x, to_y, to_level)
}

impl CellMap for Grid {
    fn step(&mut self, from: Cell, dx: i32, dy: i32) -> Option<i32> {
        let level = self.answer(from.x, from.y, from.level, dx, dy);
        (level >= 0).then_some(level)
    }

    fn move_cost(&mut self, _from: Cell, to: Cell) -> Option<Cost> {
        Cost::try_from(self.extra_into(to.x, to.y, to.level)).ok()
    }
}
