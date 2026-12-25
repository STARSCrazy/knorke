//! Hair under a hat: pressed down below it, and free again below its brim. A port of `HatShell` in
//! `src/figure/hat.ts` of the project Figure, so that both show the same.

use core::f32::consts::{PI, TAU};

use knorke_math::{Vec3, det};

/// Directions around the head and from below to above it.
const AROUND: usize = 48;
const UP: usize = 36;
/// The layers of hair keep this much of their thickness, in metres, in their order: all of them
/// at the same place flicker.
const PRESS: f32 = 0.015;
/// How far below the hat the hair stays.
const GAP: f32 = 0.005;
/// Rows by height in which it is measured how far the hair stands out, and how high each is.
const ROWS: usize = 48;
const ROW: f32 = 0.015;

/// The inside of a hat, as seen from the middle of the head.
pub(crate) struct Shell {
    middle: Vec3,
    /// Per direction how far the hat is, infinite where there is none.
    far: Vec<f32>,
    /// Per direction around the head: the lowest one up that has hat, its height and its width.
    brim: Vec<(usize, f32, f32)>,
}

/// How a point is held.
struct Limit {
    size: f32,
    most: f32,
    hold: f32,
    /// Below the hat it goes towards the middle of the head, below the brim only inwards.
    below_hat: bool,
}

/// The turn around the head of a place seen from its middle, in directions.
fn around(d: Vec3) -> f32 {
    (det::atan2(d.z, d.x) / TAU + 1.0) % 1.0 * AROUND as f32
}

/// How far up it is, in directions.
fn upward(d: Vec3) -> f32 {
    (det::atan2(d.y, Vec3::new(d.x, 0.0, d.z).length()) / PI + 0.5) * UP as f32
}

impl Shell {
    /// Of a hat's triangles; `head` are points of the head.
    pub(crate) fn new(hat: &[[Vec3; 3]], head: impl Iterator<Item = Vec3>) -> Self {
        let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in head {
            low = Vec3::new(
                det::min(low.x, p.x),
                det::min(low.y, p.y),
                det::min(low.z, p.z),
            );
            high = Vec3::new(
                det::max(high.x, p.x),
                det::max(high.y, p.y),
                det::max(high.z, p.z),
            );
        }
        let middle = (low + high) * 0.5;
        let mut far = vec![f32::INFINITY; AROUND * UP];
        for &[a, b, c] in hat {
            let long = det::max(
                (a - b).length(),
                det::max((b - c).length(), (c - a).length()),
            );
            let n = (long / 0.004).ceil().clamp(1.0, 24.0) as u32;
            for (i, j) in (0..=n).flat_map(|i| (0..=n - i).map(move |j| (i, j))) {
                let share = |i: u32| i as f32 / n as f32;
                let d = a * share(i) + b * share(j) + c * share(n - i - j) - middle;
                let bin = (upward(d) as usize).min(UP - 1) * AROUND
                    + (around(d) as usize).min(AROUND - 1);
                far[bin] = det::min(far[bin], d.length());
            }
        }
        // at the crown the directions are so narrow that some are empty
        for row in far.chunks_mut(AROUND).skip(UP - 4) {
            let least = row.iter().copied().fold(f32::INFINITY, det::min);
            (row.iter_mut().filter(|d| !d.is_finite())).for_each(|d| *d = least);
        }
        let brim = (0..AROUND).map(|a| {
            // ribbons further down do not count
            let mut up = UP - 1;
            while up > UP / 4 && far[(up - 1) * AROUND + a].is_finite() {
                up -= 1;
            }
            let d = far[up * AROUND + a];
            let (s, c) = det::sin_cos(((up as f32 + 0.5) / UP as f32 - 0.5) * PI);
            if d.is_finite() {
                (up, d * s, d * c)
            } else {
                (UP, 0.0, f32::INFINITY)
            }
        });
        Self {
            middle,
            brim: brim.collect(),
            far,
        }
    }

    fn limit(&self, d: Vec3) -> Option<Limit> {
        let u = around(d) - 0.5;
        let a = u.floor();
        let first = (a as i32).rem_euclid(AROUND as i32) as usize;
        let sides = [(first, 1.0 - (u - a)), ((first + 1) % AROUND, u - a)];
        let mean = |of: fn(&(usize, f32, f32)) -> f32| -> f32 {
            sides.iter().map(|&(b, w)| w * of(&self.brim[b])).sum()
        };
        let below = mean(|b| b.1) - d.y;
        if below > 0.0 {
            // it keeps its length; from 12 cm below the brim on it is free
            let most = mean(|b| b.2) - GAP + 0.35 * below;
            let t = ((below - 0.02) / 0.1).clamp(0.0, 1.0);
            let hold = 1.0 - t * t * (3.0 - 2.0 * t);
            let size = Vec3::new(d.x, 0.0, d.z).length();
            return (hold > 0.0 && most.is_finite()).then_some(Limit {
                size,
                most,
                hold,
                below_hat: false,
            });
        }
        let w = upward(d) - 0.5;
        let mut most = f32::INFINITY;
        for (b, _) in sides.into_iter().filter(|s| s.1 > 0.1) {
            for up in [w.floor(), w.ceil()] {
                let up = (up as usize).max(self.brim[b].0).min(UP - 1);
                most = det::min(most, self.far[up * AROUND + b]);
            }
        }
        most.is_finite().then(|| Limit {
            size: d.length(),
            most: most - GAP,
            hold: 1.0,
            below_hat: true,
        })
    }

    /// Presses the `hair` below the hat.
    pub(crate) fn press(&self, hair: &mut [Vec3]) {
        // How far it stands out over the limit here: the more, the closer its layers get.
        let mut over = vec![0.0_f32; AROUND * ROWS];
        let limits: Vec<Option<(Limit, usize)>> = (hair.iter())
            .map(|&p| {
                let d = p - self.middle;
                let limit = self.limit(d)?;
                let row = (d.y / ROW).floor() + (ROWS / 2) as f32;
                let cell = (row.clamp(0.0, (ROWS - 1) as f32) as usize) * AROUND
                    + (around(d) as usize).min(AROUND - 1);
                over[cell] = det::max(over[cell], limit.size - limit.most);
                Some((limit, cell))
            })
            .collect();
        // the most around each, then the mean, or it goes in steps
        let near = |was: &[f32], cell: usize| -> [f32; 9] {
            let (row, a) = (cell / AROUND, cell % AROUND);
            core::array::from_fn(|i| {
                let row = (row + i / 3).saturating_sub(1).min(ROWS - 1);
                was[row * AROUND + (a + i % 3 + AROUND - 1) % AROUND]
            })
        };
        let most: Vec<f32> = (0..over.len())
            .map(|c| near(&over, c).into_iter().fold(0.0, det::max))
            .collect();
        for (p, limit) in hair.iter_mut().zip(limits) {
            let Some((limit, cell)) = limit else { continue };
            let start = limit.most - PRESS;
            if limit.size <= start {
                continue;
            }
            let over = near(&most, cell).into_iter().sum::<f32>() / 9.0;
            let to = start + (limit.size - start) * PRESS / (PRESS + over);
            let k = 1.0 + limit.hold * (det::min(limit.most, to) / limit.size - 1.0);
            let d = *p - self.middle;
            let y = if limit.below_hat { k * d.y } else { d.y };
            *p = self.middle + Vec3::new(k * d.x, y, k * d.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hair on a ball with a half ball as the hat: below it nothing looks out, in the order it had;
    /// far below the brim it stays.
    #[test]
    fn hair_stays_below_the_hat_and_free_below_the_brim() {
        let at = |a: u32, up: u32, r: f32| {
            let (s, c) = det::sin_cos(a as f32 * TAU / 64.0);
            let (up_s, up_c) = det::sin_cos(up as f32 * PI / 32.0);
            Vec3::new(c * up_c, up_s, s * up_c) * r
        };
        let mut hat = Vec::new();
        for (a, up) in (0..64).flat_map(|a| (0..16).map(move |up| (a, up))) {
            let [p, q, r, s] =
                [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| at(a + i, up + j, 0.12));
            hat.extend([[p, q, r], [p, r, s]]);
        }
        let ends = [Vec3::splat(-0.1), Vec3::splat(0.1)];
        let shell = Shell::new(&hat, ends.into_iter());
        let mut hair: Vec<Vec3> = (0..64)
            .flat_map(|a| [at(a, 6, 0.125), at(a, 6, 0.14)])
            .collect();
        hair.push(Vec3::new(0.2, -0.2, 0.0));
        shell.press(&mut hair);
        assert_eq!(hair.pop(), Some(Vec3::new(0.2, -0.2, 0.0)));
        for &[inner, outer] in hair.as_chunks::<2>().0 {
            assert!(inner.length() < outer.length() && outer.length() < 0.12);
            assert!(inner.length() > 0.09, "{inner:?}");
        }
    }
}
