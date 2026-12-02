//! [`Components`]: the connected parts of a bounded grid, for a quick and sure
//! "unreachable" before a search runs.
//!
//! A search toward a goal nobody can reach expands every cell it can reach before it
//! gives up; a small budget only stops it early without an answer. Labelling the map's
//! parts once (union-find over every move, in either direction) answers in one lookup
//! when two cells lie in different parts: then no way joins them. The reverse does not
//! hold: in one part, one-way moves can still block the way, and the search tells.
//!
//! Moves out of a cell nobody can enter (a wall cell, say) are left out: a walker never
//! stands there, and joining both sides of a wall through it would make the wall useless
//! here. Such a cell is a part of its own, and a question starting there answers "maybe".
//!
//! The parts are built from the map, not kept as simulation state: no snapshot. Rebuild
//! them when the map changes for good (a door opens, a wall is blown away); passing
//! creatures and danger costs belong out of the map given here.
//!
//! ```
//! use knorke_navigation::components::Components;
//! use knorke_navigation::grid::{Cell, DenseGrid, GridRules, Preset};
//! use knorke_navigation::topology::Topology;
//!
//! let mut map = DenseGrid::new(5, 3);
//! for y in 0..3 {
//!     map.set(2, y, DenseGrid::BLOCKED);
//! }
//! let mut parts = Components::new(5, 3, 1).unwrap();
//! parts.build(Topology::Square(GridRules::preset(Preset::Octile)), &mut map);
//! assert!(!parts.may_reach(Cell::new(0, 0, 0), Cell::new(4, 2, 0)));
//! assert!(parts.may_reach(Cell::new(0, 0, 0), Cell::new(1, 2, 0)));
//! ```

use crate::grid::{Cell, CellMap};
use crate::search::{Cost, Graph};
use crate::topology::Topology;

/// The connected parts of a grid of `width` x `height` cells on `levels` levels
/// (x in `0..width`, y in `0..height`, level in `0..levels`). Memory for every cell is
/// reserved by [`Components::new`]; [`Components::build`] allocates nothing.
#[derive(Clone, Debug)]
pub struct Components {
    width: i32,
    height: i32,
    levels: i32,
    /// Union-find parents; after `build` every entry is its part's root.
    parent: Vec<u32>,
    /// Some move enters the cell.
    enterable: Vec<bool>,
    neighbours: Vec<(Cell, Cost)>,
}

impl Components {
    /// Room for the box; `None` if a size is below 1 or the cells do not fit `u32`.
    /// Before the first [`build`](Components::build) every cell is its own part.
    pub fn new(width: i32, height: i32, levels: i32) -> Option<Self> {
        if width < 1 || height < 1 || levels < 1 {
            return None;
        }
        let cells = u64::from(width.unsigned_abs())
            * u64::from(height.unsigned_abs())
            * u64::from(levels.unsigned_abs());
        let cells = u32::try_from(cells).ok()?;
        Some(Self {
            width,
            height,
            levels,
            parent: (0..cells).collect(),
            enterable: vec![true; cells as usize],
            // A cell has at most 8 moves on its level plus stairs; grows at warm-up only.
            neighbours: Vec::with_capacity(16),
        })
    }

    /// Index of `cell`, `None` outside the box.
    fn index(&self, c: Cell) -> Option<usize> {
        let inside = (0..self.width).contains(&c.x)
            && (0..self.height).contains(&c.y)
            && (0..self.levels).contains(&c.level);
        // Inside the box every factor is non-negative and the product fits u32 (new).
        inside.then(|| ((c.level * self.height + c.y) * self.width + c.x) as usize)
    }

    /// Root of `i`, halving the path on the way.
    fn find(&mut self, mut i: usize) -> u32 {
        while self.parent[i] as usize != i {
            let up = self.parent[self.parent[i] as usize];
            self.parent[i] = up;
            i = up as usize;
        }
        i as u32
    }

    /// Labels the parts by the moves `topology` makes on `map`: two cells share a part
    /// when a chain of moves joins them, in either direction. Moves that leave the box
    /// are ignored, so the box must hold every cell a walker can enter. A move the map's
    /// `move_cost` forbids counts as missing. Asks every cell's moves twice (first which
    /// cells can be entered, then the parts). Allocates nothing.
    pub fn build<M: CellMap>(&mut self, topology: Topology, map: M) {
        for (i, p) in self.parent.iter_mut().enumerate() {
            *p = i as u32;
        }
        self.enterable.fill(false);
        let mut graph = topology.graph(map, None);
        let mut out = std::mem::take(&mut self.neighbours);
        for pass in 0..2 {
            for level in 0..self.levels {
                for y in 0..self.height {
                    for x in 0..self.width {
                        let cell = Cell::new(x, y, level);
                        let Some(i) = self.index(cell) else { continue };
                        if pass == 1 && !self.enterable[i] {
                            continue;
                        }
                        out.clear();
                        graph.neighbors(cell, &mut out);
                        for &(n, _) in &out {
                            let Some(j) = self.index(n) else { continue };
                            if pass == 0 {
                                self.enterable[j] = true;
                            } else {
                                self.union(i, j);
                            }
                        }
                    }
                }
            }
        }
        self.neighbours = out;
        for i in 0..self.parent.len() {
            let root = self.find(i);
            self.parent[i] = root;
        }
    }

    /// Joins the parts of `i` and `j`. The smaller root wins, so the labels do not depend
    /// on the order of the moves.
    fn union(&mut self, i: usize, j: usize) {
        let (a, b) = (self.find(i), self.find(j));
        if a < b {
            self.parent[b as usize] = a;
        } else if b < a {
            self.parent[a as usize] = b;
        }
    }

    /// The part of `cell` (the smallest cell index in it), `None` outside the box.
    pub fn part(&self, cell: Cell) -> Option<u32> {
        self.index(cell).map(|i| self.parent[i])
    }

    /// `false` if `to` surely cannot be reached from `from`: they lie in different parts,
    /// `to` cannot be entered, or one is outside the box. `true` only means "maybe"
    /// (one-way moves, a `move_cost` that forbids more than at build time, or a `from`
    /// nobody can enter); the search tells. A level of `to` below 0 means any level, as a
    /// search goal does.
    pub fn may_reach(&self, from: Cell, to: Cell) -> bool {
        let Some(i) = self.index(from) else {
            return false;
        };
        let reaches = |to: Cell| {
            self.index(to).is_some_and(|j| {
                j == i
                    || (self.enterable[j]
                        && (!self.enterable[i] || self.parent[j] == self.parent[i]))
            })
        };
        if to.level >= 0 {
            return reaches(to);
        }
        (0..self.levels).any(|level| reaches(Cell::new(to.x, to.y, level)))
    }

    /// The box: width, height, levels.
    pub fn size(&self) -> (i32, i32, i32) {
        (self.width, self.height, self.levels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{DenseGrid, GridRules, Preset};
    use knorke_grid::HexLayout;

    const BLOCKED: Cost = DenseGrid::BLOCKED;

    fn square() -> Topology {
        Topology::Square(GridRules::preset(Preset::Octile))
    }

    #[test]
    fn a_wall_splits_and_a_stair_joins() {
        let mut map = DenseGrid::with_levels(6, 4, 2);
        for y in 0..4 {
            map.set_at(Cell::new(3, y, 0), BLOCKED);
        }
        let mut parts = Components::new(6, 4, 2).unwrap();
        parts.build(square(), &mut map);
        let (left, right, up) = (Cell::new(0, 0, 0), Cell::new(5, 3, 0), Cell::new(5, 3, 1));
        assert!(!parts.may_reach(left, right));
        assert!(!parts.may_reach(left, up));
        assert!(parts.may_reach(right, Cell::new(4, 0, 0)));
        assert!(
            !parts.may_reach(left, Cell::new(9, 0, 0)),
            "outside the box"
        );
        assert!(!parts.may_reach(Cell::new(-1, 0, 0), left));
        assert!(!parts.may_reach(left, Cell::new(3, 1, 0)), "a wall cell");
        assert!(
            parts.may_reach(Cell::new(3, 1, 0), right),
            "from a wall: maybe"
        );
        // A stair from the left side up, and one from the upper level down to the right.
        assert!(map.link(Cell::new(1, 1, 0), Cell::new(2, 1, 1)));
        assert!(map.link(Cell::new(4, 1, 1), Cell::new(5, 1, 0)));
        parts.build(square(), &mut map);
        assert!(parts.may_reach(left, right));
        assert!(parts.may_reach(left, Cell::new(5, 3, -1)), "any level");
        assert_eq!(parts.part(left), Some(0));
    }

    #[test]
    fn hex_and_square_agree_with_the_search() {
        use crate::nav::{Budget, Navigator, Status};
        let layouts = [
            square(),
            Topology::Hex {
                layout: HexLayout::OddR,
                step_cost: 10,
            },
        ];
        for topology in layouts {
            // A ring of walls with a closed inside.
            let mut map = DenseGrid::new(9, 9);
            for i in 2..7 {
                for c in [
                    Cell::new(i, 2, 0),
                    Cell::new(i, 6, 0),
                    Cell::new(2, i, 0),
                    Cell::new(6, i, 0),
                ] {
                    map.set_at(c, BLOCKED);
                }
            }
            let mut parts = Components::new(9, 9, 1).unwrap();
            parts.build(topology, &mut map);
            let mut nav = Navigator::new(topology, 200);
            let start = Cell::new(0, 0, 0);
            for y in 0..9 {
                for x in 0..9 {
                    let goal = Cell::new(x, y, 0);
                    let found = nav
                        .find_path(&mut map, start, &[goal], Budget::UNLIMITED)
                        .status
                        == Status::Found;
                    assert_eq!(parts.may_reach(start, goal), found, "{topology:?} {goal:?}");
                }
            }
        }
    }

    #[test]
    fn sizes_are_checked() {
        assert!(Components::new(0, 1, 1).is_none());
        assert!(Components::new(1, 1, -1).is_none());
        assert!(Components::new(65536, 65536, 2).is_none());
        assert_eq!(Components::new(3, 2, 1).unwrap().size(), (3, 2, 1));
    }
}
