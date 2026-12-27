//! System: event automaton — build-up, event, recovery (JS `systems/climax.js`).
//! Thresholds and durations are design parameters, not biomarkers.

use super::contacts::ContactOut;
use super::sources::SourcesOut;
use super::targets::{max_of, pool};
use crate::data::Region;
use crate::math::{clamp, combine, max, min, signal, smooth, sq};
use crate::model::Options;
use crate::params::Normal;
use crate::state::{
    ClimaxPhase, CommitSource, ExperienceFactors, Ingredients, IntensityFactors, Recovery, State,
};
use knorke_math::det64;
use std::collections::BTreeSet;

/// JS `defaults.orgasmThreshold`.
const DEFAULT_THRESHOLD: f64 = 0.8;

/// JS `advanceEvent(...)`; returns whether an event started in this step (`orgasmEvent`).
#[allow(clippy::too_many_arguments)]
pub fn advance_event(
    state: &mut State,
    prev: &State,
    opts: &Options,
    contacts: &[ContactOut],
    context: &Normal,
    overall_threat: f64,
    s: &SourcesOut,
    dt: f64,
) -> bool {
    let mx = |f: fn(&ContactOut) -> f64| max_of(contacts, f);
    let trigger: Option<&Normal> = contacts
        .iter()
        .find(|c| c.input.orgasm_enabled && c.contact_processing.zone.orgasm_capable)
        .map(|c| &c.input)
        .or(
            if s.source_active
                && context.mental_orgasm_enabled
                && context.orgasm_enabled
                && s.non_touch_drive > 0.0
            {
                Some(context)
            } else {
                None
            },
        );
    let mut orgasm_event = false;
    let current_input = trigger
        .or(contacts.first().map(|c| &c.input))
        .unwrap_or(context);
    let ef = ExperienceFactors {
        presence: 0.6 + 0.4 * s.attention,
        energy: 1.0 - 0.35 * current_input.fatigue,
        damping: 1.0 - 0.7 * current_input.orgasm_damping,
        pelvic_function: 0.85 + 0.3 * current_input.pelvic_function,
    };
    let sexual_subjective = state.sexual_subjective;
    let sexual_body = state.sexual_body;
    let genital_response = state.genital_response;
    let plateau_memory = state.plateau_memory;
    let event = &mut state.climax;
    event.experience_factors = Some(ef);
    let base_threshold = trigger
        .map(|t| t.orgasm_threshold)
        .or(event.threshold)
        .unwrap_or(DEFAULT_THRESHOLD);
    event.activation = clamp(0.75 * prev.arousal_level + 0.25 * prev.sexual_body);
    let pain = mx(|c| c.nociception);
    let blocked = pain >= 0.1
        || overall_threat >= 0.2
        || contacts.iter().any(|c| !c.input.wanted)
        || (s.source_active && !context.source_wanted);
    let pause_factor = if contacts.is_empty() && !s.source_active && !blocked {
        0.5 + opts.pause_persistence
    } else {
        1.0
    };
    let divided = if trigger.is_some() && !contacts.is_empty() && !blocked {
        s.touch_attention * (1.0 - s.touch_attention)
    } else {
        0.0
    };
    let progress_to_peak = clamp((event.charge - 0.6) / 0.4);
    let buffer = progress_to_peak * progress_to_peak * (3.0 - 2.0 * progress_to_peak);
    let drift = if divided > 0.0 {
        0.08 * current_input.variability * signal(opts.seed, state.time * 0.2, 17.0)
    } else {
        0.0
    };
    let threshold = (base_threshold + divided * (drift - 0.1 * buffer)).clamp(0.5, 0.95);
    event.ingredients = Some(Ingredients {
        physical_orgasm_supported: contacts
            .iter()
            .any(|c| c.contact_processing.zone.orgasm_capable),
        subjective: sexual_subjective,
        body: sexual_body,
        genital: genital_response,
        direct_stimulation: mx(|c| c.direct_drive),
        manual_stimulation: mx(|c| c.manual_drive),
        vibration: mx(|c| c.vib),
        pattern: mx(|c| c.stimulation_pattern),
        inhibition: if contacts.is_empty() {
            context.inhibition
        } else {
            contacts.iter().fold(f64::NEG_INFINITY, |a, c| {
                max(a, c.contact_processing.effective_inhibition)
            })
        },
        source_drive: s.non_touch_drive,
        source_signals: s.source_signals,
        attention: s.attention,
        threat: overall_threat,
        pain,
        threshold,
        activation: event.activation,
        enabled: trigger.is_some(),
        build_seconds: trigger.map(|t| t.orgasm_build_seconds),
        charge: event.charge,
        blocked,
        ..Ingredients::default()
    });
    let local_discomfort = mx(|c| c.local_discomfort);
    if event.phase == ClimaxPhase::Orgasm {
        event.remaining = max(0.0, event.remaining - dt);
        if event.remaining == 0.0 {
            event.phase = ClimaxPhase::Recovery;
            // Always set when the event started.
            let seconds = event.recovery_seconds.unwrap_or(0.0);
            state.recovery = Recovery {
                active: true,
                remaining: seconds,
                duration: seconds,
                retention: state.recovery_retention,
            };
            state.climax.remaining = state.recovery.remaining;
        }
    } else if state.recovery.active {
        state.recovery.remaining = max(0.0, state.recovery.remaining - dt);
        event.remaining = state.recovery.remaining;
        if state.recovery.remaining == 0.0 {
            state.recovery.active = false;
            event.phase = ClimaxPhase::Building;
            if opts.resume_plateau
                && trigger.is_some()
                && !blocked
                && local_discomfort <= 0.25
                && mx(|c| c.erotic_drive) > 0.0
            {
                event.charge =
                    0.8 * clamp(state.recovery_retention) * clamp(event.activation / threshold);
            }
        }
    } else {
        let eligible = trigger.is_some() && !blocked && event.activation >= threshold;
        if event.committed
            && (blocked
                || !context.orgasm_enabled
                || contacts.iter().any(|c| !c.input.orgasm_enabled)
                || (event.commit_source == Some(CommitSource::NonTouch)
                    && !context.mental_orgasm_enabled))
        {
            event.committed = false;
            event.charge = min(event.charge, 0.8);
        }
        if event.committed {
            event.commit_remaining = max(0.0, event.commit_remaining - dt);
        }
        let accumulating = trigger.is_some() && !blocked && event.activation > 0.15;
        let effective_stimulus = (0.25
            + 0.75
                * max(
                    mx(|c| c.stimulation_pattern),
                    s.non_touch_drive * s.attention,
                ))
            * clamp(
                0.4 + 0.6
                    * combine(&mut [
                        pool(contacts, |c| c.erotic_drive),
                        s.non_touch_drive * s.attention,
                    ]),
            )
            * ef.pelvic_function;
        let ratio = clamp(event.activation / threshold);
        let plateau_brake = if ratio < 1.0 {
            plateau_memory * max(0.0, event.charge - 0.45) * 1.5 * (1.0 - ratio)
        } else {
            0.0
        };
        let plateau_amount = trigger.map_or(0.0, |t| t.plateau_dynamics);
        let balance = 1.0 + plateau_amount * 0.65 * signal(opts.seed, state.time * 0.35, 11.0);
        let plateau_loss = plateau_amount * plateau_memory * max(0.0, event.charge - 0.5) * 0.04;
        let near_threshold = clamp((ratio - 0.9) / 0.1);
        let subthreshold_ceiling =
            0.8 * ratio + 0.2 * near_threshold * near_threshold * (3.0 - 2.0 * near_threshold);
        let rate = match trigger {
            Some(t) if accumulating => {
                (ratio * effective_stimulus * (0.55 + 1.4 * sq(event.charge))
                    - 0.18 * (1.0 - ratio)
                    - plateau_brake)
                    / t.orgasm_build_seconds
            }
            _ => -event.charge / (90.0 * (1.0 + 3.0 * ratio) * pause_factor),
        };
        let wave = if rate > 0.0 {
            1.0 + 0.15
                * trigger.map_or(0.0, |t| t.variability)
                * signal(opts.seed, state.time * 0.35, 12.0)
        } else {
            1.0
        };
        let transition = clamp(0.5 + (event.activation - threshold) / (0.005 + 0.16 * divided));
        let release = transition * transition * (3.0 - 2.0 * transition);
        let bounded_rate = if rate > 0.0 && release < 1.0 {
            max(
                wave * rate
                    * (1.0 - (1.0 - release) * sq(event.charge / max(0.01, subthreshold_ceiling))),
                -max(0.0, event.charge - subthreshold_ceiling) / 30.0,
            )
        } else {
            wave * rate
        };
        event.plateau_ceiling = Some(if eligible { 1.0 } else { subthreshold_ceiling });
        event.activation_threshold_met = Some(eligible);
        let mut build_rate = bounded_rate
            * balance
            * (1.0 - local_discomfort)
            * (1.0 - 0.75 * current_input.orgasm_damping)
            - plateau_loss;
        if !eligible && build_rate > 0.0 {
            build_rate = min(
                build_rate,
                max(0.0, subthreshold_ceiling - event.charge) / dt,
            );
        }
        if !event.committed {
            event.charge = clamp(event.charge + dt * build_rate);
        }
        event.build_rate = Some(build_rate);
        if event.charge > 0.65 && accumulating && ratio > 0.85 {
            event.edge_armed = true;
        }
        event.idle_seconds = if accumulating {
            0.0
        } else {
            event.idle_seconds + dt
        };
        if blocked {
            event.edge_armed = false;
        }
        if event.edge_armed && event.idle_seconds >= 2.0 && !event.committed {
            event.edge_credit = clamp(event.edge_credit + 0.25 * (1.0 - event.edge_credit));
            event.edge_armed = false;
        }
        event.edge_credit = smooth(event.edge_credit, 0.0, dt, 180.0);
        let holding = accumulating && ratio * event.charge > 0.75;
        event.hold_credit = smooth(
            event.hold_credit,
            if holding { 1.0 } else { 0.0 },
            dt,
            if holding { 240.0 } else { 180.0 },
        );
        if let Some(t) = trigger.filter(|_| eligible)
            && event.charge >= 0.995
            && !event.committed
        {
            event.committed = true;
            event.commit_remaining =
                0.7 + (0.5 * t.variability * (signal(opts.seed, event.count, 2.0) + 1.0)) / 2.0;
            event.commit_source = Some(if contacts.is_empty() {
                CommitSource::NonTouch
            } else {
                CommitSource::Touch
            });
            event.commit_input = Some(Box::new(t.clone()));
            event.commit_ingredients = event.ingredients;
        }
        if event.committed && event.commit_remaining == 0.0 {
            // Set together with `committed`.
            let ci = event.commit_input.clone().unwrap_or_default();
            let mut ti = event.commit_ingredients.unwrap_or_default();
            ti.charge = 1.0;
            ti.time = Some(state.time);
            let event = &mut state.climax;
            event.trigger_ingredients = Some(ti);
            event.phase = ClimaxPhase::Orgasm;
            let episode_signal = signal(opts.seed, event.count * 19.0 + 3.0, 7.0);
            let episode_variation = ci.variability * episode_signal;
            event.episode_variation = Some(episode_variation);
            let duration_spread = 2.0 * ci.variability;
            let duration = min(
                60.0,
                max(
                    2.0,
                    ci.orgasm_duration
                        * det64::exp(
                            duration_spread * signal(opts.seed, event.count * 19.0 + 3.0, 7.0)
                                - sq(duration_spread) / 8.0,
                        ),
                ),
            );
            event.duration = Some(duration);
            event.remaining = duration;
            event.envelope_decay = Some(4.0 + 0.8 * episode_variation);
            event.threshold = Some(threshold);
            state.recovery_retention = ci.retained_activation;
            state.local_sensitivity = 1.0;
            for c in contacts.iter().filter(|c| c.region == Region::Genital) {
                state.local_sensitivity_by_site.0.insert(c.key.clone(), 1.0);
            }
            let event = &mut state.climax;
            event.motor_delay =
                Some(2.0 + ci.variability * (signal(opts.seed, event.count * 17.0, 9.0) + 1.0));
            let extra: BTreeSet<&str> = contacts
                .iter()
                .filter(|c| c.erotic_drive > 0.2)
                .map(|c| c.key.as_str())
                .collect();
            let mut f = IntensityFactors {
                presence: 0.6 + 0.4 * s.attention,
                energy: 1.0 - 0.35 * ci.fatigue,
                damping: 1.0 - 0.7 * ci.orgasm_damping,
                pelvic_function: 0.85 + 0.3 * ci.pelvic_function,
                plateau: state.plateau_memory,
                tension: event.tension,
                edge_credit: event.edge_credit,
                hold_credit: event.hold_credit,
                extra_sites: max(0.0, extra.len() as f64 - 1.0),
                mental_context: clamp(2.0 * s.non_touch_drive * s.attention),
                lubrication: state.lubrication,
                raw: 0.0,
            };
            let raw = max(
                f.presence
                    * f.energy
                    * f.damping
                    * f.pelvic_function
                    * ci.orgasm_pleasure
                    * (1.0 + 0.25 * combine(&mut [event.edge_credit, event.hold_credit]))
                    * (1.0 + min(0.15, 0.1 * f.extra_sites))
                    * (1.0 + 0.1 * f.mental_context)
                    * (0.72 + 0.18 * event.tension + 0.1 * state.plateau_memory)
                    * (1.0
                        + 0.18
                            * ci.variability
                            * signal(opts.seed, event.count * 23.0 + 5.0, 14.0))
                    * (if ci.self_ { 0.92 } else { 1.0 })
                    * (0.55 + 0.45 * state.sexual_subjective)
                    * (0.9 + 0.1 * state.lubrication)
                    * (0.85 + 0.15 * max(0.0, state.valence))
                    * (1.0 - 0.5 * mx(|c| c.threat) - 0.5 * pain),
                0.0,
            );
            event.peak_intensity = if raw <= 0.8 {
                raw
            } else {
                0.8 + 0.2 * det64::tanh((raw - 0.8) / 0.2)
            };
            f.raw = raw;
            event.intensity_factors = Some(f);
            event.recovery_seconds = Some(max(
                5.0,
                ci.recovery_seconds * (1.0 - 0.75 * ci.retained_activation),
            ));
            event.committed = false;
            event.edge_armed = false;
            event.edge_credit = 0.0;
            event.hold_credit = 0.0;
            event.count += 1.0;
            event.last_event_time = Some(state.time);
            event.charge = 0.0;
            orgasm_event = true;
        }
    }
    let event = &mut state.climax;
    if let Some(i) = event.ingredients.as_mut() {
        i.charge = event.charge;
        i.local_discomfort = Some(local_discomfort);
    }
    event.proximity = match event.phase {
        ClimaxPhase::Building => clamp(min(1.0, event.activation / threshold) * event.charge),
        ClimaxPhase::Orgasm => 1.0,
        ClimaxPhase::Recovery => 0.0,
    };
    let orgasm = event.phase == ClimaxPhase::Orgasm;
    let duration = event.duration.unwrap_or(f64::NAN);
    let elapsed = if orgasm {
        duration - event.remaining
    } else {
        0.0
    };
    event.motor_active = Some(orgasm && elapsed >= event.motor_delay.unwrap_or(2.0));
    let progress = if orgasm { elapsed / duration } else { 0.0 };
    event.intensity = if orgasm {
        event.peak_intensity
            * (if progress < 0.12 {
                1.0
            } else {
                det64::exp(-event.envelope_decay.unwrap_or(4.0) * (progress - 0.12))
            })
            * (1.0 - 0.04 * sq(det64::sin(elapsed * 7.0)))
    } else {
        0.0
    };
    let tension_target = if event.phase == ClimaxPhase::Building {
        clamp(
            (0.25 * prev.climax.activation
                + 0.65 * prev.climax.proximity
                + 0.1 * prev.climax.edge_credit)
                * 0.7
                * ef.presence
                * ef.energy,
        )
    } else {
        0.0
    };
    event.tension = smooth(
        event.tension,
        tension_target,
        dt,
        if tension_target > event.tension {
            2.0
        } else {
            35.0
        },
    );
    orgasm_event
}

/// JS `annotateIngredients(event, fluctuation)`.
pub fn annotate_ingredients(state: &mut State, fluctuation: f64) {
    let e = &mut state.climax;
    if let Some(i) = e.ingredients.as_mut() {
        i.edge_credit = Some(e.edge_credit);
        i.attention = fluctuation;
        i.tension = Some(e.tension);
        i.committed = Some(e.committed);
    }
}
