//! System: non-touch sources (sight, sound, smell, imagination) and spontaneous desire
//! (JS `systems/sources.js`).

use crate::data::{Region, Source};
use crate::math::{clamp, combine, max, max0, signal, smooth};
use crate::model::Options;
use crate::params::Normal;
use crate::state::{SourceSignals, State};

/// Results of the source system.
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct SourcesOut {
    pub attention: f64,
    pub touch_attention: f64,
    pub odor_warmth: f64,
    pub source_signals: SourceSignals,
    pub sensory_drive: f64,
    pub mental_drive: f64,
    pub non_touch_drive: f64,
    pub source_active: bool,
    pub source_valence: f64,
    pub source_threat: f64,
    pub source_subjective: f64,
    pub source_body: f64,
    pub source_interest: f64,
}

fn stimulus(c: &Normal, s: Source) -> f64 {
    match s {
        Source::Visual => c.visual_stimulus,
        Source::Audio => c.audio_stimulus,
        Source::Odor => c.odor_stimulus,
        Source::Fantasy => c.fantasy_stimulus,
        Source::Memory => c.memory_stimulus,
        Source::Anticipation => c.anticipation_stimulus,
    }
}

fn preference(c: &Normal, s: Source) -> f64 {
    match s {
        Source::Visual => c.visual_preference,
        Source::Audio => c.audio_preference,
        Source::Odor => c.odor_preference,
        _ => c.mental_preference,
    }
}

/// JS `evaluateSources(state, context, dt, inputs)`.
pub fn evaluate_sources(
    state: &mut State,
    prev: &State,
    opts: &Options,
    context: &Normal,
    dt: f64,
    inputs: &[Normal],
) -> SourcesOut {
    let spontaneous_target = clamp(
        context.spontaneous_drive
            * (1.0 - context.desire_damping)
            * (1.0 - context.inhibition)
            * (1.0 - 0.6 * context.stress)
            * (1.0 - 0.5 * context.fatigue)
            * (1.0 + 0.15 * context.variability * signal(opts.seed, state.time, 13.0)),
    );
    state.spontaneous_desire = smooth(
        prev.spontaneous_desire,
        spontaneous_target,
        dt,
        if spontaneous_target > prev.spontaneous_desire {
            15.0
        } else {
            25.0
        },
    );
    let wet_sound = clamp(max0(
        inputs
            .iter()
            .filter(|c| c.region == Region::Genital && c.force > 0.0)
            .map(|c| {
                0.5 * max(prev.lubrication, c.lubricant)
                    * max(clamp(c.speed / 5.0), clamp(c.rhythm / 1.5))
            }),
    ));
    let remaining = 1.0 - 0.5 * max(0.0, -context.wet_sound_attitude) * wet_sound;
    let attention = (1.0 - context.distraction) * remaining;
    let touch_loss = inputs
        .first()
        .filter(|first| {
            opts.use_contact_distraction
                && inputs.iter().all(|c| c.distraction == first.distraction)
        })
        .map_or(context.distraction, |c| c.distraction);
    let touch_attention = (1.0 - touch_loss) * remaining;
    let mut sig = [0.0; 6];
    for s in Source::ALL {
        let stim = stimulus(context, s);
        let pref = preference(context, s);
        let adapt = &mut state.source_memory[s as usize];
        sig[s as usize] = clamp(stim * pref * (1.0 - s.habituation() * *adapt));
        *adapt = smooth(*adapt, stim, dt, if stim > *adapt { 45.0 } else { 20.0 });
    }
    let signals = SourceSignals {
        visual: sig[0],
        audio: sig[1],
        odor: sig[2],
        fantasy: sig[3],
        memory: sig[4],
        anticipation: sig[5],
        wet_sound: wet_sound * max(0.0, context.wet_sound_attitude),
    };
    let odor_warmth = signals.odor * context.odor_valence;
    let source_stress = clamp(context.stress - 0.3 * odor_warmth);
    let sensory_drive = combine(&mut [
        signals.visual,
        signals.audio,
        0.3 * signals.odor * max(0.0, context.odor_valence),
        signals.wet_sound,
    ]);
    let mental_drive = max(max(signals.fantasy, signals.memory), signals.anticipation);
    let non_touch_drive = combine(&mut [sensory_drive, mental_drive]);
    let non_touch_body_drive = combine(&mut [
        sensory_drive,
        max(
            max(signals.fantasy, signals.memory),
            0.3 * signals.anticipation,
        ),
    ]);
    let source_active = Source::ALL.iter().any(|&s| stimulus(context, s) > 0.0);
    let source_valence = if source_active {
        if context.source_wanted {
            context.cue_valence
        } else {
            -max(0.25, context.cue_valence.abs())
        }
    } else {
        0.0
    };
    let source_threat = if source_active {
        clamp(
            non_touch_drive
                * (if context.source_wanted {
                    max(0.0, -source_valence) * 0.5
                } else {
                    1.0
                }),
        )
    } else {
        0.0
    };
    let source_receptivity = clamp(
        context.receptivity
            + 0.5
                * (if context.responsive_enabled {
                    prev.responsive_interest
                } else {
                    0.0
                })
            + 0.2 * prev.spontaneous_desire
            + 0.15 * max(0.0, odor_warmth),
    );
    let source_appraisal = clamp(
        0.45 + 0.25 * max(0.0, source_valence) + 0.15 * context.trust + 0.15 * source_receptivity
            - 0.35 * source_stress
            - 0.7 * source_threat
            - 0.4 * max(0.0, -source_valence),
    );
    let source_subjective = clamp(
        non_touch_drive
            * source_receptivity
            * (1.0 - context.inhibition)
            * source_appraisal
            * attention
            * (1.0 - 0.35 * context.fatigue)
            * (1.0 + 0.25 * prev.sexual_body),
    );
    let source_body = clamp(
        non_touch_body_drive
            * attention
            * (0.4 + 0.6 * source_receptivity)
            * (1.0 - 0.25 * source_stress)
            * (1.0 - 0.2 * context.inhibition),
    );
    let source_interest = if context.responsive_enabled && context.source_wanted && source_active {
        clamp(
            attention
                * context.attraction
                * context.trust
                * (1.0 - context.desire_damping)
                * (1.0 - 0.5 * context.fatigue)
                * (1.0 - 0.3 * source_stress)
                * (1.0 - context.inhibition)
                * (1.0 - source_threat)
                * (0.8 * max(0.0, source_valence) * non_touch_drive
                    + 0.5 * prev.sexual_subjective
                    + 0.35 * prev.genital_response),
        )
    } else {
        0.0
    };
    SourcesOut {
        attention,
        touch_attention,
        odor_warmth,
        source_signals: signals,
        sensory_drive,
        mental_drive,
        non_touch_drive,
        source_active,
        source_valence,
        source_threat,
        source_subjective,
        source_body,
        source_interest,
    }
}
