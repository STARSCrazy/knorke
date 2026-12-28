//! A face that lives: [`Face`] gives the weights of the shapes in [`FACE`] for a mood, blinks,
//! twitches a little and moves the lips to a text. [`crate::Morph`] bends the skin with them.
//!
//! The shapes have the names of Apple's ARKit and of the Oculus visemes, which most tools for
//! faces write. For the picture only: the steps follow the time between two frames.
//!
//! The moods (some made stronger here; pain and death are new), the times of the blinks and the twitches are taken from TalkingHead
//! (github.com/met4citizen/TalkingHead, `modules/talkinghead.mjs`, main of 2026-12-22):
//!
//! MIT License, Copyright (c) 2023-2024 Mika Suominen
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this
//! software and associated documentation files (the "Software"), to deal in the Software
//! without restriction, including without limitation the rights to use, copy, modify, merge,
//! publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
//! to whom the Software is furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all copies or
//! substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
//! INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
//! PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
//! FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//! OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//! DEALINGS IN THE SOFTWARE.

use knorke_math::det;
use knorke_types::{Seed, unit_f32};

/// The shapes of a face, in the order of [`Face::weights`].
#[rustfmt::skip]
pub const FACE: [&str; SHAPES] = [
    "viseme_sil", "viseme_PP", "viseme_FF", "viseme_TH", "viseme_DD", "viseme_kk", "viseme_CH",
    "viseme_SS", "viseme_nn", "viseme_RR", "viseme_aa", "viseme_E", "viseme_I", "viseme_O",
    "viseme_U",
    "eyeBlinkLeft", "eyeBlinkRight", "eyeLookDownLeft", "eyeLookDownRight",
    "eyeLookUpLeft", "eyeLookUpRight", "eyeLookInLeft", "eyeLookInRight",
    "eyeLookOutLeft", "eyeLookOutRight",
    "eyeSquintLeft", "eyeSquintRight", "eyeWideLeft", "eyeWideRight",
    "browDownLeft", "browDownRight", "browInnerUp", "browOuterUpLeft", "browOuterUpRight",
    "cheekPuff", "cheekSquintLeft", "cheekSquintRight", "noseSneerLeft", "noseSneerRight",
    "jawForward", "jawLeft", "jawRight", "jawOpen",
    "mouthClose", "mouthFunnel", "mouthPucker", "mouthLeft", "mouthRight",
    "mouthSmileLeft", "mouthSmileRight", "mouthFrownLeft", "mouthFrownRight",
    "mouthDimpleLeft", "mouthDimpleRight", "mouthStretchLeft", "mouthStretchRight",
    "mouthRollLower", "mouthRollUpper", "mouthShrugLower", "mouthShrugUpper",
    "mouthPressLeft", "mouthPressRight", "mouthLowerDownLeft", "mouthLowerDownRight",
    "mouthUpperUpLeft", "mouthUpperUpRight", "tongueOut",
];

const SHAPES: usize = 67;
const BLINK: usize = 15;
/// Lids that follow the eyes: down, up, in, out; left, then right.
const LIDS: usize = 17;
/// From here on the shapes of jaw and mouth.
const MOUTH: usize = 39;

/// What a face shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mood {
    /// Calm.
    #[default]
    Neutral,
    /// Smiles.
    Happy,
    /// Frowns with the chin forward.
    Angry,
    /// The corners of the mouth down.
    Sad,
    /// Wide eyes, raised brows.
    Fear,
    /// Wrinkles the nose.
    Disgust,
    /// A quick grimace: eyes and teeth pressed together.
    Pain,
    /// Eyes shut, breathing on.
    Asleep,
    /// Limp, lids half shut; nothing moves by itself.
    Dead,
}

impl Mood {
    #[rustfmt::skip]
    fn shapes(self) -> &'static [(&'static str, f32)] {
        match self {
            Self::Neutral => &[],
            Self::Happy => &[
                ("mouthSmileLeft", 0.3), ("mouthSmileRight", 0.3),
                ("cheekSquintLeft", 0.5), ("cheekSquintRight", 0.5), ("browInnerUp", 0.15),
            ],
            Self::Angry => &[
                ("browDownLeft", 0.9), ("browDownRight", 0.9), ("jawForward", 0.3),
                ("noseSneerLeft", 0.3), ("noseSneerRight", 0.3),
                ("mouthFrownLeft", 0.7), ("mouthFrownRight", 0.7), ("mouthRollLower", 0.2),
                ("mouthShrugLower", 0.3),
            ],
            Self::Sad => &[
                ("browDownRight", 0.1), ("browInnerUp", 0.6), ("browOuterUpRight", 0.2),
                ("eyeSquintLeft", 0.7), ("eyeSquintRight", 0.7), ("mouthFrownLeft", 0.8),
                ("mouthFrownRight", 0.8), ("mouthLeft", 0.2), ("mouthPucker", 0.5),
                ("mouthRollLower", 0.2), ("mouthRollUpper", 0.2), ("mouthShrugLower", 0.2),
                ("mouthShrugUpper", 0.2), ("mouthStretchLeft", 0.4),
            ],
            Self::Fear => &[
                ("browInnerUp", 1.0), ("browOuterUpLeft", 0.4), ("browOuterUpRight", 0.4),
                ("eyeWideLeft", 1.0), ("eyeWideRight", 1.0), ("jawOpen", 0.12),
                ("mouthStretchLeft", 0.4), ("mouthStretchRight", 0.4), ("mouthFunnel", 0.2), ("mouthShrugLower", 0.5), ("mouthShrugUpper", 0.5),
            ],
            Self::Disgust => &[
                ("browDownLeft", 0.7), ("browDownRight", 0.1), ("browInnerUp", 0.3),
                ("eyeSquintLeft", 1.0), ("eyeSquintRight", 1.0), ("eyeWideLeft", 0.5),
                ("eyeWideRight", 0.5), ("mouthLeft", 0.4), ("mouthPressLeft", 0.3),
                ("mouthRollLower", 0.3), ("mouthShrugLower", 0.3), ("mouthShrugUpper", 0.8),
                ("mouthUpperUpLeft", 0.3), ("noseSneerLeft", 1.0), ("noseSneerRight", 0.7),
            ],
            Self::Pain => &[
                ("browDownLeft", 0.9), ("browDownRight", 0.9), ("browInnerUp", 0.5),
                ("eyeSquintLeft", 1.0), ("eyeSquintRight", 1.0), ("eyeBlinkLeft", 0.6),
                ("eyeBlinkRight", 0.6), ("cheekSquintLeft", 0.7), ("cheekSquintRight", 0.7),
                ("noseSneerLeft", 0.6), ("noseSneerRight", 0.6), ("mouthStretchLeft", 0.7),
                ("mouthStretchRight", 0.7), ("jawOpen", 0.15), ("mouthLowerDownLeft", 0.4),
                ("mouthLowerDownRight", 0.4), ("mouthUpperUpLeft", 0.3), ("mouthUpperUpRight", 0.3),
            ],
            Self::Asleep => &[("eyeBlinkLeft", 1.0), ("eyeBlinkRight", 1.0)],
            Self::Dead => &[
                ("eyeBlinkLeft", 0.45), ("eyeBlinkRight", 0.4), ("jawOpen", 0.2),
            ],
        }
    }
}

/// Shapes that twitch together, and how far each goes at most.
#[rustfmt::skip]
const TWITCHES: [&[(&str, f32)]; 2] = [
    &[
        ("mouthRollLower", 0.3), ("mouthRollUpper", 0.3), ("mouthStretchLeft", 0.3),
        ("mouthStretchRight", 0.3), ("mouthPucker", 0.3),
    ],
    &[
        ("eyeSquintLeft", 0.3), ("eyeSquintRight", 0.3), ("browInnerUp", 0.3),
        ("browOuterUpLeft", 0.3), ("browOuterUpRight", 0.3),
    ],
];

/// German spelling to mouth shapes, longer spellings before shorter ones; the numbers are
/// places in [`FACE`].
#[rustfmt::skip]
const SOUNDS: [(&str, &[u8]); 47] = [
    ("sch", &[6]), ("chs", &[5, 7]), ("ch", &[5]), ("ck", &[5]), ("sp", &[6, 1]), ("st", &[7, 4]),
    ("pf", &[1, 2]), ("ph", &[2]), ("qu", &[5, 2]), ("tz", &[4, 7]), ("th", &[4]), ("ng", &[8, 5]),
    ("ei", &[10, 12]), ("ai", &[10, 12]), ("au", &[10, 14]), ("eu", &[13, 12]), ("äu", &[13, 12]),
    ("ie", &[12]),
    ("a", &[10]), ("ä", &[11]), ("b", &[1]), ("c", &[5]), ("d", &[4]), ("e", &[11]), ("f", &[2]),
    ("g", &[5]), ("h", &[]), ("i", &[12]), ("j", &[12]), ("k", &[5]), ("l", &[8]), ("m", &[1]),
    ("n", &[8]), ("o", &[13]), ("ö", &[13]), ("p", &[1]), ("r", &[9]), ("s", &[7]), ("ß", &[7]),
    ("t", &[4]), ("u", &[14]), ("ü", &[14]), ("v", &[2]), ("w", &[2]), ("x", &[5, 7]),
    ("y", &[14]), ("z", &[4, 7]),
];

/// Seconds a consonant and a vowel take, and the pauses for a space and for a full stop.
const CONSONANT: f32 = 0.07;
const VOWEL: f32 = 0.12;
const SPACE: f32 = 0.04;
const STOP: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default)]
struct Twitch {
    now: [f32; 5],
    to: [f32; 5],
    /// Seconds to the next change.
    next: f32,
    resting: bool,
}

/// The face of one figure. The state between two frames.
#[derive(Clone, Debug)]
pub struct Face {
    seed: Seed,
    draws: u64,
    mood: Mood,
    /// The mood as shown, on its way to `goal`.
    shown: [f32; SHAPES],
    goal: [f32; SHAPES],
    /// Seconds to the next blink; below 0 it runs, and `twice` says another follows.
    blink: f32,
    open: f32,
    twice: bool,
    twitches: [Twitch; 2],
    /// Mouth shape and the second it ends at.
    speech: Vec<(u8, f32)>,
    said: f32,
    talk: [f32; BLINK],
    eyes: [f32; 2],
    weights: [f32; SHAPES],
}

impl Face {
    /// A calm face; figures with different seeds do not blink alike.
    pub fn new(seed: Seed) -> Self {
        Self {
            seed,
            draws: 0,
            mood: Mood::Neutral,
            shown: [0.0; SHAPES],
            goal: [0.0; SHAPES],
            blink: 1.0,
            open: 0.15,
            twice: false,
            twitches: [Twitch::default(); 2],
            speech: Vec::new(),
            said: 0.0,
            talk: [0.0; BLINK],
            eyes: [0.0; 2],
            weights: [0.0; SHAPES],
        }
    }

    fn between(&mut self, low: f32, high: f32) -> f32 {
        self.draws += 1;
        low + (high - low) * unit_f32(self.seed.derive(self.draws).0)
    }

    /// Fades into `mood`; nothing happens if it already shows it.
    pub fn feel(&mut self, mood: Mood) {
        if mood == self.mood {
            return;
        }
        self.mood = mood;
        self.goal = [0.0; SHAPES];
        for &(name, weight) in mood.shapes() {
            self.goal[place(name)] = weight;
        }
    }

    /// Moves the lips to a German `text`, in place of what it was saying. Returns the seconds
    /// it takes.
    pub fn say(&mut self, text: &str) -> f32 {
        self.hush();
        let text = text.to_lowercase();
        let mut rest = text.as_str();
        let mut end = 0.0;
        while let Some(letter) = rest.chars().next() {
            let sound = SOUNDS.iter().find(|(s, _)| rest.starts_with(s));
            if let Some((spelt, shapes)) = sound {
                for &shape in *shapes {
                    // Double letters are one longer sound.
                    let time = if shape >= 10 { VOWEL } else { CONSONANT };
                    end += time;
                    match self.speech.last_mut() {
                        Some(last) if last.0 == shape => last.1 = end,
                        _ => self.speech.push((shape, end)),
                    }
                }
                rest = &rest[spelt.len()..];
            } else {
                end += match letter {
                    '.' | ',' | '!' | '?' | ';' | ':' => STOP,
                    ' ' => SPACE,
                    _ => 0.0,
                };
                // Over a space the lips glide on, at a stop they close.
                if letter != ' ' && end > 0.0 {
                    self.speech.push((0, end));
                }
                rest = &rest[letter.len_utf8()..];
            }
        }
        end
    }

    /// Stops talking.
    pub fn hush(&mut self) {
        self.speech.clear();
        self.said = 0.0;
    }

    /// Whether the text of [`Face::say`] is still running.
    pub fn talking(&self) -> bool {
        self.speech.last().is_some_and(|s| self.said < s.1)
    }

    /// Moves on by `seconds`. `eyes` is how far the eyes are turned in the head, as
    /// [`crate::Gaze::step`] returns it: the lids go along.
    pub fn step(&mut self, seconds: f32, eyes: [f32; 2]) {
        let towards = |rate: f32| 1.0 - det::exp(-rate * seconds);
        let limp = matches!(self.mood, Mood::Asleep | Mood::Dead);
        let quick = towards(if self.mood == Mood::Pain { 25.0 } else { 6.0 });
        for (now, to) in self.shown.iter_mut().zip(&self.goal) {
            *now += (to - *now) * quick;
        }

        let talking = self.talking();
        let shape = self.speech.iter().find(|s| self.said < s.1).map(|s| s.0);
        self.said += seconds;
        let quick = towards(22.0);
        for (i, now) in self.talk.iter_mut().enumerate() {
            let to = if shape == Some(i as u8) { 0.75 } else { 0.0 };
            *now += (to - *now) * quick;
        }

        self.weights = self.shown;
        self.weights[..BLINK].copy_from_slice(&self.talk);
        if talking {
            // Speech needs the mouth; the mood still colours it.
            for weight in &mut self.weights[MOUTH..] {
                *weight *= 0.5;
            }
        }
        if !limp {
            for k in 0..TWITCHES.len() {
                if k == 0 && talking {
                    continue;
                }
                self.twitch(k, seconds);
            }
        }
        let shut = if limp {
            0.0
        } else {
            self.blinking(seconds, eyes)
        };
        // Lids follow the eyes: down, up, in and out are at the end of the way at 1.
        let [yaw, pitch] = if limp { [0.0; 2] } else { eyes };
        let (left, down) = (yaw / 0.6, pitch / 0.4);
        let lids = [down, down, -down, -down, -left, left, left, -left];
        for (weight, lid) in self.weights[LIDS..].iter_mut().zip(lids) {
            *weight = lid.clamp(0.0, 1.0);
        }
        for side in 0..2 {
            let weight = &mut self.weights[BLINK + side];
            *weight = det::max(*weight, shut);
            // A lid that is shut is not lowered once more.
            let shut = *weight;
            for lid in [0, 2] {
                self.weights[LIDS + lid + side] *= 1.0 - shut;
            }
        }
        for weight in &mut self.weights {
            *weight = weight.clamp(0.0, 1.0);
        }
    }

    /// Apply once after stepping. Speech retains control over the jaw.
    pub fn express(&mut self, e: crate::Expression) {
        if e == crate::Expression::default() {
            return;
        }
        for side in 0..2 {
            let w = &mut self.weights[BLINK + side];
            let old = *w;
            // A blink only has the remaining opening to travel.
            let lids = e.lids.clamp(0., 1.);
            let offset = if side == 0 { 0.11 } else { -0.11 };
            let stagger = offset * lids * (1. - lids) * (e.brace + e.soften).clamp(0., 1.);
            *w = old + (1. - old) * (lids + stagger);
            if *w > old {
                let left = (1. - *w) / (1. - old);
                for lid in [0, 2] {
                    self.weights[LIDS + lid + side] *= left;
                }
            }
        }
        let talking = self.talking();
        let mut add = |name: &str, value: f32| {
            let w = &mut self.weights[place(name)];
            *w = (*w + value).clamp(0., 1.);
        };
        let mouth = if talking { 0.25 } else { 1. };
        if !talking {
            add("jawOpen", e.jaw);
            add(
                "mouthFunnel",
                (0.18 * e.inhale + 0.15 * e.awe + 0.28 * e.chin) * (1. - e.upper_lip),
            );
            add("mouthPucker", 0.20 * e.brace * (1. - e.jaw) * e.inhale);
            for name in ["mouthLowerDownLeft", "mouthLowerDownRight"] {
                add(name, 0.11 * e.awe);
            }
            for name in ["mouthDimpleLeft", "mouthDimpleRight"] {
                add(name, 0.25 * e.smile * e.soften);
            }
        }
        add(
            "browInnerUp",
            0.48 * e.strain + 0.25 * e.surprise + 0.32 * e.brace + 0.38 * e.awe,
        );
        for name in ["mouthSmileLeft", "mouthSmileRight"] {
            add(name, 0.68 * e.smile * mouth);
        }
        for name in ["cheekSquintLeft", "cheekSquintRight"] {
            add(name, 0.45 * e.smile + 0.12 * e.awe);
        }
        for name in ["eyeSquintLeft", "eyeSquintRight"] {
            add(name, 0.35 * e.smile + 0.45 * e.strain + 0.32 * e.brace);
        }
        for name in ["eyeWideLeft", "eyeWideRight"] {
            add(name, 0.8 * e.surprise);
        }
        for name in ["browDownLeft", "browDownRight"] {
            add(name, 0.44 * e.strain + 0.44 * e.focus);
        }
        for name in ["mouthStretchLeft", "mouthStretchRight"] {
            add(name, (0.48 * e.strain + 0.28 * e.upper_lip) * mouth);
        }
        for name in ["noseSneerLeft", "noseSneerRight"] {
            add(name, 0.04 * e.nostrils + 0.08 * e.strain);
        }
        if !talking {
            add("mouthClose", 0.13 * e.swallow + e.seal * e.jaw);
            add("mouthFunnel", 0.33 * e.rounding);
            add("mouthPucker", 0.19 * e.rounding * (1. - e.jaw));
            for name in ["mouthUpperUpLeft", "mouthUpperUpRight"] {
                add(name, (0.17 * e.jaw + 0.68 * e.upper_lip) * (1. - e.seal));
            }
            for name in ["mouthPressLeft", "mouthPressRight"] {
                add(name, 0.095 * e.swallow);
            }
        }
        add("mouthFunnel", e.jaw * e.strain * 0.48 * mouth);
    }

    /// The weight of each shape in [`FACE`], 0 to 1.
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }

    fn twitch(&mut self, k: usize, seconds: f32) {
        self.twitches[k].next -= seconds;
        if self.twitches[k].next <= 0.0 {
            let resting = !self.twitches[k].resting;
            // Mostly small.
            let to = [0; 5].map(|_| {
                let r = self.between(0.0, 1.0);
                if resting { 0.0 } else { r * r }
            });
            let next = self.between(0.3, 5.0);
            let twitch = &mut self.twitches[k];
            (twitch.to, twitch.next, twitch.resting) = (to, next, resting);
        }
        let ease = 1.0 - det::exp(-5.0 * seconds);
        let twitch = &mut self.twitches[k];
        for ((now, to), (name, most)) in twitch.now.iter_mut().zip(twitch.to).zip(TWITCHES[k]) {
            *now += (to - *now) * ease;
            self.weights[place(name)] += *now * most;
        }
    }

    /// How far the lids are shut by blinking.
    fn blinking(&mut self, seconds: f32, eyes: [f32; 2]) -> f32 {
        // People blink when the eyes go far.
        let far = (eyes[0] - self.eyes[0]).abs() + (eyes[1] - self.eyes[1]).abs() > 0.25;
        self.eyes = eyes;
        if far && self.blink > 0.3 {
            self.blink = 0.0;
        }
        self.blink -= seconds;
        if self.blink > 0.0 {
            return 0.0;
        }
        const SHUT: f32 = 0.06;
        const OPEN: f32 = 0.12;
        let t = -self.blink;
        if t >= SHUT + self.open + OPEN {
            self.blink = if self.twice {
                self.twice = false;
                0.1
            } else {
                self.twice = self.between(0.0, 1.0) < 0.15;
                self.between(1.0, 7.0)
            };
            self.open = self.between(0.04, 0.12);
            return 0.0;
        }
        det::min(t / SHUT, (SHUT + self.open + OPEN - t) / OPEN).clamp(0.0, 1.0)
    }
}

fn place(name: &str) -> usize {
    FACE.iter()
        .position(|n| *n == name)
        .expect("a shape of FACE")
}
