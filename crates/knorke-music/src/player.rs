//! The sequencer: plays a [`Song`] through a [`Sampler`] on exact output frames.

use crate::kit::Kit;
use crate::reverb::Reverb;
use crate::sampler::Sampler;
use crate::song::{Kind, Part, Song, part_of};

/// Song, sampler and optional reverb in one: the host calls [`Player::render`] with the
/// buffer it needs (any size; the result does not depend on the sizes it picks).
#[derive(Debug)]
pub struct Player {
    sampler: Sampler,
    song: Song,
    next: usize,
    frame: u64,
    program: [u8; 16],
    reverb: Option<Reverb>,
    /// Linear gain on the final mix.
    pub gain: f32,
}

impl Player {
    /// A player for `song` with `voices` voices. The sampler runs at the song's rate.
    pub fn new(song: Song, voices: usize) -> Self {
        Self {
            sampler: Sampler::new(voices, song.rate),
            song,
            next: 0,
            frame: 0,
            program: [0; 16],
            reverb: None,
            gain: 1.0,
        }
    }

    /// Adds a reverb to the output.
    pub fn with_reverb(mut self, reverb: Reverb) -> Self {
        self.reverb = Some(reverb);
        self
    }

    /// Output frames rendered so far.
    pub fn position(&self) -> u64 {
        self.frame
    }

    /// `true` once every event has run and the voices and reverb have faded out.
    pub fn finished(&self) -> bool {
        self.next >= self.song.events.len()
            && self.sampler.active() == 0
            && self.reverb.as_ref().is_none_or(Reverb::silent)
    }

    /// Back to the start.
    pub fn restart(&mut self) {
        self.sampler.reset();
        if let Some(r) = &mut self.reverb {
            r.reset();
        }
        self.next = 0;
        self.frame = 0;
        self.program = [0; 16];
    }

    /// Renders `out.len() / 2` stereo frames, overwriting `out`.
    pub fn render(&mut self, kit: &Kit, out: &mut [f32]) {
        let total = out.len() / 2;
        let mut done = 0;
        while done < total {
            let due = self.song.events.get(self.next).map(|e| e.frame);
            match due {
                Some(f) if f <= self.frame => {
                    let e = self.song.events[self.next];
                    self.next += 1;
                    self.apply(kit, e.channel, e.kind);
                }
                _ => {
                    let room = (total - done) as u64;
                    let seg = due.map_or(room, |f| (f - self.frame).min(room)) as usize;
                    self.sampler
                        .render(&kit.instruments, &mut out[2 * done..2 * (done + seg)]);
                    done += seg;
                    self.frame += seg as u64;
                }
            }
        }
        if let Some(r) = &mut self.reverb {
            r.process(out);
        }
        if self.gain != 1.0 {
            for s in out.iter_mut() {
                *s *= self.gain;
            }
        }
    }

    /// Renders from here to the end of the song plus at most `tail` frames of ringing out
    /// (stopping early once voices and reverb are silent) into one interleaved stereo buffer. For a
    /// game that renders its music at load time and plays it in the `knorke-audio` mixer as
    /// `Pcm { stereo: true }`. Allocates the buffer; a live device callback uses
    /// [`Player::render`].
    pub fn bake(&mut self, kit: &Kit, tail: u64) -> Vec<f32> {
        const BLOCK: usize = 512;
        let max = self.song.length.saturating_add(tail);
        let mut out = Vec::new();
        while self.frame < max && (self.frame < self.song.length || !self.finished()) {
            let n = (max - self.frame).min(BLOCK as u64) as usize;
            let at = out.len();
            out.resize(at + 2 * n, 0.0);
            self.render(kit, &mut out[at..]);
        }
        out
    }

    fn apply(&mut self, kit: &Kit, ch: u8, kind: Kind) {
        match kind {
            Kind::Program(p) => self.program[usize::from(ch)] = p,
            Kind::Control(c, v) => self.sampler.control(ch, c, v),
            Kind::NoteOff(k) => self.sampler.note_off(ch, k),
            Kind::Bend(b) => self.sampler.pitch_bend(ch, b),
            Kind::NoteOn(k, v) => {
                let part: Part = part_of(ch, self.program[usize::from(ch)]);
                if let Some(i) = kit.instrument_for(part) {
                    self.sampler.note_on(&kit.instruments[i], i, ch, k, v);
                }
            }
        }
    }
}
