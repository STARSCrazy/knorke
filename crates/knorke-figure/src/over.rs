//! Long hair falls over a hood, a scarf and a collar. The calculation follows
//! `src/core/hair-over.js` of the project Figure, so that both show the same.
//!
//! Counted is the height above the skin, in cells on it: where cloth is higher, the hair goes over
//! it. Its layers keep their order, or dark spots would show.

use std::collections::BTreeMap;

use knorke_math::{Vec3, det};

/// How wide the cells on the skin are, in metres.
const CELL: f32 = 0.012;
/// The layers of hair move together to so much over cloth.
const PACK: f32 = 0.02;
/// Hair stays so far above cloth.
const KEEP: f32 = 0.003;
/// Over so many cells beside the cloth it comes down again.
const FADE: u32 = 8;
/// So many times the shifts are averaged in space.
const SOFT: u32 = 8;

type Cell = [i32; 3];
type Field = BTreeMap<Cell, f32>;

/// Points, their triangles and the point of the skin next to each.
pub(crate) struct Worn {
    pub points: Vec<Vec3>,
    pub tris: Vec<u32>,
    pub near: Vec<u32>,
}

fn around([x, y, z]: Cell) -> impl Iterator<Item = Cell> {
    (0..27).map(move |i| [x + i / 9 - 1, y + i / 3 % 3 - 1, z + i % 3 - 1])
}

fn mean(from: &Field, cell: Cell) -> f32 {
    let near = around(cell).filter_map(|c| from.get(&c));
    let (sum, n) = near.fold((0.0, 0.0), |(sum, n), v| (sum + v, n + 1.0));
    sum / n
}

fn set(field: &mut Field, cell: Cell, v: f32, pick: fn(f32, f32) -> f32) {
    field
        .entry(cell)
        .and_modify(|o| *o = pick(*o, v))
        .or_insert(v);
}

/// The outermost value around each cell, then the mean of those: no steps from cell to cell.
fn soften(from: &Field, pick: fn(f32, f32) -> f32) -> Field {
    let mut wide = Field::new();
    for (&cell, &v) in from {
        around(cell).for_each(|c| set(&mut wide, c, v, pick));
    }
    wide.keys().map(|&c| (c, mean(&wide, c))).collect()
}

fn cell(at: Vec3) -> Cell {
    [at.x, at.y, at.z].map(|v| v.floor() as i32)
}

/// The value at `at`, in cells, between the middles of the eight cells around that have one.
fn blend<const N: usize>(at: Vec3, of: impl Fn(&Cell) -> Option<[f32; N]>) -> Option<[f32; N]> {
    let at = at - Vec3::new(0.5, 0.5, 0.5);
    let from = cell(at);
    let part = [at.x, at.y, at.z];
    let (mut sum, mut all) = ([0.0; N], 0.0);
    for e in 0..8 {
        let on = [e & 1, e >> 1 & 1, e >> 2];
        let Some(value) = of(&std::array::from_fn(|k| from[k] + on[k])) else {
            continue;
        };
        let share = (0..3).fold(1.0, |w, k| {
            let past = part[k] - from[k] as f32;
            w * if on[k] == 1 { past } else { 1.0 - past }
        });
        all += share;
        for (sum, v) in sum.iter_mut().zip(value) {
            *sum += share * v;
        }
    }
    (all > 0.0).then(|| sum.map(|v| v / all))
}

/// Shifts `hair` by `shifts`, which run out softly in space. From the back of the head to the nape
/// the nearest point of the skin jumps: without this a step would lie across the hair there.
fn spread(hair: &mut [Vec3], shifts: &[Vec3]) {
    let mut own = BTreeMap::<Cell, Vec3>::new();
    for (&p, &shift) in hair.iter().zip(shifts) {
        let most = own.entry(cell(p * (1.0 / CELL))).or_insert(shift);
        if shift.length() > most.length() {
            *most = shift;
        }
    }
    let mut now = own.clone();
    for _ in 0..SOFT {
        let next = own.iter().map(|(&c, &v)| {
            let near = around(c).filter_map(|c| now.get(&c));
            let (sum, n) = near.fold((Vec3::ZERO, 0.0), |(sum, n), v| (sum + *v, n + 1.0));
            let mean = sum * (1.0 / n);
            (c, if mean.length() < v.length() { v } else { mean })
        });
        now = next.collect();
    }
    for p in hair {
        let shift = blend(*p * (1.0 / CELL), |c| now.get(c).map(|v| [v.x, v.y, v.z]));
        let [x, y, z] = shift.unwrap_or_default();
        *p += Vec3::new(x, y, z);
    }
}

/// Lifts `hair` out of what is `under` it; `near` is the point of the skin next to each point.
pub(crate) fn hair_over(
    hair: &mut [Vec3],
    near: &[u32],
    (skin, normals): (&[Vec3], &[Vec3]),
    under: &[Worn],
) {
    // how high above the skin, and where on it
    let spot = |p: Vec3, i: u32| {
        let n = normals[i as usize];
        let high = (p - skin[i as usize]).dot(n);
        (high, (p - n * high) * (1.0 / CELL))
    };
    let mut cloth = Field::new();
    for worn in under {
        let mut add = |p, i| {
            let (high, at) = spot(p, i);
            if high > 0.0 {
                set(&mut cloth, cell(at), high, det::max);
            }
        };
        for (&p, &i) in worn.points.iter().zip(&worn.near) {
            add(p, i);
        }
        // coarse cloth has meshes of some centimetres
        for t in worn.tris.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| worn.points[i as usize]);
            let middles = [
                (a + b + c) * (1.0 / 3.0),
                (a + b) * 0.5,
                (b + c) * 0.5,
                (a + c) * 0.5,
            ];
            for p in middles {
                add(p, worn.near[t[0] as usize]);
            }
        }
    }
    if cloth.is_empty() {
        return;
    }
    let at: Vec<_> = hair.iter().zip(near).map(|(&p, &i)| spot(p, i)).collect();
    let (mut low, mut far) = (Field::new(), Field::new());
    for &(high, at) in &at {
        set(&mut low, cell(at), high, det::min);
        set(&mut far, cell(at), high, det::max);
    }
    let tops = soften(&cloth, det::max);
    let (lows, fars) = (soften(&low, det::min), soften(&far, det::max));
    let need = lows.iter().map(|(c, low)| {
        let top = tops.get(c).map_or(0.0, |top| top + KEEP - low);
        (*c, det::max(top, 0.0))
    });
    let need: Field = need.collect();
    let mut lift = need.clone();
    for _ in 0..FADE {
        let next = need.iter().map(|(&c, &n)| (c, det::max(n, mean(&lift, c))));
        lift = next.collect();
    }
    let shifts = near.iter().zip(at).map(|(&i, (high, at))| {
        let of = |c: &Cell| Some([*lift.get(c)?, lows[c], fars[c]]);
        let [up, low, far] = blend(at, of).unwrap_or_default();
        if up <= 1e-4 {
            return Vec3::ZERO;
        }
        let deep = det::max(far - low, 0.001);
        let packed = det::max(high - low, 0.0) / deep * det::min(deep, PACK);
        normals[i as usize] * det::max(up + low + packed - high, 0.0)
    });
    let shifts: Vec<Vec3> = shifts.collect();
    spread(hair, &shifts);
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: u32 = 11;

    /// A flat grid of a point each centimetre, `z` above the skin.
    fn sheet(z: f32) -> Vec<Vec3> {
        let at = |k: u32| Vec3::new((k % N) as f32 * 0.01, (k / N) as f32 * 0.01, z);
        (0..N * N).map(at).collect()
    }

    fn worn(z: f32) -> Worn {
        let cells = (0..N * (N - 1)).filter(|k| k % N < N - 1);
        Worn {
            points: sheet(z),
            tris: cells
                .flat_map(|k| [k, k + 1, k + N, k + 1, k + N + 1, k + N])
                .collect(),
            near: (0..N * N).collect(),
        }
    }

    #[test]
    fn hair_goes_over_cloth_in_its_order_and_stays_where_it_is_higher() {
        let skin = sheet(0.0);
        let up = vec![Vec3::new(0.0, 0.0, 1.0); skin.len()];
        let mut hair = [0.01, 0.03, 0.05].map(sheet).concat();
        let near: Vec<u32> = (0..3).flat_map(|_| 0..N * N).collect();
        hair_over(&mut hair, &near, (&skin, &up), &[worn(0.06)]);
        let [a, b, c] = [0, 1, 2].map(|l| hair[l * skin.len() + 60].z);
        assert!(a > 0.06 && b - a > 0.005 && c - b > 0.005, "{a} {b} {c}");

        let mut hair = sheet(0.05);
        hair_over(&mut hair, &near, (&skin, &up), &[worn(0.01)]);
        assert_eq!(hair, sheet(0.05));
    }

    #[test]
    fn a_step_between_shifts_runs_out() {
        // a strand hangs down; its lower half is lifted by 3 cm
        let mut hair: Vec<_> = (0..60)
            .map(|k| Vec3::new(0.0, k as f32 * -0.005, 0.0))
            .collect();
        let shifts: Vec<_> = (0..60)
            .map(|k| Vec3::new(0.0, 0.0, if k < 30 { 0.0 } else { 0.03 }))
            .collect();
        spread(&mut hair, &shifts);
        let steps = hair.windows(2).map(|w| (w[1].z - w[0].z).abs());
        let most = steps.fold(0.0, det::max);
        assert!(most < 0.01, "{most}");
        assert!(
            hair[59].z > 0.029 && hair[0].z < 0.005,
            "{:?}",
            (hair[59], hair[0])
        );
    }
}
