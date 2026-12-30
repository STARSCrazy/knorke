//! Block compression of photos ([`Texture::as_photo`](crate::Texture::as_photo)), 4 x 4 texels in 16 bytes: BC7 of the
//! kind that has a line through all four channels with 16 steps (mode 6), or where that is nearer one of 4 steps that
//! knows black (mode 5), and BC5 for two channels by themselves.
//! Numbers get BC5 twice: the slopes and the height of a relief change each their own way, which no line follows.
//! Every GPU of a desktop reads both.
use crate::Photo;

/// 4 x 4 texels, row by row.
type Block = [[u8; 4]; 16];

/// How far the steps of BC7 lie along its line, in 64ths.
const STEPS: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];
/// The same of mode 5.
const FEW_STEPS: [i32; 4] = [0, 21, 43, 64];

/// The blocks of `texels`, `width` a row, row by row; both sides are multiples of 4. Of numbers those of red and green,
/// then those of blue and alpha.
pub(crate) fn blocks(texels: &[[u8; 4]], width: usize, kind: Photo) -> Vec<[u8; 16]> {
    let rows = texels.chunks_exact(4 * width);
    let blocks = rows.flat_map(|rows| {
        (0..width / 4)
            .map(move |x| -> Block { std::array::from_fn(|k| rows[k / 4 * width + 4 * x + k % 4]) })
    });
    match kind {
        Photo::Color => blocks.map(|b| four(&b)).collect(),
        Photo::Normal => blocks.map(|b| two(&b, 0)).collect(),
        Photo::Data => {
            let rest = blocks.clone().map(|b| two(&b, 2));
            blocks.map(|b| two(&b, 0)).chain(rest).collect()
        }
    }
}

/// Bits of a block from the lowest on.
struct Bits(u128, u32);

impl Bits {
    fn put(&mut self, value: u32, count: u32) {
        self.0 |= u128::from(value) << self.1;
        self.1 += count;
    }
}

/// BC5: channel `first` and the next, each eight steps from its lowest value to its highest.
fn two(block: &Block, first: usize) -> [u8; 16] {
    let mut bits = Bits(0, 0);
    for c in first..first + 2 {
        let values = block.iter().map(|t| u32::from(t[c]));
        let (lo, hi) = values
            .clone()
            .fold((255, 0), |(l, h), v| (v.min(l), v.max(h)));
        bits.put(hi, 8);
        bits.put(lo, 8);
        let span = (hi - lo).max(1);
        for v in values {
            // the ends come first, then the steps from the highest down
            let step = match ((v - lo) * 14 + span) / (2 * span) {
                0 if hi > lo => 1,
                0 | 7 => 0,
                k => 8 - k,
            };
            bits.put(step, 3);
        }
    }
    bits.0.to_le_bytes()
}

/// One end of a BC7 line: 7 bits a channel and a last one they share.
#[derive(Clone, Copy)]
struct End([u32; 4], u32);

impl End {
    /// The nearest to `v`; `odd`: with a set last bit, which is what keeps opaque blocks opaque.
    fn near(v: [f32; 4], odd: bool) -> Self {
        let with = |last: u32| {
            let q = v.map(|c| (((c - last as f32) * 0.5 + 0.5) as u32).min(127));
            let off = |c: usize| ((2 * q[c] + last) as f32 - v[c]).powi(2);
            (Self(q, last), (0..4).map(off).sum::<f32>())
        };
        let (set, unset) = (with(1), with(0));
        if odd || set.1 <= unset.1 {
            set.0
        } else {
            unset.0
        }
    }

    fn value(self) -> [i32; 4] {
        self.0.map(|q| (2 * q + self.1) as i32)
    }

    /// The nearest of mode 5, whose last bit is the first once more, a channel each.
    fn near_few(v: [f32; 4]) -> Self {
        Self(v.map(|c| ((c * 127.0 / 255.0 + 0.5) as u32).min(127)), 0)
    }

    /// What mode 5 reads of an opaque block.
    fn value_few(self) -> [i32; 4] {
        let [r, g, b, _] = self.0.map(|q| (q << 1 | q >> 6) as i32);
        [r, g, b, 255]
    }
}

/// A line for a block: its ends, the step of each texel and the sum of the squares they are off by.
type Line = ([End; 2], [usize; 16], i32);

/// The step of `table` nearest to each texel on the line between two ends, and the sum of the squares it is off by.
fn steps(block: &Block, [a, b]: [[i32; 4]; 2], table: &[i32]) -> ([usize; 16], i32) {
    let way: [i32; 4] = std::array::from_fn(|c| b[c] - a[c]);
    let long = way.iter().map(|w| w * w).sum::<i32>().max(1);
    let last = table.len() as i32 - 1;
    let mut off = 0;
    let steps = std::array::from_fn(|k| {
        let t = block[k].map(i32::from);
        let along: i32 = (0..4).map(|c| (t[c] - a[c]) * way[c]).sum();
        let step = ((along * 2 * last + long) / (2 * long)).clamp(0, last) as usize;
        let s = table[step];
        let read = |c: usize| ((64 - s) * a[c] + s * b[c] + 32) >> 6;
        off += (0..4).map(|c| (t[c] - read(c)).pow(2)).sum::<i32>();
        step
    });
    (steps, off)
}

/// The line through the texels: its middle and which way it goes.
fn line(texels: &[[f32; 4]; 16]) -> ([f32; 4], [f32; 4]) {
    let mean: [f32; 4] = std::array::from_fn(|c| texels.iter().map(|t| t[c]).sum::<f32>() / 16.0);
    let mut spread = [[0.0f32; 4]; 4];
    for t in texels {
        for (i, row) in spread.iter_mut().enumerate() {
            for (j, s) in row.iter_mut().enumerate() {
                *s += (t[i] - mean[i]) * (t[j] - mean[j]);
            }
        }
    }
    // from the channel that varies most
    let most = (0..4).max_by(|&i, &j| spread[i][i].total_cmp(&spread[j][j]));
    let mut way = spread[most.unwrap_or(0)];
    for _ in 0..6 {
        let long = way.iter().fold(0.0f32, |m, w| m.max(w.abs())).max(1e-9);
        way = way.map(|w| w / long);
        way = std::array::from_fn(|i| (0..4).map(|j| spread[i][j] * way[j]).sum());
    }
    let long = way.iter().map(|w| w * w).sum::<f32>().sqrt().max(1e-9);
    (mean, way.map(|w| w / long))
}

/// The ends that suit the texels best if each stays at its step (least squares); `None` if all have the same.
fn fitted(texels: &[[f32; 4]; 16], steps: &[usize; 16], table: &[i32]) -> Option<[[f32; 4]; 2]> {
    let (mut aa, mut ab, mut bb) = (0.0, 0.0, 0.0);
    let (mut ax, mut bx) = ([0.0f32; 4], [0.0f32; 4]);
    for (t, &s) in texels.iter().zip(steps) {
        let b = table[s] as f32 / 64.0;
        let a = 1.0 - b;
        aa += a * a;
        ab += a * b;
        bb += b * b;
        for c in 0..4 {
            ax[c] += a * t[c];
            bx[c] += b * t[c];
        }
    }
    let turn = aa * bb - ab * ab;
    (turn > 1e-3).then(|| {
        [
            std::array::from_fn(|c| (ax[c] * bb - bx[c] * ab) / turn),
            std::array::from_fn(|c| (bx[c] * aa - ax[c] * ab) / turn),
        ]
    })
}

/// The best line of the steps of `table` for a block; `near` makes an end of a colour and `value` says what it reads as.
fn lined(
    block: &Block,
    table: &[i32],
    near: impl Fn([f32; 4]) -> End,
    value: impl Fn(End) -> [i32; 4],
) -> Line {
    let texels = block.map(|t| t.map(f32::from));
    let (mean, way) = line(&texels);
    let along = texels.map(|t| (0..4).map(|c| (t[c] - mean[c]) * way[c]).sum::<f32>());
    let far = |s: f32| std::array::from_fn(|c| mean[c] + way[c] * s);
    // one colour lies between two others
    let lo = along.iter().fold(-0.5f32, |m, s| m.min(*s));
    let hi = along.iter().fold(0.5f32, |m, s| m.max(*s));
    let mut ends = [far(lo), far(hi)].map(&near);
    let (mut at, mut off) = steps(block, ends.map(&value), table);
    for _ in 0..2 {
        let Some(new) = fitted(&texels, &at, table).filter(|_| off > 0) else {
            break;
        };
        let new = new.map(&near);
        let (new_at, new_off) = steps(block, new.map(&value), table);
        if new_off >= off {
            break;
        }
        (ends, at, off) = (new, new_at, new_off);
    }
    // the first texel has no room for a step of the upper half
    if at[0] >= table.len() / 2 {
        ends.reverse();
        at = at.map(|s| table.len() - 1 - s);
    }
    (ends, at, off)
}

/// BC7 mode 6, or 5 where that is nearer.
fn four(block: &Block) -> [u8; 16] {
    let opaque = block.iter().all(|t| t[3] == 255);
    let (ends, at, off) = lined(block, &STEPS, |e| End::near(e, opaque), End::value);
    // the odd last bit of an opaque end makes black 1 of 255, which a strong glow shows
    if opaque && block.iter().any(|t| t[..3].contains(&0)) {
        let few = lined(block, &FEW_STEPS, End::near_few, End::value_few);
        if few.2 < off {
            return four_few(few);
        }
    }
    let mut bits = Bits(1 << 6, 7);
    for c in 0..4 {
        ends.iter().for_each(|e| bits.put(e.0[c], 7));
    }
    ends.iter().for_each(|e| bits.put(e.1, 1));
    for (k, s) in at.into_iter().enumerate() {
        bits.put(s as u32, if k == 0 { 3 } else { 4 });
    }
    bits.0.to_le_bytes()
}

/// BC7 mode 5 of an opaque block.
fn four_few((ends, at, _): Line) -> [u8; 16] {
    let mut bits = Bits(1 << 5, 8);
    for c in 0..3 {
        ends.iter().for_each(|e| bits.put(e.0[c], 7));
    }
    // alpha has two ends and steps of its own
    bits.put(0xffff, 16);
    for (k, s) in at.into_iter().enumerate() {
        bits.put(s as u32, if k == 0 { 1 } else { 2 });
    }
    bits.0.to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_types::splitmix64;

    fn take(bits: &mut u128, count: u32) -> i32 {
        let value = *bits & ((1 << count) - 1);
        *bits >>= count;
        value as i32
    }

    /// What the GPU reads from a block of [`four`].
    fn read_four(block: &[u8; 16]) -> Block {
        let mut bits = u128::from_le_bytes(*block);
        let mut ends = [[0; 4]; 2];
        if bits & 63 == 1 << 5 {
            // mode 5, no channel swapped with alpha
            assert_eq!(take(&mut bits, 8), 1 << 5);
            for c in 0..3 {
                ends.iter_mut().for_each(|e| {
                    let v = take(&mut bits, 7);
                    e[c] = v << 1 | v >> 6;
                });
            }
            ends.iter_mut().for_each(|e| e[3] = take(&mut bits, 8));
            let steps: [i32; 16] = std::array::from_fn(|k| {
                FEW_STEPS[take(&mut bits, if k == 0 { 1 } else { 2 }) as usize]
            });
            assert_eq!(bits, 0, "alpha stays at its first end");
            return steps.map(|s| {
                std::array::from_fn(|c| (((64 - s) * ends[0][c] + s * ends[1][c] + 32) >> 6) as u8)
            });
        }
        assert_eq!(take(&mut bits, 7), 1 << 6, "mode 6");
        for c in 0..4 {
            ends.iter_mut().for_each(|e| e[c] = 2 * take(&mut bits, 7));
        }
        for e in &mut ends {
            let last = take(&mut bits, 1);
            e.iter_mut().for_each(|c| *c += last);
        }
        std::array::from_fn(|k| {
            let s = STEPS[take(&mut bits, if k == 0 { 3 } else { 4 }) as usize];
            std::array::from_fn(|c| (((64 - s) * ends[0][c] + s * ends[1][c] + 32) >> 6) as u8)
        })
    }

    /// What the GPU reads from a block of [`two`].
    fn read_two(block: &[u8; 16]) -> Block {
        let mut bits = u128::from_le_bytes(*block);
        let mut out = [[0; 4]; 16];
        for c in 0..2 {
            let (a, b) = (take(&mut bits, 8) as f32, take(&mut bits, 8) as f32);
            for t in &mut out {
                let v = match take(&mut bits, 3) {
                    0 => a,
                    1 => b,
                    k => {
                        assert!(a > b, "eight steps");
                        ((8 - k) as f32 * a + (k - 1) as f32 * b) / 7.0
                    }
                };
                t[c] = v.round() as u8;
            }
        }
        out
    }

    /// Peak signal to noise in dB of a picture of `side` texels, but for what its kind leaves out.
    fn quality(side: usize, kind: Photo, texel: impl Fn(usize) -> [u8; 4]) -> f64 {
        let texels: Vec<[u8; 4]> = (0..side * side).map(texel).collect();
        let blocks = blocks(&texels, side, kind);
        let (mut off, mut count) = (0.0, 0);
        for (n, block) in blocks.iter().enumerate() {
            let (plane, n) = (n / (side * side / 16), n % (side * side / 16));
            let (read, first, channels) = match kind {
                Photo::Color => (read_four(block), 0, 3),
                Photo::Normal | Photo::Data => (read_two(block), 2 * plane, 2),
            };
            for (k, t) in read.iter().enumerate() {
                let (x, y) = (n % (side / 4) * 4 + k % 4, n / (side / 4) * 4 + k / 4);
                let want = &texels[y * side + x][first..first + channels];
                let part = t.iter().zip(want);
                off += part
                    .map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2))
                    .sum::<f64>();
                count += channels;
            }
        }
        10.0 * (255.0f64.powi(2) * count as f64 / off.max(1e-9)).log10()
    }

    #[test]
    fn blocks_hold_what_they_were_given() {
        // one colour a block: never off by more than one, and opaque stays opaque
        for seed in 0..500u64 {
            let mut t = (splitmix64(seed) as u32).to_le_bytes();
            if seed % 2 == 0 {
                t[3] = 255;
            }
            let read = read_four(&four(&[t; 16]))[5];
            let off = read.iter().zip(t).map(|(a, b)| a.abs_diff(b)).max();
            assert!(
                off <= Some(1) && (t[3] < 255 || read[3] == 255),
                "{t:?} {read:?}"
            );
            assert_eq!(read_two(&two(&[t; 16], 0))[5][..2], t[..2]);
        }
        // a strong glow shows the least grey
        let black = [[0, 0, 0, 255]; 16];
        assert_eq!(read_four(&four(&black)), black);
        // a red glow in the dark stays red, and black beside it black
        let glow = std::array::from_fn(|k| [[0, 2, 4, 6][k / 4], 0, 0, 255]);
        assert_eq!(read_four(&four(&glow)), glow);
        // the ends of a ramp, whichever way it goes
        let up: Block = std::array::from_fn(|k| [k as u8 * 17; 4]);
        let mut down = up;
        down.reverse();
        for block in [up, down] {
            for (a, b) in read_four(&four(&block)).iter().zip(block) {
                assert!(a[0].abs_diff(b[0]) <= 2, "{a:?} {b:?}");
            }
            for (a, b) in read_two(&two(&block, 0)).iter().zip(block) {
                assert!(a[1].abs_diff(b[1]) <= 255 / 14 + 1, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn photos_lose_little() {
        let wave = |k: usize, f: f32| (k as f32 * f).sin();
        let grain = |k: usize| (splitmix64(k as u64) & 15) as f32 - 7.5;
        // stone with grain: one hue, of any brightness
        let stone = quality(128, Photo::Color, |k| {
            let v = 120.0 + 50.0 * wave(k % 128, 0.21) * wave(k / 128, 0.17) + grain(k);
            [v, 0.8 * v + 10.0, 0.6 * v + 15.0, 255.0].map(|c| c as u8)
        });
        let bumps = |k: usize| {
            let (x, y) = (0.5 * wave(k % 128, 0.3), 0.5 * wave(k / 128, 0.23));
            let z = 1.0 / (1.0 + x * x + y * y).sqrt();
            let height = 0.5 * wave(k, 0.31);
            [x * z, y * z, z, height].map(|c| ((0.5 + 0.5 * c) * 255.0) as u8)
        };
        let normal = quality(128, Photo::Normal, bumps);
        let numbers = quality(128, Photo::Data, bumps);
        println!("stone {stone:.1} dB, normals {normal:.1} dB, with height {numbers:.1} dB");
        assert!(stone > 42.0 && normal > 42.0 && numbers > 38.0);
    }
}
