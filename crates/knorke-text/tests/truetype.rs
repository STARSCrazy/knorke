//! ADR 0025 step 3: TrueType fonts rasterised into the same atlas form (feature `ttf`).
#![cfg(feature = "ttf")]

use knorke_assets::Folder;
use knorke_text::{Font, Style, TTF, draw_rgba8, layout};

fn ttf(px: f32) -> Font {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../knorke-integration/assets");
    let bytes = Folder::new(root)
        .bytes("fonts/atkinson_hyperlegible", "ttf")
        .unwrap();
    Font::from_ttf(&bytes, px, (' '..='~').chain(['ä', 'ö', 'ü', 'ß'])).unwrap()
}

/// Ink bounds of a canvas: (left, top, right, bottom), exclusive.
fn ink(canvas: &[u8], w: usize) -> (usize, usize, usize, usize) {
    let mut b = (usize::MAX, usize::MAX, 0, 0);
    for (i, p) in canvas.chunks(4).enumerate() {
        if p[3] > 0 {
            let (x, y) = (i % w, i / w);
            b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
        }
    }
    b
}

#[test]
fn two_sizes_scale_and_sit_on_one_baseline() {
    let mut out = Vec::new();
    let mut heights = Vec::new();
    for px in [16.0, 32.0] {
        let font = ttf(px);
        let m = layout(&font, "Hxy", &Style::default(), &mut out);
        assert_eq!(m.missing, 0);
        assert!(m.height >= px as i32, "line {} at {px}", m.height);
        let (w, h) = (m.width as usize + 4, m.height as usize + 4);
        let mut canvas = vec![0u8; w * h * 4];
        draw_rgba8(
            &mut canvas,
            (w as u32, h as u32),
            &font,
            &out,
            [2, 2],
            [255; 4],
        );
        let (l, t, r, b) = ink(&canvas, w);
        assert!(l < r && t < b, "nothing drawn at {px}");
        // 'H' sits on the baseline, 'y' hangs below it.
        let h_bottom = (0..w * h)
            .filter(|i| {
                i % w < 2 + font.metrics(out[0].index).advance as usize && canvas[i * 4 + 3] > 0
            })
            .map(|i| i / w)
            .max()
            .unwrap();
        assert!(b > h_bottom + 1, "descender of y at {px}");
        heights.push(b - t);
    }
    // Twice the size: about twice the ink height.
    let ratio = heights[1] as f32 / heights[0] as f32;
    assert!((1.8..2.2).contains(&ratio), "ratio {ratio}");
}

#[test]
fn umlauts_and_missing() {
    let font = ttf(20.0);
    let mut out = Vec::new();
    assert_eq!(
        layout(&font, "Größe", &Style::default(), &mut out).missing,
        0
    );
    // '€' was not requested: drawn as '?'.
    let m = layout(&font, "€", &Style::default(), &mut out);
    assert_eq!((m.missing, out[0].index), (1, font.index('?').unwrap()));
}

#[test]
fn bad_files_and_sizes() {
    assert_eq!(
        Font::from_ttf(b"not a font", 16.0, ['a']).unwrap_err().code,
        TTF
    );
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../knorke-integration/assets");
    let bytes = Folder::new(root)
        .bytes("fonts/atkinson_hyperlegible", "ttf")
        .unwrap();
    assert_eq!(Font::from_ttf(&bytes, 0.0, ['a']).unwrap_err().code, TTF);
    assert_eq!(
        Font::from_ttf(&bytes, 2000.0, '!'..='~').unwrap_err().code,
        knorke_text::ATLAS_FULL
    );
}
