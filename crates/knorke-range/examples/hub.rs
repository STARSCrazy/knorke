//! Hub connecting all 3D test worlds of `knorke-range` through walkthrough portals:
//!
//! - **Spielplatz** (`knorke_range::play`): physics, rubber lances, slime, water, ice, haunts
//! - **Badestrand** (`knorke_range::beach`): sand, waves, swimming and diving
//! - **Schießstand** (`knorke_range::Sim`): first-person shooting range with boards and guards
//!
//! Walk through any glowing portal to enter its world (your current figure and wardrobe outfit
//! stay intact), or walk through the golden return portal (`Zum Hub`) — or press **Tab** — to
//! return to the hub at any time.
//!
//! `cargo run --release -p knorke-range --features window,sdl-build-static --example hub -- [seconds]`

#[path = "shooting_range/closet.rs"]
mod closet;
#[allow(dead_code, reason = "some of it is for `shooting_range`")]
#[path = "shooting_range/load.rs"]
mod load;
#[path = "shooting_range/playing.rs"]
mod playing;

use closet::Fitting;
use knorke_exec::Rayon;
use knorke_figure::steer::{self, Steer};
use knorke_host::{Host, HostConfig, audio};
use knorke_input::{Button, InputState, MouseButton, PadAxis, PadButton, Scancode};
use knorke_math::{Vec2, Vec3};
use knorke_range::beach::{self, Beach};
use knorke_range::hub::{self, Gate, Zone};
use knorke_range::nerves::Nerves;
use knorke_range::play::{HAUNTED, Play, Shot, Spray, Strike, Wish as PlayWish};
use knorke_range::stroll::{self, Stroll, Stroller};
use knorke_range::view::sound::{self, Sound};
use knorke_range::view::{Haunts, THREADS, View};
use knorke_range::{Command, Player, Sim, TICKS_PER_SECOND};
use knorke_replay::Simulation;
use knorke_runtime::FixedStep;
use knorke_touch::{Person, Reaction};
use knorke_types::Tick;
use load::shown;

const LOOK: [f32; 2] = [0.0022, 2.8];
const IDLE: f32 = 0.2;
const LINES: [&str; 3] = [
    "Hallo! Schön, dass du da bist.",
    "Welches Portal probieren wir zuerst?",
    "Schau mal, wie mein Umhang fliegt.",
];

fn stick(input: &InputState, x: PadAxis, y: PadAxis) -> Vec2 {
    let at = Vec2::new(input.axis(x), input.axis(y));
    let far = at.length();
    if far < IDLE {
        Vec2::ZERO
    } else {
        at * ((far - IDLE) / (far * (1.0 - IDLE)))
    }
}

fn portal_draws(
    zone: Zone,
) -> Result<Vec<(Vec3, f32, knorke_math::Srgba8, knorke_scene3d::Texture)>, String> {
    hub::portals(zone)
        .into_iter()
        .map(|p| Ok((p.at, p.yaw, p.color, playing::paint_sign(p.label)?)))
        .collect()
}

struct Worlds {
    hub: Stroll,
    play: Play,
    nerves: Nerves,
    reaction: Option<Reaction>,
    play_built: bool,
    beach: Beach,
    range: Sim,
    before_stroller: Stroller,
    before_player: Player,
    beach_first_sound: bool,
}

impl Worlds {
    fn new() -> Self {
        let hub = Stroll::new();
        let before_stroller = hub.figure;
        let range = Sim::new();
        let play = Play::new();
        let before_player = range.world.player;
        Self {
            hub,
            nerves: Nerves::new(Person::relaxed(), &play.figure),
            reaction: None,
            play,
            play_built: false,
            beach: Beach::new(),
            range,
            before_stroller,
            before_player,
            beach_first_sound: true,
        }
    }

    fn enter(
        &mut self,
        zone: Zone,
        view: &mut View<'_>,
        steer: &mut Steer,
        haunts: &mut Haunts,
    ) -> Result<(), String> {
        steer.near = false;
        steer.poke = None;
        steer.flips = false;
        match zone {
            Zone::Hub => {
                self.hub = Stroll::new();
                self.before_stroller = self.hub.figure;
                steer.yaw = 0.0;
                view.set_hub();
            }
            Zone::Play => {
                self.play = Play::new();
                self.nerves = Nerves::new(Person::relaxed(), &self.play.figure);
                self.before_stroller = self.play.figure;
                haunts.everywhere = false;
                steer.yaw = 0.0;
                if self.play_built {
                    view.set_play();
                } else {
                    view.set_stations(playing::signs()?);
                    self.play_built = true;
                }
            }
            Zone::Beach => {
                self.beach = Beach::new();
                self.before_stroller = self.beach.figure;
                self.beach_first_sound = true;
                steer.yaw = 0.0;
                view.set_beach();
            }
            Zone::Range => {
                self.range = Sim::new();
                self.before_player = self.range.world.player;
                view.set_range();
            }
        }
        view.set_portals(portal_draws(zone)?);
        Ok(())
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
    let (figure, mut steer, gestures) = load::stroller().map_err(shown)?;
    let host = Host::new(&HostConfig {
        title: "Knorke Hub | Portale: Spielplatz, Badestrand, Schießstand | WASD, Maus, K Kleiderschrank, Tab zum Hub, R neu, Esc Ende".into(),
        shader_packs: load::pack_specs()?,
        ..HostConfig::default()
    })
    .map_err(shown)?;
    let mut view =
        View::with_figure(host.gpu(), host.shader_packs().clone(), figure).map_err(shown)?;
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
    let speakers = host
        .open_audio(sound::CONFIG, clips)
        .map_err(|e| eprintln!("{}", shown(e)))
        .ok();
    let mut sound = Sound::default();

    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let idle_yard = Sim::new();
    let mut worlds = Worlds::new();
    let mut gate = Gate::new(Zone::Hub);
    let mut haunts = Haunts::new(vec![(HAUNTED, 1.0)]);
    worlds.enter(Zone::Hub, &mut view, &mut steer, &mut haunts)?;

    let mut step = FixedStep::new(1_000_000_000 / TICKS_PER_SECOND, 4);
    let mut next = Tick(120);
    let mut input = InputState::new();
    let (mut pulled, mut total) = (false, 0u64);
    let mut fitting = Fitting::new(host.gpu()).map_err(shown)?;
    let mut shut = false;
    let (mut sprayed, mut slime) = (false, false);
    let (mut line, mut gesture) = (0, 0);

    loop {
        let mut frame = host.begin_frame().map_err(shown)?;
        for &event in frame.input() {
            input.apply(event);
        }
        let ends =
            input.held(Button::Key(Scancode::ESCAPE)) || input.held(Button::Pad(PadButton::Back));
        let busy = fitting.as_ref().is_some_and(|f| f.open);
        shut = ends && (shut || busy);
        let quit = frame.quit() || (ends && !shut);

        let key = |k| !busy && input.held(Button::Key(k));
        let pad = |b| !busy && input.held(Button::Pad(b));
        let axis = |plus, minus| f32::from(i8::from(key(plus)) - i8::from(key(minus)));
        let seconds = frame.elapsed_nanos() as f32 * 1e-9;

        if gate.zone() != Zone::Range {
            let look = stick(&input, PadAxis::RightX, PadAxis::RightY) * (LOOK[1] * seconds);
            steer.turn(look.x, -look.y);
        }
        let left = stick(&input, PadAxis::LeftX, PadAxis::LeftY);
        let (ahead, right) = (
            axis(Scancode::W, Scancode::S) - left.y,
            axis(Scancode::D, Scancode::A) + left.x,
        );
        let range_walk = i8::from(key(Scancode::W)) - i8::from(key(Scancode::S));
        let range_strafe = i8::from(key(Scancode::D)) - i8::from(key(Scancode::A));
        let example = [(63, 't'), (64, 'r'), (65, 'y')]
            .into_iter()
            .find(|(code, _)| key(Scancode(*code)));
        let run = key(Scancode::LSHIFT) || input.axis(PadAxis::RightTrigger) > 0.3;
        let keep = key(Scancode::LALT);
        let duck = key(Scancode::LCTRL) || key(Scancode::C) || pad(PadButton::East);
        let spray = (33..)
            .zip(Spray::ALL)
            .find(|(k, _)| key(Scancode(*k)))
            .map_or(Spray::None, |s| s.1);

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
            let tapped = |k, b| input.pressed(Button::Key(k)) || input.pressed(Button::Pad(b));
            if input.pressed(Button::Key(Scancode(67))) {
                eprintln!("F10 · {:?}", banks.next_style());
            }
            if input.pressed(Button::Key(Scancode(66))) {
                eprintln!("F9 · voice bank {}", banks.cycle());
            }
            let (dx, dy) = input.motion();

            // Quick return to the Hub from any world via Tab (SDL scancode 43).
            if !busy && input.pressed(Button::Key(Scancode(43))) && gate.zone() != Zone::Hub {
                gate.go(Zone::Hub);
                worlds.enter(Zone::Hub, &mut view, &mut steer, &mut haunts)?;
                input.end_tick();
                continue;
            }

            if gate.zone() == Zone::Range {
                view.flashlight ^= input.pressed(Button::Key(Scancode::F))
                    || input.pressed(Button::Key(Scancode::O));
                view.night ^= input.pressed(Button::Key(Scancode::N))
                    || input.pressed(Button::Key(Scancode::L));
                let command = Command {
                    walk: range_walk,
                    strafe: range_strafe,
                    turn: dx * LOOK[0],
                    tilt: -dy * LOOK[0],
                    fire: input.held(Button::Mouse(MouseButton::Left)),
                    reset: input.pressed(Button::Key(Scancode::R)),
                };
                worlds.before_player = worlds.range.world.player;
                worlds.range.step(next, &[command]);
                let p = worlds.range.world.player.pos;
                if let Some(dest) = gate.step(Vec3::new(p.x, 0.0, p.y)) {
                    worlds.enter(dest, &mut view, &mut steer, &mut haunts)?;
                }
                next = next.next();
                input.end_tick();
                continue;
            }

            // Third-person worlds: Hub, Play, Beach.
            steer.turn(dx * LOOK[0], -dy * LOOK[0]);
            if tapped(Scancode::T, PadButton::DpadUp) {
                view.laid_off ^= load::CLOAK;
            }
            view.night ^= input.pressed(Button::Key(Scancode::L));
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
                let current = match gate.zone() {
                    Zone::Hub => &worlds.hub.figure,
                    Zone::Play => &worlds.play.figure,
                    Zone::Beach => &worlds.beach.figure,
                    Zone::Range => unreachable!(),
                };
                steer.face(current);
                host.capture_mouse(false).map_err(shown)?;
            }
            if tapped(Scancode::G, PadButton::DpadDown) {
                steer.near = !steer.near;
                if steer.near {
                    let current = match gate.zone() {
                        Zone::Hub => &worlds.hub.figure,
                        Zone::Play => &worlds.play.figure,
                        Zone::Beach => &worlds.beach.figure,
                        Zone::Range => unreachable!(),
                    };
                    steer.face(current);
                }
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

            let pos = match gate.zone() {
                Zone::Hub => {
                    if tapped(Scancode::R, PadButton::Start) {
                        worlds.hub = Stroll::new();
                    }
                    let wish = stroll::Wish {
                        go: steer.way(ahead, right),
                        face: if keep {
                            steer.way(1.0, 0.0)
                        } else {
                            Vec2::ZERO
                        },
                        run,
                        duck,
                        jump: tapped(Scancode::SPACE, PadButton::South),
                        ..stroll::Wish::default()
                    };
                    worlds.before_stroller = worlds.hub.figure;
                    worlds.hub.step(next, &[wish]);
                    worlds.hub.figure.pos
                }
                Zone::Play => {
                    haunts.everywhere ^= input.pressed(Button::Key(Scancode::J));
                    if input.pressed(Button::Key(Scancode::B)) {
                        steer.poke = steer.poke.is_none().then_some(Vec2::ZERO);
                        steer.near = false;
                    }
                    if input.pressed(Button::Key(Scancode::H)) {
                        steer.flips = !steer.flips;
                    }
                    if tapped(Scancode::R, PadButton::Start) {
                        worlds.play = Play::new();
                        worlds.nerves = Nerves::new(Person::relaxed(), &worlds.play.figure);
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
                    let strikes = [
                        (Scancode(30), Strike::Fist),
                        (Scancode(31), Strike::Ball),
                        (Scancode(32), Strike::Car),
                    ];
                    let strike = strikes.iter().find(|(k, _)| input.pressed(Button::Key(*k)));
                    sprayed ^= input.pressed(Button::Key(Scancode::P));
                    slime ^= input.pressed(Button::Key(Scancode(38)));
                    let wish = PlayWish {
                        walk: stroll::Wish {
                            go: steer.way(ahead, right),
                            face: if keep || worlds.play.holds().is_some() {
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
                        aim: playing::aim(&view, &steer, &worlds.play),
                        hold: tapped(Scancode::E, PadButton::RightShoulder),
                        shot,
                        strike: strike.map_or(Strike::None, |s| s.1),
                        spray,
                        slime,
                        sprayed,
                        wind: tapped(Scancode::V, PadButton::North),
                        moon: tapped(Scancode::M, PadButton::LeftStick),
                    };
                    banks.bind(&mut worlds.nerves.performance);
                    worlds.before_stroller = worlds.play.figure;
                    worlds.play.step(next, &[wish]);
                    if let Some((_, key)) = example {
                        worlds.nerves.sample(key);
                    }
                    worlds.reaction = Some(worlds.nerves.step_play(&worlds.play, &view));
                    if let (Some(speaker), Some(cue)) = (speakers.as_ref(), worlds.nerves.cue) {
                        for command in banks.commands(cue, &worlds.nerves.performance) {
                            let _ = speaker.send(command);
                        }
                    }
                    if let Some(text) =
                        playing::exclaims([&worlds.before_stroller, &worlds.play.figure])
                    {
                        view.say(0, text);
                    }
                    worlds.play.figure.pos
                }
                Zone::Beach => {
                    if tapped(Scancode::R, PadButton::Start) {
                        worlds.beach = Beach::new();
                    }
                    let wish = stroll::Wish {
                        go: steer.way(ahead, right),
                        run,
                        duck,
                        jump: tapped(Scancode::SPACE, PadButton::South),
                        ..stroll::Wish::default()
                    };
                    worlds.before_stroller = worlds.beach.figure;
                    worlds.beach.step(next, &[wish]);
                    worlds.beach.figure.pos
                }
                Zone::Range => unreachable!(),
            };
            if let Some(dest) = gate.step(pos) {
                worlds.enter(dest, &mut view, &mut steer, &mut haunts)?;
            }
            next = next.next();
            input.end_tick();
        }

        if let Some(sewn) = fitting.as_mut().and_then(Fitting::ready) {
            match sewn {
                Ok((figure, by)) => {
                    view.change(figure).map_err(shown)?;
                    steer = by.looking_like(&steer);
                }
                Err(d) => eprintln!("{}", shown(d)),
            }
        }

        let now = next.0 as f32 - 1.0 + step.alpha();
        let menu = fitting.as_mut().filter(|f| f.open);

        match gate.zone() {
            Zone::Hub => {
                let ticks = [&worlds.before_stroller, &worlds.hub.figure];
                playing::in_hub(&mut view, &mut steer, ticks, step.alpha(), seconds);
                if let Some(led) = view.led.as_mut().filter(|_| menu.is_some()) {
                    Fitting::aside(led);
                }
                if let Some(target) = frame.target() {
                    let world = &idle_yard.world;
                    view.draw_into(&pool, frame.commands(), target, world, &world.player, now)
                        .map_err(shown)?;
                    if let Some(menu) = menu {
                        menu.draw(frame.commands(), target).map_err(shown)?;
                    }
                }
            }
            Zone::Play => {
                let at = worlds.play.figure.pos;
                view.dread = haunts.follow(Vec2::new(at.x, at.z), seconds);
                playing::show(
                    &mut view,
                    &mut steer,
                    &worlds.play,
                    &worlds.before_stroller,
                    step.alpha(),
                    seconds,
                );
                playing::feels(&mut view, worlds.reaction.as_ref());
                view.express(worlds.nerves.performance.expression);
                if let Some(led) = view.led.as_mut().filter(|_| menu.is_some()) {
                    Fitting::aside(led);
                }
                if let Some((speakers, led)) = speakers.as_ref().zip(view.led) {
                    let time = f64::from(now) / TICKS_PER_SECOND as f64;
                    sound::track_actor(at, |c| {
                        let _ = speakers.send(c);
                    });
                    sound.hear(view.dread, &led.camera, time, |c| {
                        let _ = speakers.send(c);
                    });
                }
                if let Some(target) = frame.target() {
                    let world = &idle_yard.world;
                    view.draw_into(&pool, frame.commands(), target, world, &world.player, now)
                        .map_err(shown)?;
                    if let Some(menu) = menu {
                        menu.draw(frame.commands(), target).map_err(shown)?;
                    }
                }
            }
            Zone::Beach => {
                let ticks = [&worlds.before_stroller, &worlds.beach.figure];
                let sea = worlds.beach.sea(f64::from(now) / TICKS_PER_SECOND as f64);
                playing::on_the_beach(&mut view, &mut steer, &sea, ticks, step.alpha(), seconds);
                if let Some(led) = view.led.as_mut().filter(|_| menu.is_some()) {
                    Fitting::aside(led);
                }
                if let Some(speakers) = &speakers {
                    let at = worlds.beach.figure.pos;
                    sound::surf(
                        -beach::off(Vec2::new(at.x, at.z)),
                        worlds.beach_first_sound,
                        |c| {
                            let _ = speakers.send(c);
                        },
                    );
                    worlds.beach_first_sound = false;
                }
                if let Some(target) = frame.target() {
                    let world = &idle_yard.world;
                    view.draw_into(&pool, frame.commands(), target, world, &world.player, now)
                        .map_err(shown)?;
                    if let Some(menu) = menu {
                        menu.draw(frame.commands(), target).map_err(shown)?;
                    }
                }
            }
            Zone::Range => {
                let world = &worlds.range.world;
                let (dx, dy) = input.motion();
                let eye = Player {
                    pos: worlds
                        .before_player
                        .pos
                        .lerp(world.player.pos, step.alpha()),
                    yaw: world.player.yaw + dx * LOOK[0],
                    pitch: world.player.pitch - dy * LOOK[0],
                };
                if let Some(target) = frame.target() {
                    view.draw_into(&pool, frame.commands(), target, world, &eye, now)
                        .map_err(shown)?;
                }
            }
        }

        host.end_frame(frame).map_err(shown)?;
        if quit || limit.is_some_and(|l| total >= l) {
            return Ok(());
        }
    }
}
