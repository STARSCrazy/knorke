//! What dread ([`View::dread`](super::View::dread)) sounds like: wind around the walls, the hum
//! of each lamp as brightly as it burns, a crackle when a loose contact closes, and a heart that
//! beats faster the worse it gets. And the surf of the beach ([`surf`]).
//!
//! With embedded breath recordings and no device, [`clips`] makes the sounds, [`Sound::hear`] gives the commands for a
//! [`Mixer`](knorke_audio::Mixer) set up with [`CONFIG`]. Without dread nothing plays.

mod banks;
pub use banks::Banks;
use core::f32::consts::TAU;

use knorke_audio::{Command, Config, Listener, Play, Room, SoundId, VoiceId};
use knorke_math::{At, Vec2, Vec3, World2};
use knorke_scene3d::Camera;
use knorke_scene3d::particles::hash01;

use super::dread::{LAMPS, Lamps};

/// Samples a second of the [`clips`]; they are mono.
pub const RATE: u32 = 48_000;

/// How the mixer has to be set up: a yard needs sounds that reach further than in a dungeon.
pub const CONFIG: Config = Config {
    rate: RATE,
    voices: 32,
    buses: 1,
    unit: 2.0,
    rolloff: 0.39,
    air: 0.25,
    range: 24.0,
    headphones: false,
    sound_speed: 0.0,
};

const WIND: SoundId = SoundId(0);
const HUM: SoundId = SoundId(1);
const CRACKLE: SoundId = SoundId(2);
const HEART: SoundId = SoundId(3);
const SURF: SoundId = SoundId(4);

/// Voices: the hum and the crackle of lamp `i` are `i` and `i + LAMPS.len()`.
const WIND_VOICE: VoiceId = VoiceId(100);
const HEART_VOICE: VoiceId = VoiceId(101);
const SURF_VOICE: VoiceId = VoiceId(102);

/// Frames a gain takes to follow the picture.
const FOLLOW: u32 = RATE / 40;
/// From this brightness on a lamp counts as on.
const ON: f32 = 0.4;
/// Heartbeats a minute, calm and at full dread.
const HEART_RATE: [f32; 2] = [60.0, 110.0];

fn clip(seconds: f32, at: impl FnMut(f32) -> f32) -> Vec<f32> {
    let samples = (seconds * RATE as f32) as usize;
    (0..samples)
        .map(|i| i as f32 / RATE as f32)
        .map(at)
        .collect()
}

/// The sounds, in the order of their ids.
pub fn clips() -> [Vec<f32>; 28] {
    let base = [
        wind(),
        hum(),
        crackle(),
        heart(),
        breakers(),
        vocal(Cue::Laugh),
        vocal(Cue::Groan),
        vocal(Cue::Gasp),
        breath(include_bytes!("../../assets/breath/breath.pcm")),
        breath(include_bytes!("../../assets/breath/pant.pcm")),
        breath(include_bytes!("../../assets/breath/sigh.pcm")),
        breath(include_bytes!("../../assets/breath/puff.pcm")),
    ];
    // Prepare at load time. Padding places each take on the exhale, even
    // when the device consumes commands in a different audio block size.
    let takes = [
        breath(include_bytes!("../../assets/breath/voice0.pcm")),
        breath(include_bytes!("../../assets/breath/voice1.pcm")),
        breath(include_bytes!("../../assets/breath/voice2.pcm")),
    ];
    let long = [
        breath(include_bytes!("../../assets/breath/long0.pcm")),
        breath(include_bytes!("../../assets/breath/long1.pcm")),
        breath(include_bytes!("../../assets/breath/long2.pcm")),
    ];
    // Reuse complete inhale and exhale segments, preserving their fades.
    let at = |t: f32| (t * RATE as f32).round() as usize;
    let (up, down) = Cue::Held.breath_times();
    let mut held = vec![0.; at(Cue::Held.duration())];
    let intake = breath(include_bytes!("../../assets/breath/breath-soft.pcm"));
    held[..at(up)].copy_from_slice(&intake[..at(up)]);
    held[at(up + Cue::Held.pause())..].copy_from_slice(&base[10][base[10].len() - at(down)..]);
    let mut base = base.into_iter();
    core::array::from_fn(|i| {
        if let Some(samples) = base.next() {
            return samples;
        }
        if i == HELD_AIR {
            return core::mem::take(&mut held);
        }
        let (cue, take) = if i > HELD_AIR {
            (Cue::Held, &long[i - HELD_AIR - 1])
        } else {
            (BREATHS[(i - 12) / 3], &takes[(i - 12) % 3])
        };
        padded(cue, take)
    })
}

fn padded(cue: Cue, take: &[f32]) -> Vec<f32> {
    let at = |t: f32| (t * RATE as f32).round() as usize;
    let mut layer = vec![0.; at(cue.duration())];
    let start = at(cue.breath_times().0 + cue.pause());
    layer[start..start + take.len()].copy_from_slice(take);
    layer
}

use knorke_integration::performance::{Cue, Performance};

const HELD_AIR: usize = 24;
const BREATHS: [Cue; 4] = [Cue::Breath, Cue::Pant, Cue::Sigh, Cue::Puff];

// CC0 recordings and source time ranges are documented in assets/breath.
fn breath(pcm: &[u8]) -> Vec<f32> {
    let (samples, extra) = pcm.as_chunks::<2>();
    assert!(extra.is_empty(), "incomplete PCM sample");
    samples
        .iter()
        .map(|&pair| f32::from(i16::from_le_bytes(pair)) / 32768.)
        .collect()
}

/// A breathy glottal source through three vowel resonances. The amplitude
/// curve is shared with the actor's mouth and shoulders.
fn vocal(cue: Cue) -> Vec<f32> {
    let mut phase = 0.;
    let mut state = [[0.; 2]; 3];
    let mut previous = 0.;
    let mut samples = clip(cue.duration(), |t| {
        let env = cue.envelope(t);
        let x = t / cue.duration();
        let noise = hash01(781, (t * RATE as f32) as i64, 0) * 2. - 1.;
        let (pitch, air, formants) = match cue {
            Cue::Laugh => {
                let local = if t < 0.205 {
                    t
                } else if t < 0.46 {
                    t - 0.205
                } else {
                    t - 0.46
                };
                let air = 0.25 + 0.69 * (1. - local / 0.115).clamp(0., 1.);
                (
                    247. + 40. * env - 68. * x + 7. * (t * 22.).sin(),
                    air,
                    [840., 1480., 2770.],
                )
            }
            Cue::Groan => (176. + 43. * env - 66. * x, 0.19, [480., 1090., 2510.]),
            Cue::Gasp => (288. - 60. * x, 0.88, [820., 1630., 2930.]),
            _ => unreachable!("breaths use recorded PCM"),
        };
        phase += (pitch + 2.6 * (t * 34.).sin() + noise * 4.) / RATE as f32;
        phase -= phase.floor();
        let glottis = (TAU * phase.clamp(0., 0.68) / 0.68).sin();
        let rasp = if cue == Cue::Laugh {
            0.11 * ((TAU * phase * 3.).sin() + 0.44 * (TAU * phase * 5.).sin())
        } else {
            0.
        };
        let input = ((glottis - previous) * 12. + rasp) * (1. - air) + noise * air;
        previous = glottis;
        let mut out = 0.;
        for (i, pair) in state.iter_mut().enumerate() {
            let radius = [0.993, 0.989, 0.982][i];
            let angle = TAU * formants[i] * (0.94 + 0.06 * env) / RATE as f32;
            let filtered = input + 2. * radius * angle.cos() * pair[0] - radius * radius * pair[1];
            *pair = [filtered, pair[0]];
            out += filtered * [1., 0.75, 0.45][i];
        }
        env * out
    });
    let peak = samples.iter().fold(0.001f32, |a, s| a.max(s.abs()));
    for s in &mut samples {
        *s *= 0.78 / peak;
    }
    samples
}

/// Start the actor's sound on its own voice. Each cue replaces any earlier one.
pub fn vocalize(cue: Cue) -> Command {
    play_cue(cue, (1., 1.))
}

/// Play the new cue with the same timing used for the actor's current breath.
pub fn vocalize_at(cue: Cue, actor: &knorke_integration::performance::Performance) -> Command {
    play_cue(cue, actor.delivery())
}

/// Synchronized air and voiced exhale. Assign a different pair of mixer
/// voices to each concurrent actor. A new reaction cancels both old tracks.
pub fn layers(cue: Cue, actor: &Performance, voices: [VoiceId; 2]) -> [Command; 2] {
    let (pitch, level) = actor.delivery();
    let (air, tone, take) = actor.layers();
    let mut main = vocalize_at(cue, actor);
    let breath = if cue == Cue::Held {
        Some(HELD_AIR + 1)
    } else {
        BREATHS.iter().position(|&b| b == cue).map(|i| 12 + i * 3)
    };
    if let Command::Play { voice, play } = &mut main {
        *voice = voices[0];
        if breath.is_some() {
            play.gain *= air;
        }
    }
    let accent = match breath {
        Some(i) if tone > 0. => Command::Play {
            voice: voices[1],
            play: Play {
                sound: SoundId((i + take) as u32),
                gain: 0.24 * tone * level,
                pitch,
                priority: 180,
                ..Play::default()
            },
        },
        _ => Command::Stop {
            voice: voices[1],
            fade: RATE / 100,
        },
    };
    [main, accent]
}

/// The steered figure's two reserved mixer voices.
pub fn actor_layers(cue: Cue, actor: &Performance) -> [Command; 2] {
    layers(cue, actor, [VoiceId(103), VoiceId(104)])
}

fn play_cue(cue: Cue, (pitch, level): (f32, f32)) -> Command {
    let (id, gain) = match cue {
        Cue::Laugh => (5, 0.6),
        Cue::Groan => (6, 0.58),
        Cue::Gasp => (7, 0.46),
        Cue::Breath => (8, 0.205),
        Cue::Pant => (9, 0.19),
        Cue::Sigh => (10, 0.215),
        Cue::Puff => (11, 0.145),
        Cue::Held => (HELD_AIR as u32, 0.17),
    };
    Command::Play {
        voice: VoiceId(103),
        play: Play {
            sound: SoundId(id),
            gain: gain * level,
            pitch,
            priority: 180,
            ..Play::default()
        },
    }
}

/// Noise through a narrow filter whose pitch goes up and down as gusts do. Everything repeats
/// after the length of the clip, and the first time around only fills the filter: no seam.
fn wind() -> Vec<f32> {
    const SECONDS: usize = 12;
    let around = SECONDS * RATE as usize;
    let (mut low, mut band) = (0.0, 0.0);
    let mut out = Vec::with_capacity(around);
    for i in 0..2 * around {
        let i = i % around;
        let turn = TAU * i as f32 / around as f32;
        let gust = 0.5 + 0.3 * (2.0 * turn).sin() + 0.2 * (5.0 * turn + 1.0).sin();
        let noise = 2.0 * hash01(1, i as i64, 0) - 1.0;
        // a state variable filter
        let f = 2.0 * (TAU / 2.0 * (180.0 + 420.0 * gust) / RATE as f32).sin();
        low += f * band;
        band += f * (noise - low - 0.12 * band);
        out.push((0.14 * low + 0.35 * band) * (0.25 + 0.75 * gust));
    }
    out.split_off(around)
}

/// Three breakers on a beach: each rumbles as it falls over, then hisses up the sand and drains away,
/// over the steady roar of all the others. Without a seam as [`wind`].
fn breakers() -> Vec<f32> {
    const EACH: f32 = 6.5;
    let around = (3.0 * EACH * RATE as f32) as usize;
    // per breaker how loud and how many seconds late
    let how = [(1.0, 0.0), (0.7, 0.5), (0.88, -0.35)];
    let (mut deep, mut mid, mut high) = ([0.0_f32; 2], [0.0_f32; 2], 0.0);
    let mut out = Vec::with_capacity(2 * around);
    for i in 0..2 * around {
        let i = i % around;
        let t = i as f32 / RATE as f32;
        let noise = 2.0 * hash01(4, i as i64, 0) - 1.0;
        // low passes at about 160, 900 and 5000 Hz
        deep[0] += 0.021 * (noise - deep[0]);
        deep[1] += 0.021 * (deep[0] - deep[1]);
        mid[0] += 0.111 * (noise - mid[0]);
        mid[1] += 0.111 * (mid[0] - mid[1]);
        high += 0.48 * (noise - high);
        let (mut fall, mut hiss) = (0.0, 0.0);
        for (k, (much, late)) in how.iter().enumerate() {
            // the one before the start is the last one of the clip
            let since = (t - EACH * k as f32 - late - 1.0).rem_euclid(3.0 * EACH);
            let swell = |rise: f32, fall: f32, from: f32| {
                let s = since - from;
                if s < 0.0 {
                    0.0
                } else {
                    (1.0 - (-s / rise).exp()) * (-s / fall).exp()
                }
            };
            fall += much * swell(0.35, 1.3, 0.0);
            hiss += much * swell(0.9, 1.7, 0.8);
        }
        out.push(
            (0.5 + 2.6 * fall) * deep[1]
                + (0.22 + 1.5 * fall + 0.35 * hiss) * mid[1]
                + (0.010 + 0.10 * hiss) * (high - mid[0]),
        );
    }
    out.split_off(around)
}

/// The mains in a bad lamp: 100 Hz and what is above it. Whole waves only, so it has no seam.
fn hum() -> Vec<f32> {
    let above = [0.30, 0.22, 0.16, 0.10, 0.0, 0.07, 0.05, 0.0, 0.04, 0.03];
    clip(1.0, |t| {
        let waves = above.iter().zip(1u8..);
        let tone: f32 = waves
            .map(|(a, n)| a * (TAU * 100.0 * f32::from(n) * t).sin())
            .sum();
        tone * (0.9 + 0.1 * (TAU * 3.0 * t).sin())
    })
}

/// Sparks: short bursts of noise, fewer and weaker towards the end.
fn crackle() -> Vec<f32> {
    let (mut spark, mut before) = (0.0, 0.0);
    let mut i = 0;
    clip(0.25, |t| {
        i += 1;
        if hash01(2, i, 0) < 0.004 {
            spark = 1.0 - t / 0.25;
        }
        spark *= 0.985;
        let noise = 2.0 * hash01(3, i, 0) - 1.0;
        let sharp = 0.5 * (noise - before);
        before = noise;
        sharp * spark
    })
}

/// Two thuds. Each falls in pitch and starts with a knock that small speakers can play too.
fn heart() -> Vec<f32> {
    let thud = |t: f32| {
        if t < 0.0 {
            return 0.0;
        }
        let wave = TAU * (48.0 * t + 1.4 * (1.0 - (-t * 30.0).exp()));
        let rise = (t * 200.0).min(1.0);
        rise * (-t * 16.0).exp() * (wave.sin() + 0.35 * (2.0 * wave).sin())
    };
    // faded, for the thuds never end quite
    clip(0.5, |t| {
        (0.6 * thud(t) + 0.4 * thud(t - 0.2)) * ((0.5 - t) * 20.0).min(1.0)
    })
}

/// Where a place in the yard is for the mixer: seen from above, x east and y south.
fn flat(v: Vec3) -> Vec2 {
    Vec2::new(v.x, v.z)
}

/// Track both reserved actor voices while a breath or a reflex is playing.
/// The yard mixer projects world coordinates into the horizontal plane.
pub fn track_actor(at: Vec3, mut send: impl FnMut(Command)) {
    for voice in [VoiceId(103), VoiceId(104)] {
        send(Command::Place {
            voice,
            at: At::new(flat(at)),
        });
    }
}

/// The surf, `off` metres from the waterline; once a frame, `first` in the first one.
pub fn surf(off: f32, first: bool, mut send: impl FnMut(Command)) {
    if first {
        send(Command::Play {
            voice: SURF_VOICE,
            play: Play {
                sound: SURF,
                gain: 0.0,
                looped: true,
                ..Play::default()
            },
        });
    }
    send(Command::Gain {
        voice: SURF_VOICE,
        // a long line of sound: with the distance, not with its square
        gain: 0.9 / (1.0 + off.max(0.0) / 25.0),
        fade: FOLLOW,
    });
}

/// What plays now.
#[derive(Default)]
pub struct Sound {
    /// Whether the loops play.
    on: bool,
    /// How brightly each lamp burned.
    burned: [f32; LAMPS.len()],
    /// Part of the time to the next heartbeat that is over.
    pulse: f32,
    time: f64,
}

impl Sound {
    /// Follows the picture: once a frame, with its [`View::dread`](super::View::dread), its
    /// camera and its time in seconds.
    pub fn hear(&mut self, dread: f32, camera: &Camera, time: f64, mut send: impl FnMut(Command)) {
        let seconds = ((time - self.time) as f32).clamp(0.0, 0.1);
        self.time = time;
        let dread = dread.clamp(0.0, 1.0);
        let hums = || (0..).map(VoiceId).take(LAMPS.len());
        // Camera motion also affects the actor in an otherwise quiet yard.
        let (sin, cos) = camera.yaw.sin_cos();
        send(Command::Listener(Listener {
            at: At::new(flat(camera.position)),
            forward: Vec2::new(sin, -cos),
            right: Vec2::new(cos, sin),
            room: if dread > 0. { Room::STONE } else { Room::NONE },
        }));
        if dread <= 0.0 {
            if self.on {
                for voice in hums().chain([WIND_VOICE]) {
                    send(Command::Stop {
                        voice,
                        fade: FOLLOW,
                    });
                }
                *self = Self {
                    time,
                    ..Self::default()
                };
            }
            return;
        }
        let place = |i: usize| -> At<World2, Vec2> { At::new(flat(LAMPS[i].0)) };
        if !self.on {
            self.on = true;
            let silent = Play {
                gain: 0.0,
                looped: true,
                priority: 200,
                ..Play::default()
            };
            send(Command::Play {
                voice: WIND_VOICE,
                play: Play {
                    sound: WIND,
                    ..silent
                },
            });
            for (i, voice) in hums().enumerate() {
                send(Command::Play {
                    voice,
                    play: Play {
                        sound: HUM,
                        // no two alike
                        pitch: [1.0, 0.98, 0.5, 0.505, 1.03][i],
                        at: Some(place(i)),
                        ..silent
                    },
                });
            }
        }
        let gain = |voice, gain| Command::Gain {
            voice,
            gain,
            fade: FOLLOW,
        };
        send(gain(WIND_VOICE, 0.8 * dread));
        for (i, voice) in hums().enumerate() {
            let burns = Lamps::burns(i, time);
            send(gain(voice, 0.5 * dread * burns));
            if self.burned[i] < ON && burns >= ON && LAMPS[i].4.fails() {
                send(Command::Play {
                    voice: VoiceId(voice.0 + LAMPS.len() as u32),
                    play: Play {
                        sound: CRACKLE,
                        gain: 0.9 * dread,
                        at: Some(place(i)),
                        priority: 100,
                        ..Play::default()
                    },
                });
            }
            self.burned[i] = burns;
        }
        let [calm, worst] = HEART_RATE;
        self.pulse += seconds * (calm + (worst - calm) * dread) / 60.0;
        if self.pulse >= 1.0 {
            self.pulse -= 1.0;
            send(Command::Play {
                voice: HEART_VOICE,
                play: Play {
                    sound: HEART,
                    gain: 0.5 * dread,
                    priority: 150,
                    ..Play::default()
                },
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_audio::{Mixer, Pcm};

    /// Plays `seconds` of dread at a place, 60 pictures a second; what is heard, left and right.
    fn listen(
        sound: &mut Sound,
        mixer: &mut Mixer,
        dread: f32,
        camera: Camera,
        seconds: u32,
    ) -> Vec<f32> {
        let clips = clips();
        let pcm = clips.each_ref().map(|samples| Pcm {
            samples,
            rate: RATE,
            stereo: false,
        });
        let frame = RATE as usize / 60 * 2;
        let mut out = vec![0.0; frame * 60 * seconds as usize];
        for part in out.chunks_exact_mut(frame) {
            let time = sound.time + 1.0 / 60.0;
            sound.hear(dread, &camera, time, |c| mixer.apply(c));
            mixer.render(&pcm[..], part);
        }
        out
    }

    fn loud(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn only_dread_is_heard_and_it_goes_again() {
        let (mut sound, mut mixer) = (Sound::default(), Mixer::new(CONFIG));
        let middle = Camera::default();
        let quiet = listen(&mut sound, &mut mixer, 0.0, middle, 1);
        assert!(quiet.iter().all(|&s| s == 0.0) && mixer.stats().voices == 0);
        let dread = listen(&mut sound, &mut mixer, 1.0, middle, 4);
        assert!(loud(&dread) > 0.01, "{}", loud(&dread));
        assert!(dread.iter().all(|s| s.abs() < 0.95), "too loud");
        listen(&mut sound, &mut mixer, 0.0, middle, 2);
        assert_eq!(mixer.stats().voices, 0);
        let after = listen(&mut sound, &mut mixer, 0.0, middle, 1);
        assert!(loud(&after) < 1e-4);
    }

    #[test]
    fn a_lamp_is_heard_from_where_it_is() {
        // west of the red one in the east; heart and wind are the same in both ears
        let position = LAMPS[2].0 + Vec3::new(-3.0, 0.0, 0.0);
        let right_over_left = |yaw| {
            let (mut sound, mut mixer) = (Sound::default(), Mixer::new(CONFIG));
            let camera = Camera {
                position,
                yaw,
                ..Camera::default()
            };
            let out = listen(&mut sound, &mut mixer, 1.0, camera, 4);
            let ear = |e| loud(&out.iter().skip(e).step_by(2).copied().collect::<Vec<_>>());
            ear(1) / ear(0)
        };
        let (north, south) = (right_over_left(0.0), right_over_left(TAU / 2.0));
        assert!(north > 1.05 && south < 0.95, "{north} {south}");
    }

    #[test]
    fn the_heart_beats_faster_the_worse_it_gets() {
        let beats = |dread| {
            let (mut sound, mut n) = (Sound::default(), 0);
            for k in 0..60 * 60 {
                let time = f64::from(k) / 60.0;
                sound.hear(dread, &Camera::default(), time, |c| {
                    n +=
                        u32::from(matches!(c, Command::Play { voice, .. } if voice == HEART_VOICE));
                });
            }
            n
        };
        assert!((83..=86).contains(&beats(0.5)), "{}", beats(0.5));
        assert!((108..=111).contains(&beats(1.0)), "{}", beats(1.0));
    }

    #[test]
    fn the_surf_swells_and_is_softer_from_afar() {
        let heard = |off| {
            let clips = clips();
            let pcm = clips.each_ref().map(|samples| Pcm {
                samples,
                rate: RATE,
                stereo: false,
            });
            let mut mixer = Mixer::new(CONFIG);
            // half a second each
            let mut out = vec![0.0; RATE as usize];
            let mut first = true;
            let parts: Vec<f32> = (0..26)
                .map(|_| {
                    surf(off, first, |c| mixer.apply(c));
                    first = false;
                    mixer.render(&pcm[..], &mut out);
                    loud(&out)
                })
                .collect();
            parts[1..].to_vec()
        };
        let (near, far) = (heard(0.0), heard(50.0));
        let most = |p: &[f32]| p.iter().copied().fold(0.0, f32::max);
        let least = |p: &[f32]| p.iter().copied().fold(1.0, f32::min);
        assert!(most(&near) > 1.8 * least(&near), "{near:?}");
        assert!(most(&far) < 0.5 * most(&near) && most(&far) > 0.0);
    }

    #[test]
    fn loops_have_no_seam_and_no_clip_is_too_loud() {
        for (i, clip) in clips().iter().enumerate() {
            let peak = clip.iter().fold(0.0, |a, s| f32::max(a, s.abs()));
            assert!((0.2..=1.0).contains(&peak), "{i}: {peak}");
            let most = clip
                .windows(2)
                .fold(0.0, |a, w| f32::max(a, (w[1] - w[0]).abs()));
            let seam = (clip[0] - clip[clip.len() - 1]).abs();
            assert!(seam <= most, "{i}: {seam} of {most}");
        }
    }
}
