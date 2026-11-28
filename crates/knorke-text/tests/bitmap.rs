//! ADR 0025 step 2: bitmap font from a grid, layout and CPU drawing.

use knorke_assets::Folder;
use knorke_text::{Align, BAD_GRID, Font, Glyph, Style, draw_rgba8, layout};

fn font8x8() -> Font {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../knorke-integration/assets");
    let img = Folder::new(root).image("fonts/font8x8").unwrap();
    Font::from_grid(&img.rgba, img.width, img.height, 16, 6, ' ').unwrap()
}

fn xs(out: &[Glyph]) -> Vec<(i32, i32)> {
    out.iter().map(|g| (g.x, g.y)).collect()
}

#[test]
fn draws_the_letter_a() {
    let font = font8x8();
    let mut glyphs = Vec::new();
    layout(&font, "A", &Style::default(), &mut glyphs);
    let mut canvas = vec![0u8; 8 * 8 * 4];
    draw_rgba8(
        &mut canvas,
        (8, 8),
        &font,
        &glyphs,
        [0, 0],
        [255, 255, 255, 255],
    );
    let rows: Vec<String> = canvas
        .chunks(8 * 4)
        .map(|r| {
            r.chunks(4)
                .map(|p| if p[0] > 0 { 'X' } else { '.' })
                .collect()
        })
        .collect();
    // From the font's README: 'A' is 0C 1E 33 33 3F 33 33 00, bit 0 on the left.
    assert_eq!(
        rows,
        [
            "..XX....", ".XXXX...", "XX..XX..", "XX..XX..", "XXXXXX..", "XX..XX..", "XX..XX..",
            "........"
        ]
    );
}

#[test]
fn lines_spaces_and_missing_characters() {
    let font = font8x8();
    let mut out = Vec::new();
    let m = layout(&font, "ab c\nd", &Style::default(), &mut out);
    assert_eq!(xs(&out), [(0, 0), (8, 0), (24, 0), (0, 8)]);
    assert_eq!((m.width, m.height, m.missing), (32, 16, 0));

    // 'ä' is not in the font: drawn as '?' and counted.
    let m = layout(&font, "ä", &Style::default(), &mut out);
    assert_eq!(m.missing, 1);
    assert_eq!(out[0].index, font.index('?').unwrap());
}

#[test]
fn wraps_at_words_and_breaks_long_words() {
    let font = font8x8();
    let mut out = Vec::new();
    let wrap = Style {
        max_width: Some(40),
        align: Align::Left,
    };
    // "ab cd" fits (40 px); "ef" moves to the next line.
    let m = layout(&font, "ab cd ef", &wrap, &mut out);
    assert_eq!(xs(&out), [(0, 0), (8, 0), (24, 0), (32, 0), (0, 8), (8, 8)]);
    assert_eq!((m.width, m.height), (40, 16));
    // A seven-letter word in 40 px: five, then two.
    layout(&font, "abcdefg", &wrap, &mut out);
    assert_eq!(
        out[4],
        Glyph {
            x: 32,
            y: 0,
            index: out[4].index
        }
    );
    assert_eq!((out[5].x, out[5].y), (0, 8));
}

#[test]
fn aligns_lines() {
    let font = font8x8();
    let mut out = Vec::new();
    let centre = Style {
        max_width: Some(40),
        align: Align::Center,
    };
    layout(&font, "ab\nabcd", &centre, &mut out);
    assert_eq!(
        xs(&out),
        [(12, 0), (20, 0), (4, 8), (12, 8), (20, 8), (28, 8)]
    );
    let right = Style {
        max_width: None,
        align: Align::Right,
    };
    layout(&font, "ab\nabcd", &right, &mut out);
    assert_eq!((out[0].x, out[2].x), (16, 0));
}

#[test]
fn bad_grid_and_clipping() {
    let e = Font::from_grid(&[0; 4 * 10 * 8], 10, 8, 3, 1, ' ').unwrap_err();
    assert_eq!(e.code, BAD_GRID);
    assert_eq!(
        Font::from_grid(&[], 0, 0, 1, 1, ' ').unwrap_err().code,
        BAD_GRID
    );
    // Text partly outside a small canvas: no panic, only the inside is drawn.
    let font = font8x8();
    let mut out = Vec::new();
    layout(&font, "AAAA", &Style::default(), &mut out);
    let mut canvas = vec![0u8; 4 * 4 * 4];
    draw_rgba8(&mut canvas, (4, 4), &font, &out, [-6, -3], [255, 0, 0, 255]);
    assert!(canvas.chunks(4).any(|p| p == [255, 0, 0, 255]));
}
