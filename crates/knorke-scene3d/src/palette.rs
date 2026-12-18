//! Output palette with a fast nearest-colour lookup, shared by the CPU renderer's last pass
//! (`knorke-render`) and the GPU look pass (`knorke-render3d`), which reads the same tables.
//!
//! Origin: moved out of `knorke-render` (pixelraum `src/palette.rs` @ 81927d8, same author,
//! MIT OR Apache-2.0); the lookup is unchanged.

use std::collections::BTreeMap;

/// Up to 256 sRGB colours. `nearest` takes a colour of the palette to its first index and any
/// other colour to the palette entry nearest the centre of its 6-bit cell.
#[derive(Clone, Debug)]
pub struct Palette {
    colors: Vec<[u8; 3]>,
    exact: BTreeMap<[u8; 3], u8>,
    /// Nearest index for every colour with 6 bits per channel.
    cache: Vec<u8>,
    /// One bit per 6-bit cell: some palette colour lies in it, so `exact` must be asked.
    has_exact: Vec<u64>,
}

impl Palette {
    /// The palette of `rgb` (RGB triples); None for no colour, more than 256 or a partial triple.
    pub fn new(rgb: &[u8]) -> Option<Palette> {
        let n = rgb.len() / 3;
        if n == 0 || n > 256 || !rgb.len().is_multiple_of(3) {
            return None;
        }
        let colors: Vec<[u8; 3]> = rgb
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let mut exact = BTreeMap::new();
        let mut has_exact = vec![0u64; 64 * 64 * 64 / 64];
        for (i, c) in colors.iter().enumerate() {
            exact.entry(*c).or_insert(i as u8);
            let k = cell(*c);
            has_exact[k / 64] |= 1 << (k % 64);
        }
        let mut cache = vec![0u8; 64 * 64 * 64];
        for r in 0..64u32 {
            for g in 0..64u32 {
                for b in 0..64u32 {
                    let c = [(r * 4 + 2) as i32, (g * 4 + 2) as i32, (b * 4 + 2) as i32];
                    cache[((r * 64 + g) * 64 + b) as usize] = nearest_slow(&colors, c);
                }
            }
        }
        Some(Palette {
            colors,
            exact,
            cache,
            has_exact,
        })
    }

    /// The colours in order.
    pub fn colors(&self) -> &[[u8; 3]] {
        &self.colors
    }

    /// Nearest palette index. Colours that are in the palette map to their first index exactly.
    #[inline]
    pub fn nearest(&self, c: [u8; 3]) -> u8 {
        let k = cell(c);
        if self.has_exact[k / 64] >> (k % 64) & 1 != 0
            && let Some(&i) = self.exact.get(&c)
        {
            return i;
        }
        self.cache[k]
    }

    /// The lookup as tables, for a GPU copy of [`nearest`](Self::nearest): the index of each
    /// 6-bit cell (`((r >> 2) * 64 + (g >> 2)) * 64 + (b >> 2)`), and one bit per cell (bit
    /// `k % 64` of word `k / 64`) where a palette colour lies, to be matched exactly first.
    pub fn tables(&self) -> (&[u8], &[u64]) {
        (&self.cache, &self.has_exact)
    }
}

#[inline]
fn cell(c: [u8; 3]) -> usize {
    ((c[0] as usize >> 2) * 64 + (c[1] as usize >> 2)) * 64 + (c[2] as usize >> 2)
}

fn nearest_slow(colors: &[[u8; 3]], c: [i32; 3]) -> u8 {
    let mut best = 0usize;
    let mut best_d = i32::MAX;
    for (i, p) in colors.iter().enumerate() {
        // Weighted distance, roughly matching how the eye sees brightness.
        let dr = p[0] as i32 - c[0];
        let dg = p[1] as i32 - c[1];
        let db = p[2] as i32 - c[2];
        let d = 3 * dr * dr + 4 * dg * dg + 2 * db * db;
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_colours_keep_their_first_index_and_others_take_their_cell() {
        let p = Palette::new(&[0, 0, 0, 255, 255, 255, 1, 1, 1, 0, 0, 0]).unwrap();
        assert_eq!(p.nearest([0, 0, 0]), 0, "first of two equal entries");
        assert_eq!(p.nearest([1, 1, 1]), 2, "exact beats the cell's entry");
        assert_eq!(p.nearest([2, 2, 2]), p.tables().0[0], "the cell's entry");
        assert_eq!(p.nearest([250, 250, 250]), 1);
        assert!(Palette::new(&[]).is_none() && Palette::new(&[1, 2]).is_none());
    }
}
