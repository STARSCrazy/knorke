//! System: combines contacts and sources into targets for valence, threat and arousal
//! (JS `systems/targets.js`, plus `poolContacts` from `input.js`).

use super::contacts::ContactOut;
use super::sources::SourcesOut;
use crate::math::{combine, max};
use std::collections::BTreeMap;

/// JS `poolContacts(contacts, key)`: strongest value per site, bounded across sites.
pub fn pool(contacts: &[ContactOut], f: impl Fn(&ContactOut) -> f64) -> f64 {
    let mut sites: BTreeMap<&str, f64> = BTreeMap::new();
    for c in contacts {
        let v = sites.entry(&c.key).or_insert(0.0);
        *v = max(*v, f(c));
    }
    let mut values: Vec<f64> = sites.into_values().collect();
    combine(&mut values)
}

/// JS `max(k)` = `Math.max(0, ...contacts.map(c => c[k]))`.
pub fn max_of(contacts: &[ContactOut], f: impl Fn(&ContactOut) -> f64) -> f64 {
    crate::math::max0(contacts.iter().map(f))
}

/// Results of the target system.
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct Targets {
    pub target_v: f64,
    pub overall_threat: f64,
    pub body_target: f64,
    pub subjective_target: f64,
    pub interest_target: f64,
    pub overall_intensity: f64,
}

/// JS `combineTargets(contacts, sources)`.
pub fn combine_targets(contacts: &[ContactOut], s: &SourcesOut) -> Targets {
    // Strongest contact per site, in order of first appearance (JS object insertion order).
    let mut unique: Vec<&ContactOut> = Vec::new();
    for c in contacts {
        match unique.iter_mut().find(|u| u.key == c.key) {
            Some(u) => {
                if u.intensity < c.intensity {
                    *u = c;
                }
            }
            None => unique.push(c),
        }
    }
    let sum = unique.iter().fold(0.0, |a, c| a + c.intensity);
    let source_weight = if s.source_active {
        s.non_touch_drive
    } else {
        0.0
    };
    let denom = sum + source_weight;
    let target_v = if denom != 0.0 && !denom.is_nan() {
        (unique.iter().fold(0.0, |a, c| a + c.valence * c.intensity)
            + s.source_valence * source_weight)
            / (sum + source_weight)
    } else {
        0.0
    };
    let overall_threat = max(max_of(contacts, |c| c.threat), s.source_threat);
    let body_target = combine(&mut [pool(contacts, |c| c.sexual_body), s.source_body]);
    let strongest = max_of(contacts, |c| c.sexual_subjective);
    let shared = strongest + 0.65 * (pool(contacts, |c| c.sexual_subjective) - strongest);
    let subjective_target = combine(&mut [shared, s.source_subjective]);
    let interest_target = combine(&mut [pool(contacts, |c| c.interest_target), s.source_interest]);
    let overall_intensity = pool(contacts, |c| c.intensity);
    Targets {
        target_v,
        overall_threat,
        body_target,
        subjective_target,
        interest_target,
        overall_intensity,
    }
}
