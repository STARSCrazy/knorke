//! The sampler: a fixed set of voices that play SFZ regions.
//!
//! Everything is allocated in [`Sampler::new`]; `note_on`, `note_off`, `control` and `render`
//! never allocate. All state advances per output frame (envelope, gain smoothing, play
//! position), never per block, so the output does not depend on how a host splits its
//! `render` calls. Math goes through `knorke_math::det`: the same notes give the same bits on
//! every platform. Pitch is resampling with 4-point cubic (Hermite) interpolation.

use crate::instrument::Instrument;
use crate::sfz::{LoopMode, Region};
use knorke_math::{det, det64};
use knorke_types::{splitmix64, unit_f32};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Free,
    Attack,
    Decay,
    Sustain,
    Release,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    stage: Stage,
    channel: u8,
    key: u8,
    inst: u32,
    region: u32,
    /// Play position in source frames.
    pos: f64,
    /// Source frames per output frame at pitch 1 (sample rate / output rate).
    ratio: f64,
    /// Pitch in cents from key, tuning and keytrack (before bend).
    cents: f32,
    /// Velocity and region gain.
    amp: f32,
    env: f32,
    att_inc: f32,
    dec_dec: f32,
    sus: f32,
    rel_coef: f32,
    /// Smoothed left and right gain.
    gl: f32,
    gr: f32,
    /// Key still held.
    held: bool,
    /// Key up but the pedal holds the note.
    pedal: bool,
    one_shot: bool,
    /// Loop `(first, end exclusive)` while looping.
    looping: Option<(f64, f64)>,
    /// Loop only until the key goes up.
    loop_until_off: bool,
    wrapped: bool,
    last: [f32; 2],
    end: f64,
    off_by: u32,
    age: u64,
}

impl Voice {
    const FREE: Self = Self {
        stage: Stage::Free,
        channel: 0,
        key: 0,
        inst: 0,
        region: 0,
        pos: 0.0,
        ratio: 1.0,
        cents: 0.0,
        amp: 0.0,
        env: 0.0,
        att_inc: 1.0,
        dec_dec: 1.0,
        sus: 1.0,
        rel_coef: 0.0,
        gl: 0.0,
        gr: 0.0,
        held: false,
        pedal: false,
        one_shot: false,
        looping: None,
        loop_until_off: false,
        wrapped: false,
        last: [0.; 2],
        end: 0.0,
        off_by: 0,
        age: 0,
    };

    fn release(&mut self) {
        if self.stage != Stage::Free && self.stage != Stage::Release {
            self.stage = Stage::Release;
            if self.loop_until_off {
                self.looping = None;
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    volume: f32,
    expression: f32,
    pan: f32,
    sustain: bool,
    /// Normalized wheel position, independent of the current RPN range.
    bend: f32,
    bend_range: f32,
    /// Registered parameter being set: 0 = pitch bend range, else none.
    rpn: (u8, u8),
    data_msb: u8,
    /// Last controller values; `-1` until the song sets one (then the instrument's start value counts).
    cc: [i16; 128],
    /// Last keyswitch key played, `-1` for the instrument's default.
    switch: i16,
}

impl Channel {
    const DEFAULT: Self = Self {
        volume: 100.0 / 127.0,
        expression: 1.0,
        pan: 0.0,
        sustain: false,
        bend: 0.0,
        bend_range: 2.0,
        rpn: (127, 127),
        data_msb: 2,
        cc: [-1; 128],
        switch: -1,
    };
}

/// Voice-based SFZ player for 16 MIDI channels.
#[derive(Debug)]
pub struct Sampler {
    voices: Vec<Voice>,
    chans: [Channel; 16],
    rate: u32,
    age: u64,
    counter: u64,
    smooth: f32,
    // Short, preallocated ramps for discontinuities when voices are replaced.
    tails: Vec<[f32; 2]>,
    tail_at: usize,
}

impl Sampler {
    /// A sampler with `voices` voices at output rate `rate`.
    pub fn new(voices: usize, rate: u32) -> Self {
        Self {
            voices: vec![Voice::FREE; voices.max(1)],
            chans: [Channel::DEFAULT; 16],
            rate,
            age: 0,
            tails: vec![[0.; 2]; (rate / 500).max(1) as usize],
            tail_at: 0,
            counter: 0,
            smooth: 1.0 - det::exp(-1.0 / (rate as f32 * 0.004)),
        }
    }

    /// Active voices. A remaining de-click ramp keeps the sampler active.
    pub fn active(&self) -> usize {
        let n = self
            .voices
            .iter()
            .filter(|v| v.stage != Stage::Free)
            .count();
        if n == 0 && self.tails.iter().any(|v| *v != [0.; 2]) {
            1
        } else {
            n
        }
    }

    /// Output rate in Hz.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Stops everything at once and resets all channels.
    pub fn reset(&mut self) {
        self.voices.fill(Voice::FREE);
        self.tails.fill([0.; 2]);
        self.tail_at = 0;
        self.age = 0;
        self.chans = [Channel::DEFAULT; 16];
        self.counter = 0;
    }

    /// Starts every region of `inst` (index `inst_index` in the bank the host renders with)
    /// that matches `key` and `vel`.
    pub fn note_on(&mut self, inst: &Instrument, inst_index: usize, channel: u8, key: u8, vel: u8) {
        if vel == 0 {
            return self.note_off(channel, key);
        }
        if let Some((lo, hi)) = inst.sw_range
            && (lo..=hi).contains(&key)
        {
            self.chans[usize::from(channel & 15)].switch = i16::from(key);
            return;
        }
        self.counter += 1;
        let n = self.counter;
        let rolled = unit_f32(splitmix64(
            n ^ (u64::from(key) << 40) ^ (u64::from(channel) << 48),
        ));
        for (ri, r) in inst.regions.iter().enumerate() {
            let Some(si) = r.sample_index else { continue };
            if key < r.lokey || key > r.hikey || vel < r.lovel || vel > r.hivel {
                continue;
            }
            let chan = &self.chans[usize::from(channel & 15)];
            let held = |(n, lo, hi): &(u8, u8, u8)| {
                let v = match chan.cc[usize::from(*n)] {
                    -1 => i16::from(inst.cc_default[usize::from(*n)]),
                    v => v,
                };
                (i16::from(*lo)..=i16::from(*hi)).contains(&v)
            };
            if let Some(k) = r.sw_last {
                let cur = match chan.switch {
                    -1 => inst.sw_default.map_or(-1, i16::from),
                    s => s,
                };
                if cur != i16::from(k) {
                    continue;
                }
            }
            if !r.cc.iter().all(held) {
                continue;
            }
            if r.rand != (0.0, 1.0) && !(rolled >= r.rand.0 && rolled < r.rand.1) {
                continue;
            }
            if r.seq.0 > 0 && (n.wrapping_sub(1) % u64::from(r.seq.0)) as u32 + 1 != r.seq.1 {
                continue;
            }
            self.start(inst, inst_index, ri, si, r, channel & 15, key, vel);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        inst: &Instrument,
        inst_index: usize,
        ri: usize,
        si: usize,
        r: &Region,
        channel: u8,
        key: u8,
        vel: u8,
    ) {
        let s = &inst.samples[si];
        let frames = s.frames() as f64;
        if r.group != 0 {
            for v in &mut self.voices {
                if v.stage != Stage::Free && v.inst as usize == inst_index && v.off_by == r.group {
                    v.release();
                    v.rel_coef = det::exp(-6.9 / (0.01 * self.rate as f32));
                    v.one_shot = false;
                }
            }
        }
        let slot = self.free_voice();
        let old = &self.voices[slot];
        if old.stage != Stage::Free {
            let n = self.tails.len();
            for i in 0..n {
                let t = &mut self.tails[(self.tail_at + i) % n];
                let gain = (n - i) as f32 / n as f32;
                t[0] += old.last[0] * gain;
                t[1] += old.last[1] * gain;
            }
        }
        let rate = self.rate as f32;
        let sus = r.sustain;
        let v = f32::from(vel) / 127.0;
        let amp = (1.0 - r.veltrack + r.veltrack * v * v) * det::exp(r.volume_db * 0.115_129_25);
        let mode = r.loop_mode.or(s.file_loop.map(|_| LoopMode::Continuous));
        let (ls, le) = match (r.loop_start, r.loop_end, s.file_loop) {
            (Some(a), Some(b), _) => (a, b),
            (_, _, Some((a, b))) => (a, b),
            (a, b, None) => (
                a.unwrap_or(0),
                b.unwrap_or(s.frames().saturating_sub(1) as u32),
            ),
        };
        let bounds = (f64::from(ls), det64::min(f64::from(le) + 1.0, frames));
        let loops = matches!(mode, Some(LoopMode::Continuous | LoopMode::Sustain))
            && bounds.1 > bounds.0 + 1.0;
        let dec_dec = if r.decay > 0.0 {
            (1.0 - sus) / (r.decay * rate)
        } else {
            1.0
        };
        self.age += 1;
        self.voices[slot] = Voice {
            stage: Stage::Attack,
            channel,
            key,
            inst: inst_index as u32,
            region: ri as u32,
            pos: f64::from(r.offset),
            ratio: f64::from(s.rate) / f64::from(self.rate),
            cents: f32::from(i16::from(key) - i16::from(r.center)) * r.keytrack + r.tune,
            amp,
            env: 0.0,
            att_inc: 1.0 / (det::max(r.attack, 0.002) * rate),
            dec_dec,
            sus,
            rel_coef: det::exp(-6.9 / (det::max(r.release, 0.005) * rate)),
            gl: 0.0,
            gr: 0.0,
            held: true,
            pedal: false,
            one_shot: mode == Some(LoopMode::OneShot),
            looping: loops.then_some(bounds),
            loop_until_off: mode == Some(LoopMode::Sustain),
            wrapped: false,
            last: [0.; 2],
            end: r
                .end
                .map_or(frames, |e| det64::min(f64::from(e) + 1.0, frames)),
            off_by: r.off_by,
            age: self.age,
        };
    }

    /// A free voice, else the quietest releasing one, else the oldest.
    fn free_voice(&self) -> usize {
        let mut best = 0;
        let mut best_score = (u8::MAX, f32::MAX, u64::MAX);
        for (i, v) in self.voices.iter().enumerate() {
            if v.stage == Stage::Free {
                return i;
            }
            let score = if v.stage == Stage::Release {
                (0, v.env, v.age)
            } else {
                (1, 0.0, v.age)
            };
            if score < best_score {
                best_score = score;
                best = i;
            }
        }
        best
    }

    /// Releases the voices of `key` on `channel` (held by the pedal if it is down).
    pub fn note_off(&mut self, channel: u8, key: u8) {
        let channel = channel & 15;
        let pedal = self.chans[usize::from(channel)].sustain;
        for v in &mut self.voices {
            if v.stage != Stage::Free && v.channel == channel && v.key == key && v.held {
                v.held = false;
                if pedal {
                    v.pedal = true;
                } else if !v.one_shot {
                    v.release();
                }
            }
        }
    }

    /// Controller change: 7 volume, 10 pan, 11 expression, 64 sustain pedal, 100/101 and 6
    /// set the pitch bend range, 120/123 stop all notes of the channel.
    pub fn control(&mut self, channel: u8, cc: u8, value: u8) {
        let ch = usize::from(channel & 15);
        let c = &mut self.chans[ch];
        c.cc[usize::from(cc & 127)] = i16::from(value);
        match cc {
            7 => c.volume = f32::from(value) / 127.0,
            10 => c.pan = (f32::from(value) - 64.0) / 63.0,
            11 => c.expression = f32::from(value) / 127.0,
            64 => {
                let down = value >= 64;
                c.sustain = down;
                if !down {
                    for v in &mut self.voices {
                        if v.stage != Stage::Free && v.channel as usize == ch && v.pedal {
                            v.pedal = false;
                            if !v.one_shot {
                                v.release();
                            }
                        }
                    }
                }
            }
            100 => c.rpn.1 = value,
            101 => c.rpn.0 = value,
            6 => {
                c.data_msb = value;
                if c.rpn == (0, 0) {
                    c.bend_range = f32::from(value);
                }
            }
            38 => {
                if c.rpn == (0, 0) {
                    c.bend_range = f32::from(c.data_msb) + f32::from(value) / 100.0;
                }
            }
            120 => {
                for v in &mut self.voices {
                    if v.channel as usize == ch {
                        *v = Voice::FREE;
                    }
                }
            }
            123 => {
                for v in &mut self.voices {
                    if v.stage != Stage::Free && v.channel as usize == ch {
                        v.held = false;
                        v.pedal = false;
                        v.one_shot = false;
                        v.release();
                    }
                }
            }
            121 => {
                *c = Channel::DEFAULT;
                self.control(channel, 64, 0);
            }
            _ => {}
        }
    }

    /// Pitch bend, `-8192..=8191` (0 is centre).
    pub fn pitch_bend(&mut self, channel: u8, value: i16) {
        let c = &mut self.chans[usize::from(channel & 15)];
        c.bend = f32::from(value) / 8192.0;
    }

    /// Renders `out.len() / 2` frames of interleaved stereo, overwriting `out`. `bank` is the
    /// instrument list the notes were started with.
    pub fn render(&mut self, bank: &[Instrument], out: &mut [f32]) {
        for frame in out.as_chunks_mut::<2>().0 {
            *frame = std::mem::take(&mut self.tails[self.tail_at]);
            self.tail_at = (self.tail_at + 1) % self.tails.len();
        }
        let k = self.smooth;
        for vi in 0..self.voices.len() {
            let v = &mut self.voices[vi];
            if v.stage == Stage::Free {
                continue;
            }
            let inst = &bank[v.inst as usize];
            let r = &inst.regions[v.region as usize];
            let Some(si) = r.sample_index else {
                *v = Voice::FREE;
                continue;
            };
            let s = &inst.samples[si];
            let ch = &self.chans[usize::from(v.channel)];
            let step = v.ratio
                * f64::from(det::exp2(
                    (v.cents + ch.bend * ch.bend_range * 100.0) / 1200.0,
                ));
            let vol = ch.volume * ch.expression;
            let g = v.amp * vol * vol;
            let angle = (((ch.pan + r.pan).clamp(-1.0, 1.0)) + 1.0) * core::f32::consts::FRAC_PI_4;
            let (sn, cs) = det::sin_cos(angle);
            let (tl, tr) = (g * cs, g * sn);
            render_voice(v, s, step, [tl, tr], k, self.tails.len() as f64, out);
        }
    }
}

/// Plays `v` into `out` until the block ends or the voice does.
fn render_voice(
    v: &mut Voice,
    s: &crate::sample::Sample,
    step: f64,
    [tl, tr]: [f32; 2],
    k: f32,
    fade: f64,
    out: &mut [f32],
) {
    let data = &s.data[..];
    let stereo = s.channels == 2;
    let nframes = s.frames() as isize;
    for frame in out.as_chunks_mut::<2>().0 {
        match v.stage {
            Stage::Attack => {
                v.env += v.att_inc;
                if v.env >= 1.0 {
                    v.env = 1.0;
                    v.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                v.env -= v.dec_dec;
                if v.env <= v.sus {
                    v.env = v.sus;
                    v.stage = Stage::Sustain;
                }
            }
            Stage::Release => {
                v.env *= v.rel_coef;
                if v.env < 1.0e-4 {
                    v.stage = Stage::Free;
                    return;
                }
            }
            Stage::Sustain | Stage::Free => {}
        }
        let i = v.pos as isize;
        let f = (v.pos - i as f64) as f32;
        let idx = |j: isize| -> usize {
            let j = match v.looping {
                Some((a, b)) if v.wrapped && (j as f64) < a => b as isize - 1,
                Some((a, b)) if j as f64 >= b => {
                    let len = (b - a) as isize;
                    a as isize + (j - b as isize) % len
                }
                _ => j.clamp(0, nframes - 1),
            };
            j as usize
        };
        let (i0, i1, i2, i3) = (idx(i - 1), idx(i), idx(i + 1), idx(i + 2));
        let (l, r) = if stereo {
            (
                hermite(data[2 * i0], data[2 * i1], data[2 * i2], data[2 * i3], f),
                hermite(
                    data[2 * i0 + 1],
                    data[2 * i1 + 1],
                    data[2 * i2 + 1],
                    data[2 * i3 + 1],
                    f,
                ),
            )
        } else {
            let m = hermite(data[i0], data[i1], data[i2], data[i3], f);
            (m, m)
        };
        v.gl += (tl - v.gl) * k;
        v.gr += (tr - v.gr) * k;
        // Taper the final two milliseconds even if the source ends at full scale.
        let gain = if v.looping.is_none() && v.end - v.pos < step * fade {
            v.env * ((v.end - v.pos) / (step * fade)).clamp(0., 1.) as f32
        } else {
            v.env
        };
        v.last = [l * gain * v.gl, r * gain * v.gr];
        frame[0] += v.last[0];
        frame[1] += v.last[1];
        v.pos += step;
        if let Some((a, b)) = v.looping {
            if v.pos >= b {
                v.wrapped = true;
                v.pos = a + (v.pos - b) % (b - a);
            }
        } else if v.pos >= v.end {
            v.stage = Stage::Free;
            return;
        }
    }
}

#[inline]
fn hermite(y0: f32, y1: f32, y2: f32, y3: f32, f: f32) -> f32 {
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * f + c2) * f + c1) * f + y1
}
