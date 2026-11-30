//! Where a rectangular grid lies in the world (ADR 0032): the one mapping between [`Tile`]
//! (grid units, cell `(x, y)` covers `[x, x+1) × [y, y+1)`) and [`World2`].

use crate::{Affine2, At, IVec2, Tile, Transform2, Vec2, World2};

/// An axis-aligned rectangular grid in the world: the world corner of cell `(0, 0)` and the
/// world size of one cell per axis. Every module that puts a grid into the world (collision,
/// light, a game's map) takes one of these instead of its own cell size, so cell centres and
/// rounding agree everywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct GridFrame {
    /// World position of the corner of cell `(0, 0)` where `x` and `y` are smallest.
    pub origin: Vec2,
    /// World size of one cell per axis; finite and > 0 (a negative axis would mirror the
    /// grid, which no module expects).
    pub cell_size: Vec2,
}

impl Default for GridFrame {
    fn default() -> Self {
        Self::UNIT
    }
}

impl GridFrame {
    /// One world unit per cell, cell `(0, 0)` at the world origin: grid and world coincide.
    pub const UNIT: Self = Self {
        origin: Vec2::ZERO,
        cell_size: Vec2::new(1.0, 1.0),
    };

    /// Square cells `cell` world units wide, cell `(0, 0)` at `origin`.
    pub const fn square(origin: Vec2, cell: f32) -> Self {
        Self {
            origin,
            cell_size: Vec2::new(cell, cell),
        }
    }

    /// `true` if both cell sizes are finite and > 0.
    pub fn is_valid(&self) -> bool {
        let ok = |v: f32| v.is_finite() && v > 0.0;
        ok(self.cell_size.x)
            && ok(self.cell_size.y)
            && self.origin.x.is_finite()
            && self.origin.y.is_finite()
    }

    /// The mapping grid units → world.
    pub fn to_world(&self) -> Transform2<Tile, World2> {
        Transform2::new(Affine2 {
            x_axis: Vec2::new(self.cell_size.x, 0.0),
            y_axis: Vec2::new(0.0, self.cell_size.y),
            translation: self.origin,
        })
    }

    /// A point in grid units as a world point.
    pub fn world(&self, p: At<Tile, Vec2>) -> At<World2, Vec2> {
        At::new(Vec2::new(
            self.origin.x + p.value.x * self.cell_size.x,
            self.origin.y + p.value.y * self.cell_size.y,
        ))
    }

    /// A world point in grid units.
    pub fn tile(&self, p: At<World2, Vec2>) -> At<Tile, Vec2> {
        At::new(Vec2::new(
            (p.value.x - self.origin.x) / self.cell_size.x,
            (p.value.y - self.origin.y) / self.cell_size.y,
        ))
    }

    /// The world centre of `cell`.
    pub fn center(&self, cell: At<Tile, IVec2>) -> At<World2, Vec2> {
        self.world(At::new(Vec2::new(
            cell.value.x as f32 + 0.5,
            cell.value.y as f32 + 0.5,
        )))
    }

    /// The world corner of `cell` where `x` and `y` are smallest.
    pub fn corner(&self, cell: At<Tile, IVec2>) -> At<World2, Vec2> {
        self.world(At::new(Vec2::new(cell.value.x as f32, cell.value.y as f32)))
    }

    /// The cell that contains world point `p` (rounded down, also left of and above the
    /// origin). A point on a shared edge belongs to the cell with the larger index.
    pub fn cell_of(&self, p: At<World2, Vec2>) -> At<Tile, IVec2> {
        let t = self.tile(p).value;
        At::new(IVec2::new(
            libm::floorf(t.x) as i32,
            libm::floorf(t.y) as i32,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(x: i32, y: i32) -> At<Tile, IVec2> {
        At::new(IVec2::new(x, y))
    }

    #[test]
    fn centres_and_cells_agree_with_the_transform() {
        let f = GridFrame {
            origin: Vec2::new(10.0, -4.0),
            cell_size: Vec2::new(2.0, 0.5),
        };
        assert!(f.is_valid());
        let c = f.center(cell(3, -2));
        assert_eq!(c.raw(), Vec2::new(17.0, -4.75));
        assert_eq!(f.cell_of(c), cell(3, -2));
        assert_eq!(f.corner(cell(3, -2)).raw(), Vec2::new(16.0, -5.0));
        let via = f.to_world().point(At::new(Vec2::new(3.5, -1.5)));
        assert_eq!(via, c);
        // Left of the origin rounds down, a shared edge belongs to the larger cell.
        assert_eq!(f.cell_of(At::new(Vec2::new(9.9, -4.0))), cell(-1, 0));
        assert_eq!(f.cell_of(At::new(Vec2::new(12.0, -3.5))), cell(1, 1));
    }

    #[test]
    fn unit_frame_is_the_identity_and_bad_sizes_are_invalid() {
        let f = GridFrame::default();
        assert_eq!(f.center(cell(0, 0)).raw(), Vec2::new(0.5, 0.5));
        assert_eq!(f.cell_of(At::new(Vec2::new(-0.25, 7.0))), cell(-1, 7));
        assert!(!GridFrame::square(Vec2::ZERO, 0.0).is_valid());
        assert!(!GridFrame::square(Vec2::ZERO, f32::NAN).is_valid());
        assert!(!GridFrame::square(Vec2::ZERO, -1.0).is_valid());
    }
}
