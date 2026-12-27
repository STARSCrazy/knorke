//! System: regional goosebumps, autonomic drives and the visible action tendency
//! (JS `systems/autonomic.js`).

use super::contacts::ContactOut;
use super::targets::max_of;
use crate::data::Region;
use crate::math::{clamp, clamp_to, max, max0, smooth};
use crate::state::{REGIONS, State};

/// Autonomic drives (JS `autonomic`).
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct Autonomic {
    pub sympathetic: f64,
    pub parasympathetic: f64,
    pub heart_drive: f64,
    pub breath_drive: f64,
    pub muscle_tension: f64,
    pub goosebumps: f64,
    /// Indexed by `Region as usize`.
    pub goosebumps_by_region: [f64; REGIONS],
}

/// JS `updateAutonomic(state, { contacts, max }, dt)`; returns drives and action label.
pub fn update_autonomic(
    state: &mut State,
    contacts: &[ContactOut],
    dt: f64,
) -> (Autonomic, &'static str) {
    let mut goose = state.goose_memory.unwrap_or([0.0; REGIONS]);
    for k in Region::ALL {
        let target = max0(
            contacts
                .iter()
                .filter(|c| c.region == k)
                .map(|c| c.goosebumps),
        );
        goose[k as usize] = smooth(goose[k as usize], target, dt, 2.0);
    }
    state.goose_memory = Some(goose);
    let withdraw = max_of(contacts, |c| c.withdraw);
    let autonomic = Autonomic {
        sympathetic: state.sympathetic,
        parasympathetic: state.parasympathetic,
        heart_drive: clamp_to(
            0.75 * state.sympathetic - 0.35 * state.parasympathetic,
            -1.0,
            1.0,
        ),
        breath_drive: clamp_to(
            0.65 * state.sympathetic - 0.3 * state.parasympathetic,
            -1.0,
            1.0,
        ),
        muscle_tension: clamp(0.6 * state.sympathetic + 0.4 * withdraw),
        goosebumps: goose.iter().fold(f64::NEG_INFINITY, |a, &v| max(a, v)),
        goosebumps_by_region: goose,
    };
    let action = if withdraw > 0.4 {
        "Abstand herstellen"
    } else if max_of(contacts, |c| c.gargalesis) > 0.35 {
        "Kitzelbedingtes Ausweichen"
    } else if max_of(contacts, |c| c.orient) > 0.25 {
        "Zur Berührung orientieren"
    } else if state.valence > 0.12 {
        "Entspannung zulassen"
    } else if !contacts.is_empty() {
        "Kontakt registrieren"
    } else {
        "Ruhezustand"
    };
    (autonomic, action)
}
