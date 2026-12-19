//! Short stereo room echo on one delay line (Wizardry 7 rewrite, `mix_reflections`): the
//! listener's room, and the own room of a source in another one ([`crate::Play::room`]).

use crate::Room;
use crate::ramp::Ramp;

/// Feedback tap of the echo line in milliseconds.
const FEEDBACK_MS: u32 = 67;
/// Longest tap a [`Room`] may use in milliseconds.
const MAX_TAP_MS: u32 = 150;
/// Highest [`Room::ring`]; more would build up instead of fading.
const MAX_RING: f32 = 0.7;
/// Fade between rooms in milliseconds.
const FADE_MS: u32 = 50;

#[derive(Debug)]
pub(crate) struct Echo {
    rate: u32,
    line: Vec<f32>,
    pos: usize,
    taps: [usize; 3],
    feedback: usize,
    /// Share fed back from the feedback tap: how long the room rings.
    ring: f32,
    /// Input low-pass coefficient: how bright the room sounds.
    bright: f32,
    input: f32,
    level: Ramp,
    next: Option<Room>,
    /// The line went unfed while silent and holds old sound.
    stale: bool,
}

impl Echo {
    pub(crate) fn new(rate: u32) -> Self {
        let len = (rate * (MAX_TAP_MS + FEEDBACK_MS) / 1000 + 1).next_power_of_two() as usize;
        Self {
            rate,
            line: vec![0.0; len],
            pos: 0,
            taps: [0; 3],
            feedback: (rate * FEEDBACK_MS / 1000) as usize,
            ring: 0.0,
            bright: Room::NONE.bright,
            input: 0.0,
            level: Ramp::at(0.0),
            next: None,
            stale: false,
        }
    }

    fn frames(&self, ms: u32) -> usize {
        (self.rate * ms / 1000) as usize
    }

    /// Starts over in `room` at once, with an empty line (a source room taken by a new voice).
    pub(crate) fn start(&mut self, room: Room) {
        self.line.fill(0.0);
        self.input = 0.0;
        self.stale = false;
        self.adopt(room);
        self.level = Ramp::at(room.level);
        self.next = None;
    }

    fn adopt(&mut self, room: Room) {
        self.taps = room
            .taps_ms
            .map(|t| self.frames(u32::from(t).min(MAX_TAP_MS)));
        self.ring = room.ring.clamp(0.0, MAX_RING);
        self.bright = room.bright.clamp(0.02, 1.0);
    }

    /// Fades the current room out; [`Echo::settle`] then takes over `room`.
    pub(crate) fn switch(&mut self, room: Room) {
        self.next = Some(room);
        self.level.to(0.0, self.frames(FADE_MS) as u32);
    }

    /// At a block start: adopt a pending room once the old one is silent.
    pub(crate) fn settle(&mut self) {
        if let Some(room) = self.next.filter(|_| self.level.silent()) {
            if self.stale {
                self.line.fill(0.0);
                self.input = 0.0;
                self.stale = false;
            }
            self.adopt(room);
            self.level.to(room.level, self.frames(FADE_MS) as u32);
            self.next = None;
        }
    }

    pub(crate) fn active(&self) -> bool {
        !self.level.silent()
    }

    /// Called for output stretches without echo: the line was not fed.
    pub(crate) fn idle(&mut self) {
        self.stale = true;
    }

    #[inline]
    pub(crate) fn frame(&mut self, send: f32) -> [f32; 2] {
        let (pos, mask) = (self.pos, self.line.len() - 1);
        let tap = |line: &[f32], d: usize| line[pos.wrapping_sub(d) & mask];
        self.input += (send - self.input) * self.bright;
        self.line[pos] = self.input + self.ring * tap(&self.line, self.feedback);
        let level = self.level.next();
        let late = 0.40 * tap(&self.line, self.taps[2]);
        self.pos = (pos + 1) & mask;
        [
            level * (tap(&self.line, self.taps[0]) + late),
            level * (0.86 * tap(&self.line, self.taps[1]) + late),
        ]
    }
}
