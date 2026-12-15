//! Cached quads of a [`GridMap`], one entry per column in the order the renderers draw them
//! (z, then x, then level). [`GridMesh::refresh`] rebuilds the 3x3 neighbourhood of every changed
//! column (a cell's walls, back faces and steps read its four neighbours), so a door animating
//! costs nine columns, not the map.
//!
//! The quads carry texture ids, not animation frames or scroll offsets: those stay a draw-time
//! matter ([`Textures::resolve`](crate::textures::Textures::resolve)), so the cache does not depend on time.
//! `GridMap::shadow_quads` reads opacity at the current animation frame and is not cached.
//!
//! Every column has its own [`Revision`] (the mesh revision of its last rebuild), so any number of
//! consumers (a GPU upload per chunk) can tell what changed since they last looked without
//! consuming the map's dirty bits.

use crate::grid::{GridMap, Quad};
use knorke_types::{BitSet, Revision};

/// Quads of one column, all levels.
#[derive(Clone, Debug, Default)]
struct Column {
    quads: Vec<Quad>,
    /// End index in `quads` per level.
    level_end: Vec<u32>,
    revision: Revision,
}

/// Per-column quad cache of one [`GridMap`]. A mesh follows one map: refresh it from the same map
/// every time (a different map with equal size and revision is not detected).
#[derive(Clone, Debug, Default)]
pub struct GridMesh {
    width: usize,
    depth: usize,
    levels: usize,
    cell_size: f32,
    /// `GridMap::revision` at the last refresh; None before the first.
    grid_revision: Option<Revision>,
    columns: Vec<Column>,
    revision: Revision,
    /// Columns to rebuild (reused).
    todo: BitSet,
}

impl GridMesh {
    /// Empty mesh; the first refresh builds every column.
    pub fn new() -> GridMesh {
        GridMesh::default()
    }

    /// Brings the cache up to date with `grid` and clears its dirty columns. A new size or cell
    /// size rebuilds everything; otherwise only the neighbourhood of changed columns. Allocates
    /// nothing once every column has had its largest quad count.
    pub fn refresh(&mut self, grid: &mut GridMap) {
        let same_shape = self.grid_revision.is_some()
            && (self.width, self.depth, self.levels) == (grid.width, grid.depth, grid.levels)
            && self.cell_size.to_bits() == grid.cell_size.to_bits();
        if same_shape && grid.dirty().is_empty() {
            self.grid_revision = Some(grid.revision());
            return;
        }
        let (w, d) = (grid.width, grid.depth);
        self.todo.clear();
        if same_shape {
            for i in grid.dirty().iter() {
                let (x, z) = ((i % w) as i64, (i / w) as i64);
                for nz in z - 1..=z + 1 {
                    for nx in x - 1..=x + 1 {
                        if nx >= 0 && nz >= 0 && (nx as usize) < w && (nz as usize) < d {
                            self.todo.insert(nz as usize * w + nx as usize);
                        }
                    }
                }
            }
        } else {
            self.width = w;
            self.depth = d;
            self.levels = grid.levels;
            self.cell_size = grid.cell_size;
            self.columns.resize_with(w * d, Column::default);
            (0..w * d).for_each(|i| {
                self.todo.insert(i);
            });
        }
        let rev = self.revision.bump();
        for i in self.todo.iter() {
            let c = &mut self.columns[i];
            c.quads.clear();
            c.level_end.clear();
            for level in 0..grid.levels {
                grid.cell_quads(i % w, i / w, level, &mut c.quads);
                c.level_end.push(c.quads.len() as u32);
            }
            c.revision = rev;
        }
        grid.clear_dirty();
        self.grid_revision = Some(grid.revision());
    }

    /// True if the last refresh saw `grid` as it is now (same size, cell size and revision).
    pub fn is_current(&self, grid: &GridMap) -> bool {
        self.grid_revision == Some(grid.revision())
            && (self.width, self.depth, self.levels) == (grid.width, grid.depth, grid.levels)
            && self.cell_size.to_bits() == grid.cell_size.to_bits()
    }

    /// Changes with every refresh that rebuilt a column.
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Mesh revision of the last rebuild of column (x, z); None outside the mesh.
    pub fn column_revision(&self, x: usize, z: usize) -> Option<Revision> {
        self.column_index(x, z).map(|i| self.columns[i].revision)
    }

    /// Quads of column (x, z), all levels bottom to top, and the end index per level; None
    /// outside the mesh. Same quads in the same order as `GridMap::cell_quads` level by level.
    pub fn column(&self, x: usize, z: usize) -> Option<(&[Quad], &[u32])> {
        let c = &self.columns[self.column_index(x, z)?];
        Some((&c.quads, &c.level_end))
    }

    fn column_index(&self, x: usize, z: usize) -> Option<usize> {
        (x < self.width && z < self.depth && !self.columns.is_empty()).then(|| z * self.width + x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{Cell, DoorMode};

    fn bits(q: &Quad) -> Vec<u32> {
        let mut v = Vec::new();
        for c in q.corners {
            v.extend([c.x, c.y, c.z].map(f32::to_bits));
        }
        for uv in q.uv {
            v.extend(uv.map(f32::to_bits));
        }
        v.extend([q.normal.x, q.normal.y, q.normal.z, q.light, q.alpha].map(f32::to_bits));
        v.extend([
            q.texture as u32,
            q.side as u32,
            q.wrap as u32,
            q.part.bits() as u32,
        ]);
        v
    }

    fn assert_fresh(mesh: &GridMesh, g: &GridMap) {
        assert!(mesh.is_current(g));
        let mut fresh = Vec::new();
        for z in 0..g.depth {
            for x in 0..g.width {
                let (quads, ends) = mesh.column(x, z).unwrap();
                assert_eq!(ends.len(), g.levels);
                let mut start = 0;
                for (level, &end) in ends.iter().enumerate() {
                    fresh.clear();
                    g.cell_quads(x, z, level, &mut fresh);
                    let cached = &quads[start..end as usize];
                    assert_eq!(cached.len(), fresh.len(), "cell ({x}, {z}, {level})");
                    for (a, b) in cached.iter().zip(&fresh) {
                        assert_eq!(bits(a), bits(b), "cell ({x}, {z}, {level})");
                    }
                    start = end as usize;
                }
            }
        }
    }

    struct Rng(u32);
    impl Rng {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.0 >> 8) as f32 / (1u32 << 24) as f32
        }
        fn below(&mut self, n: usize) -> usize {
            ((self.next() * n as f32) as usize).min(n - 1)
        }
    }

    /// Random edit of one cell: heights, slopes, solid, textures, walls, doors, back faces.
    fn edit(c: &mut Cell, r: &mut Rng) {
        match r.below(6) {
            0 => c.floor_height = (r.next() * 4.0).floor() * 0.25,
            1 => c.ceiling_height = c.floor_height + (r.next() * 4.0).floor() * 0.5,
            2 => c.floor_corners[r.below(4)] = r.next() * 0.5,
            3 => c.floor_texture = r.below(3) as i32 - 1,
            4 => {
                let w = &mut c.walls[r.below(4)];
                w.texture = r.below(3) as i32 - 1;
                w.back_texture = r.below(3) as i32 - 1;
            }
            _ => {
                let w = &mut c.walls[r.below(4)];
                w.texture = 1;
                w.leaf_texture = 2;
                w.leaf_u0 = 0.25;
                w.leaf_u1 = 0.75;
                w.leaf_top = 0.8;
                w.door_mode = DoorMode::ALL[r.below(DoorMode::ALL.len())];
                w.open = r.next();
                w.swing_angle = r.next() * 90.0;
            }
        }
    }

    #[test]
    fn cache_equals_fresh_build_after_random_edits() {
        for seed in 1..6u32 {
            let mut r = Rng(seed);
            let mut g = GridMap::with_levels(7, 6, 2, 1.0);
            let mut mesh = GridMesh::new();
            for step in 0..60 {
                let edits = 1 + r.below(3);
                for _ in 0..edits {
                    let (x, z, l) = (r.below(g.width), r.below(g.depth), r.below(g.levels));
                    edit(g.cell_at_mut(x, z, l).unwrap(), &mut r);
                }
                if step % 17 == 16 {
                    // bulk edit through the slice
                    let n = g.cells().len();
                    let i = r.below(n);
                    edit(&mut g.cells_mut()[i], &mut r);
                }
                mesh.refresh(&mut g);
                assert!(g.dirty().is_empty());
                assert_fresh(&mesh, &g);
            }
            g.cell_size = 2.0;
            assert!(!mesh.is_current(&g));
            mesh.refresh(&mut g);
            assert_fresh(&mesh, &g);
        }
    }

    #[test]
    fn only_the_neighbourhood_gets_a_new_revision() {
        let mut g = GridMap::new(6, 6, 1.0);
        let mut mesh = GridMesh::new();
        mesh.refresh(&mut g);
        let first = mesh.revision();
        mesh.refresh(&mut g);
        assert_eq!(mesh.revision(), first, "nothing changed");
        g.cell_mut(3, 3).unwrap().walls[0].open = 0.5;
        mesh.refresh(&mut g);
        for z in 0..6usize {
            for x in 0..6usize {
                let near = x.abs_diff(3) <= 1 && z.abs_diff(3) <= 1;
                let want = if near { mesh.revision() } else { first };
                assert_eq!(mesh.column_revision(x, z), Some(want), "({x}, {z})");
            }
        }
    }
}
