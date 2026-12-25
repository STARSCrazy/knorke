//! A sunny beach to walk along (`knorke_range::beach`): sand, surf and the open sea.
//!
//! | | keys | gamepad |
//! |---|---|---|
//! | walk, and swim where it is deep | WASD | left stick |
//! | look around | mouse | right stick |
//! | run | Shift | right trigger |
//! | duck, and dive while swimming | Ctrl or C | B |
//! | jump, and come up from a dive | Space | A |
//! | its face from near by, and back | G | down |
//! | the wardrobe: whose body, which clothes, which colour, and back | K | right |
//! | start over | R | Start |
//! | end | Escape | Back |
//!
//! `cargo run --release -p knorke-range --features window,sdl-build-static --example beach -- [seconds]`
//!
//! `seconds` ends the run after that long (for smoke runs). The asset folder is that of `stroll`.

#[path = "shooting_range/closet.rs"]
mod closet;
#[allow(dead_code, reason = "some of it is for `shooting_range`")]
#[path = "shooting_range/load.rs"]
mod load;
#[allow(dead_code, reason = "the rest is for the yard")]
#[path = "shooting_range/playing.rs"]
mod playing;

use closet::Fitting;
use knorke_exec::Rayon;
use knorke_host::{Host, HostConfig, audio};
use knorke_input::{Button, InputState, PadAxis, PadButton, Scancode};
use knorke_math::Vec2;
use knorke_range::beach::{self, Beach};
use knorke_range::stroll::Wish;
use knorke_range::view::{THREADS, View, sound};
use knorke_range::{Sim, TICKS_PER_SECOND};
use knorke_replay::Simulation;
use knorke_runtime::FixedStep;
use knorke_types::Tick;
use load::shown;

/// Radians per pixel of mouse movement, and a second at the end of the stick.
const LOOK: [f32; 2] = [0.0022, 2.8];
/// A stick this near its middle is let go.
const IDLE: f32 = 0.2;

fn stick(input: &InputState, x: PadAxis, y: PadAxis) -> Vec2 {
    let at = Vec2::new(input.axis(x), input.axis(y));
    if at.length() < IDLE { Vec2::ZERO } else { at }
}

fn main() -> Result<(), String> {
    let limit = match std::env::args().nth(1) {
        Some(s) => {
            let seconds: f64 = s.parse().map_err(|_| format!("unknown argument {s}"))?;
            Some((seconds * 1e9) as u64)
        }
        None => None,
    };
    let (figure, mut steer, _) = load::stroller().map_err(shown)?;
    let host = Host::new(&HostConfig {
        title: "Knorke | Strand: WASD gehen, Umschalt rennen, Strg ducken und tauchen, Leertaste springen und auftauchen, G Gesicht, K Kleiderschrank, R neu, Esc Ende".into(),
        shader_packs: load::pack_specs()?,
        ..HostConfig::default()
    })
    .map_err(shown)?;
    let mut view =
        View::with_figure(host.gpu(), host.shader_packs().clone(), figure).map_err(shown)?;
    view.set_beach();
    host.capture_mouse(true).map_err(shown)?;
    let clips = sound::clips().map(|samples| audio::Clip {
        samples,
        rate: sound::RATE,
        stereo: false,
    });
    // without speakers it is a silent sea, not none
    let speakers = host
        .open_audio(sound::CONFIG, clips.into())
        .map_err(|e| eprintln!("{}", shown(e)))
        .ok();

    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let yard = Sim::new();
    let mut sim = Beach::new();
    let mut step = FixedStep::new(1_000_000_000 / TICKS_PER_SECOND, 4);
    let mut next = Tick(120);
    let mut input = InputState::new();
    let mut before = sim.figure;
    let (mut first, mut total) = (true, 0u64);
    let mut fitting = Fitting::new(host.gpu()).map_err(shown)?;
    let mut shut = false;
    loop {
        let mut frame = host.begin_frame().map_err(shown)?;
        for &event in frame.input() {
            input.apply(event);
        }
        let ends = input.held(Button::Key(Scancode::ESCAPE));
        let ends = ends || input.held(Button::Pad(PadButton::Back));
        // Escape closes the wardrobe, and ends the program only when it goes down again
        let busy = fitting.as_ref().is_some_and(|f| f.open);
        shut = ends && (shut || busy);
        let quit = frame.quit() || (ends && !shut);
        // with the wardrobe open the sea goes on, but the figure hears nothing
        let key = |k| !busy && input.held(Button::Key(k));
        let pad = |b| !busy && input.held(Button::Pad(b));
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
        if let Some(menu) = fitting.as_mut().filter(|_| busy) {
            let (turn, done) = menu.input(&input, seconds);
            steer.yaw += turn * LOOK[1] * seconds;
            if done {
                menu.toggle();
                host.capture_mouse(true).map_err(shown)?;
            }
            input.end_tick();
        }
        for _ in 0..step.advance(frame.elapsed_nanos()) {
            // the mouse and the taps count once, in the first tick of a frame
            let tapped = |k, b| input.pressed(Button::Key(k)) || input.pressed(Button::Pad(b));
            let (dx, dy) = input.motion();
            steer.turn(dx * LOOK[0], -dy * LOOK[0]);
            if tapped(Scancode::G, PadButton::DpadDown) {
                steer.near = !steer.near;
                if steer.near {
                    steer.face(&sim.figure);
                }
            }
            if Fitting::asked(&input)
                && let Some(menu) = &mut fitting
            {
                menu.toggle();
                steer.near = false;
                steer.face(&sim.figure);
                host.capture_mouse(false).map_err(shown)?;
            }
            if tapped(Scancode::R, PadButton::Start) {
                sim = Beach::new();
            }
            let wish = Wish {
                go: steer.way(ahead, right),
                run,
                duck,
                jump: tapped(Scancode::SPACE, PadButton::South),
                ..Wish::default()
            };
            before = sim.figure;
            sim.step(next, &[wish]);
            next = next.next();
            input.end_tick();
        }
        if let Some(sewn) = fitting.as_mut().and_then(Fitting::ready) {
            match sewn {
                Ok((figure, by)) => {
                    view.change(figure).map_err(shown)?;
                    steer = by.looking_like(&steer);
                }
                // it keeps on what it wears
                Err(d) => eprintln!("{}", shown(d)),
            }
        }
        let ticks = [&before, &sim.figure];
        let now = next.0 as f32 - 1.0 + step.alpha();
        let sea = sim.sea(f64::from(now) / TICKS_PER_SECOND as f64);
        playing::on_the_beach(&mut view, &mut steer, &sea, ticks, step.alpha(), seconds);
        let menu = fitting.as_mut().filter(|f| f.open);
        if let Some(led) = view.led.as_mut().filter(|_| menu.is_some()) {
            Fitting::aside(led);
        }
        if let Some(speakers) = &speakers {
            let at = sim.figure.pos;
            sound::surf(-beach::off(Vec2::new(at.x, at.z)), first, |c| {
                // a full inbox means the device stalls: a sound lost is better than waiting
                let _ = speakers.send(c);
            });
            first = false;
        }
        if let Some(target) = frame.target() {
            let world = &yard.world;
            view.draw_into(&pool, frame.commands(), target, world, &world.player, now)
                .map_err(shown)?;
            if let Some(menu) = menu {
                menu.draw(frame.commands(), target).map_err(shown)?;
            }
        }
        host.end_frame(frame).map_err(shown)?;
        if quit || limit.is_some_and(|l| total >= l) {
            return Ok(());
        }
    }
}
