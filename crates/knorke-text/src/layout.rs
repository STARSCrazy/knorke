use alloc::vec::Vec;

use crate::Font;

/// Horizontal alignment of each line inside the text block.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Lines start at x = 0.
    #[default]
    Left,
    /// Lines are centred in the block.
    Center,
    /// Lines end at the right edge of the block.
    Right,
}

/// How [`layout`] places text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// Wrap at word boundaries so no line is wider; a word longer than this breaks between
    /// characters. `None` wraps only at `\n`.
    pub max_width: Option<i32>,
    /// Alignment inside the block: `max_width` if given, else the widest line.
    pub align: Align,
}

/// One placed character: pen position (left edge, top of its line) relative to the block's
/// top-left corner, and its index in the [`Font`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    /// Pen x.
    pub x: i32,
    /// Top of the line.
    pub y: i32,
    /// Index for [`Font::metrics`].
    pub index: u32,
}

/// Size of a laid-out block and how many characters the font lacked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Measure {
    /// Width of the block.
    pub width: i32,
    /// Height of the block (lines × line height).
    pub height: i32,
    /// Characters the font does not have; drawn as `?` if it has that.
    pub missing: u32,
}

/// Lays out `text` into `out` (cleared first; kept capacity means no allocation once it is
/// large enough). Spaces move the pen but produce no glyph.
pub fn layout(font: &Font, text: &str, style: &Style, out: &mut Vec<Glyph>) -> Measure {
    out.clear();
    let line_h = font.line_height();
    let fallback = font.index('?');
    let space = font
        .index(' ')
        .map_or(line_h / 2, |i| i32::from(font.metrics(i).advance));
    let mut m = Measure::default();
    let (mut pen, mut y) = (0i32, 0i32);
    // Where the current word starts: its first glyph in `out` and the pen there.
    let (mut word_start, mut word_pen) = (0usize, 0i32);
    let mut widest = 0i32;
    // Pen after the last visible character of the line, so trailing spaces do not count.
    let mut line_end = 0i32;
    for c in text.chars() {
        if c == '\n' {
            widest = widest.max(line_end);
            (pen, line_end, y) = (0, 0, y + line_h);
            (word_start, word_pen) = (out.len(), 0);
            continue;
        }
        if c == ' ' {
            pen += space;
            (word_start, word_pen) = (out.len(), pen);
            continue;
        }
        let index = match font.index(c) {
            Some(i) => i,
            None => {
                m.missing += 1;
                match fallback {
                    Some(i) => i,
                    None => continue,
                }
            }
        };
        let advance = i32::from(font.metrics(index).advance);
        if let Some(max) = style.max_width
            && pen + advance > max
            && pen > 0
        {
            let line_start_glyph = out.iter().rposition(|g| g.y != y).map_or(0, |i| i + 1);
            if word_start > line_start_glyph && word_pen > 0 {
                // Move the word that does not fit to the next line.
                widest =
                    widest.max(out[word_start - 1].x + glyph_advance(font, out[word_start - 1]));
                for g in &mut out[word_start..] {
                    g.x -= word_pen;
                    g.y += line_h;
                }
                pen -= word_pen;
            } else {
                // The word alone is too wide: break between characters.
                widest = widest.max(line_end);
                pen = 0;
                word_start = out.len();
            }
            y += line_h;
            word_pen = 0;
        }
        out.push(Glyph { x: pen, y, index });
        pen += advance;
        line_end = pen;
    }
    widest = widest.max(line_end);
    m.width = style.max_width.unwrap_or(widest).max(widest);
    m.height = y + line_h;
    if style.align != Align::Left {
        align(font, out, style.align, m.width);
    }
    m
}

fn glyph_advance(font: &Font, g: Glyph) -> i32 {
    i32::from(font.metrics(g.index).advance)
}

/// Shifts each line (a run of glyphs with the same `y`) inside a block `width` wide.
fn align(font: &Font, out: &mut [Glyph], align: Align, width: i32) {
    let mut start = 0;
    while start < out.len() {
        let y = out[start].y;
        let end = start + out[start..].iter().take_while(|g| g.y == y).count();
        let last = out[end - 1];
        let free = width - (last.x + glyph_advance(font, last));
        let shift = if align == Align::Center {
            free / 2
        } else {
            free
        };
        for g in &mut out[start..end] {
            g.x += shift;
        }
        start = end;
    }
}

/// Blends `glyphs` at `origin` into an RGBA8 canvas `width` × `height` with `color`
/// (straight alpha). Parts outside the canvas are skipped. Blending happens on the stored
/// bytes (sRGB); for hard-edged bitmap fonts that is exact, for antialiased edges a little
/// dark – acceptable for UI text, which is not lit.
pub fn draw_rgba8(
    canvas: &mut [u8],
    (width, height): (u32, u32),
    font: &Font,
    glyphs: &[Glyph],
    origin: [i32; 2],
    color: [u8; 4],
) {
    let (aw, _) = font.atlas_size();
    let atlas = font.atlas();
    let (w, h) = (width as i32, height as i32);
    for g in glyphs {
        let gm = font.metrics(g.index);
        let x0 = origin[0] + g.x + i32::from(gm.offset[0]);
        let y0 = origin[1] + g.y + i32::from(gm.offset[1]);
        for gy in 0..i32::from(gm.h) {
            let y = y0 + gy;
            if !(0..h).contains(&y) {
                continue;
            }
            for gx in 0..i32::from(gm.w) {
                let x = x0 + gx;
                if !(0..w).contains(&x) {
                    continue;
                }
                let src = (u32::from(gm.y) + gy as u32) * aw + u32::from(gm.x) + gx as u32;
                let a = u32::from(atlas[src as usize]) * u32::from(color[3]) / 255;
                if a == 0 {
                    continue;
                }
                let at = ((y * w + x) * 4) as usize;
                for (dst, src) in canvas[at..at + 3].iter_mut().zip(color) {
                    let d = u32::from(*dst);
                    *dst = ((d * (255 - a) + u32::from(src) * a + 127) / 255) as u8;
                }
                let d = u32::from(canvas[at + 3]);
                canvas[at + 3] = (a + d * (255 - a) / 255) as u8;
            }
        }
    }
}
