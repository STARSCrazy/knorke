//! Collision queries (ADR 0026): one read-only contract, [`Query`], that AI, player and later
//! projectiles share, and an own implementation on a grid, [`GridWorld`].
//!
//! Every query reduces to one case: a ray against a rectangle with rounded corners. A shape
//! moving against a target is the same as its centre moving against the Minkowski sum of
//! both, and box ⊕ box is a box, box ⊕ circle a rounded box, circle ⊕ circle a circle (a
//! rounded box with no core). So there is one cast and one overlap test, not one per pair.
//!
//! Deterministic (ADR 0003, 0011): basic arithmetic and `sqrt` only; equal distances are
//! decided by [`Target`] order, overlaps come sorted.

#![no_std]
extern crate alloc;

mod grid;
mod shape;

pub use grid::{GridWorld, IN_WALL, check_in_wall};
pub use shape::Shape;

use alloc::vec::Vec;
use knorke_math::{Ray2, Vec2};

/// A body: the caller's handle, e.g. an actor index. Never a pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Body(pub u32);

/// What a query found. Walls order before bodies, walls by cell, bodies by handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Target {
    /// A wall cell `[x, y]`; cells outside the grid count as walls.
    Wall([i32; 2]),
    /// A body.
    Body(Body),
}

/// The layer bit of walls in a [`Filter`].
pub const WALLS: u32 = 1;

/// Which targets a query sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filter {
    /// Layer bits; walls are [`WALLS`], bodies carry their own.
    pub mask: u32,
    /// A body the query ignores, usually the one asking.
    pub ignore: Option<Body>,
}

impl Filter {
    /// Everything, ignoring nothing.
    pub const ALL: Self = Self {
        mask: u32::MAX,
        ignore: None,
    };

    /// Everything except `body`.
    pub const fn all_but(body: Body) -> Self {
        Self {
            mask: u32::MAX,
            ignore: Some(body),
        }
    }
}

/// The first thing a cast reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// What was hit.
    pub target: Target,
    /// Ray parameter, in units of the direction (0 when starting inside).
    pub t: f32,
    /// Where the ray point (the moving shape's centre) is at `t`.
    pub point: Vec2,
    /// Unit surface normal at the contact; when starting inside, the way out of the nearest
    /// face.
    pub normal: Vec2,
}

/// The query contract (Plan 17.8). Read-only; results go into caller buffers, no callbacks
/// (ADR 0008). A physics engine can stand behind it later (ADR 0026 point 7).
pub trait Query {
    /// First target on `ray` with `t` in `[0, max_t]`.
    fn raycast(&self, ray: &Ray2, max_t: f32, filter: &Filter) -> Option<Hit>;

    /// First target `shape` meets when moved by `dir * t`, `t` in `[0, max_t]`.
    fn shape_cast(&self, shape: &Shape, dir: Vec2, max_t: f32, filter: &Filter) -> Option<Hit>;

    /// All targets `shape` overlaps (touching does not count), sorted. `out` is cleared first.
    fn overlap(&self, shape: &Shape, filter: &Filter, out: &mut Vec<Target>);
}
