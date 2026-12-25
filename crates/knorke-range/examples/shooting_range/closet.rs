//! The menu of the wardrobe: on the left what to change, on the right what there is. What is
//! picked is sewn on a thread of its own and put on as soon as it is ready.

use std::sync::mpsc::{self, Receiver, Sender};

use knorke_figure::closet::{Choice, Closet, Row};
use knorke_figure::model::Model;
use knorke_figure::steer::{Led, Steer};
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB, SDL_GPU_TEXTUREUSAGE_SAMPLER,
    SDL_GPUBufferUsageFlags,
};
use knorke_gpu::{CommandBuffer, Gpu, Texture, TextureDesc, TextureRef, UploadBuffer};
use knorke_input::{Button, InputState, MouseButton, PadButton, Scancode};
use knorke_math::{Srgba8, Vec3, det};
use knorke_text::ui::fill_rect_rgba8;
use knorke_text::{Font, Glyph, Style, draw_rgba8, layout};
use knorke_types::Diagnostic;

use super::load;

const FONT: &[u8] =
    include_bytes!("../../../knorke-stealth/assets/fonts/atkinson_hyperlegible.ttf");

/// The share of the picture's width it takes, on the right.
const WIDTH: f32 = 0.46;
/// Lines of text it has in its height.
const LINES: usize = 23;
/// How far the camera goes to the right for it.
const ASIDE: f32 = 0.8;
/// The lines above the lists, so many of a list at once, and the line the colours begin in.
const HEAD: usize = 1;
const SHOWN: usize = 16;
const SWATCHES: usize = HEAD + SHOWN + 1;
const MARGIN: i32 = 14;
/// Seconds a key is held until it repeats, and from then on.
const REPEAT: [f32; 2] = [0.35, 0.07];

const ROWS: [(Row, &str); 15] = [
    (Row::Person, "Person"),
    (Row::Hair, "Haare"),
    (Row::Whole, "Kleid, Anzug"),
    (Row::Top, "Oberteil"),
    (Row::Bottom, "Hose, Rock"),
    (Row::Jacket, "Jacke"),
    (Row::Cloak, "Umhang"),
    (Row::Shoes, "Schuhe"),
    (Row::Hat, "Hut, Mütze"),
    (Row::Glasses, "Brille"),
    (Row::Scarf, "Schal"),
    (Row::Gloves, "Handschuhe"),
    (Row::UnderTop, "Wäsche oben"),
    (Row::UnderBottom, "Wäsche unten"),
    (Row::Swimsuit, "Badeanzug"),
];
/// The line below those: whole outfits.
const OUTFITS: usize = ROWS.len();
const OUTFITS_NAME: &str = "Fertige Outfits";
const NOTHING: &str = "(nichts)";
const TITLE: &str = "Kleiderschrank";
const SEWS: &str = "wird angezogen ...";
const HINTS: [&str; 2] = [
    "Pfeiltasten oder Maus: auswählen",
    "F: Farbe    A, D: drehen    K: fertig",
];

/// What cloth and hair can be dyed; the first is as it was made.
const COLOURS: [Option<Srgba8>; 14] = {
    const fn c(r: u8, g: u8, b: u8) -> Option<Srgba8> {
        Some(Srgba8::rgb(r, g, b))
    }
    [
        None,
        c(0xe8, 0xe6, 0xe0),
        c(0x8a, 0x8c, 0x90),
        c(0x24, 0x1f, 0x22),
        c(0x78, 0x42, 0x2e),
        c(0xe4, 0xbc, 0x83),
        c(0xae, 0x50, 0x30),
        c(0xb0, 0x20, 0x2c),
        c(0xd8, 0x70, 0x90),
        c(0xe0, 0xa8, 0x20),
        c(0x4c, 0x80, 0x3c),
        c(0x3f, 0x7f, 0x8c),
        c(0x28, 0x48, 0x98),
        c(0x6a, 0x3c, 0x8c),
    ]
};

const INK: [u8; 4] = [236, 232, 222, 255];
const FAINT: [u8; 4] = [150, 146, 140, 255];
const GROUND: [u8; 4] = [30, 28, 34, 255];
const PICKED: [u8; 4] = [92, 70, 120, 255];
const MARKED: [u8; 4] = [58, 50, 72, 255];

/// What the thread is asked for: the pieces of an outfit.
type Wish = Vec<String>;
type Sewn = Result<(Model, Steer), Diagnostic>;

/// The menu, and what the figure wears of the wardrobe.
pub(crate) struct Fitting<'d> {
    gpu: Gpu<'d>,
    closet: Closet,
    outfits: Vec<(String, Wish)>,
    choice: Choice,
    /// The number of the whole outfit it wears in place of `choice`.
    outfit: Option<usize>,
    wishes: Sender<Wish>,
    sewn: Receiver<(Wish, Sewn)>,
    /// What was asked for last, until it is there.
    waits: Option<Wish>,
    /// Whether it wears anything of all this yet.
    worn: bool,
    pub(crate) open: bool,
    /// The line on the left, and whether the keys move on the right.
    row: usize,
    inside: bool,
    /// The first line shown on the right.
    first: usize,
    /// How long the arrow key has been down, less what it has repeated since.
    held: f32,
    paint: Option<Paint<'d>>,
}

/// What one picture's input asks for.
#[derive(Clone, Copy)]
enum Act {
    Row(usize),
    Item(usize),
    Colour(usize),
    Scroll(isize),
}

impl<'d> Fitting<'d> {
    /// `None` without a wardrobe among the assets.
    pub(crate) fn new(gpu: Gpu<'d>) -> Result<Option<Self>, Diagnostic> {
        let closet = Closet::read(&load::assets())?;
        // the figure the program begins with is no person of the wardrobe
        let Some(choice) = closet.own(closet.items(Row::Person).len() / 2).cloned() else {
            return Ok(None);
        };
        let (wishes, asked) = mpsc::channel::<Wish>();
        let (send, sewn) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(wish) = asked.recv() {
                // only the last of what was picked in the meantime counts
                let wish = asked.try_iter().last().unwrap_or(wish);
                let done = load::dressed(&wish);
                if send.send((wish, done)).is_err() {
                    return;
                }
            }
        });
        Ok(Some(Self {
            gpu,
            closet,
            outfits: load::outfits(),
            choice,
            outfit: None,
            wishes,
            sewn,
            waits: None,
            worn: false,
            open: false,
            row: 0,
            inside: false,
            first: 0,
            held: 0.0,
            paint: None,
        }))
    }

    /// The names on the right, and which of them is worn.
    fn items(&self) -> (Vec<&str>, usize) {
        if self.row == OUTFITS {
            // first what each person wears by herself
            let persons = self.closet.items(Row::Person);
            let own = |i| self.closet.own(i) == Some(&self.choice);
            let worn = match self.outfit {
                Some(i) => Some(persons.len() + i),
                None => (0..persons.len()).find(|&i| own(i)),
            };
            let names = persons.iter().map(|p| &*p.name);
            let names = names.chain(self.outfits.iter().map(|o| &*o.0));
            return (names.collect(), worn.unwrap_or(usize::MAX));
        }
        let row = ROWS[self.row].0;
        let names = self.closet.items(row).iter().map(|i| &*i.name);
        let worn = self.choice.worn(row).filter(|_| self.outfit.is_none());
        if row == Row::Person {
            (names.collect(), worn.unwrap_or(usize::MAX))
        } else {
            let names = std::iter::once(NOTHING).chain(names);
            (names.collect(), worn.map_or(0, |i| i + 1))
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Row(row) => {
                self.row = row;
                self.inside = false;
                self.first = self.first_for(self.items().1);
                return self.repaint();
            }
            Act::Scroll(by) => {
                let most = self.items().0.len().saturating_sub(SHOWN);
                self.first = self.first.saturating_add_signed(by).min(most);
                return self.repaint();
            }
            Act::Item(i) if i >= self.items().0.len() => return,
            Act::Item(i) if self.row == OUTFITS => {
                self.outfit = i.checked_sub(self.closet.items(Row::Person).len());
                if let (None, Some(own)) = (self.outfit, self.closet.own(i)) {
                    self.choice = own.clone();
                }
                self.inside = true;
            }
            Act::Item(i) => {
                let row = ROWS[self.row].0;
                let i = if row == Row::Person {
                    Some(i)
                } else {
                    i.checked_sub(1)
                };
                self.choice.wear(row, i);
                self.outfit = None;
                self.inside = true;
            }
            Act::Colour(i) if self.row != OUTFITS => {
                self.choice.dye(ROWS[self.row].0, COLOURS[i]);
                self.outfit = None;
            }
            Act::Colour(_) => return,
        }
        self.first = self.first_for(self.items().1);
        self.ask();
    }

    /// The first line on the right with line `i` in sight.
    fn first_for(&self, i: usize) -> usize {
        let i = if i == usize::MAX { 0 } else { i };
        self.first.clamp((i + 1).saturating_sub(SHOWN), i)
    }

    fn ask(&mut self) {
        let wish = match self.outfit {
            Some(i) => self.outfits[i].1.clone(),
            None => self.choice.pieces(&self.closet),
        };
        self.waits = Some(wish.clone());
        self.worn = true;
        // the thread is gone only if it panicked, and then said why
        let _ = self.wishes.send(wish);
        self.repaint();
    }

    fn repaint(&mut self) {
        if let Some(paint) = &mut self.paint {
            paint.stale = true;
        }
    }

    /// Whether the player asks for the closed menu.
    pub(crate) fn asked(input: &InputState) -> bool {
        input.pressed(Button::Key(Scancode::K)) || input.pressed(Button::Pad(PadButton::DpadRight))
    }

    /// Moves the camera so that the figure stands beside the menu.
    pub(crate) fn aside(led: &mut Led) {
        let (s, c) = det::sin_cos(led.camera.yaw);
        led.camera.position += Vec3::new(c, 0.0, s) * ASIDE;
        led.aims = false;
    }

    /// Opens the menu, and dresses the figure from the wardrobe if it is not yet.
    pub(crate) fn toggle(&mut self) {
        self.open = !self.open;
        self.repaint();
        if self.open && !self.worn {
            self.ask();
        }
    }

    /// What the input since the last picture, `seconds` ago, does to the open menu. `input` must
    /// not have ended its tick yet. Returns how fast to turn the camera, -1 to 1, and whether the
    /// player is done.
    pub(crate) fn input(&mut self, input: &InputState, seconds: f32) -> (f32, bool) {
        const ARROWS: [(Scancode, PadButton); 4] = [
            (Scancode::UP, PadButton::DpadUp),
            (Scancode::DOWN, PadButton::DpadDown),
            (Scancode::LEFT, PadButton::DpadLeft),
            (Scancode::RIGHT, PadButton::DpadRight),
        ];
        let key = |(k, b)| [Button::Key(k), Button::Pad(b)];
        let held = ARROWS.map(|a| key(a).iter().any(|&b| input.held(b)));
        let pressed = ARROWS.map(|a| key(a).iter().any(|&b| input.pressed(b)));
        self.held = if held.contains(&true) {
            self.held + seconds
        } else {
            0.0
        };
        let again = self.held > REPEAT[0];
        if again {
            self.held -= REPEAT[1];
        }
        let [up, down, left, right] =
            std::array::from_fn(|i| pressed[i] || (i < 2 && again && held[i]));
        if left || right {
            self.inside = right;
            self.repaint();
        }
        let step = i32::from(down) - i32::from(up);
        if step != 0 {
            let (len, at) = if self.inside {
                let (names, worn) = self.items();
                (names.len(), worn)
            } else {
                (OUTFITS + 1, self.row)
            };
            let at = if at == usize::MAX {
                0
            } else {
                (at as i32 + step).rem_euclid(len as i32) as usize
            };
            self.act(if self.inside {
                Act::Item(at)
            } else {
                Act::Row(at)
            });
        }
        let dyes =
            input.pressed(Button::Key(Scancode::F)) || input.pressed(Button::Pad(PadButton::North));
        if dyes && self.row != OUTFITS {
            let now = self.choice.colour(ROWS[self.row].0);
            let i = COLOURS.iter().position(|&c| c == now).unwrap_or(0);
            self.act(Act::Colour((i + 1) % COLOURS.len()));
        }
        let wheel = input.wheel().1;
        if wheel != 0.0 {
            self.act(Act::Scroll(if wheel > 0.0 { -3 } else { 3 }));
        }
        if input.pressed(Button::Mouse(MouseButton::Left))
            && let Some(act) = self
                .paint
                .as_ref()
                .and_then(|p| p.at(input.mouse(), self.first))
        {
            self.act(act);
        }
        let held = |k| f32::from(u8::from(input.held(Button::Key(k))));
        let done = input.pressed(Button::Key(Scancode::K))
            || input.pressed(Button::Key(Scancode::ESCAPE))
            || input.pressed(Button::Pad(PadButton::East));
        (held(Scancode::D) - held(Scancode::A), done)
    }

    /// The figure in what was picked last, once it is sewn.
    pub(crate) fn ready(&mut self) -> Option<Sewn> {
        let (wish, sewn) = self.sewn.try_iter().last()?;
        if self.waits.as_ref() == Some(&wish) {
            self.waits = None;
            self.repaint();
        }
        Some(sewn)
    }

    /// Puts the open menu over the right side of the finished picture.
    pub(crate) fn draw(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        target: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let whole = (target.width(), target.height());
        if !self.open || whole.0 < 64 || whole.1 < 64 {
            return Ok(());
        }
        let mut paint = match self.paint.take().filter(|p| p.whole == whole) {
            Some(paint) => paint,
            None => Paint::new(self.gpu, whole)?,
        };
        if paint.stale {
            paint.menu(self);
            paint.upload.map()?.bytes()[..paint.canvas.len()].copy_from_slice(&paint.canvas);
            cmd.copy_pass()?
                .upload_to_texture(&paint.upload, paint.texture.texture_ref(), true)?;
            paint.stale = false;
        }
        let at = [whole.0 - paint.size.0, 0];
        cmd.blit_at(paint.texture.texture_ref(), target, at)?;
        self.paint = Some(paint);
        Ok(())
    }
}

/// The picture of the menu for one size of the window.
struct Paint<'d> {
    whole: (u32, u32),
    size: (u32, u32),
    font: Font,
    glyphs: Vec<Glyph>,
    canvas: Vec<u8>,
    texture: Texture<'d>,
    upload: UploadBuffer<'d>,
    stale: bool,
}

impl<'d> Paint<'d> {
    fn new(gpu: Gpu<'d>, whole: (u32, u32)) -> Result<Self, Diagnostic> {
        let size = ((whole.0 as f32 * WIDTH) as u32, whole.1);
        let desc = TextureDesc::new(
            size.0,
            size.1,
            SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB,
            SDL_GPU_TEXTUREUSAGE_SAMPLER,
        );
        let canvas = vec![0; (4 * size.0 * size.1) as usize];
        let mut upload = UploadBuffer::new(gpu, SDL_GPUBufferUsageFlags(0), 0, "wardrobe");
        upload.reserve(canvas.len() as u64)?;
        // as high as a line allows, and as wide as the longest names
        let px = det::min(0.68 * size.1 as f32 / LINES as f32, size.0 as f32 / 28.0);
        let letters = (' '..='~').chain("ÄÖÜäöüßéèç".chars());
        Ok(Self {
            whole,
            size,
            font: Font::from_ttf(FONT, det::max(px, 6.0), letters)?,
            glyphs: Vec::new(),
            canvas,
            texture: Texture::new(gpu, desc)?,
            upload,
            stale: true,
        })
    }

    /// The top of line `i`.
    fn top(&self, i: usize) -> i32 {
        i as i32 * self.size.1 as i32 / LINES as i32
    }

    /// Where the list on the right begins.
    fn middle(&self) -> i32 {
        self.size.0 as i32 * 56 / 100
    }

    fn swatch(&self) -> i32 {
        (self.size.0 as i32 - 2 * MARGIN) / COLOURS.len() as i32
    }

    /// What a click at `x` and `y` in the window means, with line `first` the first on the right.
    fn at(&self, (x, y): (f32, f32), first: usize) -> Option<Act> {
        let x = x as i32 - (self.whole.0 - self.size.0) as i32;
        let line = usize::try_from(y as i32 * LINES as i32 / self.size.1 as i32).ok()?;
        if x < 0 {
            return None;
        }
        if (SWATCHES..SWATCHES + 2).contains(&line) {
            let i = usize::try_from((x - MARGIN) / self.swatch()).ok()?;
            return (i < COLOURS.len()).then_some(Act::Colour(i));
        }
        let line = line.checked_sub(HEAD)?;
        if x < self.middle() {
            (line <= OUTFITS).then_some(Act::Row(line))
        } else {
            (line < SHOWN).then_some(Act::Item(first + line))
        }
    }

    fn fill(&mut self, rect: [i32; 4], color: [u8; 4]) {
        fill_rect_rgba8(&mut self.canvas, self.size, rect, color);
    }

    /// Writes `text` into line `i` from `x` on, as much of it as fits before `end`.
    fn write(&mut self, text: &str, i: usize, [x, end]: [i32; 2], color: [u8; 4]) {
        let mut text = text.to_owned();
        while layout(&self.font, &text, &Style::default(), &mut self.glyphs).width > end - x
            && text.pop().is_some()
        {}
        let y = self.top(i) + (self.top(1) - self.font.line_height()) / 2;
        draw_rgba8(
            &mut self.canvas,
            self.size,
            &self.font,
            &self.glyphs,
            [x, y],
            color,
        );
    }

    fn menu(&mut self, of: &Fitting<'_>) {
        let (w, h, high, middle) = (
            self.size.0 as i32,
            self.size.1 as i32,
            self.top(1),
            self.middle(),
        );
        self.fill([0, 0, w, h], GROUND);
        self.write(TITLE, 0, [MARGIN, middle], INK);
        if of.waits.is_some() {
            self.write(SEWS, 0, [middle, w], FAINT);
        }
        let mark = |on: bool| if on { PICKED } else { MARKED };
        self.fill(
            [0, self.top(HEAD + of.row), middle - 4, high],
            mark(!of.inside),
        );
        for (i, name) in ROWS.iter().map(|r| r.1).chain([OUTFITS_NAME]).enumerate() {
            self.write(name, HEAD + i, [MARGIN, middle - 8], INK);
            let Some((row, _)) = ROWS.get(i).filter(|_| of.outfit.is_none()) else {
                continue;
            };
            if let Some(worn) = of.choice.worn(*row) {
                let name = &of.closet.items(*row)[worn].name;
                self.write(name, HEAD + i, [middle * 45 / 100, middle - 8], FAINT);
            }
        }
        let (names, worn) = of.items();
        for (line, (i, name)) in names
            .iter()
            .enumerate()
            .skip(of.first)
            .take(SHOWN)
            .enumerate()
        {
            if i == worn {
                self.fill(
                    [middle, self.top(HEAD + line), w - middle, high],
                    mark(of.inside),
                );
            }
            self.write(name, HEAD + line, [middle + 8, w - 16], INK);
        }
        // how far down the list one is
        if names.len() > SHOWN {
            let long = SHOWN as i32 * high;
            let part = |n: usize| (n as i32) * long / names.len() as i32;
            self.fill(
                [w - 6, self.top(HEAD) + part(of.first), 4, part(SHOWN)],
                FAINT,
            );
        }
        let dyed = ROWS.get(of.row).map(|r| r.0).filter(|&r| r != Row::Person);
        if let Some(row) = dyed.filter(|&r| of.outfit.is_none() && of.choice.worn(r).is_some()) {
            let (now, side) = (of.choice.colour(row), self.swatch());
            let known = COLOURS.contains(&now);
            for (i, &c) in COLOURS.iter().enumerate() {
                let (x, y) = (MARGIN + i as i32 * side, self.top(SWATCHES) + 4);
                let size = (side - 4).min(2 * high - 8);
                if c == now {
                    self.fill([x - 3, y - 3, size + 6, size + 6], INK);
                }
                let shown = c.unwrap_or(Srgba8::rgb(GROUND[0], GROUND[1], GROUND[2]));
                self.fill([x, y, size, size], [shown.r, shown.g, shown.b, 255]);
                if c.is_none() {
                    // as it was made: a cross
                    let cross = if known { INK } else { FAINT };
                    for k in 4..size - 4 {
                        self.fill([x + k, y + k, 2, 2], cross);
                        self.fill([x + k, y + size - k, 2, 2], cross);
                    }
                }
            }
        }
        for (i, hint) in HINTS.iter().enumerate() {
            self.write(hint, SWATCHES + 2 + i, [MARGIN, w], FAINT);
        }
    }
}
