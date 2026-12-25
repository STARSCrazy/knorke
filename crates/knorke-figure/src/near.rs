//! Finds the nearest of many points.

use knorke_math::Vec3;

/// Edge of a cell in metres.
const CELL: f32 = 0.02;
/// More cells than this in one direction there are not; what lies beyond falls into the last.
const MOST: f32 = 255.0;

/// Points sorted into cells.
pub(crate) struct Grid {
    low: Vec3,
    size: [i32; 3],
    /// Per cell where its points begin; one more at the end.
    from: Vec<u32>,
    /// The points by cell, each with its number.
    by_cell: Vec<(Vec3, u32)>,
    points: Vec<Vec3>,
}

impl Grid {
    pub(crate) fn new(points: &[Vec3]) -> Self {
        let low = points.iter().copied().reduce(Vec3::min).unwrap_or_default();
        let high = points.iter().copied().reduce(Vec3::max).unwrap_or_default();
        let wide = (high - low) * (1.0 / CELL);
        let mut grid = Self {
            low,
            size: [wide.x, wide.y, wide.z].map(|w| w.clamp(0.0, MOST) as i32 + 1),
            from: Vec::new(),
            by_cell: Vec::new(),
            points: points.to_vec(),
        };
        let cells: usize = grid.size.iter().map(|&s| s as usize).product();
        let of = |&p: &Vec3| {
            let c = grid.cell(p);
            grid.index(std::array::from_fn(|i| c[i].clamp(0, grid.size[i] - 1)))
        };
        let mut order: Vec<(usize, u32)> = points.iter().map(of).zip(0..).collect();
        order.sort_unstable();
        let mut from = vec![0; cells + 1];
        for &(cell, _) in &order {
            from[cell + 1] += 1;
        }
        for c in 0..cells {
            from[c + 1] += from[c];
        }
        grid.from = from;
        grid.by_cell = (order.iter())
            .map(|&(_, i)| (points[i as usize], i))
            .collect();
        grid
    }

    pub(crate) fn at(&self, i: u32) -> Vec3 {
        self.points[i as usize]
    }

    fn cell(&self, p: Vec3) -> [i32; 3] {
        let c = (p - self.low) * (1.0 / CELL);
        [c.x, c.y, c.z].map(|c| c.floor() as i32)
    }

    fn index(&self, [x, y, z]: [i32; 3]) -> usize {
        ((x * self.size[1] + y) * self.size[2] + z) as usize
    }

    /// Fills `best` with the points nearest to `p`, no farther than `rings` cells: the squares of
    /// their distances, the least first, and their numbers. Places left over stay as they are.
    pub(crate) fn nearest(&self, p: Vec3, rings: i32, best: &mut [(f32, u32)]) {
        let last = best.len() - 1;
        let middle = self.cell(p);
        let in_cell = (p - self.low) * (1.0 / CELL);
        let in_cell = [in_cell.x, in_cell.y, in_cell.z];
        for ring in 0..=rings {
            for a in -ring..=ring {
                for b in -ring..=ring {
                    // inside the ring only its two ends are new
                    let edge = a.abs() == ring || b.abs() == ring;
                    let step = if edge { 1 } else { 2 * ring.max(1) };
                    for c in (-ring..=ring).step_by(step as usize) {
                        let by = [a, b, c];
                        let cell: [i32; 3] =
                            std::array::from_fn(|i| middle[i].saturating_add(by[i]));
                        if (0..3).any(|i| !(0..self.size[i]).contains(&cell[i])) {
                            continue;
                        }
                        let off = |i: usize| match by[i] {
                            0 => 0.0,
                            1.. => cell[i] as f32 - in_cell[i],
                            _ => in_cell[i] - (cell[i] + 1) as f32,
                        };
                        let least: f32 = (0..3).map(|i| off(i) * off(i)).sum();
                        // a little less, for what rounding does
                        if least * CELL * CELL * 0.9999 > best[last].0 {
                            continue;
                        }
                        let k = self.index(cell);
                        let there = self.from[k] as usize..self.from[k + 1] as usize;
                        for &(q, i) in &self.by_cell[there] {
                            let far = (q - p).length_squared();
                            if far < best[last].0 {
                                let mut to = last;
                                while to > 0 && best[to - 1].0 > far {
                                    best[to] = best[to - 1];
                                    to -= 1;
                                }
                                best[to] = (far, i);
                            }
                        }
                    }
                }
            }
            let sure = ring as f32 * CELL;
            if best[last].0 <= sure * sure {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_trying_all_finds() {
        let random = |k: u64| knorke_types::unit_f32(knorke_types::splitmix64(k));
        let spot = |k: u64| Vec3::new(random(3 * k), random(3 * k + 1), random(3 * k + 2)) * 0.15;
        let points: Vec<Vec3> = (0..500).map(spot).collect();
        let grid = Grid::new(&points);
        for p in (1000..1200).map(|k| spot(k) * 1.3 - Vec3::new(0.02, 0.02, 0.02)) {
            let mut best = [(f32::MAX, u32::MAX); 5];
            grid.nearest(p, 12, &mut best);
            let mut all: Vec<f32> = points.iter().map(|&q| (q - p).length_squared()).collect();
            all.sort_by(f32::total_cmp);
            assert_eq!(best.map(|b| b.0), all[..5], "{p:?}");
            assert!(
                best.iter()
                    .all(|&(far, i)| (grid.at(i) - p).length_squared() == far)
            );
        }
    }
}
