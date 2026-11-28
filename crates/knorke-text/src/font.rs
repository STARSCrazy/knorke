use alloc::format;
use alloc::vec::Vec;
use knorke_types::{Diagnostic, DiagnosticCode};

/// The image size does not fit the grid, or the grid holds no character.
pub const BAD_GRID: DiagnosticCode = DiagnosticCode::new("knorke.text.bad_grid");

/// Where one character sits in the atlas and how it moves the pen, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlyphMetrics {
    /// Left edge in the atlas.
    pub x: u16,
    /// Top edge in the atlas.
    pub y: u16,
    /// Width in the atlas.
    pub w: u16,
    /// Height in the atlas.
    pub h: u16,
    /// Offset of the atlas rectangle from the pen (x) and from the top of the line (y).
    pub offset: [i16; 2],
    /// How far the pen moves after the character.
    pub advance: i16,
}

/// A font in atlas form: coverage bytes (0 = empty, 255 = full) and metrics per character,
/// sorted by character for a binary search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Font {
    atlas: Vec<u8>,
    atlas_size: (u32, u32),
    chars: Vec<char>,
    metrics: Vec<GlyphMetrics>,
    line_height: i32,
}

impl Font {
    /// A bitmap font from an RGBA8 image (rows top to bottom) cut into `cols` × `rows` equal
    /// cells; the cells hold consecutive characters from `first`, row by row. Coverage is the
    /// alpha channel. Every character is as wide as a cell.
    ///
    /// # Errors
    /// [`BAD_GRID`] when the image is empty, does not split evenly, or has the wrong length.
    pub fn from_grid(
        rgba: &[u8],
        width: u32,
        height: u32,
        cols: u32,
        rows: u32,
        first: char,
    ) -> Result<Self, Diagnostic> {
        let fits = cols > 0
            && rows > 0
            && width > 0
            && height > 0
            && width.is_multiple_of(cols)
            && height.is_multiple_of(rows)
            && width / cols <= u32::from(u16::MAX)
            && rgba.len() as u64 == u64::from(width) * u64::from(height) * 4;
        if !fits {
            return Err(Diagnostic::error(
                BAD_GRID,
                format!(
                    "{width} x {height} image ({} bytes) does not split into {cols} x {rows} cells",
                    rgba.len()
                ),
            ));
        }
        let (cw, ch) = (width / cols, height / rows);
        let mut chars = Vec::with_capacity((cols * rows) as usize);
        let mut metrics = Vec::with_capacity(chars.capacity());
        for i in 0..cols * rows {
            // Skips the surrogate gap; a grid never spans it in practice.
            let Some(c) = char::from_u32(first as u32 + i) else {
                continue;
            };
            chars.push(c);
            metrics.push(GlyphMetrics {
                x: ((i % cols) * cw) as u16,
                y: ((i / cols) * ch) as u16,
                w: cw as u16,
                h: ch as u16,
                offset: [0, 0],
                advance: cw as i16,
            });
        }
        Ok(Self {
            atlas: rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
            atlas_size: (width, height),
            chars,
            metrics,
            line_height: ch as i32,
        })
    }

    /// A font from parts, e.g. a rasterised TrueType font. `glyphs` need not be sorted;
    /// a later duplicate of a character wins.
    pub fn from_parts(
        atlas: Vec<u8>,
        atlas_size: (u32, u32),
        mut glyphs: Vec<(char, GlyphMetrics)>,
        line_height: i32,
    ) -> Self {
        glyphs.sort_by_key(|g| g.0);
        glyphs.dedup_by(|later, earlier| {
            let same = later.0 == earlier.0;
            if same {
                earlier.1 = later.1;
            }
            same
        });
        Self {
            atlas,
            atlas_size,
            chars: glyphs.iter().map(|g| g.0).collect(),
            metrics: glyphs.iter().map(|g| g.1).collect(),
            line_height,
        }
    }

    /// Index of `c` for [`Font::metrics`], if the font has it.
    pub fn index(&self, c: char) -> Option<u32> {
        self.chars.binary_search(&c).ok().map(|i| i as u32)
    }

    /// Metrics of the character at `index`.
    pub fn metrics(&self, index: u32) -> GlyphMetrics {
        self.metrics[index as usize]
    }

    /// Distance between two lines, in pixels.
    pub fn line_height(&self) -> i32 {
        self.line_height
    }

    /// Coverage bytes, `atlas_size().0` per row.
    pub fn atlas(&self) -> &[u8] {
        &self.atlas
    }

    /// Width and height of the atlas.
    pub fn atlas_size(&self) -> (u32, u32) {
        self.atlas_size
    }
}
