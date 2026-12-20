//! Pixel art and telegraphs for the heist. These frames never feed back into the rules.

use super::{Look, PX, Pose};
use crate::{Actors, Beat, CHASE, Event, Phase, Sentry, WINDUP, World, world_centre};
use knorke_grid::Cell;
use knorke_math::Vec2;
use knorke_types::{EventCursor, Events, Tick};

const CYAN: [u8; 3] = [103, 248, 237];
const AMBER: [u8; 3] = [255, 155, 67];
const GREEN: [u8; 3] = [156, 251, 161];
const RED: [u8; 3] = [255, 69, 85];

pub(super) fn surface(wall: bool, x: u32, y: u32) -> [u8; 4] {
    let (u, v) = (x % PX, y % PX);
    let (col, row) = (x / PX, y / PX);
    let hash = x.wrapping_mul(1_170_749) ^ y.wrapping_mul(783_413);
    let grit = ((hash ^ (hash >> 11)) % 10) as u8;
    let c = if wall {
        match (u, v) {
            (_, 0) => [102, 127, 150],
            (0, 1..=11) => [80, 105, 129],
            (15, 1..=11) => [42, 56, 76],
            (_, 2) => [47, 66, 92],
            (3 | 12, 4 | 9) => [112, 135, 150],
            (_, 11) => [36, 44, 66],
            (_, 12) => [26, 34, 54],
            (_, 13..=15) => [22, 28, 46],
            _ => [60, 75, 100],
        }
    } else if (col + 2 * row).is_multiple_of(9) && (5..11).contains(&u) && (5..11).contains(&v) {
        if v % 2 == 0 {
            [35, 44, 57]
        } else {
            [72, 83, 91]
        }
    } else if row.is_multiple_of(6) && (v == 3 || v == 12) && (u + 2) % 8 < 5 {
        [100, 103, 91]
    } else if u == 0 || v == 0 {
        [40, 52, 69]
    } else if u == 1 || v == 1 {
        [64, 77, 94]
    } else {
        const PLATES: [[u8; 3]; 3] = [[60, 73, 91], [65, 78, 94], [56, 68, 87]];
        PLATES[((col + 2 * row) % 3) as usize]
    };
    [c[0] + grit, c[1] + grit, c[2] + grit, 255]
}

pub(super) fn actors(look: &mut Look) {
    let intruder = [
        "................",
        "......kkk.......",
        ".....kwwwk......",
        "....kwwwwkk.....",
        "....kwcwcwk.....",
        "....kwwwwk......",
        "...kkbbbk.......",
        "..kbbwwbk.......",
        "..kbwwbbwkk.....",
        "...kbbbwccck....",
        "...kbwbwkkk.....",
        "....kbbbk.......",
        "....kbkbk.......",
        "....kb.kbk......",
        "...kkk.kkk......",
        "................",
    ];
    let guard = [
        "................",
        ".....kkkkk......",
        "....kaaaak......",
        "...kaaaaaak.....",
        "...kaaawaak.....",
        "...kawawwak.....",
        "...kbbbbbbk.....",
        "..kagaabagk.....",
        "..kagggbaagkk...",
        "..kkbggbkaaak...",
        "....kbbbk.kkk...",
        "...kbbbbbk......",
        "...kbbkbbk......",
        "...kbk.kbk......",
        "..kkk..kkk......",
        "................",
    ];
    let paint = |rows: [&str; 16], dst: &mut [u8]| {
        for (row, pixels) in rows
            .iter()
            .zip(dst.as_chunks_mut::<{ PX as usize * 4 }>().0)
        {
            for (p, shade) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(row.bytes()) {
                let rgba = match shade {
                    b'k' => [14, 25, 39, 255],
                    b'b' => [54, 92, 113, 255],
                    b'w' => [229, 239, 226, 255],
                    b'c' => [118, 255, 241, 255],
                    b'a' => [249, 146, 66, 255],
                    b'g' => [144, 131, 117, 255],
                    _ => [0; 4],
                };
                p.copy_from_slice(&rgba);
            }
        }
    };
    paint(intruder, &mut look.intruder);
    paint(guard, &mut look.guard);
}

#[derive(Clone, Copy)]
struct Flash {
    beat: Beat,
    at: Vec2,
    end: Vec2,
    start: Tick,
}

pub(super) struct Effects {
    cursor: EventCursor,
    flashes: [Option<Flash>; 24],
    next: usize,
    last_tick: Tick,
}

impl Effects {
    pub(super) fn new() -> Self {
        let queue = knorke_types::EventQueue::<Event>::new();
        Self {
            cursor: queue.cursor_at_end(),
            flashes: [None; 24],
            next: 0,
            last_tick: Tick::ZERO,
        }
    }

    fn advance(&mut self, actors: &Actors, tick: Tick) {
        if tick < self.last_tick {
            *self = Self::new();
        }
        self.last_tick = tick;
        if let Events::Since { ticks, events } = actors.events.read(&mut self.cursor) {
            for (&start, &event) in ticks.iter().zip(events) {
                if let Event::Heist { beat, at } = event {
                    self.flashes[self.next] = Some(Flash {
                        beat,
                        at: world_centre(at),
                        end: world_centre(actors.intruder),
                        start,
                    });
                    self.next = (self.next + 1) % self.flashes.len();
                }
            }
        }
    }

    pub(super) fn draw(
        &mut self,
        pixels: &mut [u8],
        size: (u32, u32),
        world: &World,
        pose: &Pose,
        (tick, alpha): (Tick, f32),
    ) {
        let Some(raid) = &world.raid else { return };
        let actors = &world.actors;
        self.advance(actors, tick);
        let mut canvas = Canvas { pixels, size };
        let t = (tick.0 % 720) as f32 + alpha;
        let glow = (t * 0.39).sin() * 0.5 + 0.5;
        for i in 0..28 {
            let x = ((i * 97) as f32 + t * (0.32 + (i % 5) as f32 * 0.1)) as i32;
            let y = ((i * 61) as f32 - t * 0.33) as i32;
            canvas.dot(
                [x.rem_euclid(size.0 as i32), y.rem_euclid(size.1 as i32)],
                CYAN,
                55,
            );
        }
        let core = point(raid.core);
        let exit = point(raid.exit);
        if raid.phase == Phase::Infiltrate {
            canvas.diamond(core, 5, CYAN, 255);
            canvas.diamond([core[0], core[1] - 3], 8, CYAN, 174);
            canvas.frame(core, 11, CYAN, 135 + (glow * 80.0) as u8);
            canvas.pointer([core[0], core[1] - 15 - (glow * 3.0) as i32], CYAN);
        }
        let extraction = raid.phase == Phase::Extract;
        canvas.frame(exit, 9, GREEN, if extraction { 255 } else { 96 });
        for y in [-4, 1] {
            for x in -3i32..=3 {
                canvas.dot(
                    [exit[0] + x, exit[1] + y + x.abs()],
                    GREEN,
                    if extraction { 245 } else { 85 },
                );
            }
        }
        if extraction {
            canvas.pointer([exit[0], exit[1] - 15 - (glow * 3.0) as i32], GREEN);
        }
        for (id, guard) in actors.guards.iter() {
            let Some(&(_, where_at, facing)) = pose.guards.iter().find(|p| p.0 == guard.spec)
            else {
                continue;
            };
            let [x, y] = pixel(where_at);
            let d = super::lamp_direction(facing);
            let lamp = [x + (d.x * 5.0) as i32, y + (d.y * 5.0) as i32 - 1];
            match raid.sentries.get(id) {
                Some(Sentry::Windup(target, end)) if !raid.phase.finished() => {
                    let at = point(*target);
                    let strength = 1.0
                        - (end.age(tick) as f32 - alpha).clamp(0.0, WINDUP as f32) / WINDUP as f32;
                    canvas.line(lamp, at, AMBER, 115, true);
                    for dy in -7..=7 {
                        for dx in -7..=7 {
                            if (dx - dy) % 4 == 0 {
                                canvas.dot([at[0] + dx, at[1] + dy], RED, 82);
                            }
                        }
                    }
                    canvas.frame(at, 8, AMBER, 255);
                    canvas.line(
                        [x - 5, y - 10],
                        [x - 5 + (strength * 10.0) as i32, y - 10],
                        AMBER,
                        255,
                        false,
                    );
                    canvas.dot(lamp, AMBER, 255);
                }
                Some(Sentry::Stunned(_)) => {
                    let r = 5 + (glow * 3.0) as i32;
                    canvas.diamond([x, y - 8], r, CYAN, 205);
                    canvas.dot([x, y - 8], CYAN, 255);
                }
                _ => {
                    canvas.dot(lamp, AMBER, 230);
                    if guard.sm.state() == CHASE {
                        canvas.line([x, y - 13], [x, y - 10], RED, 255, false);
                        canvas.dot([x, y - 8], RED, 255);
                    }
                }
            }
        }
        let player = pixel(pose.intruder);
        canvas.frame([player[0], player[1] + 4], 7, CYAN, 110);
        canvas.line(
            [player[0] - 2, player[1] + 6],
            [player[0] + 2, player[1] + 6],
            CYAN,
            255,
            false,
        );

        for flash in self.flashes.iter().flatten() {
            let age = tick.age(flash.start) as f32 + alpha;
            let [x, y] = pixel(flash.at);
            let opacity = ((1.0 - age / 4.0).clamp(0.0, 1.0) * 255.0) as u8;
            if opacity == 0 {
                continue;
            }
            match flash.beat {
                Beat::Dash => {
                    for offset in [-1, 0, 1] {
                        let end = pixel(flash.end);
                        canvas.line(
                            [x, y + offset],
                            [end[0], end[1] + offset],
                            CYAN,
                            opacity / 2,
                            offset != 0,
                        );
                    }
                }
                Beat::Pulse => {
                    let r = (8.0 + age * 12.0) as i32;
                    canvas.ring([x, y], r, CYAN, opacity);
                    canvas.ring([x, y], r - 3, CYAN, opacity / 2);
                }
                Beat::Strike | Beat::Damage => {
                    canvas.frame([x, y], 7 + (age * 2.5) as i32, RED, opacity);
                    for (dx, dy) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
                        let r = (5.0 + age * 3.0) as i32;
                        canvas.line(
                            [x + dx * r, y + dy * r],
                            [x + dx * (r + 4), y + dy * (r + 4)],
                            AMBER,
                            opacity,
                            false,
                        );
                    }
                    if flash.beat == Beat::Damage {
                        canvas.edges(RED, opacity / 2);
                    }
                }
                Beat::Core | Beat::Escape => {
                    let colour = if flash.beat == Beat::Core { RED } else { GREEN };
                    canvas.ring([x, y], (12.0 + age * 11.0) as i32, colour, opacity);
                    canvas.edges(colour, opacity / 2);
                }
            }
        }
    }
}

fn point(cell: Cell) -> [i32; 2] {
    pixel(world_centre(cell))
}

fn pixel(at: Vec2) -> [i32; 2] {
    [(at.x * PX as f32) as i32, (at.y * PX as f32) as i32]
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    size: (u32, u32),
}

impl Canvas<'_> {
    fn dot(&mut self, [x, y]: [i32; 2], colour: [u8; 3], alpha: u8) {
        let (x, y) = (x as u32, y as u32);
        if x >= self.size.0 || y >= self.size.1 {
            return;
        }
        let [r, g, b] = colour;
        let p = ((y * self.size.0 + x) * 4) as usize;
        let a = u16::from(alpha);
        for (d, s) in self.pixels[p..p + 4].iter_mut().zip([r, g, b, 255]) {
            *d = ((u16::from(s) * a + u16::from(*d) * (255 - a)) / 255) as u8;
        }
    }

    fn line(&mut self, [x, y]: [i32; 2], [ex, ey]: [i32; 2], c: [u8; 3], alpha: u8, dotted: bool) {
        let (dx, dy) = (ex - x, ey - y);
        let steps = dx.abs().max(dy.abs()).max(1);
        for i in 0..=steps {
            if !dotted || i % 3 == 0 {
                self.dot([x + dx * i / steps, y + dy * i / steps], c, alpha);
            }
        }
    }

    fn frame(&mut self, [x, y]: [i32; 2], r: i32, c: [u8; 3], alpha: u8) {
        for (dx, dy) in [(-1, -1), (-1, 1), (1, -1), (1, 1)] {
            for i in 0..4 {
                self.dot([x + dx * (r - i), y + dy * r], c, alpha);
                self.dot([x + dx * r, y + dy * (r - i)], c, alpha);
            }
        }
    }

    fn diamond(&mut self, [x, y]: [i32; 2], r: i32, c: [u8; 3], alpha: u8) {
        for dx in -r..=r {
            let dy = r - dx.abs();
            self.dot([x + dx, y + dy], c, alpha);
            self.dot([x + dx, y - dy], c, alpha);
        }
    }

    fn ring(&mut self, [x, y]: [i32; 2], radius: i32, c: [u8; 3], alpha: u8) {
        for i in 0..=radius * 7 {
            let t = i as f32 / (radius * 7) as f32 * std::f32::consts::TAU;
            let (sin, cos) = t.sin_cos();
            self.dot(
                [
                    x + (cos * radius as f32) as i32,
                    y + (sin * radius as f32) as i32,
                ],
                c,
                alpha,
            );
        }
    }

    fn pointer(&mut self, [x, y]: [i32; 2], c: [u8; 3]) {
        for dx in -3i32..=3 {
            self.dot([x + dx, y + 3 - dx.abs()], c, 255);
        }
    }

    fn edges(&mut self, c: [u8; 3], alpha: u8) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        for i in 0..4 {
            let a = alpha / (i + 1) as u8;
            self.line([i, i], [w - i - 1, i], c, a, false);
            self.line([i, h - i - 1], [w - i - 1, h - i - 1], c, a, false);
            self.line([i, i], [i, h - i - 1], c, a, false);
            self.line([w - i - 1, i], [w - i - 1, h - i - 1], c, a, false);
        }
    }
}
