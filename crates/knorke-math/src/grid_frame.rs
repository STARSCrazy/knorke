//! Where a rectangular grid lies in the world (ADR 0032): the one mapping between [`Tile`]
//! (grid units, cell `(x, y)` covers `[x, x+1) × [y, y+1)`) and [`World2`], and its 3D
//! counterpart [`GridFrame3`] between [`Voxel`] and [`World3`].

use crate::{Affine2, At, IVec2, IVec3, Tile, Transform2, Vec2, Vec3, Voxel, World2, World3};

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

/// An axis-aligned box grid in the 3D world: the world corner of voxel `(0, 0, 0)` and the
/// world size of one voxel per axis. The 3D counterpart of [`GridFrame`]; every module that
/// puts a voxel grid into the world takes one of these instead of its own cell size.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct GridFrame3 {
    /// World position of the corner of voxel `(0, 0, 0)` where `x`, `y` and `z` are smallest.
    pub origin: Vec3,
    /// World size of one voxel per axis; finite and > 0.
    pub cell_size: Vec3,
}

impl Default for GridFrame3 {
    fn default() -> Self {
        Self::UNIT
    }
}

impl GridFrame3 {
    /// One world unit per voxel, voxel `(0, 0, 0)` at the world origin.
    pub const UNIT: Self = Self {
        origin: Vec3::ZERO,
        cell_size: Vec3::new(1.0, 1.0, 1.0),
    };

    /// Cubic voxels `cell` world units wide, voxel `(0, 0, 0)` at `origin`.
    pub const fn cube(origin: Vec3, cell: f32) -> Self {
        Self {
            origin,
            cell_size: Vec3::new(cell, cell, cell),
        }
    }

    /// `true` if all cell sizes are finite and > 0 and the origin is finite.
    pub fn is_valid(&self) -> bool {
        let ok = |v: f32| v.is_finite() && v > 0.0;
        ok(self.cell_size.x)
            && ok(self.cell_size.y)
            && ok(self.cell_size.z)
            && self.origin.x.is_finite()
            && self.origin.y.is_finite()
            && self.origin.z.is_finite()
    }

    /// `true` if all three cell sizes are equal (cubic voxels).
    pub fn is_cubic(&self) -> bool {
        self.cell_size.x == self.cell_size.y && self.cell_size.y == self.cell_size.z
    }

    /// The horizontal (XY) grid of this frame, for 2D grids laid over the same ground plane.
    pub fn plane(&self) -> GridFrame {
        GridFrame {
            origin: Vec2::new(self.origin.x, self.origin.y),
            cell_size: Vec2::new(self.cell_size.x, self.cell_size.y),
        }
    }

    /// A point in grid units as a world point.
    pub fn world(&self, p: At<Voxel, Vec3>) -> At<World3, Vec3> {
        At::new(Vec3::new(
            self.origin.x + p.value.x * self.cell_size.x,
            self.origin.y + p.value.y * self.cell_size.y,
            self.origin.z + p.value.z * self.cell_size.z,
        ))
    }

    /// A world point in grid units.
    pub fn voxel(&self, p: At<World3, Vec3>) -> At<Voxel, Vec3> {
        At::new(Vec3::new(
            (p.value.x - self.origin.x) / self.cell_size.x,
            (p.value.y - self.origin.y) / self.cell_size.y,
            (p.value.z - self.origin.z) / self.cell_size.z,
        ))
    }

    /// The world centre of `cell`.
    pub fn center(&self, cell: At<Voxel, IVec3>) -> At<World3, Vec3> {
        self.world(At::new(cell.value.as_vec3() + Vec3::splat(0.5)))
    }

    /// The world corner of `cell` where `x`, `y` and `z` are smallest.
    pub fn corner(&self, cell: At<Voxel, IVec3>) -> At<World3, Vec3> {
        self.world(At::new(cell.value.as_vec3()))
    }

    /// The voxel that contains world point `p` (rounded down, also below the origin). A
    /// point on a shared face belongs to the voxel with the larger index.
    pub fn cell_of(&self, p: At<World3, Vec3>) -> At<Voxel, IVec3> {
        let t = self.voxel(p).value;
        At::new(IVec3::new(
            libm::floorf(t.x) as i32,
            libm::floorf(t.y) as i32,
            libm::floorf(t.z) as i32,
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

    #[test]
    fn voxel_frame_matches_the_planar_frame() {
        let f = GridFrame3 {
            origin: Vec3::new(10.0, -4.0, 2.0),
            cell_size: Vec3::new(2.0, 0.5, 1.0),
        };
        assert!(f.is_valid() && !f.is_cubic());
        let v = |x, y, z| At::<Voxel, IVec3>::new(IVec3::new(x, y, z));
        let c = f.center(v(3, -2, 1));
        assert_eq!(c.raw(), Vec3::new(17.0, -4.75, 3.5));
        assert_eq!(f.cell_of(c), v(3, -2, 1));
        assert_eq!(f.corner(v(3, -2, 1)).raw(), Vec3::new(16.0, -5.0, 3.0));
        assert_eq!(f.cell_of(At::new(Vec3::new(9.9, -4.0, 1.99))), v(-1, 0, -1));
        let p = f.plane();
        assert_eq!(p.center(cell(3, -2)).raw(), Vec2::new(17.0, -4.75));
        assert!(GridFrame3::cube(Vec3::ZERO, 0.25).is_cubic());
        assert!(!GridFrame3::cube(Vec3::ZERO, f32::NAN).is_valid());
    }
}
