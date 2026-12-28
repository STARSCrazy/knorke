//! The lamps beyond the first [`MAX_LIGHTS`](knorke_scene3d::light::MAX_LIGHTS) of a frame
//! (`Options3d::many_lights`): one table with all of them and a grid of cells over what the eye sees, each with the
//! lamps that reach it, so that a pixel asks only those of its own cell (Olsson et al., "Clustered Deferred and Forward
//! Shading", 2012).

use knorke_math::Vec3;

use crate::light::LAMP_ROWS;
use crate::view::ViewUniform;

/// Cells across, down and into the distance.
const CELLS: [usize; 3] = [16, 9, 24];
/// Most lamps beyond the first 16.
const MOST: usize = 1024 - knorke_scene3d::light::MAX_LIGHTS;
/// The cells next to the eye reach at least this far; from there each layer is a fixed factor deeper than the last.
const FIRST: f32 = 0.5;

/// The two rows of the light uniform that find a pixel's cell: (cells per pixel across and down, layers per doubling
/// of the distance, layer at 1) and, as bits, (row of the first cell, row of the first lamp number, lamps, 0).
pub(crate) type ManyUniform = [[f32; 4]; 2];

/// The table of one frame, kept for its memory.
#[derive(Debug, Default)]
pub(crate) struct ManyLights {
    /// [`LAMP_ROWS`] per lamp, then two cells a row (first number, how many), then four lamp numbers a row.
    pub(crate) rows: Vec<[u32; 4]>,
    /// (cell, lamp), lamp after lamp.
    pairs: Vec<(u16, u16)>,
}

impl ManyLights {
    /// Fills the table with the `lamps` (place, radius and rows) that reach what `view` sees, the first [`MOST`] of
    /// them. `None` if none does.
    pub(crate) fn build(
        &mut self,
        view: &ViewUniform,
        lamps: impl Iterator<Item = (Vec3, f32, [[f32; 4]; LAMP_ROWS])> + Clone,
    ) -> Option<ManyUniform> {
        self.rows.clear();
        self.pairs.clear();
        let row = |k: usize| Vec3::new(view[k][0], view[k][1], view[k][2]);
        // right of the eye, above it and ahead
        let seen = |p: Vec3| {
            let d = p - row(0);
            [d.dot(row(1)), d.dot(row(2)), d.dot(row(3))]
        };
        let far = lamps.clone().map(|(p, r, _)| seen(p)[2] + r);
        let far = far.fold(2.0 * FIRST, f32::max);
        let [across, down, deep] = CELLS;
        let per_doubling = deep as f32 / (far / FIRST).log2();
        let at_one = -FIRST.log2() * per_doubling;
        let layer = |z: f32| ((z.max(FIRST).log2() * per_doubling + at_one) as usize).min(deep - 1);
        // the first layer begins at the eye
        let depth = |k: usize| {
            if k == 0 {
                0.0
            } else {
                FIRST * (k as f32 / per_doubling).exp2()
            }
        };
        let [cx, cy, focal, _] = view[4];
        let [width, height, ..] = view[5];
        let mut count = 0;
        for (place, radius, rows) in lamps {
            // a little more, for the rounding here and there
            let r = 1.01 * radius;
            let [x, y, z] = seen(place);
            if z + r <= 0.0 || count == MOST {
                continue;
            }
            let before = self.pairs.len();
            for k in layer(z - r)..=layer(z + r) {
                let (near, far) = (depth(k), depth(k + 1));
                // squared distance to the cells of row or column `i` of `n`, whose sides fan out from the eye
                let gap = |i: usize, n: usize, size: f32, middle: f32, v: f32| {
                    let side = |i: usize| (i as f32 * size / n as f32 - middle) / focal;
                    let (lo, hi) = (side(i), side(i + 1));
                    let (lo, hi) = ((lo * near).min(lo * far), (hi * near).max(hi * far));
                    (lo - v).max(v - hi).max(0.0).powi(2)
                };
                let left = r * r - (near - z).max(z - far).max(0.0).powi(2);
                for j in 0..down {
                    let left = left - gap(j, down, height, cy, -y);
                    if left < 0.0 {
                        continue;
                    }
                    for i in 0..across {
                        if gap(i, across, width, cx, x) <= left {
                            let cell = (k * down + j) * across + i;
                            self.pairs.push((cell as u16, count as u16));
                        }
                    }
                }
            }
            if self.pairs.len() > before {
                self.rows.extend(rows.map(|r| r.map(f32::to_bits)));
                count += 1;
            }
        }
        if count == 0 {
            return None;
        }
        // sorted by cell: count, sum up, fill
        let cells = self.rows.len();
        let numbers = cells + across * down * deep / 2;
        self.rows
            .resize(numbers + self.pairs.len().div_ceil(4), [0; 4]);
        let entry = |cell: usize| (cells + cell / 2, 2 * (cell % 2));
        for &(cell, _) in &self.pairs {
            let (row, k) = entry(cell.into());
            self.rows[row][k + 1] += 1;
        }
        let mut first = 0;
        for cell in 0..across * down * deep {
            let (row, k) = entry(cell);
            let n = std::mem::take(&mut self.rows[row][k + 1]);
            self.rows[row][k] = first;
            first += n;
        }
        for &(cell, lamp) in &self.pairs {
            let (row, k) = entry(cell.into());
            let at = (self.rows[row][k] + self.rows[row][k + 1]) as usize;
            self.rows[row][k + 1] += 1;
            self.rows[numbers + at / 4][at % 4] = lamp.into();
        }
        let bits = |v: usize| f32::from_bits(v as u32);
        Some([
            [
                across as f32 / width,
                down as f32 / height,
                per_doubling,
                at_one,
            ],
            [bits(cells), bits(numbers), bits(count), 0.0],
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::view_uniform;
    use knorke_scene3d::camera::Camera;
    use knorke_scene3d::view::View;
    use knorke_types::{splitmix64, unit_f32};

    /// What the shader does (`ManyRun`): the lamps of the cell that a pixel at depth `z` lies in.
    fn lamps_at(many: &ManyLights, u: &ManyUniform, x: f32, y: f32, z: f32) -> Vec<u32> {
        let [across, down, deep] = CELLS;
        let layer = (z.log2() * u[0][2] + u[0][3]).clamp(0.0, deep as f32 - 1.0) as usize;
        let (i, j) = ((x * u[0][0]) as usize, (y * u[0][1]) as usize);
        let cell = (layer * down + j.min(down - 1)) * across + i.min(across - 1);
        let [cells, numbers, ..] = u[1].map(|v| v.to_bits() as usize);
        let two = many.rows[cells + cell / 2];
        let (first, n) = (
            two[2 * (cell % 2)] as usize,
            two[2 * (cell % 2) + 1] as usize,
        );
        (first..first + n)
            .map(|k| many.rows[numbers + k / 4][k % 4])
            .collect()
    }

    #[test]
    fn a_cell_names_every_lamp_that_reaches_a_pixel_in_it_and_few_others() {
        let camera = Camera {
            position: Vec3::new(3.0, 2.0, -1.0),
            yaw: 0.7,
            pitch: -0.3,
            ..Camera::default()
        };
        let view = View::new(&camera, 640, 360, 0.0);
        let uniform = view_uniform(&view, 640, 360);
        let mut s = 5;
        let mut r = |lo: f32, hi: f32| {
            s = splitmix64(s);
            lo + (hi - lo) * unit_f32(s)
        };
        let all: Vec<_> = (0..300)
            .map(|k| {
                let place = Vec3::new(r(-30.0, 30.0), r(-3.0, 6.0), r(-30.0, 30.0));
                // its number, to find it again
                (place, r(0.2, 5.0), [[k as f32; 4]; LAMP_ROWS])
            })
            .collect();
        let mut many = ManyLights::default();
        let u = many
            .build(&uniform, all.iter().copied())
            .expect("lamps in sight");
        let (mut asked, mut reached) = (0, 0);
        for _ in 0..4000 {
            let (x, y, z) = (r(0.0, 639.9), r(0.0, 359.9), r(0.05, 60.0));
            let across = view.right * ((x - view.cx) / view.focal);
            let up = view.up * ((view.cy - y) / view.focal);
            let p = view.eye + (view.forward + across + up) * z;
            let of = lamps_at(&many, &u, x, y, z);
            let of: Vec<usize> = of
                .iter()
                .map(|&k| f32::from_bits(many.rows[k as usize * LAMP_ROWS][0]) as usize)
                .collect();
            asked += of.len();
            for (k, (place, radius, _)) in all.iter().enumerate() {
                let d = *place - p;
                if d.dot(d) < radius * radius {
                    reached += 1;
                    assert!(of.contains(&k), "lamp {k} at {x} {y} {z}");
                }
            }
        }
        assert!(
            reached > 500 && asked < 6 * reached,
            "{asked} for {reached}"
        );
        assert!(many.build(&uniform, all.iter().copied().take(0)).is_none());
    }
}
