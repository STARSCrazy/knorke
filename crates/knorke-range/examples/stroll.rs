//! A figure to steer through the yard, to see how body, clothes and hair move.
//!
//! | | keys | gamepad |
//! |---|---|---|
//! | walk | WASD | left stick |
//! | look around | mouse | right stick |
//! | run | Shift | right trigger |
//! | duck | Ctrl or C | B |
//! | jump, or climb the crate ahead | Space | A |
//! | explosion | X | X |
//! | a shove from behind | F | left shoulder |
//! | wind on and off | V | Y |
//! | cloak off and on | T | up |
//! | next outfit | K | right |
//! | its face from near by, and back | G | down |
//! | it says something (no sound) | Q | left |
//! | start over | R | Start |
//! | end | Escape | Back |
//!
//! `cargo run --release -p knorke-range --features window,sdl-build-static --example stroll -- [seconds]`
//!
//! `seconds` ends the run after that long (for smoke runs). The asset folder
//! (`KNORKE_RANGE_ASSETS`) needs `models/guard.glb` and both libraries of motions,
//! `models/motions.glb` and `models/motions-2.glb` (see `shooting_range/motions.rs`). More outfits
//! come from `figur/` (see `shooting_range/wardrobe.rs`).

#[allow(dead_code, reason = "the trial clothes are for `figure_pictures`")]
#[path = "shooting_range/dress.rs"]
mod dress;
#[allow(dead_code, reason = "some of it is for `shooting_range`")]
#[path = "shooting_range/load.rs"]
mod load;
#[path = "shooting_range/model.rs"]
mod model;
#[allow(dead_code, reason = "some of it is for `shooting_range`")]
#[path = "shooting_range/motions.rs"]
mod motions;
#[path = "shooting_range/moves.rs"]
mod moves;
#[path = "shooting_range/steer.rs"]
mod steer;
#[path = "shooting_range/wardrobe.rs"]
mod wardrobe;

use knorke_host::{Host, HostConfig};
use knorke_input::{Button, InputState, PadAxis, PadButton, Scancode};
use knorke_math::{Vec2, Vec3};
use knorke_range::stroll::{CRATES, Stroll, Wish};
use knorke_range::view::View;
use knorke_range::{Sim, TICKS_PER_SECOND};
use knorke_replay::Simulation;
use knorke_runtime::FixedStep;
use knorke_types::Tick;
use load::shown;

/// Radians per pixel of mouse movement, and a second at the end of the stick.
const LOOK: [f32; 2] = [0.0022, 2.8];
/// A stick this near its middle is let go.
const IDLE: f32 = 0.2;
/// What it says when asked to, in turn.
const LINES: [&str; 3] = [
    "Hallo! Schön, dass du da bist.",
    "Schau mal, wie mein Umhang fliegt.",
    "Wollen wir auf die Kisten klettern?",
];
const WIND: Vec3 = Vec3::new(3.5, 0.0, 2.0);

/// A stick without its dead middle.
fn stick(input: &InputState, x: PadAxis, y: PadAxis) -> Vec2 {
    let at = Vec2::new(input.axis(x), input.axis(y));
    let far = at.length();
    if far < IDLE {
        Vec2::ZERO
    } else {
        at * ((far - IDLE) / (far * (1.0 - IDLE)))
    }
}

fn main() -> Result<(), String> {
    let limit = match std::env::args().nth(1) {
        Some(s) => {
            let seconds: f64 = s.parse().map_err(|_| format!("unknown argument {s}"))?;
            Some((seconds * 1e9) as u64)
        }
        None => None,
    };
    let (figure, mut steer) = load::stroller(0)?;
    let host = Host::new(&HostConfig {
        title: "Knorke | WASD gehen, Umschalt rennen, Strg ducken, Leertaste springen/klettern, X Explosion, F Schubs, V Wind, T Umhang, K Outfit, G Gesicht, Q sprechen, R neu, Esc Ende".into(),
        shader_packs: load::pack_specs()?,
        ..HostConfig::default()
    })
    .map_err(shown)?;
    let mut view =
        View::with_figure(host.gpu(), host.shader_packs().clone(), figure).map_err(shown)?;
    view.set_crates(&CRATES);
    host.capture_mouse(true).map_err(shown)?;

    // The yard with its boards down.
    let mut yard = Sim::new();
    yard.world.down.fill(1);
    let player = yard.world.player;
    let mut sim = Stroll::new();
    let mut step = FixedStep::new(1_000_000_000 / TICKS_PER_SECOND, 4);
    let mut next = Tick(120);
    let mut input = InputState::new();
    let mut before = sim.figure;
    let (mut wind, mut total) = (false, 0u64);
    let (outfits, mut outfit) = (load::outfits(), 0);
    let mut line = 0;
    loop {
        let mut frame = host.begin_frame().map_err(shown)?;
        for &event in frame.input() {
            input.apply(event);
        }
        let key = |k| input.held(Button::Key(k));
        let pad = |b| input.held(Button::Pad(b));
        let quit = frame.quit() || key(Scancode::ESCAPE) || pad(PadButton::Back);
        let axis = |plus, minus| f32::from(i8::from(key(plus)) - i8::from(key(minus)));
        let seconds = frame.elapsed_nanos() as f32 * 1e-9;
        let look = stick(&input, PadAxis::RightX, PadAxis::RightY) * (LOOK[1] * seconds);
        steer.turn(look.x, -look.y);

        let left = stick(&input, PadAxis::LeftX, PadAxis::LeftY);
        let (ahead, right) = (
            axis(Scancode::W, Scancode::S) - left.y,
            axis(Scancode::D, Scancode::A) + left.x,
        );
        let run = key(Scancode::LSHIFT) || input.axis(PadAxis::RightTrigger) > 0.3;
        let duck = key(Scancode::LCTRL) || key(Scancode::C) || pad(PadButton::East);

        total += frame.elapsed_nanos();
        let mut change = false;
        for _ in 0..step.advance(frame.elapsed_nanos()) {
            // The mouse and the taps count once, in the first tick of a frame.
            let tapped = |k, b| input.pressed(Button::Key(k)) || input.pressed(Button::Pad(b));
            let (dx, dy) = input.motion();
            steer.turn(dx * LOOK[0], -dy * LOOK[0]);
            wind ^= tapped(Scancode::V, PadButton::North);
            if tapped(Scancode::T, PadButton::DpadUp) {
                view.laid_off ^= load::CLOAK;
            }
            change |= tapped(Scancode::K, PadButton::DpadRight);
            if tapped(Scancode::G, PadButton::DpadDown) {
                steer.near = !steer.near;
                if steer.near {
                    steer.face(&sim.figure);
                }
            }
            if tapped(Scancode::Q, PadButton::DpadLeft) {
                view.say(0, LINES[line]);
                line = (line + 1) % LINES.len();
            }
            if tapped(Scancode::R, PadButton::Start) {
                sim = Stroll::new();
            }
            let wish = Wish {
                go: steer.way(ahead, right),
                run,
                duck,
                jump: tapped(Scancode::SPACE, PadButton::South),
                blast: tapped(Scancode::X, PadButton::West),
                shove: tapped(Scancode::F, PadButton::LeftShoulder),
            };
            before = sim.figure;
            sim.step(next, &[wish]);
            if let Some(text) = steer::exclaims([&before, &sim.figure]) {
                view.say(0, text);
            }
            next = next.next();
            input.end_tick();
        }
        if change && outfits > 1 {
            outfit = (outfit + 1) % outfits;
            let (figure, dressed) = load::stroller(outfit)?;
            steer = dressed.looking_like(&steer);
            view = View::with_figure(host.gpu(), host.shader_packs().clone(), figure)
                .map_err(shown)?;
            view.set_crates(&CRATES);
        }
        view.wind = steer::gust(&sim.figure) + if wind { WIND } else { Vec3::default() };
        let head = view.head(0);
        view.led = Some(steer.led([&before, &sim.figure], step.alpha(), seconds, head));
        let now = next.0 as f32 - 1.0 + step.alpha();
        if let Some(target) = frame.target() {
            view.draw_into(frame.commands(), target, &yard.world, &player, now)
                .map_err(shown)?;
        }
        host.end_frame(frame).map_err(shown)?;
        if quit || limit.is_some_and(|l| total >= l) {
            return Ok(());
        }
    }
}
