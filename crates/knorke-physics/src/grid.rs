//! Static walls from a cell grid (ADR 0034, ADR 0032): solid cells are merged into few
//! rectangles (greedy: rows into runs, equal runs downwards), each one static box.

use crate::body::{BodyDesc, BodyHandle};
use crate::dim::D2;
use crate::shape2::Shape2;
use crate::world::World;
use alloc::vec;
use alloc::vec::Vec;
use knorke_math::{At, GridFrame, Vec2};
use knorke_types::Diagnostic;

impl World<D2> {
    /// Inserts static boxes covering every cell `[x, y]` in `0..size[0]` × `0..size[1]`
    /// for which `solid` is true, placed through `frame`. Material and filter come from
    /// `template` (its kind, shape and placement are replaced). New handles are appended
    /// to `out`. Setup path: allocates.
    pub fn insert_cells(
        &mut self,
        size: [i32; 2],
        frame: &GridFrame,
        solid: impl Fn([i32; 2]) -> bool,
        template: &BodyDesc<D2>,
        out: &mut Vec<BodyHandle<D2>>,
    ) -> Result<(), Diagnostic> {
        let [w, h] = size;
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        let (wu, hu) = (w as usize, h as usize);
        let mut used = vec![false; wu * hu];
        for y in 0..h {
            for x in 0..w {
                let i = y as usize * wu + x as usize;
                if used[i] || !solid([x, y]) {
                    continue;
                }
                // Run to the right.
                let mut x1 = x + 1;
                while x1 < w && !used[y as usize * wu + x1 as usize] && solid([x1, y]) {
                    x1 += 1;
                }
                // Grow downwards while the whole run is solid and free.
                let mut y1 = y + 1;
                'grow: while y1 < h {
                    for xx in x..x1 {
                        if used[y1 as usize * wu + xx as usize] || !solid([xx, y1]) {
                            break 'grow;
                        }
                    }
                    y1 += 1;
                }
                for yy in y..y1 {
                    for xx in x..x1 {
                        used[yy as usize * wu + xx as usize] = true;
                    }
                }
                let a = frame.world(At::new(Vec2::new(x as f32, y as f32))).value;
                let b = frame.world(At::new(Vec2::new(x1 as f32, y1 as f32))).value;
                let (lo, hi) = (a.min(b), a.max(b));
                let desc = BodyDesc {
                    kind: crate::BodyKind::Static,
                    shape: Shape2::cuboid((hi - lo) * 0.5),
                    position: (lo + hi) * 0.5,
                    rotation: knorke_math::Rot2::IDENTITY,
                    ..template.clone()
                };
                out.push(self.insert(&desc)?);
            }
        }
        Ok(())
    }
}
