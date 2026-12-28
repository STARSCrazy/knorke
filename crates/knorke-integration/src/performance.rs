//! Shared timing for face, postural reactions and nonverbal sounds.
use knorke_animation::Expression;
use knorke_math::det;
use knorke_touch::{
    Feel, Person, Reaction,
    state::{ClimaxPhase, CyclePhase},
};

/// One nonverbal sound, started once at the indicated tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// Three laughter pulses.
    Laugh,
    /// A pained exhalation.
    Groan,
    /// A quick intake of air.
    Gasp,
    /// Recovery breath.
    Breath,
    /// Short, fast breath.
    Pant,
    /// A lighter, shorter breath between stronger efforts.
    Puff,
    /// Long releasing breath.
    Sigh,
    /// Full intake, suspended breath, then a voiced exhale.
    Held,
}

impl Cue {
    /// Duration in seconds.
    pub fn duration(self) -> f32 {
        match self {
            Self::Laugh => 0.76,
            Self::Groan => 0.65,
            Self::Gasp => 0.34,
            Self::Breath => 1.15,
            Self::Pant => 0.78,
            Self::Puff => 0.65,
            Self::Sigh => 2.45,
            Self::Held => 2.58,
        }
    }
    /// Time with no airflow between the two parts of a breath.
    pub fn pause(self) -> f32 {
        if self == Self::Held { 0.54 } else { 0.04 }
    }
    /// Duration of the selected vocal recording, in seconds.
    pub fn tone_duration(self, take: usize) -> f32 {
        if self == Self::Held {
            [1.52, 0.94, 1.19][take]
        } else {
            0.36
        }
    }
    // Smoothed relative energy in tenths of each sustained take. Retain
    // the jaw posture underneath this smaller articulation signal.
    fn articulation(self, take: usize, x: f32, contour: Option<[f32; 12]>) -> f32 {
        if !(0.0..1.0).contains(&x) {
            return 0.;
        }
        let energy = if let Some(levels) = contour {
            levels
        } else if self != Self::Held {
            return det::sin(core::f32::consts::PI * x);
        } else {
            [
                [
                    0., 0.27, 1., 0.60, 0.20, 0.40, 0.47, 0.47, 0.67, 0.47, 0.07, 0.,
                ],
                [
                    0., 0.25, 1., 1., 0.42, 0.58, 0.58, 0.67, 0.83, 0.25, 0.08, 0.,
                ],
                [
                    0., 0.07, 0.40, 1., 1., 0.47, 0.33, 0.40, 0.33, 0.40, 0.13, 0.,
                ],
            ][take]
        };
        let pos = 10. * x + 0.5;
        let i = pos as usize;
        energy[i] + (energy[i + 1] - energy[i]) * (pos - i as f32)
    }

    /// Duration of the inhale and exhale, excluding the pause.
    pub fn breath_times(self) -> (f32, f32) {
        let up = match self {
            Self::Pant => 0.28,
            Self::Puff => 0.22,
            Self::Sigh => 0.79,
            _ => 0.42,
        };
        (up, self.duration() - up - self.pause())
    }
    // Airflow peaks mid-inhalation. The chest stays expanded during the pause.
    fn expansion(self, t: f32) -> f32 {
        let (up, down) = self.breath_times();
        let x = if t < up {
            t / up
        } else {
            1. - (t - up - self.pause()) / down
        }
        .clamp(0., 1.);
        x * x * (3. - 2. * x)
    }
    /// The same envelope for the jaw and voice.
    pub fn envelope(self, t: f32) -> f32 {
        let pulse = |start: f32, width: f32| {
            let x = ((t - start) / width).clamp(0., 1.);
            let s = det::sin(core::f32::consts::PI * x);
            s * s
        };
        match self {
            Self::Laugh => pulse(0., 0.19) + 0.87 * pulse(0.205, 0.22) + 0.68 * pulse(0.46, 0.29),
            Self::Groan => pulse(0., 0.65) * (1.3 - t),
            Self::Gasp => pulse(0., 0.34),
            Self::Breath | Self::Pant | Self::Puff | Self::Sigh | Self::Held => {
                let (up, down) = self.breath_times();
                0.65 * pulse(0., up) + pulse(up + self.pause(), down)
            }
        }
    }
}

/// Presentation only. These gains never feed back into the touch model.
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    /// Depth of chest movement.
    pub depth: f32,
    /// Amplitude of fine movement.
    pub shake: f32,
    /// How slowly the actor settles.
    pub ease: f32,
    /// Strength of a positive expression after release, zero disables it.
    pub relief: f32,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            depth: 1.,
            shake: 1.,
            ease: 1.,
            relief: 0.72,
        }
    }
}
impl Profile {
    /// Derive visual variation from the existing per-person settings.
    pub fn of(p: &Person) -> Self {
        Self {
            depth: (0.65 + p.sensitivity as f32 * 0.38).clamp(0.65, 1.3),
            shake: (p.sensitivity as f32 * (0.85 + p.stress as f32)).clamp(0.3, 1.45),
            ease: (p.settles as f32).clamp(0.5, 2.),
            relief: (p.openness * p.trust) as f32,
        }
    }
}

/// Relative levels and timing of the two synchronized voice tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceProfile {
    /// Breath recording gain.
    pub air: f32,
    /// Gain of the voiced part of an exhale, zero for breath alone.
    pub tone: f32,
    /// Relative playback rate for both layers and the breathing animation.
    pub rate: f32,
}

impl Default for VoiceProfile {
    fn default() -> Self {
        Self {
            air: 1.,
            tone: 1.,
            rate: 1.,
        }
    }
}

impl VoiceProfile {
    /// Use the same actor parameters as the body's response.
    pub fn of(person: &Person) -> Self {
        let p = Profile::of(person);
        Self {
            air: p.depth,
            tone: (0.56 + 0.62 * p.relief).clamp(0.5, 1.2),
            rate: (1. + 0.05 * (1. - p.ease)).clamp(0.96, 1.04),
        }
    }
}

/// Reproducible delivery choices. They never affect the touch simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// Alternating gaze and release.
    #[default]
    Balanced,
    /// Less voice, reduced motion and a slower release.
    Quiet,
    /// Clearer accents, a brief sideways glance and opposite hand lead.
    Expressive,
}

/// Keep one per actor and advance on the simulation clock.
#[derive(Clone, Debug, Default)]
pub struct Performance {
    last: Feel,
    /// Independent of the selected sound bank.
    pub style: Style,
    /// Per-actor style, independent of simulation thresholds.
    pub profile: Profile,
    /// Actor-specific voice controls, sampled at the start of each breath.
    pub timbre: VoiceProfile,
    /// Optional per-take amplitude contours, sampled at the next cue.
    /// Three short and three long takes, each with ten bins and zero edges.
    pub contours: Option<[[f32; 12]; 6]>,
    contour: Option<[f32; 12]>,
    air_gain: f32,
    breath_take: u8,
    tone_gain: f32,
    take: usize,
    pause: f32,
    echo: f32,
    // Short breaths left before the next sustained one.
    short_left: u8,
    last_held: Option<usize>,
    last_short: Option<usize>,
    previous_short: Option<usize>,
    parted: f32,
    jaw_target: f32,
    lid_target: f32,
    recovering: bool,
    short: bool,
    relief: f32,
    phase: f32,
    elapsed: f32,
    clock: f32,
    voice: Option<Cue>,
    delivery: Option<(f32, f32)>,
    next: f32,
    /// The expression for every frame until the next tick.
    pub expression: Expression,
}

impl Performance {
    /// Playback speed and relative gain sampled once when the sound starts.
    pub fn delivery(&self) -> (f32, f32) {
        self.delivery.unwrap_or((1., 1.))
    }

    /// Rotation of full breaths, independent of voice selection and pitch.
    pub fn breath_take(&self) -> u8 {
        self.breath_take
    }

    /// Relative air and voice levels and the current take (0..3).
    pub fn layers(&self) -> (f32, f32, usize) {
        (self.air_gain, self.tone_gain, self.take)
    }

    /// True only during the still, expanded portion of a suspended breath.
    pub fn holding(&self) -> bool {
        let up = Cue::Held.breath_times().0;
        self.voice == Some(Cue::Held) && (up..up + Cue::Held.pause()).contains(&self.elapsed)
    }

    /// Returns only new sound starts. Pain takes priority over an ongoing sound.
    pub fn step(&mut self, r: &Reaction, dt: f32) -> Option<Cue> {
        use Feel::*;
        let changed = r.feel != self.last;
        self.last = r.feel;
        self.clock += dt;
        self.elapsed += dt * self.delivery().0;
        self.next -= dt;
        self.pause -= dt;
        self.echo *= det::exp(-dt * 2.4);
        if self.voice.is_some_and(|c| self.elapsed >= c.duration()) {
            self.voice = None;
            self.delivery = None;
            self.tone_gain = 0.;
        }
        let event = &r.output.climax;
        let active = r.climax == ClimaxPhase::Orgasm;
        let recovering = r.climax == ClimaxPhase::Recovery;
        let released = recovering && !self.recovering;
        self.recovering = recovering;
        let near = r.output.cycle.phase == CyclePhase::Near;
        let calm = matches!(r.feel, Idle | Curious | Tingles | Content | Settling)
            && r.guard < 0.15
            && r.stress < 0.3
            && r.output.contacts.iter().all(|c| c.input.wanted);
        let rec = &r.output.recovery;
        let age = (rec.duration - rec.remaining) as f32;
        let (energy, side, pace) = match self.style {
            Style::Balanced => (1., 1., 1.),
            Style::Quiet => (0.66, 0.42, 0.82),
            Style::Expressive => (1.15, -1.32, 1.09),
        };
        let ease = (self.profile.ease / pace).clamp(0.5, 2.);
        let tail = if recovering {
            det::exp(-age / ((rec.duration as f32 * 0.26).clamp(4., 13.) * ease))
                * (rec.remaining as f32).clamp(0., 1.)
        } else {
            0.
        };
        // Read independent drives from the same simulation tick. Presentation
        // never writes a new contact or changes the underlying cycle.
        let autonomic = &r.output.autonomic;
        // A calm cycle can have no withdrawal tension at all. The cycle
        // maintains its own activation and its own slower release.
        let muscle = det::max(
            autonomic.muscle_tension as f32,
            if calm && (near || active) {
                event.tension as f32
            } else {
                0.
            },
        )
        .clamp(0., 1.);
        let drive = (autonomic.breath_drive as f32).clamp(-1., 1.);
        let air = (r.breath as f32 * (1. + 0.42 * drive)).clamp(0., 1.);
        // Leave time for the last breath to finish before the long exhale.
        let remaining = event.remaining as f32;
        let winding_down = active && remaining < 5.5;
        let since = (event.duration.unwrap_or_default() - event.remaining) as f32;
        // Let an existing breath finish, then bring the first accent forward.
        if r.output.orgasm_event && calm {
            self.short_left = 0;
            self.last_held = None;
            self.pause = 0.;
            self.next = 0.;
        }
        // Near starts above 0.7 proximity. Follow the remaining approach,
        // including a retreat, without predicting when the event will fire.
        let build = if calm && near && !active {
            ((event.proximity as f32 - 0.7) / 0.3).clamp(0., 1.)
        } else {
            0.
        };
        let ready = self.voice.is_none() && self.next <= 0.;
        let start = match r.feel {
            Hurt if changed => Some(Cue::Groan),
            Startled if changed => Some(Cue::Gasp),
            Ticklish if changed || self.next <= 0. => Some(Cue::Laugh),
            _ if calm && released => Some(Cue::Sigh),
            _ if calm && ready && winding_down => {
                (remaining > Cue::Breath.duration() + 0.12).then_some(Cue::Breath)
            }
            _ if calm && ready && active && self.short_left == 0 => Some(Cue::Held),
            _ if calm && ready && (near || active) => {
                self.short = !self.short && det::sin(self.clock * 2.83) < 0.54;
                Some(if self.short { Cue::Puff } else { Cue::Pant })
            }
            _ if calm && ready && (tail > 0.24 || air > 0.24) => Some(Cue::Breath),
            Uneasy | Overwhelmed | Settling if ready && air > 0.04 => Some(Cue::Breath),
            _ => None,
        };
        if let Some(c) = start {
            // One clock for the sound, the jaw and the rib cage. Vary short
            // breaths without moving the trigger or stretching the long sigh.
            if c == Cue::Breath {
                self.breath_take = (self.breath_take + 1) % 4;
            }
            let accent = det::sin(self.clock * 3.73);
            let urgency = (0.62 * air + 0.38 * muscle).clamp(0., 1.);
            self.delivery = match c {
                Cue::Pant | Cue::Puff => Some((
                    1. + 0.055 * det::sin(self.clock * 2.19) + 0.052 * build,
                    0.66 + 0.14 * accent + 0.17 * self.expression.brace,
                )),
                Cue::Breath => Some((
                    1. + 0.035 * accent,
                    (0.62 + 0.13 * accent + 0.15 * air)
                        * if recovering { 0.28 + 0.72 * tail } else { 1. },
                )),
                Cue::Sigh => Some((1., 0.88)),
                Cue::Held => Some((1. - 0.045 * accent, 0.90 + 0.06 * accent)),
                _ => None,
            };
            let short = matches!(c, Cue::Pant | Cue::Puff);
            if let Some((rate, _)) = &mut self.delivery
                && c != Cue::Sigh
            {
                *rate = (*rate * self.timbre.rate.clamp(0.9, 1.1)).clamp(0.94, 1.06);
            }
            // Voicing rides on the outgoing air. Leave unvoiced breaths
            // between accents and a longer quiet interval after the first.
            let weight = match c {
                Cue::Sigh => 0.42,
                Cue::Held => {
                    if since < 1.25 {
                        1.
                    } else {
                        0.81
                    }
                }
                _ if short && active && self.short_left == 4 && accent < 0.5 => 0.,
                _ if short && self.pause <= 0. && active => {
                    if since < 1.25 {
                        1.
                    } else {
                        0.49 + 0.27 * accent
                    }
                }
                _ if short && self.pause <= 0. && near && accent > 0.25 - 1.28 * build => {
                    0.20 + 0.56 * build * build + 0.075 * accent
                }
                _ => 0.,
            };
            if active && short && since > 2. && weight > 0. {
                self.echo = weight;
            }
            self.tone_gain =
                weight * energy * (0.86 + 0.28 * urgency) * self.timbre.tone.clamp(0., 1.5);
            // Leave the natural aspirated attack in voiced takes audible.
            let air_level = if short {
                0.68 + 0.19 * det::sin(self.clock * 4.12)
            } else if c == Cue::Breath {
                0.71 + 0.13 * accent
            } else {
                0.88
            };
            self.air_gain = self.timbre.air.clamp(0., 1.5)
                * air_level
                * (1. - 0.56 * det::min(self.tone_gain, 1.));
            if weight > 0. {
                // Keep short and long rotations independent. Tying the index
                // to the accent could alternate just two takes indefinitely.
                if c == Cue::Held {
                    self.take = self.last_held.map_or(0, |i| (i + 2) % 3);
                    self.last_held = Some(self.take);
                    self.previous_short = None;
                } else {
                    // Vary the order after a held breath, but avoid A-B-A-B loops.
                    self.take = self.last_short.map_or(0, |last| {
                        let next = (last + if accent < -0.48 { 2 } else { 1 }) % 3;
                        if self.previous_short == Some(next) {
                            3 - last - next
                        } else {
                            next
                        }
                    });
                    self.previous_short = self.last_short;
                    self.last_short = Some(self.take);
                }
                self.pause = if active && since < 1.25 {
                    2.45
                } else {
                    1.52 + 0.58 * accent
                };
            }
            let index = self.take + if c == Cue::Held { 3 } else { 0 };
            self.contour = self.contours.as_ref().map(|values| values[index]);
            self.voice = Some(c);
            self.elapsed = 0.;
            self.next = match c {
                Cue::Laugh => 1.06,
                Cue::Groan | Cue::Gasp => 0.76,
                Cue::Breath => {
                    2.1 - air * 0.8
                        + 0.23 * det::sin(self.clock * 1.37)
                        + if recovering { 1.9 * (1. - tail) } else { 0. }
                }
                Cue::Puff => 0.84 + 0.086 * det::sin(self.clock * 1.83),
                Cue::Pant => {
                    1.12 - 0.28 * (event.intensity as f32 + 0.35 * air).clamp(0., 1.)
                        + 0.084 * det::sin(self.clock * 2.7)
                }
                Cue::Sigh => 2.7,
                Cue::Held => {
                    self.short_left = if since > 3. && accent < 0.4 { 4 } else { 6 };
                    c.duration() / self.delivery().0 + 0.24 + 0.13 * accent
                }
            };
            if short && near && !active {
                self.next *= 1.36 - 0.68 * build;
                if weight > 0. {
                    self.pause *= 1.48 - 1.23 * build;
                }
            }
            if short && active {
                // Short clusters with progressively more room between breaths.
                self.short_left = self.short_left.saturating_sub(1);
                if self.short_left >= 2 {
                    self.next = 0.74 + 0.062 * f32::from(5 - self.short_left) + 0.115 * accent;
                    self.pause = 0.;
                } else {
                    self.next += 0.30 + 0.21 * accent;
                }
                self.next = (self.next + 0.16 * (0.40 - urgency)) / pace;
            }
        }
        let env = self.voice.map_or(0., |c| c.envelope(self.elapsed));
        let voiced = self.voice.map_or(0., |c| {
            let time = self.elapsed - c.breath_times().0 - c.pause();
            let x = time / c.tone_duration(self.take);
            self.tone_gain * c.articulation(self.take, x, self.contour)
        });
        let beat = if self.voice == Some(Cue::Laugh) {
            env
        } else {
            0.
        };
        let restless = if r.feel == Ticklish { 1. } else { 0. };
        let guard = r.guard as f32;
        let stress = r.stress as f32;
        let strain = match r.feel {
            Hurt | Overwhelmed => 1.,
            Uneasy => 0.4 + 0.6 * guard,
            _ => 0.,
        };
        let t = self.clock;
        // A brief, stronger reaction at the transition, then small irregular
        // changes of effort. Follow the event clock, not the camera time.
        let smooth = |x: f32| {
            let u = x.clamp(0., 1.);
            u * u * (3. - 2. * u)
        };
        let onset = if active && calm {
            smooth((since + dt) / 0.10) * det::exp(-det::max(0., since - 0.48) * 1.67)
        } else {
            0.
        };
        let effort = if !calm {
            0.
        } else if active {
            let ebb = 0.5 + 0.5 * det::sin(since * 2.3 + 0.55 * det::sin(since * 1.4));
            let tension = 0.34 + 0.60 * event.intensity as f32 + 0.16 * onset + 0.12 * ebb;
            tension.clamp(0., 1.) * (0.52 + 0.48 * smooth(remaining / 3.2))
        } else if near {
            0.18 + 0.54 * build
        } else {
            0.
        };
        let release = if calm { tail } else { 0. };
        self.phase = (self.phase + dt * (1.55 + 3.4 * air)) % core::f32::consts::TAU;
        let wave = det::sin(self.phase);
        let inhale = match self.voice {
            Some(c @ (Cue::Breath | Cue::Pant | Cue::Puff | Cue::Sigh | Cue::Held)) => {
                c.expansion(self.elapsed)
                    * match c {
                        Cue::Sigh | Cue::Held => 1.,
                        Cue::Pant => 0.68 + 0.30 * build,
                        Cue::Puff => 0.53 + 0.34 * build,
                        _ => 0.84,
                    }
            }
            Some(Cue::Gasp) => env,
            _ => 0.,
        };
        // Each intake gathers the shoulders and lifts the head a little.
        // On the outgoing sound the jaw opens further and the eyes narrow.
        let gather = build * energy * (0.28 + 0.72 * inhale);
        let accent = build * energy * (0.26 * env + 0.74 * voiced);
        let sustained = self.voice == Some(Cue::Held) && calm && active;
        let e = &mut self.expression;
        let follow =
            |x: &mut f32, target: f32, rate: f32| *x += (target - *x) * (1. - det::exp(-dt * rate));
        // Accumulate effort on a slower timescale than a single breath.
        // Shape a short swallow in the gap after the long exhalation.
        let load = (air * 1.35 + effort * 0.68 + guard * 0.25).clamp(0., 1.);
        let fatigue = if recovering {
            0.92 * tail.sqrt()
        } else {
            load * 0.63
        };
        let rate = if fatigue > e.fatigue {
            0.55
        } else {
            0.24 / ease
        };
        follow(&mut e.fatigue, fatigue, rate);
        let x = ((age - 2.34) / 0.38).clamp(0., 1.);
        e.swallow = if recovering && calm && x > 0. && x < 1. {
            let s = det::sin(x * core::f32::consts::PI);
            s * s
        } else {
            0.
        };
        follow(
            &mut e.nostrils,
            (0.66 * env + 0.32 * air).clamp(0., 1.),
            18.,
        );
        follow(
            &mut e.pupil,
            (0.39 * air + 0.46 * effort + 0.12 * release).clamp(0., 1.),
            2.1,
        );
        follow(
            &mut e.flush,
            (0.29 * load + 0.17 * e.fatigue).clamp(0., 1.),
            0.43 / ease,
        );
        let rising = load > 0.18 + e.sheen / 0.55;
        follow(
            &mut e.sheen,
            ((load - 0.18) * 0.55).clamp(0., 1.),
            // Surface moisture persists after exertion, even on a long plateau.
            if rising { 0.15 / ease } else { 0.10 / ease },
        );
        let rate = if effort > e.brace { 5. } else { 3.8 / ease };
        let tension = (effort * (0.96 + 0.23 * muscle)).clamp(0., 1.);
        follow(&mut e.brace, tension, rate);
        for (i, curl) in e.curl.iter_mut().enumerate() {
            // One hand catches the intake, the other follows on release.
            // Retain a little grip through the pause instead of mirroring
            // the trunk continuously. The hand holding a prop is handled by IK.
            let leads = (i == 0) == (side > 0.);
            let intake = if leads { inhale } else { env * (1. - inhale) };
            let catch = if leads { onset } else { self.echo };
            let squeeze = smooth((intake + 0.48 * catch - 0.16) / 0.70);
            let force = (e.brace * (0.36 + 0.84 * energy * squeeze + 0.19 * muscle)
                + 0.25 * e.strain
                + 0.13 * beat)
                .clamp(0., 1.);
            let speed = if force > *curl {
                [10., 7.][i]
            } else {
                [3.6, 2.5][i] / ease
            };
            follow(curl, force, speed / (1. + 0.45 * e.fatigue));
        }
        // The eyelids lead, then the weight transfers over the feet. Keep
        // the pelvis velocity continuous when recovery starts.
        let knees = release * smooth((age - 0.10) / 0.74) * det::exp(-age * 0.085);
        let rate = if knees > e.soften { 5.2 } else { 2.1 / ease };
        follow(&mut e.soften, knees, rate);
        follow(&mut e.inhale, inhale, 24.);
        let blink = 0.54 * (1. - smooth((age - 0.44) / 0.48));
        let closing = release * smooth(age / 0.24);
        // Chin trails the lids and stays lifted through the brief silence.
        let hold = if calm && active {
            smooth((since - 0.13) / 0.39) * (1. - smooth((since - 3.26) / 1.91))
        } else {
            0.
        };
        // The hips follow the head and return last. Only shift a planted stance.
        let lean = if calm && active {
            smooth((since - 0.24) / 0.71) * (1. - smooth((since - 3.67) / 2.23))
        } else {
            0.
        };
        follow(
            &mut e.recline,
            det::min(energy * lean + 0.32 * gather, 1.),
            if calm { 4.2 } else { 12. },
        );
        // Lift with the intake, then let the chin settle over the exhale.
        let echo = if calm && active { self.echo } else { 0. };
        // Follow the initial head drop with smaller returns on later exhales.
        // Transfer part of the pitch to the neck, leaving the jaw independent.
        let reprise = if sustained && since > 3. {
            smooth((self.elapsed - 0.67) / 0.49) * (1. - smooth((self.elapsed - 1.78) / 0.79))
        } else {
            0.
        };
        let arc = energy * (hold + (0.29 + 0.24 * e.brace) * reprise) + 0.30 * gather;
        let neck_speed = if arc > e.neck_arc { 10. } else { 3.4 };
        follow(&mut e.neck_arc, arc.clamp(0., 1.), neck_speed);
        // The chin can dip while airflow is suspended, then lift on release.
        let nod = if sustained && since > 3. {
            let x = self.elapsed;
            -0.115 * smooth(x / 0.55) + 0.29 * smooth((x - 0.65) / 0.69)
                - 0.175 * smooth((x - 1.45) / 0.93)
        } else {
            0.
        };
        follow(
            &mut e.chin,
            det::min(
                energy
                    * (0.37 * hold
                        + 0.19 * echo * (1. - hold)
                        + 0.047 * voiced
                        + 0.075 * build * inhale
                        + nod
                        + (0.045 + 0.08 * voiced) * reprise),
                0.41,
            ),
            8.5,
        );
        follow(
            &mut e.tilt,
            e.brace * (0.068 * det::sin(t * 1.43) - 0.04) + 0.06 * hold,
            2.6,
        );
        // Keep the lids partially lowered between accents. Let them reopen
        // independently of the jaw and of the normal blink controller.
        let resting_lids = if active && calm {
            (0.32 + 0.105 * det::sin(1.38 * since)) * smooth(remaining / 2.2)
        } else if near && calm {
            0.08 * e.brace + 0.23 * build * build + 0.37 * accent
        } else {
            0.
        };
        // Open the eyes on a later release. The initial catch can keep
        // the eyes closed, even with an open jaw. Do not retrigger a blink.
        let glance = if sustained && since > 3. {
            smooth((self.elapsed - 0.56) / 0.35) * (1. - smooth((self.elapsed - 1.34) / 0.58))
        } else {
            0.
        };
        let return_look = if recovering && calm {
            smooth((age - 0.54) / 0.46) * (1. - smooth((age - 1.56) / 1.42))
        } else {
            0.
        };
        follow(
            &mut e.side_look,
            side * (0.25 * glance - 0.12 * return_look)
                + 0.036 * (e.brace + closing) * det::sin(t * 3.24 + 0.7 * wave) * (1. - e.lids),
            11.,
        );
        follow(
            &mut e.focus,
            (0.64 * e.brace + 0.24 * inhale) * (1. - glance) * (1. - e.awe),
            5.,
        );
        follow(
            &mut self.lid_target,
            (resting_lids
                + (0.23 + 0.09 * wave) * e.brace
                + 0.54 * onset
                + 0.25 * hold
                + 0.12 * voiced
                - 0.40 * energy * glance
                + 0.38 * echo
                + closing * (0.15 + blink))
                .clamp(0., 0.9),
            16.,
        );
        // Ease the lids back open more slowly than they close. Blinks remain independent.
        let lid_rate = if self.lid_target > e.lids { 12. } else { 6.2 };
        follow(&mut e.lids, self.lid_target, lid_rate);
        follow(
            &mut e.glance,
            0.065 * e.brace + 0.22 * closing
                - 0.18 * glance
                - 0.09 * return_look
                - 0.12 * e.neck_arc,
            3.8 / (1. + e.fatigue),
        );
        follow(
            &mut self.relief,
            (1.45 * release * smooth((age - 0.35) / 1.1) * self.profile.relief).clamp(0., 1.),
            if calm { 1.5 / ease } else { 18. },
        );
        follow(
            &mut e.smile,
            match r.feel {
                Ticklish => 0.94,
                Content => 0.52,
                Tingles => 0.28,
                Idle | Curious | Settling if calm => self.relief,
                _ => 0.,
            },
            12.,
        );
        follow(
            &mut e.surprise,
            if r.feel == Startled { 1. } else { 0. },
            19.,
        );
        follow(&mut e.strain, strain, 16.);
        follow(
            &mut e.crouch,
            match r.feel {
                Overwhelmed => 1.,
                Hurt => 0.8,
                Uneasy => guard * 0.85,
                _ => 0.,
            },
            6.,
        );
        e.lift = self.profile.depth.clamp(0.4, 1.4)
            * (0.010 * air * wave * (1. - e.inhale) + 0.026 * e.inhale)
            + 0.016 * beat
            + 0.012 * e.surprise;
        e.shift =
            0.023 * e.soften * det::sin(age * 1.32 + 0.4) + 0.005 * e.brace * det::sin(t * 3.1);
        let jaw = env
            * match self.voice {
                Some(Cue::Breath) => 0.22,
                Some(Cue::Pant) => 0.31,
                Some(Cue::Puff) => 0.225,
                Some(Cue::Sigh) => 0.24,
                Some(Cue::Held) => 0.31,
                Some(Cue::Laugh) => 0.74,
                _ => 0.56,
            };
        // Let the first breath catch. Keep the mouth open across the short
        // pause in airflow, then return control to the breathing rhythm.
        let rate = if onset > e.awe { 13. } else { 6. };
        follow(&mut e.awe, onset, rate);
        // A held jaw posture starts on intake and outlasts the audible tone.
        let rest = if sustained {
            0.38 + 0.085 * inhale + 0.038 * e.neck_arc
        } else if active && calm {
            (0.15 + 0.065 * det::sin(since * 1.65) + 0.055 * e.brace + 0.058 * e.neck_arc)
                * smooth(remaining / 2.)
        } else if near && calm {
            0.21 * e.brace + 0.17 * build * build + 0.18 * accent
        } else {
            0.
        };
        let settling = if calm && (near || active) {
            2.3 / ease
        } else {
            10.
        };
        let rate = if rest > self.parted { 8. } else { settling };
        follow(&mut self.parted, rest, rate);
        let opening = det::max(
            jaw + 0.073 * e.brace + 0.060 * e.inhale + 0.14 * accent,
            self.parted + 0.12 * voiced + 0.05 * echo,
        );
        let caught = 0.59 + 0.36 * jaw;
        let target = opening + e.awe * (caught - opening);
        // A short sound must not snap the jaw back to neutral. Filter the
        // target first so even an abrupt change of cue eases into motion.
        if calm {
            follow(&mut self.jaw_target, target, 27.);
            let speed = if self.jaw_target < e.jaw { 6.4 } else { 19. };
            follow(&mut e.jaw, self.jaw_target, speed);
        } else {
            self.jaw_target = target;
            follow(&mut e.jaw, target, 36.);
        }
        // Lips narrow just before the second chin rise, then round for
        // the outgoing tone. Neither posture forces the jaw to shut.
        let narrow = if sustained && since > 3. {
            smooth((self.elapsed - 0.35) / 0.45) * (1. - smooth((self.elapsed - 0.84) / 0.35))
        } else {
            0.
        };
        follow(&mut e.seal, 0.46 * narrow + 0.18 * e.swallow, 10.);
        let reveal = (0.48 * onset + 0.42 * hold + 0.25 * voiced + 0.19 * reprise) * (1. - e.seal);
        follow(&mut e.upper_lip, if calm { reveal } else { 0. }, 7.);
        let rounded = (0.32 * inhale + 0.53 * voiced + 0.25 * e.awe) * (1. - e.seal);
        follow(&mut e.rounding, (energy * rounded).clamp(0., 1.), 10.);
        follow(
            &mut e.twist,
            restless * 0.18 * det::sin(t * 14.3) + 0.09 * guard,
            22.,
        );
        follow(
            &mut e.bend,
            0.13 * beat + 0.10 * e.strain
                - 0.09 * e.surprise
                - 0.036 * air * wave * (1. - e.inhale)
                - 0.042 * e.brace
                - 0.033 * gather
                + 0.075 * e.soften
                + 0.030 * closing
                - 0.035 * e.awe,
            23.,
        );
        let vibration = e.brace
            * energy
            * self.profile.shake.clamp(0., 1.5)
            * (0.12
                + 0.32 * smooth((inhale + 0.52 * voiced - 0.14) / 0.58)
                + 0.08 * muscle
                + 0.06 * onset);
        e.shake = vibration * (0.037 * det::sin(t * 49.) + 0.013 * det::sin(t * 68.));
        // Chest roll travels up to the head. Keep this much smaller than the wrist motion.
        e.tremor = (0.026 * guard + 0.022 * stress + 0.0025 * vibration)
            * (det::sin(t * 57.) + 0.45 * det::sin(t * 81.));
        start
    }
}
