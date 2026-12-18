//! Grid rooms in chunks of [`CHUNK`] x [`CHUNK`] columns (3D-2 C3): each chunk is one GPU buffer of
//! [`GridQuad`]s, rebuilt only when one of its columns has a new revision in the scene's quad
//! cache (`GridMesh::column_revision`). A door animating rebuilds its 3x3 neighbourhood of
//! columns, so one chunk (or the two to four it touches at a chunk border), not the room.
//!
//! GPU-free, so the upload decisions are tested without a device.

use knorke_scene3d::grid::{Part, Quad, SHADOW_SOLID, SIDE_SUN_ONLY};
use knorke_scene3d::scene::SceneGrid;
use knorke_types::{BitSet, Revision};

/// Columns per chunk side.
pub const CHUNK: usize = 8;

/// One grid quad as the grid vertex shader reads it (`scene3d_grid.vert`): per corner
/// (x, y, z, u), then the four v, then (light, texture id bits with bit 31 = repeat, column
/// centre x, column centre z; a billboard sprite's axis x and z), then (front normal xyz, 1 =
/// billboard sprite, [`SUN_ONLY`]).
pub type GridQuad = [[f32; 4]; 7];

/// The normal row's w of a shadow-only quad that only the sun map draws (roofs, caps and the outer
/// parts of border boxes, `grid::SIDE_SUN_ONLY`); point lights leave it out, as the CPU's
/// `sun_only` casters. Never drawn as a surface.
pub const SUN_ONLY: f32 = 2.0;

/// Bit 31 of a quad's texture id: repeat the texture instead of clamping it.
pub const REPEAT: u32 = 1 << 31;

/// Bit 30 of a quad's texture id: drawn, but no shadow caster. A back face repeats its front's
/// geometry, and the CPU records only the front (`draw_grid_column`).
pub const NO_CAST: u32 = 1 << 30;

/// Texture id (below the flag bits) of an untextured, opaque shadow-only blocker
/// (`grid::SHADOW_SOLID`): no alpha test.
pub const SOLID: u32 = NO_CAST - 1;

/// Which chunks of one grid the GPU holds, by the column revisions they were built from.
#[derive(Debug, Default)]
pub struct GridChunks {
    /// Width, depth, levels and cell size bits the chunks were laid out for.
    shape: Option<(usize, usize, usize, u32)>,
    /// Per chunk, the revision of each of its columns at its last build (row-major in the chunk).
    seen: Vec<[Option<Revision>; CHUNK * CHUNK]>,
}

impl GridChunks {
    /// No chunks yet; the first refresh marks every chunk stale.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of chunks of the grid laid out by the last refresh.
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    /// No chunks.
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    /// Chunks per row of the grid.
    fn per_row(width: usize) -> usize {
        width.div_ceil(CHUNK)
    }

    /// Puts into `stale` (cleared first) every chunk whose columns changed since its last
    /// refresh, and takes their current revisions as seen. A new size or cell size marks every
    /// chunk. `grid`'s cache must be current (`Scene3d::prepare`). Allocates only on a new size.
    pub fn refresh(&mut self, grid: &SceneGrid, stale: &mut BitSet) {
        stale.clear();
        let g = &grid.map;
        let shape = (g.width, g.depth, g.levels, g.cell_size.to_bits());
        if self.shape != Some(shape) {
            self.shape = Some(shape);
            let n = Self::per_row(g.width) * g.depth.div_ceil(CHUNK);
            self.seen.clear();
            self.seen.resize(n, [None; CHUNK * CHUNK]);
        }
        let per_row = Self::per_row(g.width);
        let mesh = grid.mesh();
        for z in 0..g.depth {
            for x in 0..g.width {
                let c = (z / CHUNK) * per_row + x / CHUNK;
                let slot = &mut self.seen[c][(z % CHUNK) * CHUNK + x % CHUNK];
                let now = mesh.column_revision(x, z);
                if *slot != now {
                    *slot = now;
                    stale.insert(c);
                }
            }
        }
    }

    /// Writes the opaque quads of chunk `chunk` into `out` and its transparent quads (alpha < 1)
    /// with their alpha into `glass` (both cleared first), columns z, then x, then level as the
    /// CPU draws them. Quads without a texture are left out: a negative id draws nothing.
    /// Transparent quads are sorted and drawn per frame, so they stay on the CPU.
    pub fn build(
        &self,
        grid: &SceneGrid,
        chunk: usize,
        out: &mut Vec<GridQuad>,
        glass: &mut Vec<(GridQuad, f32)>,
    ) {
        out.clear();
        glass.clear();
        let g = &grid.map;
        let per_row = Self::per_row(g.width);
        let (x0, z0) = ((chunk % per_row) * CHUNK, (chunk / per_row) * CHUNK);
        let s = g.cell_size;
        for z in z0..(z0 + CHUNK).min(g.depth) {
            for x in x0..(x0 + CHUNK).min(g.width) {
                let Some((quads, _)) = grid.mesh().column(x, z) else {
                    continue;
                };
                // The column centre exactly as the CPU grid loop computes it (`grid_columns`), so the
                // draw distance cuts the same columns; hence no GridFrame here.
                let centre = [(x as f32 + 0.5) * s, (z as f32 + 0.5) * s];
                for q in quads.iter().filter(|q| q.texture >= 0) {
                    let mut g = grid_quad(q, centre);
                    if q.part.contains(Part::BACK) {
                        g[5][1] = f32::from_bits(g[5][1].to_bits() | NO_CAST);
                    }
                    if q.alpha < 1.0 {
                        glass.push((g, q.alpha));
                    } else {
                        out.push(g);
                    }
                }
            }
        }
    }
}

/// Writes the shadow-only quads of chunk `chunk` (`GridMap::shadow_quads`, never drawn) into
/// `out` (cleared first), in the CPU's column order; `opaque` tells which texture ids (at the
/// frame's time) have no transparent texel, `scratch` is reused. Untextured blockers get the
/// id [`SOLID`], those for the sun alone [`SUN_ONLY`]. They depend on texture opacity, so they
/// are rebuilt when that changes too.
pub fn build_shadow(
    grid: &SceneGrid,
    chunk: usize,
    opaque: &dyn Fn(i32) -> bool,
    scratch: &mut Vec<Quad>,
    out: &mut Vec<GridQuad>,
) {
    out.clear();
    let g = &grid.map;
    let per_row = GridChunks::per_row(g.width);
    let (x0, z0) = ((chunk % per_row) * CHUNK, (chunk / per_row) * CHUNK);
    let s = g.cell_size;
    for z in z0..(z0 + CHUNK).min(g.depth) {
        for x in x0..(x0 + CHUNK).min(g.width) {
            scratch.clear();
            g.shadow_quads(x, z, opaque, scratch);
            let centre = [(x as f32 + 0.5) * s, (z as f32 + 0.5) * s];
            out.extend(scratch.iter().map(|q| {
                let mut r = grid_quad(q, centre);
                if q.texture == SHADOW_SOLID {
                    r[5][1] = f32::from_bits(SOLID);
                }
                if q.side == SIDE_SUN_ONLY {
                    r[6][3] = SUN_ONLY;
                }
                r
            }));
        }
    }
}

/// The GPU record of one quad of the column with centre `centre` (x, z).
pub fn grid_quad(q: &Quad, centre: [f32; 2]) -> GridQuad {
    let p = |i: usize| {
        let c = q.corners[i];
        [c.x, c.y, c.z, q.uv[i][0]]
    };
    let tex = q.texture as u32 | if q.wrap { REPEAT } else { 0 };
    [
        p(0),
        p(1),
        p(2),
        p(3),
        [q.uv[0][1], q.uv[1][1], q.uv[2][1], q.uv[3][1]],
        [q.light, f32::from_bits(tex), centre[0], centre[1]],
        [q.normal.x, q.normal.y, q.normal.z, 0.0],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_scene3d::grid::GridMap;
    use knorke_scene3d::scene::Scene3d;

    fn room() -> (Scene3d, knorke_types::Handle<SceneGrid>) {
        let mut s = Scene3d::new();
        let mut g = GridMap::new(16, 16, 1.0);
        for c in g.cells_mut() {
            c.floor_texture = 0;
            c.ceiling_texture = 0;
        }
        let h = s.grids.insert(SceneGrid::new(g));
        s.prepare();
        (s, h)
    }

    #[test]
    fn a_door_frame_rebuilds_only_its_chunk() {
        let (mut s, h) = room();
        let mut chunks = GridChunks::new();
        let mut stale = BitSet::default();
        chunks.refresh(s.grids.get(h).unwrap(), &mut stale);
        assert_eq!(chunks.len(), 4);
        assert_eq!(stale.count(), 4, "first refresh builds everything");
        chunks.refresh(s.grids.get(h).unwrap(), &mut stale);
        assert!(stale.is_empty(), "nothing changed");
        // a door in cell (3, 3): its 3x3 neighbourhood lies inside chunk 0
        let w = &mut s
            .grids
            .get_mut(h)
            .unwrap()
            .map
            .cell_mut(3, 3)
            .unwrap()
            .walls[0];
        w.texture = 0;
        w.open = 0.5;
        s.prepare();
        chunks.refresh(s.grids.get(h).unwrap(), &mut stale);
        assert_eq!(stale.iter().collect::<Vec<_>>(), [0]);
        // at a chunk corner the neighbourhood touches all four chunks
        s.grids
            .get_mut(h)
            .unwrap()
            .map
            .cell_mut(8, 8)
            .unwrap()
            .walls[0]
            .open = 0.5;
        s.prepare();
        chunks.refresh(s.grids.get(h).unwrap(), &mut stale);
        assert_eq!(stale.count(), 4);
    }

    #[test]
    fn chunks_hold_every_quad_once_in_draw_order() {
        let (mut s, h) = room();
        {
            let g = &mut s.grids.get_mut(h).unwrap().map;
            g.cell_mut(2, 9).unwrap().walls[1].texture = 0;
            g.cell_mut(2, 9).unwrap().walls[1].alpha = 0.5; // transparent: kept apart
            g.cell_mut(5, 5).unwrap().floor_texture = -1; // no texture: not here
            g.cell_mut(12, 3).unwrap().floor_corners = [0.0, 0.5, 0.0, 0.0];
        }
        s.prepare();
        let grid = s.grids.get(h).unwrap();
        let chunks = {
            let mut c = GridChunks::new();
            c.refresh(grid, &mut BitSet::default());
            c
        };
        let mut want = Vec::new();
        for z in 0..16 {
            for x in 0..16 {
                let (quads, _) = grid.mesh().column(x, z).unwrap();
                let centre = [x as f32 + 0.5, z as f32 + 0.5];
                for q in quads.iter().filter(|q| q.texture >= 0 && q.alpha >= 1.0) {
                    let mut g = grid_quad(q, centre);
                    if q.part.contains(Part::BACK) {
                        g[5][1] = f32::from_bits(g[5][1].to_bits() | NO_CAST);
                    }
                    want.push(((z / CHUNK) * 2 + x / CHUNK, g));
                }
            }
        }
        let (mut out, mut glass) = (Vec::new(), Vec::new());
        let (mut got, mut got_glass) = (Vec::new(), Vec::new());
        for c in 0..chunks.len() {
            chunks.build(grid, c, &mut out, &mut glass);
            got.extend(out.iter().map(|q| (c, *q)));
            got_glass.extend(glass.iter().map(|&(_, a)| a));
        }
        // the transparent wall comes apart, with its alpha
        assert_eq!(got_glass, [0.5]);
        // the same quads; within a chunk in the CPU's order
        want.sort_by_key(|(c, _)| *c);
        let bits = |v: &[(usize, GridQuad)]| -> Vec<(usize, Vec<u32>)> {
            v.iter()
                .map(|(c, q)| (*c, q.iter().flatten().map(|f| f.to_bits()).collect()))
                .collect()
        };
        assert_eq!(bits(&got), bits(&want));
        assert!(got.len() > 256, "{}", got.len());
    }
}
