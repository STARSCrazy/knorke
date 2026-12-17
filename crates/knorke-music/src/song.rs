//! Standard MIDI files (format 0 and 1) turned into a list of events on exact output frames.

use crate::instrument::Usage;
use crate::sample::{MIDI, err};
use knorke_types::Diagnostic;

/// What happens at an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Program (instrument) change.
    Program(u8),
    /// Controller change.
    Control(u8, u8),
    /// Note off.
    NoteOff(u8),
    /// Note on with velocity (never 0).
    NoteOn(u8, u8),
    /// Pitch bend `-8192..=8191`.
    Bend(i16),
}

/// One event on one channel at one output frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    /// Output frame.
    pub frame: u64,
    /// MIDI channel 0..=15.
    pub channel: u8,
    /// What happens.
    pub kind: Kind,
}

/// Which instrument a channel plays: a melodic program or the drum kit (channel 10).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// General MIDI program 0..=127.
    Program(u8),
    /// The drum channel.
    Drums,
}

/// A song: events sorted by frame, fixed for an output rate.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    /// Sorted events.
    pub events: Vec<Event>,
    /// Output rate the frames refer to.
    pub rate: u32,
    /// Frame of the last event.
    pub length: u64,
}

struct Reader<'a> {
    d: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, Diagnostic> {
        let b = *self
            .d
            .get(self.at)
            .ok_or_else(|| err(MIDI, "unexpected end of file"))?;
        self.at += 1;
        Ok(b)
    }

    fn skip(&mut self, n: usize) -> Result<(), Diagnostic> {
        if n > self.d.len() - self.at {
            return Err(err(MIDI, "unexpected end of file"));
        }
        self.at += n;
        Ok(())
    }

    fn vlq(&mut self) -> Result<u32, Diagnostic> {
        let mut v = 0u32;
        for _ in 0..4 {
            let b = self.byte()?;
            v = (v << 7) | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(err(MIDI, "variable length number too long"))
    }
}

struct Raw {
    tick: u64,
    order: u32,
    channel: u8,
    kind: Option<Kind>,
    /// New tempo in microseconds per quarter note.
    tempo: Option<u32>,
}

fn rank(r: &Raw) -> u8 {
    match r.kind {
        None => 0,
        Some(Kind::NoteOff(_)) => 2,
        Some(Kind::NoteOn(..)) => 3,
        _ => 1,
    }
}

impl Song {
    /// Reads a Standard MIDI file and fixes its events on frames of a `rate` Hz output. Tempo
    /// changes are applied with integer arithmetic, so the frames are exact and identical on
    /// every platform.
    pub fn from_smf(bytes: &[u8], rate: u32) -> Result<Self, Diagnostic> {
        let mut r = Reader { d: bytes, at: 0 };
        if bytes.len() < 14 || &bytes[0..4] != b"MThd" {
            return Err(err(MIDI, "not a MIDI file (no MThd)"));
        }
        let hlen = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
        let format = u16::from_be_bytes([bytes[8], bytes[9]]);
        let ntracks = u16::from_be_bytes([bytes[10], bytes[11]]);
        let division = u16::from_be_bytes([bytes[12], bytes[13]]);
        if format > 1 {
            return Err(err(
                MIDI,
                format!("MIDI format {format} is not supported (0 and 1 are)"),
            ));
        }
        if hlen < 6 || hlen > bytes.len() - 8 || ntracks == 0 || (format == 0 && ntracks != 1) {
            return Err(err(MIDI, "invalid header or track count"));
        }
        if division == 0 {
            return Err(err(MIDI, "time division 0"));
        }
        r.at = 8 + hlen;
        let mut raw: Vec<Raw> = Vec::new();
        let mut order = 0u32;
        let mut tracks = 0;
        while tracks < ntracks {
            if bytes.len() - r.at < 8 {
                return Err(err(MIDI, "missing track"));
            }
            let id = &bytes[r.at..r.at + 4];
            let len = u32::from_be_bytes([
                bytes[r.at + 4],
                bytes[r.at + 5],
                bytes[r.at + 6],
                bytes[r.at + 7],
            ]) as usize;
            r.at += 8;
            if len > bytes.len() - r.at {
                return Err(err(MIDI, "truncated track"));
            }
            let end = r.at + len;
            if id != b"MTrk" {
                r.at = end;
                continue;
            }
            tracks += 1;
            // Keep event reads inside this chunk even when an event is truncated.
            r.d = &bytes[..end];
            let mut tick = 0u64;
            let mut status = 0u8;
            while r.at < end {
                tick += u64::from(r.vlq()?);
                let mut b = r.byte()?;
                if b < 0x80 {
                    if status == 0 {
                        return Err(err(MIDI, "data byte without running status"));
                    }
                    r.at -= 1;
                    b = status;
                }
                let mut push = |channel: u8, kind: Option<Kind>, tempo: Option<u32>| {
                    order += 1;
                    raw.push(Raw {
                        tick,
                        order,
                        channel,
                        kind,
                        tempo,
                    });
                };
                match b {
                    0xFF => {
                        status = 0;
                        let ty = r.byte()?;
                        let n = r.vlq()? as usize;
                        if ty == 0x51 && n == 3 {
                            let t = (u32::from(r.byte()?) << 16)
                                | (u32::from(r.byte()?) << 8)
                                | u32::from(r.byte()?);
                            push(0, None, Some(t.max(1)));
                        } else {
                            r.skip(n)?;
                        }
                        if ty == 0x2F {
                            break;
                        }
                    }
                    0xF0 | 0xF7 => {
                        status = 0;
                        let n = r.vlq()? as usize;
                        r.skip(n)?;
                    }
                    0x80..=0xEF => {
                        status = b;
                        let ch = b & 15;
                        let a = r.byte()? & 127;
                        match b >> 4 {
                            0x8 => {
                                r.byte()?;
                                push(ch, Some(Kind::NoteOff(a)), None);
                            }
                            0x9 => {
                                let v = r.byte()? & 127;
                                let kind = if v == 0 {
                                    Kind::NoteOff(a)
                                } else {
                                    Kind::NoteOn(a, v)
                                };
                                push(ch, Some(kind), None);
                            }
                            0xA | 0xD => {
                                if b >> 4 == 0xA {
                                    r.byte()?;
                                }
                            }
                            0xB => {
                                let v = r.byte()? & 127;
                                push(ch, Some(Kind::Control(a, v)), None);
                            }
                            0xC => push(ch, Some(Kind::Program(a)), None),
                            _ => {
                                let hi = i16::from(r.byte()? & 127);
                                push(ch, Some(Kind::Bend((hi << 7 | i16::from(a)) - 8192)), None);
                            }
                        }
                    }
                    _ => return Err(err(MIDI, format!("unexpected status byte {b:#04x}"))),
                }
            }
            r.d = bytes;
            r.at = end;
        }
        raw.sort_by_key(|e| (e.tick, rank(e), e.order));

        // Ticks to frames with integer math: frames = ticks * tempo * rate / (division * 1e6).
        let smpte = division & 0x8000 != 0;
        let (mut base_tick, mut elapsed, mut tempo) = (0u64, 0u128, 500_000u128);
        let rate_u = u128::from(rate);
        let mut events = Vec::with_capacity(raw.len());
        for e in &raw {
            let dt = u128::from(e.tick - base_tick);
            let frame = if smpte {
                let fps = u128::from(match (division >> 8) as u8 as i8 {
                    -29 => 30, // 29.97 drop frame, treated as 30
                    f => f.unsigned_abs(),
                });
                let tpf = u128::from(division & 0xFF).max(1);
                u128::from(e.tick) * rate_u / (fps.max(1) * tpf)
            } else {
                (elapsed + dt * tempo) * rate_u / (u128::from(division) * 1_000_000)
            };
            if let Some(t) = e.tempo {
                if !smpte {
                    // Keep tick-microseconds exact until placing an event.
                    elapsed += dt * tempo;
                    base_tick = e.tick;
                    tempo = u128::from(t);
                }
            } else if let Some(kind) = e.kind {
                events.push(Event {
                    frame: u64::try_from(frame).map_err(|_| err(MIDI, "song too long"))?,
                    channel: e.channel,
                    kind,
                });
            }
        }
        let length = events.last().map_or(0, |e| e.frame);
        Ok(Self {
            events,
            rate,
            length,
        })
    }

    /// Calls `f(part, key, velocity)` for every note on, following program changes. Channel 10
    /// (index 9) is the drum kit.
    pub fn for_each_note(&self, mut f: impl FnMut(Part, u8, u8)) {
        let mut program = [0u8; 16];
        for e in &self.events {
            match e.kind {
                Kind::Program(p) => program[usize::from(e.channel)] = p,
                Kind::NoteOn(k, v) => f(part_of(e.channel, program[usize::from(e.channel)]), k, v),
                _ => {}
            }
        }
    }

    /// The keys and velocities the song plays, by part.
    pub fn usage(&self) -> Vec<(Part, Usage)> {
        let mut out: Vec<(Part, Usage)> = Vec::new();
        self.for_each_note(|part, k, v| {
            let i = out.iter().position(|(p, _)| *p == part).unwrap_or_else(|| {
                out.push((part, Usage::NONE));
                out.len() - 1
            });
            out[i].1.add(k, v);
        });
        out
    }
}

pub(crate) fn part_of(channel: u8, program: u8) -> Part {
    if channel == 9 {
        Part::Drums
    } else {
        Part::Program(program)
    }
}
