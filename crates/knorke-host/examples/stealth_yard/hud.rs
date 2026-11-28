//! The yard's HUD (ADR 0025 step 5): a help line, and when a guard has caught the intruder
//! "Erwischt!" with a menu. The menu belongs to the game, not the simulation: "Neustart"
//! rebuilds the simulation, "Beenden" ends the program.

use knorke_assets::Image;
use knorke_input::{Button, InputEvent, Scancode};
use knorke_text::ui::{Menu, MenuInput, MenuResult, fill_rect_rgba8};
use knorke_text::{Align, Font, Glyph, Style, draw_rgba8, layout};
use knorke_types::Diagnostic;

/// Index of "Neustart" in the menu.
pub(crate) const RESTART: usize = 0;

pub(crate) struct Hud {
    font: Font,
    glyphs: Vec<Glyph>,
    /// Open while the intruder is caught.
    menu: Option<Menu>,
}

impl Hud {
    /// `font` is the scene's bitmap font, 16 × 6 cells from the space.
    pub(crate) fn new(font: &Image) -> Result<Self, Diagnostic> {
        Ok(Self {
            font: Font::from_grid(&font.rgba, font.width, font.height, 16, 6, ' ')?,
            glyphs: Vec::with_capacity(64),
            menu: None,
        })
    }

    /// Opens the menu once the intruder is caught and feeds it this frame's key presses.
    pub(crate) fn input(&mut self, events: &[InputEvent], caught: bool) -> Option<MenuResult> {
        if !caught {
            self.menu = None;
            return None;
        }
        let menu = self
            .menu
            .get_or_insert_with(|| Menu::new(["Neustart", "Beenden"]));
        events.iter().find_map(|e| match *e {
            InputEvent::Button {
                button: Button::Key(key),
                down: true,
            } => match key {
                Scancode::UP => menu.apply(MenuInput::Up),
                Scancode::DOWN => menu.apply(MenuInput::Down),
                Scancode::RETURN | Scancode::SPACE => menu.apply(MenuInput::Confirm),
                _ => None,
            },
            _ => None,
        })
    }

    /// Draws onto the view's cleared HUD canvas of `size`.
    pub(crate) fn draw(&mut self, canvas: &mut [u8], size: (u32, u32)) {
        let (w, h) = (size.0 as i32, size.1 as i32);
        let line = self.font.line_height();
        let centre = Style {
            max_width: Some(w),
            align: Align::Center,
        };
        fill_rect_rgba8(canvas, size, [0, h - line - 4, w, line + 4], [0, 0, 0, 150]);
        layout(
            &self.font,
            "Pfeile: gehen   Esc: Ende",
            &centre,
            &mut self.glyphs,
        );
        draw_rgba8(
            canvas,
            size,
            &self.font,
            &self.glyphs,
            [0, h - line - 2],
            [200, 200, 190, 255],
        );

        if let Some(menu) = &self.menu {
            let (bw, bh) = (12 * 8, 4 * line + 8);
            let (x, y) = ((w - bw) / 2, (h - bh) / 2);
            fill_rect_rgba8(canvas, size, [x, y, bw, bh], [10, 10, 20, 210]);
            let in_box = Style {
                max_width: Some(bw),
                align: Align::Center,
            };
            layout(&self.font, "Erwischt!", &in_box, &mut self.glyphs);
            draw_rgba8(
                canvas,
                size,
                &self.font,
                &self.glyphs,
                [x, y + 4],
                [235, 70, 60, 255],
            );
            let colors = [[170, 170, 160, 255], [255, 220, 90, 255]];
            let at = [x, y + 4 + 2 * line];
            menu.draw_rgba8(canvas, size, &self.font, at, bw, colors, &mut self.glyphs);
        }
    }
}
