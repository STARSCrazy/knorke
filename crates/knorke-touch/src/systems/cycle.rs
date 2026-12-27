//! System: qualitative cycle phase (rest, excitement, plateau, near, orgasm, resolution) with
//! a hold time (JS `systems/cycle.js`), on `knorke_math::dynamics::Dwell`.

use crate::state::{ClimaxPhase, CyclePhase, State};

/// JS `advanceCycle(state, { event, previousSubjective }, dt)`; returns the phase label.
pub fn advance_cycle(state: &mut State, previous_subjective: f64, dt: f64) -> &'static str {
    let slope = (state.sexual_subjective - previous_subjective) / dt;
    let e = &state.climax;
    let candidate = if e.phase == ClimaxPhase::Orgasm {
        CyclePhase::Orgasm
    } else if state.recovery.active {
        CyclePhase::Resolution
    } else if e.committed || (e.activation_threshold_met == Some(true) && e.proximity > 0.7) {
        CyclePhase::Near
    } else if e.activation < 0.05 {
        if state.genital_response > 0.05 {
            CyclePhase::Resolution
        } else {
            CyclePhase::Rest
        }
    } else if slope < -0.002 {
        CyclePhase::Resolution
    } else if e.activation > 0.4 && state.plateau_memory > 0.25 && slope < 0.004 {
        CyclePhase::Plateau
    } else {
        CyclePhase::Excitement
    };
    let immediate = candidate == CyclePhase::Orgasm || state.recovery.active;
    state.cycle.update(candidate, dt, 2.0, immediate);
    state.cycle.phase.label()
}
