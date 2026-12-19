//! The yard's sound (ADR 0022 step 7, feature `audio`): the game reads what the simulation
//! did and gives it to the host's mixer as commands. Sound only listens; nothing flows back
//! into the simulation, so a recording replays with or without it.
//!
//! The listener is the intruder. Its own steps sound unplaced and soft; a guard's steps,
//! its alarm and the catch come from where the guard stands. The clips are files the scene
//! names (`assets.rs`); they were rendered once from noise and the retro synthesizer
//! (`knorke_audio::chip`, NES alarm, C64 catch).
//!
//! The walls shape the sound (`knorke_audio::acoustics`): rays through the yard give the
//! intruder's room echo, a guard's sound loses what the walls in between or the cheaper way
//! round them take (lows pass better than highs), and a guard out of sight echoes in its own
//! part of the yard.

use knorke_assets::Sound as File;
use knorke_host::audio::acoustics::{self, Material, Rays, Walls};
use knorke_host::audio::{
    Bus, Clip, Command, Config, Listener, Muffle, Output, Play, Room, SoundId, VoiceId,
};
use knorke_integration::prelude::Cell;
use knorke_math::{At, GridFrame, IVec2, Tile, Vec2, World2};
use knorke_stealth::{Beat, CAUGHT, Event, GuardId, Sim, World};
use knorke_types::EventCursor;

const RATE: u32 = 48_000;
/// Slots of `clips` in [`Sound::device`]: the order of `assets::Loaded::sounds`.
const WIND: SoundId = SoundId(0);
const STEP: SoundId = SoundId(1);
const ALARM: SoundId = SoundId(2);
const CATCH: SoundId = SoundId(3);
/// The looping wind keeps its voice; one-shots count up from the next one.
const WIND_VOICE: VoiceId = VoiceId(0);
/// World point `(x, y)` is the centre of cell `(x, y)` (see [`at`]).
const FRAME: GridFrame = GridFrame::square(Vec2::new(-0.5, -0.5), 1.0);
/// A yard cell is about a stride wide.
const RAYS: Rays = Rays {
    count: 48,
    bounces: 3,
    reach: 24.0,
    cell_m: 1.5,
    merge_ms: 3.0,
    keep: 6,
};

/// The yard's walls as the rays see them: stone; outside the yard is open air.
struct Stone<'a>(&'a World);

impl Walls for Stone<'_> {
    fn material(&self, cell: At<Tile, IVec2>) -> Option<Material> {
        let IVec2 { x, y } = cell.value;
        let (w, h) = self.0.size();
        let inside = (0..w).contains(&x) && (0..h).contains(&y);
        (inside && !self.0.open(Cell::new(x, y, 0))).then_some(Material::STONE)
    }
}

/// What the sound side remembers between frames.
pub(crate) struct Sound {
    out: Output,
    events: EventCursor,
    intruder: Cell,
    guards: Vec<(GuardId, Cell)>,
    next_voice: u32,
}

impl Sound {
    /// The mixer settings and clips the host opens the device with; `files` are wind, step,
    /// alarm and catch.
    pub(crate) fn device(files: [File; 4]) -> (Config, Vec<Clip>) {
        let cfg = Config {
            rate: RATE,
            ..Config::default()
        };
        let clips = files.map(|f| Clip {
            samples: f.samples,
            rate: f.rate,
            stereo: f.stereo,
        });
        (cfg, clips.into())
    }

    /// Starts the wind; `out` is the device the host opened with [`Sound::device`].
    pub(crate) fn new(out: Output, sim: &Sim) -> Self {
        let actors = &sim.world.actors;
        let sound = Self {
            out,
            events: actors.events.cursor_at_end(),
            intruder: actors.intruder,
            guards: actors.guards.iter().map(|(h, g)| (h, g.cell)).collect(),
            next_voice: 1,
        };
        sound.send(Command::Play {
            voice: WIND_VOICE,
            play: Play {
                sound: WIND,
                gain: 0.25,
                looped: true,
                priority: 200,
                fade_in: RATE,
                ..Play::default()
            },
        });
        sound
    }

    /// Follows a rebuilt simulation (restart): new event cursor and positions, so the restart
    /// itself makes no step sounds. The wind keeps playing.
    pub(crate) fn restart(&mut self, sim: &Sim) {
        let actors = &sim.world.actors;
        self.events = actors.events.cursor_at_end();
        self.intruder = actors.intruder;
        self.guards = actors.guards.iter().map(|(h, g)| (h, g.cell)).collect();
    }

    /// Turns what happened since the last call into commands. Called after the ticks of a
    /// frame; a frame without a tick sends nothing.
    pub(crate) fn update(&mut self, sim: &Sim) {
        let actors = &sim.world.actors;
        if actors.intruder != self.intruder {
            self.intruder = actors.intruder;
            self.send(Command::Listener(Listener {
                at: at(self.intruder),
                // The yard is y-down: north is -y, so the right of north is +x.
                forward: Vec2::new(0.0, -1.0),
                right: Vec2::new(1.0, 0.0),
                room: acoustics::room(
                    &Stone(&sim.world),
                    &FRAME,
                    &Listener {
                        at: at(self.intruder),
                        ..Listener::default()
                    },
                    &RAYS,
                ),
            }));
            self.one_shot(sim, STEP, None, 0.35, 1.0);
        }
        for (h, g) in actors.guards.iter() {
            let Some(known) = self.guards.iter_mut().find(|k| k.0 == h) else {
                continue;
            };
            if known.1 != g.cell {
                known.1 = g.cell;
                self.one_shot(sim, STEP, Some(g.cell), 0.6, 0.8);
            }
        }
        // A cursor that fell behind retired events just skips them: missing a beep is fine.
        let events = actors.events.read(&mut self.events).since().unwrap_or(&[]);
        for e in events {
            match *e {
                Event::Spotted { guard, .. } => {
                    let cell = actors.guards.get(guard).map(|g| g.cell);
                    self.one_shot(sim, ALARM, cell, 0.7, 1.0);
                }
                Event::State { guard, to, .. } if to == CAUGHT => {
                    let cell = actors.guards.get(guard).map(|g| g.cell);
                    self.one_shot(sim, CATCH, cell, 0.9, 1.0);
                }
                Event::State { .. } => {}
                Event::Heist { beat, at } => match beat {
                    Beat::Dash => self.one_shot(sim, STEP, None, 0.6, 1.65),
                    Beat::Pulse => self.one_shot(sim, ALARM, None, 0.42, 0.73),
                    Beat::Strike => self.one_shot(sim, STEP, Some(at), 0.8, 0.57),
                    Beat::Damage => self.one_shot(sim, CATCH, None, 0.8, 0.9),
                    Beat::Core => self.one_shot(sim, ALARM, None, 0.82, 0.84),
                    Beat::Escape => self.one_shot(sim, ALARM, None, 0.55, 1.44),
                },
            }
        }
    }

    fn one_shot(&mut self, sim: &Sim, sound: SoundId, from: Option<Cell>, gain: f32, pitch: f32) {
        let (map, ear) = (Stone(&sim.world), at(self.intruder));
        let (walls, room) = from.map_or((Muffle::NONE, Room::NONE), |c| {
            (
                acoustics::walls(&map, &FRAME, at(c), ear, &RAYS),
                acoustics::source_room(&map, &FRAME, at(c), ear, &RAYS),
            )
        });
        let voice = VoiceId(self.next_voice);
        self.next_voice = self.next_voice.wrapping_add(1).max(1);
        self.send(Command::Play {
            voice,
            play: Play {
                sound,
                bus: Bus(0),
                gain,
                pitch,
                at: from.map(at),
                walls,
                room,
                priority: 100,
                limit: 4,
                ..Play::default()
            },
        });
    }

    fn send(&self, cmd: Command) {
        // A full inbox means the device stalls; dropping a sound is better than waiting.
        let _ = self.out.send(cmd);
    }
}

fn at(c: Cell) -> At<World2, Vec2> {
    At::new(Vec2::new(c.x as f32, c.y as f32))
}
