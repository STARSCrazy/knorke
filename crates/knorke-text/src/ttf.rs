//! TrueType fonts (feature `ttf`): rasterised once at load into the same atlas form as a
//! bitmap font. Rasteriser: `fontdue` (MIT OR Apache-2.0 OR Zlib), chosen in ADR 0025 over
//! `ab_glyph` (Apache-2.0 only, two more crates).

use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use knorke_types::{Diagnostic, DiagnosticCode};

use crate::{Font, GlyphMetrics};

/// The font file cannot be read.
pub const TTF: DiagnosticCode = DiagnosticCode::new("knorke.text.ttf");
/// The requested characters do not fit into the atlas.
pub const ATLAS_FULL: DiagnosticCode = DiagnosticCode::new("knorke.text.atlas_full");

/// Atlas width; rows of glyphs are stacked until this height.
const ATLAS_W: u32 = 512;
const ATLAS_MAX_H: u32 = 2048;
/// Empty pixels between glyphs, so filtered GPU sampling does not bleed.
const PAD: u32 = 1;

/// Pixels rounded to the nearest whole one (no `f32::round` without `std`).
fn round(v: f32) -> i32 {
    if v >= 0.0 {
        (v + 0.5) as i32
    } else {
        (v - 0.5) as i32
    }
}

impl Font {
    /// Rasterises `chars` of a TrueType/OpenType font at `px` pixels per em. Characters the
    /// font does not have are left out (layout draws them as `?`). Line height is the font's
    /// own line distance at that size.
    ///
    /// # Errors
    /// [`TTF`] for an unreadable file or a size not above 0, [`ATLAS_FULL`] when the glyphs
    /// need more than 512 × 2048 pixels.
    pub fn from_ttf(
        bytes: &[u8],
        px: f32,
        chars: impl IntoIterator<Item = char>,
    ) -> Result<Self, Diagnostic> {
        if !(px > 0.0 && px.is_finite()) {
            return Err(Diagnostic::error(TTF, format!("size {px} must be above 0")));
        }
        let settings = fontdue::FontSettings {
            scale: px,
            ..fontdue::FontSettings::default()
        };
        let font = fontdue::Font::from_bytes(bytes, settings)
            .map_err(|e| Diagnostic::error(TTF, format!("font file: {e}")))?;
        let line = font
            .horizontal_line_metrics(px)
            .ok_or_else(|| Diagnostic::error(TTF, "font has no horizontal line metrics"))?;
        let ascent = round(line.ascent);

        let mut atlas = vec![0u8; (ATLAS_W * ATLAS_MAX_H) as usize];
        let mut glyphs = Vec::new();
        // Shelf packing: left to right, a new row when the width is used up.
        let (mut x, mut y, mut row_h) = (PAD, PAD, 0u32);
        let mut used_h = 0u32;
        for c in chars {
            if font.lookup_glyph_index(c) == 0 && c != ' ' {
                continue;
            }
            let (m, cover) = font.rasterize(c, px);
            let (w, h) = (m.width as u32, m.height as u32);
            if x + w + PAD > ATLAS_W {
                (x, y, row_h) = (PAD, y + row_h + PAD, 0);
            }
            if w + 2 * PAD > ATLAS_W || y + h + PAD > ATLAS_MAX_H {
                return Err(Diagnostic::error(
                    ATLAS_FULL,
                    format!(
                        "characters at {px} px need more than {ATLAS_W} x {ATLAS_MAX_H} pixels"
                    ),
                ));
            }
            for row in 0..h {
                let dst = ((y + row) * ATLAS_W + x) as usize;
                let src = (row * w) as usize;
                atlas[dst..dst + w as usize].copy_from_slice(&cover[src..src + w as usize]);
            }
            glyphs.push((
                c,
                GlyphMetrics {
                    x: x as u16,
                    y: y as u16,
                    w: w as u16,
                    h: h as u16,
                    // fontdue measures from the baseline upwards; lines start at their top.
                    offset: [m.xmin as i16, (ascent - (m.ymin + h as i32)) as i16],
                    advance: round(m.advance_width) as i16,
                },
            ));
            x += w + PAD;
            row_h = row_h.max(h);
            used_h = used_h.max(y + h + PAD);
        }
        atlas.truncate((ATLAS_W * used_h.max(1)) as usize);
        let line_height = round(line.new_line_size).max(1);
        Ok(Self::from_parts(
            atlas,
            (ATLAS_W, used_h.max(1)),
            glyphs,
            line_height,
        ))
    }
}
