//! A figure to steer through a playground of the physics (`knorke_range::play`): signs in the
//! yard say what there is to try. Also shows how body, clothes and hair move.
//!
//! | | keys | gamepad |
//! |---|---|---|
//! | walk | WASD | left stick |
//! | look around | mouse | right stick |
//! | keep looking ahead, also while it holds something | left Alt | |
//! | run | Shift | right trigger |
//! | duck | Ctrl or C | B |
//! | jump, or climb the crate ahead | Space | A |
//! | take what is ahead, let go of it | E | right shoulder |
//! | throw it, or a ball | left button | left trigger |
//! | shoot a bullet | right button | right stick |
//! | explosion | X | X |
//! | a shove from behind | F | left shoulder |
//! | hit it, from where the camera is: a fist, a heavy ball, a car | 1, 2, 3 | |
//! | spray water while held: toy pistol, pumped toy gun, garden hose, fire hose, water cannon | 4 to 8 | |
//! | slime in place of the water, and back | 9 | |
//! | the water comes at the figure instead, from where the camera is, and back | P | |
//! | wind on and off | V | Y |
//! | gravity of the moon and back | M | left stick |
//! | day and night | L | |
//! | flashlight on and off | O | |
//! | mist on and off | I | |
//! | the whole yard as frightening as its haunted corner, and back | J | |
//! | cloak off and on | T | up |
//! | up on its hands and down | H | |
//! | a ball to press into the clothes: the mouse moves it | B | |
//! | the wardrobe: whose body, which clothes, which colour, and back | K | right |
//! | everyday bra, sports bra, none | U | |
//! | its face from near by, and back | G | down |
//! | it says something (no sound) | Q | left |
//! | the next motion of the standard set | N | |
//! | start over | R | Start |
//! | end | Escape | Back |
//!
//! `cargo run --release -p knorke-range --features window,sdl-build-static --example stroll -- [seconds]`
//!
//! `cycle=<tick>` in place of seconds starts the isolated preview from that tick.
//! `seconds` ends the run after that long (for smoke runs). The asset folder
//! (`KNORKE_RANGE_ASSETS`) may have a body, `models/guard.glb`, in place of the standard puppet.
//! The wardrobe is `schrank/` (see `knorke_figure::closet`).

#[path = "shooting_range/closet.rs"]
mod closet;
#[allow(dead_code, reason = "some of it is for `shooting_range`")]
#[path = "shooting_range/load.rs"]
mod load;
#[path = "shooting_range/playing.rs"]
mod playing;

use closet::Fitting;
use knorke_exec::Rayon;
use knorke_figure::steer;
use knorke_host::{Host, HostConfig, audio};
use knorke_input::{Button, InputState, MouseButton, PadAxis, PadButton, Scancode};
use knorke_math::Vec2;
use knorke_range::nerves::Nerves;
use knorke_range::play::{HAUNTED, Play, Shot, Spray, Strike, Wish};
use knorke_range::stroll;
use knorke_range::view::sound::{self, Sound};
use knorke_range::view::{Haunts, THREADS, View};
use knorke_range::{Sim, TICKS_PER_SECOND};
use knorke_replay::Simulation;
use knorke_runtime::FixedStep;
use knorke_touch::Person;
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

/// The 9 above the letters.
const NINE: Scancode = Scancode(38);
/// The 0 beside it.
const ZERO: Scancode = Scancode(39);

fn main() -> Result<(), String> {
    let mut preview = None;
    let limit = match std::env::args().nth(1) {
        Some(s) if s.starts_with("cycle=") => {
            preview = Some(s[6..].parse::<u32>().map_err(|_| "invalid cycle tick")?);
            None
        }
        Some(s) => {
            let seconds: f64 = s.parse().map_err(|_| format!("unknown argument {s}"))?;
            Some((seconds * 1e9) as u64)
        }
        None => None,
    };
    let (figure, mut steer, gestures) = load::stroller().map_err(shown)?;
    let host = Host::new(&HostConfig {
        title: "Knorke | WASD gehen, Umschalt rennen, Alt seitwärts, Strg ducken, Leertaste springen/klettern, X Explosion, F Schubs, 4 bis 8 Wasser spritzen, P Wasser auf die Figur, V Wind, E greifen, Maus links werfen, Maus rechts schießen, M Mond, J Grusel, T Umhang, K Kleiderschrank, U BH, B Kugel an die Kleidung drücken, H Handstand, 0 nächste Yoga-Haltung, G Gesicht, Q sprechen, N nächste Bewegung, 9 sich berühren, R neu, Esc Ende".into(),
        shader_packs: load::pack_specs()?,
        ..HostConfig::default()
    })
    .map_err(shown)?;
    let mut view =
        View::with_figure(host.gpu(), host.shader_packs().clone(), figure).map_err(shown)?;
    view.set_stations(playing::signs()?);
    host.capture_mouse(true).map_err(shown)?;
    let (mut banks, data) = sound::Banks::configured().map_err(|e| e.to_string())?;
    let clips = data
        .into_iter()
        .map(|samples| audio::Clip {
            samples,
            rate: sound::RATE,
            stereo: false,
        })
        .collect();
    // without speakers it is a silent game, not none
    let speakers = host
        .open_audio(sound::CONFIG, clips)
        .map_err(|e| eprintln!("{}", shown(e)))
        .ok();
    let mut sound = Sound::default();

    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let yard = Sim::new();
    let player = yard.world.player;
    let mut sim = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &sim.figure);
    banks.bind(&mut nerves.performance);
    if let Some(tick) = preview {
        nerves.preview_cycle(tick)?;
        steer.face(&sim.figure);
    }
    let mut reaction = None;
    let mut step = FixedStep::new(1_000_000_000 / TICKS_PER_SECOND, 4);
    let mut next = Tick(120);
    let mut input = InputState::new();
    let mut before = sim.figure;
    // The trigger counts when it goes down.
    let (mut pulled, mut total) = (false, 0u64);
    let mut fitting = Fitting::new(host.gpu()).map_err(shown)?;
    let mut shut = false;
    let mut haunts = Haunts::new(vec![(HAUNTED, 1.0)]);
    let (mut sprayed, mut slime) = (false, false);
    let (mut line, mut gesture) = (0, 0);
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
        // with the wardrobe open the game goes on, but hears nothing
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
        let example = [(63, 't'), (64, 'r'), (65, 'y')]
            .into_iter()
            .find(|(code, _)| key(Scancode(*code)));
        let run = key(Scancode::LSHIFT) || input.axis(PadAxis::RightTrigger) > 0.3;
        let keep = key(Scancode::LALT);
        let duck = key(Scancode::LCTRL) || key(Scancode::C) || pad(PadButton::East);

        // the digits 4 to 8
        let spray = (33..).zip(Spray::ALL).find(|(k, _)| key(Scancode(*k)));
        let spray = spray.map_or(Spray::None, |s| s.1);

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
            // The mouse and the taps count once, in the first tick of a frame.
            let tapped = |k, b| input.pressed(Button::Key(k)) || input.pressed(Button::Pad(b));
            if input.pressed(Button::Key(Scancode(67))) {
                eprintln!("F10 · {:?}", banks.next_style());
            }
            if input.pressed(Button::Key(Scancode(66))) {
                eprintln!("F9 · voice bank {}", banks.cycle());
            }
            let (dx, dy) = input.motion();
            steer.turn(dx * LOOK[0], -dy * LOOK[0]);
            if tapped(Scancode::T, PadButton::DpadUp) {
                view.laid_off ^= load::CLOAK;
            }
            view.night ^= input.pressed(Button::Key(Scancode::L));
            haunts.everywhere ^= input.pressed(Button::Key(Scancode::J));
            view.flashlight ^= input.pressed(Button::Key(Scancode::O));
            if input.pressed(Button::Key(Scancode::I)) {
                view.mist = view.mist.is_none().then_some(View::MIST);
            }
            if input.pressed(Button::Key(Scancode::U)) {
                view.bra = view.bra.next();
                eprintln!("{:?}", view.bra);
            }
            if Fitting::asked(&input)
                && let Some(menu) = &mut fitting
            {
                menu.toggle();
                steer.near = false;
                steer.poke = None;
                steer.face(&sim.figure);
                host.capture_mouse(false).map_err(shown)?;
            }
            if tapped(Scancode::G, PadButton::DpadDown) {
                steer.near = !steer.near;
                if steer.near {
                    steer.face(&sim.figure);
                }
            }
            if input.pressed(Button::Key(Scancode::B)) {
                steer.poke = steer.poke.is_none().then_some(Vec2::ZERO);
                steer.near = false;
            }
            if input.pressed(Button::Key(Scancode::H)) {
                steer.flips = !steer.flips;
            }
            if input.pressed(Button::Key(ZERO)) {
                steer.yoga = Some(steer.yoga.map_or(0, |i| i + 1));
            }
            if input.pressed(Button::Key(NINE)) {
                steer.exercises = steer.exercises.is_none().then_some(0.0);
                (steer.touches, steer.moves) = Default::default();
            }
            if tapped(Scancode::Q, PadButton::DpadLeft) {
                view.say(0, LINES[line]);
                line = (line + 1) % LINES.len();
            }
            if input.pressed(Button::Key(Scancode::N)) {
                steer.gesture(gesture);
                eprintln!("{}", gestures[gesture]);
                gesture = (gesture + 1) % gestures.len();
            }
            if tapped(Scancode::R, PadButton::Start) {
                sim = Play::new();
                nerves = Nerves::new(Person::relaxed(), &sim.figure);
                banks.bind(&mut nerves.performance);
                if let Some(tick) = preview {
                    nerves.preview_cycle(tick)?;
                    steer.face(&sim.figure);
                }
            }
            let click = |m, b| input.pressed(Button::Mouse(m)) || b;
            let pulls = input.axis(PadAxis::LeftTrigger) > 0.5;
            let shot = if click(MouseButton::Left, pulls && !pulled) {
                steer.threw = steer::THROW;
                Shot::Ball
            } else if click(
                MouseButton::Right,
                input.pressed(Button::Pad(PadButton::RightStick)),
            ) {
                Shot::Bullet
            } else {
                Shot::None
            };
            pulled = pulls;
            // the digits 1 to 3 of SDL
            let strikes = [
                (Scancode(30), Strike::Fist),
                (Scancode(31), Strike::Ball),
                (Scancode(32), Strike::Car),
            ];
            let strike = strikes
                .iter()
                .find(|(key, _)| input.pressed(Button::Key(*key)));
            sprayed ^= input.pressed(Button::Key(Scancode::P));
            // the digit 9
            slime ^= input.pressed(Button::Key(Scancode(38)));
            let wish = Wish {
                walk: stroll::Wish {
                    go: steer.way(ahead, right),
                    face: if keep || sim.holds().is_some() {
                        steer.way(1.0, 0.0)
                    } else {
                        Vec2::ZERO
                    },
                    run,
                    duck,
                    jump: tapped(Scancode::SPACE, PadButton::South),
                    blast: tapped(Scancode::X, PadButton::West),
                    shove: tapped(Scancode::F, PadButton::LeftShoulder),
                },
                aim: playing::aim(&view, &steer, &sim),
                hold: tapped(Scancode::E, PadButton::RightShoulder),
                shot,
                strike: strike.map_or(Strike::None, |s| s.1),
                spray,
                slime,
                sprayed,
                wind: tapped(Scancode::V, PadButton::North),
                moon: tapped(Scancode::M, PadButton::LeftStick),
            };
            before = sim.figure;
            sim.step(next, &[wish]);
            if let Some((_, key)) = example {
                nerves.sample(key);
            }
            banks.bind(&mut nerves.performance);
            reaction = Some(nerves.step_play(&sim, &view));
            if let (Some(speaker), Some(cue)) = (speakers.as_ref(), nerves.cue) {
                for command in banks.commands(cue, &nerves.performance) {
                    let _ = speaker.send(command);
                }
            }
            if let Some(text) = playing::exclaims([&before, &sim.figure]) {
                view.say(0, text);
            }
            next = next.next();
            input.end_tick();
        }
        let at = sim.figure.pos;
        view.dread = haunts.follow(Vec2::new(at.x, at.z), seconds);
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
        playing::show(&mut view, &mut steer, &sim, &before, step.alpha(), seconds);
        playing::feels(&mut view, reaction.as_ref());
        view.express(nerves.performance.expression);
        let menu = fitting.as_mut().filter(|f| f.open);
        if let Some(led) = view.led.as_mut().filter(|_| menu.is_some()) {
            Fitting::aside(led);
        }
        let now = next.0 as f32 - 1.0 + step.alpha();
        if let Some((speakers, led)) = speakers.as_ref().zip(view.led) {
            let time = f64::from(now) / TICKS_PER_SECOND as f64;
            sound::track_actor(at, |c| {
                let _ = speakers.send(c);
            });
            sound.hear(view.dread, &led.camera, time, |c| {
                // a full inbox means the device stalls: a sound lost is better than waiting
                let _ = speakers.send(c);
            });
        }
        if let Some(target) = frame.target() {
            view.draw_into(&pool, frame.commands(), target, &yard.world, &player, now)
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
