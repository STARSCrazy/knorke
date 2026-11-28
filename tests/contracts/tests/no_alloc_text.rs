//! Contract: once the glyph buffer is large enough, laying out and drawing text allocate
//! nothing – a HUD does this every frame (ADR 0025, ADR 0006). Own test binary with a single
//! test, so the process-wide allocation counter is not disturbed by other tests.

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_text::{Align, Font, Style, draw_rgba8, layout};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn text_steady_state_allocates_nothing() {
    // A 2 x 1 grid: ' ' empty, '!' full, 4 x 4 pixels each.
    let mut rgba = vec![0u8; 8 * 4 * 4];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if i % 8 >= 4 {
            px[3] = 255;
        }
    }
    let font = Font::from_grid(&rgba, 8, 4, 2, 1, ' ').unwrap();
    let style = Style {
        max_width: Some(40),
        align: Align::Center,
    };
    let mut glyphs = Vec::with_capacity(64);
    let mut canvas = vec![0u8; 64 * 64 * 4];
    let texts = ["!! !!! !", "!!!!!!!!!!!!!!!!\n!", "? ! ?"];

    let before = allocations();
    let mut missing = 0;
    for frame in 0..1000usize {
        let m = layout(&font, texts[frame % texts.len()], &style, &mut glyphs);
        missing += m.missing;
        draw_rgba8(
            &mut canvas,
            (64, 64),
            &font,
            &glyphs,
            [2, 2],
            [255, 255, 255, 255],
        );
    }
    assert_eq!(allocations() - before, 0);
    assert!(missing > 0);
}
