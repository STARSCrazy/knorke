//! The playground of `knorke_range::play` for a window or a film: its signs, and the figure
//! in it.

use knorke_animation::Goal;
use knorke_math::{Vec2, Vec3, Vec3Ext, det};
use knorke_range::play::{Play, SIGNS};
use knorke_range::stroll::{Act, BLAST_TICKS, Stroller};
use knorke_range::view::View;
use knorke_range::{beach, nerves};
use knorke_scene3d::Texture;
use knorke_scene3d::sea::Moment;
use knorke_text::{Align, Font, Style, draw_rgba8, layout};
use knorke_touch::Reaction;

use knorke_figure::steer::{self, Steer};

const FONT: &[u8] =
    include_bytes!("../../../knorke-stealth/assets/fonts/atkinson_hyperlegible.ttf");

/// It ducks from a blast that is nearer than this.
const LOUD: f32 = 12.0;

/// Paints one sign texture with `title\nsubtitle` text.
#[allow(dead_code, reason = "used by the hub and the playground")]
pub(crate) fn paint_sign(text: &str) -> Result<Texture, String> {
    const SIZE: (u32, u32) = (640, 256);
    let chars = || text.chars().chain(" ?".chars());
    let font = |px, chars: &mut dyn Iterator<Item = char>| {
        Font::from_ttf(FONT, px, chars).map_err(|d| d.message)
    };
    let [head, body] = [font(66.0, &mut chars())?, font(40.0, &mut chars())?];
    let mut glyphs = Vec::new();
    let mut canvas: Vec<u8> = (0..SIZE.0 * SIZE.1)
        .flat_map(|i| {
            let (x, y) = (i % SIZE.0, i / SIZE.0);
            let edge = x.min(y).min(SIZE.0 - 1 - x).min(SIZE.1 - 1 - y);
            let [r, g, b] = if edge < 10 {
                [70, 50, 34]
            } else {
                [236, 228, 206]
            };
            [r, g, b, 255]
        })
        .collect();
    let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
    let style = Style {
        max_width: Some(SIZE.0 as i32 - 40),
        align: Align::Center,
    };
    let mut y = 26;
    for (font, text) in [(&head, title), (&body, rest)] {
        let size = layout(font, text, &style, &mut glyphs);
        let ink = [44, 34, 28, 255];
        draw_rgba8(&mut canvas, SIZE, font, &glyphs, [20, y], ink);
        y += size.height + 10;
    }
    Texture::from_rgba(SIZE.0 as usize, SIZE.1 as usize, &canvas)
        .ok_or_else(|| "a sign's texture".to_owned())
}

/// The signs of the stations, painted.
pub(crate) fn signs() -> Result<Vec<(Vec3, f32, Texture)>, String> {
    const SIZE: (u32, u32) = (640, 256);
    let chars = || SIGNS.iter().flat_map(|s| s.2.chars()).chain(" ?".chars());
    let font = |px, chars: &mut dyn Iterator<Item = char>| {
        Font::from_ttf(FONT, px, chars).map_err(|d| d.message)
    };
    let [head, body] = [font(66.0, &mut chars())?, font(40.0, &mut chars())?];
    let mut glyphs = Vec::new();
    SIGNS
        .iter()
        .map(|&(at, yaw, text)| {
            let mut canvas: Vec<u8> = (0..SIZE.0 * SIZE.1)
                .flat_map(|i| {
                    let (x, y) = (i % SIZE.0, i / SIZE.0);
                    let edge = x.min(y).min(SIZE.0 - 1 - x).min(SIZE.1 - 1 - y);
                    let [r, g, b] = if edge < 10 {
                        [70, 50, 34]
                    } else {
                        [236, 228, 206]
                    };
                    [r, g, b, 255]
                })
                .collect();
            let (title, rest) = text.split_once('\n').unwrap_or((text, ""));
            let style = Style {
                max_width: Some(SIZE.0 as i32 - 40),
                align: Align::Center,
            };
            let mut y = 26;
            for (font, text) in [(&head, title), (&body, rest)] {
                let size = layout(font, text, &style, &mut glyphs);
                let ink = [44, 34, 28, 255];
                draw_rgba8(&mut canvas, SIZE, font, &glyphs, [20, y], ink);
                y += size.height + 10;
            }
            let texture = Texture::from_rgba(SIZE.0 as usize, SIZE.1 as usize, &canvas)
                .ok_or("a sign's texture")?;
            Ok((at, yaw, texture))
        })
        .collect()
}

/// Shows `play` in `view`, `alpha` of the way from the last tick, before which its figure was
/// `before`.
pub(crate) fn show(
    view: &mut View<'_>,
    steer: &mut Steer,
    play: &Play,
    before: &Stroller,
    alpha: f32,
    seconds: f32,
) {
    let f = &play.figure;
    view.show_play(play, alpha);
    view.wind = play.air(f.pos + Vec3::new(0.0, 1.0, 0.0)) + steer::gust(f);
    steer.beside = true;
    steer.holds = play.holds();
    steer.grips = play.grips().map(|both| both.map(|g| g.map(Goal::from)));
    if play.blasts().any(|(at, _)| (at - f.pos).length() < LOUD) {
        steer.startle();
    }
    // as far back as nothing that stays is in between
    let sight = |middle: Vec3, back: Vec3, most: f32| {
        det::max(play.sight(middle, back, most + 0.2) - 0.2, 0.1)
    };
    steer.slips = play.slips();
    steer.load = play.load();
    steer.lies = view.lies(f);
    steer.tread(f, view.soles(), &|at| play.ground(at));
    let head = view.head(0);
    let led = steer.led([before, f], alpha, seconds, head, &sight);
    view.poke = steer.ray(&led.camera);
    view.led = Some(led);
}

/// Shows the figure in the open hub yard.
#[allow(dead_code, reason = "only used by the hub")]
pub(crate) fn in_hub(
    view: &mut View<'_>,
    steer: &mut Steer,
    ticks: [&Stroller; 2],
    alpha: f32,
    seconds: f32,
) {
    view.wind = steer::gust(ticks[1]);
    steer.beside = false;
    (steer.holds, steer.grips, steer.slips) = (None, None, 0.0);
    steer.load = 0.0;
    steer.lies = view.lies(ticks[1]);
    let head = view.head(0);
    let sight = |_: Vec3, _: Vec3, most: f32| most;
    let led = steer.led(ticks, alpha, seconds, head, &sight);
    view.poke = steer.ray(&led.camera);
    view.led = Some(led);
}

/// Shows the figure on the beach, `alpha` of the way from the tick before the last to the last.
#[allow(dead_code, reason = "the yard's program has no beach")]
pub(crate) fn on_the_beach(
    view: &mut View<'_>,
    steer: &mut Steer,
    sea: &Moment,
    ticks: [&Stroller; 2],
    alpha: f32,
    seconds: f32,
) {
    // a breeze from the sea
    view.wind = Vec3::new(0.7, 0.0, 1.6) + steer::gust(ticks[1]);
    let head = view.head(0);
    // no nearer to the sand than this
    let sight = |middle: Vec3, back: Vec3, most: f32| {
        let free = |far: f32| {
            let p = middle + back * far;
            p.y > det::min(beach::height(Vec2::new(p.x, p.z)) + 0.35, middle.y)
        };
        let steps = (1..=34).map(|k| 0.1 * k as f32);
        let far = steps.take_while(|&far| far <= most && free(far)).last();
        far.unwrap_or(0.1)
    };
    steer.lies = view.lies(ticks[1]);
    steer.tread(ticks[1], view.soles(), &|at| {
        let high = |x: f32, z: f32| beach::height(Vec2::new(at.x + x, at.z + z));
        let steep = |a: f32, b: f32| (a - b) / 0.2;
        let x = steep(high(-0.1, 0.0), high(0.1, 0.0));
        let z = steep(high(0.0, -0.1), high(0.0, 0.1));
        Some((high(0.0, 0.0), Vec3::new(x, 1.0, z).normalized()))
    });
    let mut led = steer.led(ticks, alpha, seconds, head, &sight);
    let eye = &mut led.camera.position;
    let level = sea.at(Vec2::new(eye.x, eye.z)).level;
    eye.y = steer.dip(ticks[1], eye.y, level, seconds);
    view.led = Some(led);
}

/// Its face shows what it feels, where the motion does not ask for a face of its own.
#[allow(dead_code, reason = "only used by the playground")]
pub(crate) fn feels(view: &mut View<'_>, reaction: Option<&Reaction>) {
    if let Some(led) = view.led.as_mut().filter(|l| l.limp.is_none()) {
        led.mood = led.mood.or_else(|| reaction.and_then(nerves::mood));
    }
}

/// What it says to what happened in this tick; only its lips move, there is no sound.
pub(crate) fn exclaims([a, b]: [&Stroller; 2]) -> Option<&'static str> {
    match (a.act(), b.act()) {
        (Act::Climb, Act::Stand) => Some("Geschafft!"),
        (Act::Blast, Act::Stand) => Some("Das war knapp."),
        (Act::Blast, Act::Blast) if b.since == BLAST_TICKS[0] => Some("Aua!"),
        _ => None,
    }
}

/// The way from the figure to what the middle of the picture shows.
pub(crate) fn aim(view: &View<'_>, steer: &Steer, play: &Play) -> Vec3 {
    view.led.map_or(Vec3::default(), |l| {
        play.aim(l.camera.position, steer.ahead())
    })
}
