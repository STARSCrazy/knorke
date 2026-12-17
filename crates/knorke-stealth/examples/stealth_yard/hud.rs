//! The yard's HUD (ADR 0025 step 5): a help line, and when a guard has caught the intruder
//! "Erwischt!" with a menu. The menu belongs to the game, not the simulation: "Neustart"
//! rebuilds the simulation, "Beenden" ends the program.

use knorke_assets::Image;
use knorke_input::{Button, InputEvent, Scancode};
use knorke_stealth::{DASH_RECHARGE, PULSE_RECHARGE, Phase, Raid};
use knorke_text::ui::{Menu, MenuInput, MenuResult, fill_rect_rgba8};
use knorke_text::{Align, Font, Glyph, Style, draw_rgba8, layout};
use knorke_types::{Diagnostic, Tick};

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

    pub(crate) fn draw_raid(
        &mut self,
        canvas: &mut [u8],
        size: (u32, u32),
        raid: &Raid,
        tick: Tick,
    ) {
        let (w, h) = (size.0 as i32, size.1 as i32);
        const INK: [u8; 4] = [8, 15, 27, 245];
        const TEXT: [u8; 4] = [224, 240, 239, 255];
        const CYAN: [u8; 4] = [116, 248, 234, 255];
        const GREEN: [u8; 4] = [158, 247, 159, 255];
        const AMBER: [u8; 4] = [255, 171, 90, 255];
        const QUIET: [u8; 4] = [151, 174, 193, 255];
        let (goal, accent) = match raid.phase {
            Phase::Infiltrate => ("KERN HOLEN", CYAN),
            Phase::Extract => ("ALARM / ZUM AUSGANG", AMBER),
            Phase::Escaped => ("KERN GEBORGEN", GREEN),
            Phase::Failed => ("SIGNAL VERLOREN", AMBER),
        };
        fill_rect_rgba8(canvas, size, [0, 0, w, 16], INK);
        fill_rect_rgba8(canvas, size, [0, 15, w, 1], [51, 80, 101, 255]);
        fill_rect_rgba8(canvas, size, [0, 14, 73, 2], accent);
        self.label(canvas, size, [8, 4], "BLACKOUT", TEXT);
        self.label(canvas, size, [88, 4], goal, accent);
        for i in 0..3 {
            let x = w - 39 + i * 11;
            let active = i < i32::from(raid.integrity);
            let color = if active { GREEN } else { [57, 65, 81, 255] };
            fill_rect_rgba8(canvas, size, [x, 5, 8, 6], color);
            fill_rect_rgba8(canvas, size, [x + 2, 4, 4, 8], color);
        }

        fill_rect_rgba8(canvas, size, [0, h - 16, w, 16], INK);
        fill_rect_rgba8(canvas, size, [0, h - 16, w, 1], [51, 80, 101, 255]);
        self.label(canvas, size, [8, h - 11], "WASD / PFEILE", QUIET);
        for (x, label, spent, duration) in [
            (128, "SPACE  DASH", raid.dash_ready, DASH_RECHARGE),
            (240, "E  IMPULS", raid.pulse_ready, PULSE_RECHARGE),
        ] {
            let left = spent.age(tick).min(duration);
            self.label(
                canvas,
                size,
                [x, h - 12],
                label,
                if left == 0 { CYAN } else { QUIET },
            );
            let width = label.len() as i32 * 8 - 3;
            fill_rect_rgba8(canvas, size, [x, h - 3, width, 1], [49, 70, 91, 255]);
            let filled = (u64::from(width as u32) * (duration - left) / duration) as i32;
            fill_rect_rgba8(canvas, size, [x, h - 3, filled, 1], CYAN);
        }

        if raid.phase.finished() {
            let bw = 192;
            let bh = 64;
            let x = (w - bw) / 2;
            let y = (h - bh) / 2;
            fill_rect_rgba8(canvas, size, [0, 16, w, h - 32], [4, 8, 18, 110]);
            fill_rect_rgba8(canvas, size, [x, y, bw, bh], INK);
            fill_rect_rgba8(canvas, size, [x, y, bw, 2], accent);
            self.label(
                canvas,
                size,
                [(w - goal.len() as i32 * 8) / 2, y + 11],
                goal,
                accent,
            );
            if let Some(menu) = &self.menu {
                menu.draw_rgba8(
                    canvas,
                    size,
                    &self.font,
                    [x, y + 27],
                    bw,
                    [QUIET, TEXT],
                    &mut self.glyphs,
                );
            }
        }
    }

    fn label(
        &mut self,
        canvas: &mut [u8],
        size: (u32, u32),
        at: [i32; 2],
        text: &str,
        color: [u8; 4],
    ) {
        layout(&self.font, text, &Style::default(), &mut self.glyphs);
        draw_rgba8(canvas, size, &self.font, &self.glyphs, at, color);
    }
}
