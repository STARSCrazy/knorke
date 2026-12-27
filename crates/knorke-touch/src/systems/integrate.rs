//! System: integrates affect, regulation, autonomic state, arousal and genital physiology over
//! one step (JS `systems/integrate.js`). Reads old values from `prev`, new ones from `state`;
//! the order of assignments is part of the model.

use super::contacts::ContactOut;
use super::sources::SourcesOut;
use super::targets::{Targets, max_of, pool};
use crate::math::{clamp, clamp_to, combine, max, smooth};
use crate::params::Normal;
use crate::state::{ClimaxPhase, State};

/// JS `integrate(...)`; returns (index of the priority contact, previous subjective arousal).
#[allow(clippy::too_many_arguments)]
pub fn integrate(
    state: &mut State,
    prev: &State,
    context: &Normal,
    contacts: &[ContactOut],
    fluctuation: f64,
    body_wave: f64,
    s: &SourcesOut,
    t: &Targets,
    dt: f64,
) -> (Option<usize>, f64) {
    let variability = contacts.first().map_or(0.0, |c| c.input.variability);
    state.valence = smooth(
        state.valence,
        clamp_to(
            t.target_v * (1.0 + 0.12 * variability * fluctuation),
            -1.0,
            1.0,
        ),
        dt,
        1.2,
    );
    state.arousal = smooth(state.arousal, max_of(contacts, |c| c.arousal), dt, 0.5);
    state.threat = smooth(state.threat, t.overall_threat, dt, 0.2);
    state.time += dt;
    // First contact with the highest withdraw + 0.25 orient (stable sort, descending).
    let mut priority: Option<usize> = None;
    for (i, c) in contacts.iter().enumerate() {
        let better = match priority {
            None => true,
            Some(j) => {
                let a = &contacts[j];
                (c.withdraw + 0.25 * c.orient) - (a.withdraw + 0.25 * a.orient) > 0.0
            }
        };
        if better {
            priority = Some(i);
        }
    }
    let positive = max(0.0, t.target_v);
    let negative = max(0.0, -t.target_v);
    let max_threat = max_of(contacts, |c| c.threat);
    state.soothing = smooth(state.soothing, positive * (1.0 - max_threat), dt, 12.0);
    state.stress_trace = smooth(state.stress_trace, max(t.overall_threat, negative), dt, 8.0);
    state.reward_trace = smooth(state.reward_trace, positive, dt, 6.0);
    state.sympathetic = smooth(
        state.sympathetic,
        clamp(
            0.65 * max_threat
                + 0.35 * max_of(contacts, |c| c.gargalesis)
                + 0.3 * max_of(contacts, |c| c.orient)
                + 0.2 * max_of(contacts, |c| c.sexual_body),
        ),
        dt,
        1.0,
    );
    state.parasympathetic = smooth(
        state.parasympathetic,
        positive * (1.0 - max_threat),
        dt,
        3.0,
    );
    let building = state.climax.phase == ClimaxPhase::Building;
    let resolving = !building;
    let retention = if building {
        1.0
    } else {
        state.recovery_retention
    };
    state.sexual_body = smooth(
        state.sexual_body,
        clamp(t.body_target * (1.0 + 0.1 * variability * body_wave)) * retention,
        dt,
        if t.body_target > state.sexual_body {
            6.0
        } else if resolving {
            18.0
        } else {
            45.0
        },
    );
    let tension = context.acute_tension;
    let tension_vascular = 1.0 + tension * (1.0 - tension) - max(0.0, tension - 0.75);
    let tension_subjective = 1.0 - 0.15 * tension * tension;
    let previous_subjective = state.sexual_subjective;
    state.arousal_level = smooth(
        state.arousal_level,
        combine(&mut [
            t.subjective_target,
            0.35 * prev.spontaneous_desire * s.attention,
        ]) * retention
            * tension_subjective,
        dt,
        if t.subjective_target > state.arousal_level {
            8.0
        } else if resolving {
            12.0
        } else {
            45.0
        },
    );
    let sustain_target = clamp((prev.arousal_level - 0.3) / 0.5);
    state.arousal_sustain = smooth(
        state.arousal_sustain,
        sustain_target,
        dt,
        if sustain_target > state.arousal_sustain {
            300.0
        } else {
            120.0
        },
    );
    state.arousal_build = smooth(
        state.arousal_build,
        if building {
            max(prev.climax.charge, state.arousal_sustain)
        } else {
            1.0
        },
        dt,
        10.0,
    );
    state.sexual_subjective = state.arousal_level * (0.6 + 0.4 * state.arousal_build);
    state.responsive_interest = smooth(
        state.responsive_interest,
        t.interest_target,
        dt,
        if t.interest_target > state.responsive_interest {
            20.0
        } else {
            45.0
        },
    );
    state.genital_responsiveness = context.genital_responsiveness;
    let genital_central_target = clamp(
        context.vascular_capacity
            * tension_vascular
            * context.genital_responsiveness
            * (0.3 * prev.sexual_subjective
                + 0.7 * combine(&mut [pool(contacts, |c| c.central_body), s.source_body])),
    );
    let genital_direct_target = clamp(
        context.vascular_capacity * tension_vascular * max_of(contacts, |c| c.genital_reflex),
    );
    state.genital_direct = smooth(
        state.genital_direct,
        genital_direct_target,
        dt,
        if genital_direct_target > state.genital_direct {
            5.0
        } else if resolving {
            12.0
        } else {
            30.0
        },
    );
    state.genital_central = smooth(
        state.genital_central,
        genital_central_target,
        dt,
        if genital_central_target > state.genital_central {
            8.0
        } else if resolving {
            15.0
        } else {
            60.0
        },
    );
    state.genital_response = 1.0 - (1.0 - state.genital_direct) * (1.0 - state.genital_central);
    state.engorgement = smooth(
        state.engorgement,
        prev.genital_response,
        dt,
        if prev.genital_response > state.engorgement {
            200.0
        } else {
            300.0
        },
    );
    let lubrication_target = clamp(
        context.lubrication_capacity * (0.5 * prev.genital_response + 0.5 * prev.engorgement),
    );
    state.lubrication = smooth(
        state.lubrication,
        lubrication_target,
        dt,
        if lubrication_target > state.lubrication {
            30.0
        } else {
            180.0
        },
    );
    let plateau_target = if prev.arousal_level > 0.4 {
        clamp((prev.arousal_level - 0.4) / 0.4)
    } else {
        0.0
    };
    state.plateau_memory = smooth(
        state.plateau_memory,
        plateau_target,
        dt,
        if plateau_target > state.plateau_memory {
            35.0
        } else {
            60.0
        },
    );
    state.local_sensitivity = smooth(state.local_sensitivity, 0.0, dt, 45.0);
    (priority, previous_subjective)
}
