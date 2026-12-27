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
        }
    }
    /// Duration of the inhale and exhale, separated by a short pause.
    pub fn breath_times(self) -> (f32, f32) {
        let up = match self {
            Self::Pant => 0.28,
            Self::Puff => 0.22,
            Self::Sigh => 0.79,
            _ => 0.42,
        };
        (up, self.duration() - up - 0.04)
    }
    // Airflow peaks mid-inhalation. The chest stays expanded during the pause.
    fn expansion(self, t: f32) -> f32 {
        let (up, down) = self.breath_times();
        let x = if t < up {
            t / up
        } else {
            1. - (t - up - 0.04) / down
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
            Self::Breath | Self::Pant | Self::Puff | Self::Sigh => {
                let (up, down) = self.breath_times();
                0.65 * pulse(0., up) + pulse(up + 0.04, down)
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

/// Keep one per actor and advance on the simulation clock.
#[derive(Clone, Debug, Default)]
pub struct Performance {
    last: Feel,
    /// Per-actor style, independent of simulation thresholds.
    pub profile: Profile,
    recovering: bool,
    short: bool,
    relief: f32,
    phase: f32,
    elapsed: f32,
    clock: f32,
    voice: Option<Cue>,
    next: f32,
    /// The expression for every frame until the next tick.
    pub expression: Expression,
}

impl Performance {
    /// Returns only new sound starts. Pain takes priority over an ongoing sound.
    pub fn step(&mut self, r: &Reaction, dt: f32) -> Option<Cue> {
        use Feel::*;
        let changed = r.feel != self.last;
        self.last = r.feel;
        self.clock += dt;
        self.elapsed += dt;
        self.next -= dt;
        if self.voice.is_some_and(|c| self.elapsed >= c.duration()) {
            self.voice = None;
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
        let ease = self.profile.ease.clamp(0.5, 2.);
        let tail = if recovering {
            det::exp(-age / (5.2 * ease)) * (rec.remaining as f32).clamp(0., 1.)
        } else {
            0.
        };
        let air = r.breath as f32;
        let ready = self.voice.is_none() && self.next <= 0.;
        let start = match r.feel {
            Hurt if changed => Some(Cue::Groan),
            Startled if changed => Some(Cue::Gasp),
            Ticklish if changed || self.next <= 0. => Some(Cue::Laugh),
            _ if calm && released => Some(Cue::Sigh),
            _ if calm && ready && (near || active) => {
                self.short = !self.short && det::sin(self.clock * 2.83) < 0.54;
                Some(if self.short { Cue::Puff } else { Cue::Pant })
            }
            _ if calm && ready && (tail > 0.24 || air > 0.24) => Some(Cue::Breath),
            Uneasy | Overwhelmed | Settling if ready && air > 0.04 => Some(Cue::Breath),
            _ => None,
        };
        if let Some(c) = start {
            self.voice = Some(c);
            self.elapsed = 0.;
            self.next = match c {
                Cue::Laugh => 1.06,
                Cue::Groan | Cue::Gasp => 0.76,
                Cue::Breath => 2.1 - air * 0.8,
                Cue::Puff => 0.84 + 0.086 * det::sin(self.clock * 1.83),
                Cue::Pant => {
                    1.12 - 0.28 * (event.intensity as f32 + 0.35 * air).clamp(0., 1.)
                        + 0.084 * det::sin(self.clock * 2.7)
                }
                Cue::Sigh => 2.7,
            };
        }
        let env = self.voice.map_or(0., |c| c.envelope(self.elapsed));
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
        let since = (event.duration.unwrap_or_default() - event.remaining) as f32;
        let onset = if active && calm {
            det::exp(-det::max(0., since - 0.42) * 1.75)
        } else {
            0.
        };
        let effort = if !calm {
            0.
        } else if active {
            (0.39 + 0.61 * event.intensity as f32 + 0.17 * onset + 0.047 * det::sin(t * 5.9))
                .clamp(0., 1.)
        } else if near {
            0.23 + 0.43 * ((event.proximity as f32 - 0.7) / 0.3).clamp(0., 1.)
        } else {
            0.
        };
        let release = if calm { tail } else { 0. };
        self.phase = (self.phase + dt * (1.55 + 3.4 * air)) % core::f32::consts::TAU;
        let wave = det::sin(self.phase);
        let inhale = match self.voice {
            Some(c @ (Cue::Breath | Cue::Pant | Cue::Puff | Cue::Sigh)) => {
                c.expansion(self.elapsed)
                    * match c {
                        Cue::Sigh => 1.,
                        Cue::Pant => 0.68,
                        Cue::Puff => 0.53,
                        _ => 0.84,
                    }
            }
            Some(Cue::Gasp) => env,
            _ => 0.,
        };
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
            (0.39 * air + 0.75 * effort + 0.22 * release).clamp(0., 1.),
            2.1,
        );
        follow(
            &mut e.flush,
            (0.29 * load + 0.17 * e.fatigue).clamp(0., 1.),
            0.43 / ease,
        );
        follow(
            &mut e.sheen,
            ((load - 0.18) * 0.55).clamp(0., 1.),
            0.15 / ease,
        );
        let rate = if effort > e.brace { 5. } else { 3.8 / ease };
        follow(&mut e.brace, effort, rate);
        for (i, curl) in e.curl.iter_mut().enumerate() {
            let force = (0.89 * e.brace + 0.25 * e.strain + 0.13 * beat).clamp(0., 1.);
            let rate = if force > *curl { 5.4 } else { 2.7 / ease };
            follow(
                curl,
                force,
                rate * (1. - 0.16 * i as f32) / (1. + e.fatigue),
            );
        }
        let rate = if release > e.soften { 4.8 } else { 2.1 / ease };
        follow(&mut e.soften, release, rate);
        follow(&mut e.inhale, inhale, 24.);
        let blink = if age < 0.6 { 0.54 } else { 0. };
        follow(
            &mut e.lids,
            ((0.33 + 0.14 * wave) * e.brace + 0.54 * onset + release * (0.15 + blink))
                .clamp(0., 0.9),
            8.,
        );
        follow(
            &mut e.glance,
            0.065 * e.brace + 0.22 * release,
            3.8 / (1. + e.fatigue),
        );
        follow(
            &mut self.relief,
            (1.25 * release * self.profile.relief).clamp(0., 1.),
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
        e.lift = self.profile.depth.clamp(0.4, 1.4) * (0.010 * air * wave + 0.026 * e.inhale)
            + 0.016 * beat
            + 0.012 * e.surprise;
        e.shift =
            0.023 * e.soften * det::sin(age * 2.1 + 0.4) + 0.005 * e.brace * det::sin(t * 3.1);
        let jaw = env
            * match self.voice {
                Some(Cue::Breath) => 0.22,
                Some(Cue::Pant) => 0.31,
                Some(Cue::Puff) => 0.225,
                Some(Cue::Sigh) => 0.24,
                Some(Cue::Laugh) => 0.74,
                _ => 0.56,
            };
        // Let the first breath catch. Keep the mouth open across the short
        // pause in airflow, then return control to the breathing rhythm.
        let rate = if onset > e.awe { 13. } else { 6. };
        follow(&mut e.awe, onset, rate);
        let opening = jaw + 0.073 * e.brace;
        let caught = 0.59 + 0.36 * jaw;
        follow(&mut e.jaw, opening + e.awe * (caught - opening), 45.);
        follow(
            &mut e.twist,
            restless * 0.18 * det::sin(t * 14.3) + 0.09 * guard,
            22.,
        );
        follow(
            &mut e.bend,
            0.13 * beat + 0.10 * e.strain
                - 0.09 * e.surprise
                - 0.036 * air * wave
                - 0.042 * e.brace
                + 0.105 * e.soften
                - 0.035 * onset,
            23.,
        );
        let vibration = e.brace
            * self.profile.shake.clamp(0., 1.5)
            * (0.43 + 0.14 * det::sin(t * 4.3) + 0.09 * onset);
        e.shake = vibration * (0.037 * det::sin(t * 49.) + 0.013 * det::sin(t * 68.));
        // Chest roll travels up to the head. Keep this much smaller than the wrist motion.
        e.tremor = (0.026 * guard + 0.022 * stress + 0.0025 * vibration)
            * (det::sin(t * 57.) + 0.45 * det::sin(t * 81.));
        start
    }
}
