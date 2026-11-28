//! A small UI (ADR 0025): state as data, no callbacks (ADR 0008). The game maps its input
//! bindings to [`MenuInput`] and decides what a choice does; a choice that changes the
//! simulation goes in as a command (ADR 0010).

use alloc::string::String;
use alloc::vec::Vec;

use crate::{Align, Font, Glyph, Style, draw_rgba8, layout};

/// What the player did to a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuInput {
    /// Previous entry (wraps around).
    Up,
    /// Next entry (wraps around).
    Down,
    /// Choose the selected entry.
    Confirm,
    /// Leave the menu without a choice.
    Back,
}

/// What a [`MenuInput`] led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuResult {
    /// The entry with this index was chosen.
    Chosen(usize),
    /// The menu was left.
    Closed,
}

/// A vertical list of entries with one selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    entries: Vec<String>,
    selected: usize,
}

impl Menu {
    /// A menu with the first entry selected.
    pub fn new(entries: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            entries: entries.into_iter().map(Into::into).collect(),
            selected: 0,
        }
    }

    /// The entries.
    pub fn entries(&self) -> &[String] {
        &self.entries
    }

    /// Index of the selected entry (0 for an empty menu).
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Applies one input. `Confirm` on an empty menu chooses nothing.
    pub fn apply(&mut self, input: MenuInput) -> Option<MenuResult> {
        let n = self.entries.len();
        match input {
            MenuInput::Up if n > 0 => self.selected = (self.selected + n - 1) % n,
            MenuInput::Down if n > 0 => self.selected = (self.selected + 1) % n,
            MenuInput::Confirm if n > 0 => return Some(MenuResult::Chosen(self.selected)),
            MenuInput::Back => return Some(MenuResult::Closed),
            _ => {}
        }
        None
    }

    /// Draws the entries centred one per line in a block `width` wide at `origin`, the
    /// selected one in `colors[1]`, the others in `colors[0]`. `glyphs` is the caller's
    /// reused buffer.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rgba8(
        &self,
        canvas: &mut [u8],
        size: (u32, u32),
        font: &Font,
        origin: [i32; 2],
        width: i32,
        colors: [[u8; 4]; 2],
        glyphs: &mut Vec<Glyph>,
    ) {
        let style = Style {
            max_width: Some(width),
            align: Align::Center,
        };
        for (i, entry) in self.entries.iter().enumerate() {
            layout(font, entry, &style, glyphs);
            let at = [origin[0], origin[1] + i as i32 * font.line_height()];
            let color = colors[usize::from(i == self.selected)];
            draw_rgba8(canvas, size, font, glyphs, at, color);
        }
    }
}

/// Blends a filled rectangle (a panel behind text) into an RGBA8 canvas, clipped to it.
pub fn fill_rect_rgba8(
    canvas: &mut [u8],
    (width, height): (u32, u32),
    [x, y, w, h]: [i32; 4],
    color: [u8; 4],
) {
    let a = u32::from(color[3]);
    let (cw, ch) = (width as i32, height as i32);
    for py in y.clamp(0, ch)..(y + h).clamp(0, ch) {
        for px in x.clamp(0, cw)..(x + w).clamp(0, cw) {
            let at = ((py * cw + px) * 4) as usize;
            for (dst, src) in canvas[at..at + 3].iter_mut().zip(color) {
                *dst = ((u32::from(*dst) * (255 - a) + u32::from(src) * a + 127) / 255) as u8;
            }
            canvas[at + 3] = (a + u32::from(canvas[at + 3]) * (255 - a) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_wraps_confirms_and_closes() {
        let mut m = Menu::new(["Restart", "Quit"]);
        assert_eq!(m.apply(MenuInput::Up), None);
        assert_eq!(m.selected(), 1);
        assert_eq!(m.apply(MenuInput::Down), None);
        assert_eq!(m.selected(), 0);
        assert_eq!(m.apply(MenuInput::Confirm), Some(MenuResult::Chosen(0)));
        assert_eq!(m.apply(MenuInput::Back), Some(MenuResult::Closed));

        let mut empty = Menu::new(Vec::<String>::new());
        for input in [MenuInput::Up, MenuInput::Down, MenuInput::Confirm] {
            assert_eq!(empty.apply(input), None);
        }
        assert_eq!(empty.selected(), 0);
    }

    #[test]
    fn panel_blends_and_clips() {
        let mut canvas = [0u8, 0, 0, 255].repeat(4);
        fill_rect_rgba8(&mut canvas, (2, 2), [1, -5, 9, 7], [255, 0, 0, 128]);
        // Right column covered at half strength, left column untouched.
        assert_eq!(&canvas[0..4], &[0, 0, 0, 255]);
        assert_eq!(&canvas[4..8], &[128, 0, 0, 255]);
        assert_eq!(&canvas[12..16], &[128, 0, 0, 255]);
    }
}
