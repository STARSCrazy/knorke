//! System: all contacts of a step — pooling, local overload, adaptation, response per contact
//! (JS `systems/contacts.js`).

use crate::contact_processing::{Peripheral, peripheral, region_preference};
use crate::data::{ContactType, Region, ZoneSpec};
use crate::error::StepError;
use crate::math::{bell, clamp, clamp_to, max, min, signal, smooth};
use crate::model::Options;
use crate::params::{Normal, contact_key};
use crate::state::State;
use crate::zone_profiles::Profile;
use crate::zone_response::{self, Readiness};
use knorke_math::det64;
use std::collections::{BTreeMap, BTreeSet};

/// Same reduced sine series as JS rhythmWave. Phase in turns.
fn rhythm_wave(phase: f64) -> f64 {
    let x = core::f64::consts::TAU
        * if phase < 0.25 {
            phase
        } else if phase < 0.75 {
            0.5 - phase
        } else {
            phase - 1.0
        };
    let mut sum = 1.0;
    for k in (2..=20).rev().step_by(2) {
        sum = 1.0 - x * x * sum / f64::from(k * (k + 1));
    }
    x * sum
}

/// JS `a || b` for numbers.
fn or(a: f64, b: f64) -> f64 {
    if a == 0.0 || a.is_nan() { b } else { a }
}

/// Calculation details of one contact (JS `contact.contactProcessing`).
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct ContactProcessing {
    pub zone: &'static ZoneSpec,
    pub ty: ContactType,
    pub profile: Profile,
    pub gain: f64,
    pub raw_physical: f64,
    pub raw_meaning: f64,
    pub saturation: f64,
    pub direct_drive: f64,
    pub associative_drive: f64,
    pub body_factor: f64,
    pub subjective_factor: f64,
    pub readiness: Readiness,
    pub readiness_discomfort: f64,
    pub effective_inhibition: f64,
    pub inhibition_factor: f64,
    pub physical: f64,
    pub mental: f64,
    pub body_physical: f64,
    pub body_meaning: f64,
    pub subjective_physical: f64,
    pub subjective_meaning: f64,
    pub subjective_before_inhibition: f64,
    pub subjective_after_inhibition: f64,
    pub final_subjective_physical: f64,
    pub final_subjective_meaning: f64,
    pub appraisal: f64,
    pub attention: f64,
    pub genital_reflex: f64,
    pub local_load: f64,
    pub post_discomfort: f64,
    pub soreness: f64,
}

/// Response of one contact (JS element of `contacts`).
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct ContactOut {
    pub contact_processing: ContactProcessing,
    pub region: Region,
    pub name: &'static str,
    pub pressure: f64,
    pub sa: f64,
    pub ra: f64,
    pub vib: f64,
    pub ct: f64,
    pub nociception: f64,
    pub local_discomfort: f64,
    pub intensity: f64,
    pub novelty: f64,
    pub tickle: f64,
    pub knismesis: f64,
    pub gargalesis: f64,
    pub hair: f64,
    pub comfort: f64,
    pub valence: f64,
    pub arousal: f64,
    pub threat: f64,
    pub sexual_body: f64,
    pub sexual_subjective: f64,
    pub genital_reflex: f64,
    pub central_body: f64,
    pub manual_drive: f64,
    pub stimulation_pattern: f64,
    pub interest_target: f64,
    pub effective_receptivity: f64,
    pub erotic_drive: f64,
    pub direct_drive: f64,
    pub associative_drive: f64,
    pub erotic_context: f64,
    pub erotic_adapt: f64,
    pub goosebumps: f64,
    pub localization_sigma_mm: f64,
    pub withdraw: f64,
    pub orient: f64,
    pub relax: f64,
    /// The contact as processed (force after rhythm, local `wanted`).
    pub input: Normal,
    /// `contactKey(input)`.
    pub key: String,
}

/// A step event (JS `stepEvents` entry).
#[derive(Clone, Debug, PartialEq)]
pub enum StepEvent {
    /// Local load crossed 0.25 at a site.
    LocalOverload {
        /// Site key.
        site: String,
        /// Local load.
        load: f64,
        /// Time at the end of the step.
        time: f64,
    },
}

/// Attention dynamics (JS `state.dynamics`).
#[derive(Clone, Copy, Debug, Default)]
#[allow(missing_docs)]
pub struct Dynamics {
    pub attention: f64,
    pub body_wave: f64,
    pub cause: &'static str,
    pub phase: &'static str,
}

/// Results of the contact system.
#[derive(Clone, Debug)]
#[allow(missing_docs)]
pub struct ContactsOut {
    pub contacts: Vec<ContactOut>,
    pub fluctuation: f64,
    pub body_wave: f64,
    pub dynamics: Dynamics,
    pub events: Vec<StepEvent>,
}

#[derive(Clone, Copy, Default)]
struct Features {
    roughness: f64,
    movement: f64,
    vib: f64,
    erotic_level: f64,
}

struct Burden {
    rate: f64,
    burden: f64,
    overload_seconds: f64,
    recovery_seconds: f64,
}

#[derive(Clone, Copy)]
struct Reference {
    erotic_adapt: f64,
    adapt: f64,
    novelty: f64,
}

/// JS `evaluateContacts(state, inputs, context, dt, attention, odorWarmth)`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_contacts(
    state: &mut State,
    prev: &State,
    opts: &Options,
    inputs: &[Normal],
    dt: f64,
    attention: f64,
    odor_warmth: f64,
) -> Result<ContactsOut, StepError> {
    // (a) decay of local sensitivity, noise
    for v in state.local_sensitivity_by_site.0.values_mut() {
        *v = smooth(*v, 0.0, dt, 45.0);
    }
    let varying = state.background.variability > 0.0 || inputs.iter().any(|c| c.variability > 0.0);
    let fluctuation = if varying {
        crate::math::clamp_to(
            (0.75 * signal(opts.seed, state.time, 0.0)
                + 0.25 * signal(opts.seed, state.time / 3.0, 14.0))
                / 0.625_f64.sqrt(),
            -1.0,
            1.0,
        )
    } else {
        0.0
    };
    let body_wave = if varying {
        signal(opts.seed, state.time, 1.0)
    } else {
        0.0
    };
    let dynamics = Dynamics {
        attention: fluctuation,
        body_wave,
        cause: if fluctuation < -0.3 {
            "Aufmerksamkeit lässt nach"
        } else if fluctuation > 0.3 {
            "Erneute Hinwendung"
        } else {
            "Ruhige Aufmerksamkeitsphase"
        },
        phase: "",
    };
    // (b) peripheral channels per contact
    let pain_tolerance = 1.0 + 0.5 * clamp(prev.arousal_level);
    let attention = attention
        * (1.0 - 0.18 * state.background.visual_stimulus * state.background.visual_preference);
    let mut parts: Vec<Peripheral> = Vec::with_capacity(inputs.len());
    for c in inputs {
        let mut m = c.clone();
        m.force = c.force
            * (if c.rhythm > 0.0 {
                0.7 + 0.3 * rhythm_wave((c.rhythm * state.time) % 1.0)
            } else {
                1.0
            });
        let soreness = clamp((state.soreness_dose_by_site.at(&contact_key(c)) - 120.0) / 500.0);
        parts.push(peripheral(&m, pain_tolerance * (1.0 - 0.35 * soreness))?);
    }
    let keys: Vec<String> = parts.iter().map(|p| contact_key(&p.c)).collect();
    let mut grouped: BTreeMap<&str, f64> = BTreeMap::new();
    let mut features: BTreeMap<&str, Features> = BTreeMap::new();
    for (p, k) in parts.iter().zip(&keys) {
        let g = grouped.entry(k).or_insert(0.0);
        *g = max(*g, p.load);
        let f = features.entry(k).or_default();
        *f = Features {
            roughness: max(f.roughness, if p.load > 0.0 { p.c.roughness } else { 0.0 }),
            movement: max(f.movement, p.movement),
            vib: max(f.vib, p.vib),
            erotic_level: max(max(max(f.erotic_level, p.load), p.ct), p.vib),
        };
    }
    // Pool repeated contacts before updating local strain.
    let mut burdens: BTreeMap<&str, Burden> = BTreeMap::new();
    for (p, k) in parts.iter().zip(&keys) {
        let profile = &p.contact.profile;
        let burden = if p.c.force > 0.0 {
            clamp(
                max(0.0, (p.pressure - p.pressure_limit) / 20.0)
                    + max(
                        0.0,
                        max(p.vib, p.c.vibration * p.c.vibration) - profile.vibration_limit,
                    ) * 2.5,
            )
        } else {
            0.0
        };
        let replace = match burdens.get(k.as_str()) {
            None => true,
            Some(old) => burden / profile.overload_seconds > old.rate,
        };
        if replace {
            burdens.insert(
                k,
                Burden {
                    rate: burden / profile.overload_seconds,
                    burden,
                    overload_seconds: profile.overload_seconds,
                    recovery_seconds: profile.overload_recovery_seconds,
                },
            );
        }
    }
    let load_keys: BTreeSet<String> = state
        .local_load_by_site
        .0
        .keys()
        .cloned()
        .chain(burdens.keys().map(|k| k.to_string()))
        .collect();
    for key in load_keys {
        let old = state.local_load_by_site.at(&key);
        let b = burdens.get(key.as_str());
        let target = or(b.map_or(0.0, |b| b.burden), 0.0);
        let recovery = state.local_recovery_by_site.at(&key);
        let next = if target > old {
            // `target > old >= 0` implies a burden entry.
            smooth(old, target, dt, b.map_or(0.0, |b| b.overload_seconds))
        } else {
            smooth(
                old,
                target,
                dt,
                or(or(b.map_or(0.0, |b| b.recovery_seconds), recovery), 25.0),
            )
        };
        state.local_load_by_site.0.insert(key.clone(), next);
        state.local_recovery_by_site.0.insert(
            key,
            or(or(b.map_or(0.0, |b| b.recovery_seconds), recovery), 25.0),
        );
    }
    let readiness_target = clamp(0.75 * prev.arousal_level + 0.25 * prev.sexual_body);
    state.readiness_activation = smooth(
        state.readiness_activation,
        readiness_target,
        dt,
        if readiness_target > state.readiness_activation {
            40.0
        } else {
            60.0
        },
    );
    state.genital_readiness = smooth(
        state.genital_readiness,
        prev.genital_response,
        dt,
        if prev.genital_response > state.genital_readiness {
            20.0
        } else {
            60.0
        },
    );
    // (c) adaptation and novelty per site
    let mut references: BTreeMap<String, Reference> = BTreeMap::new();
    let memory_keys: BTreeSet<String> = state
        .memory
        .0
        .keys()
        .cloned()
        .chain(grouped.keys().map(|k| k.to_string()))
        .collect();
    for k in memory_keys {
        let level = grouped.get(k.as_str()).copied().unwrap_or(0.0);
        let level = or(level, 0.0);
        let f = features.get(k.as_str()).copied().unwrap_or_default();
        let m = state.memory.0.entry(k.clone()).or_default();
        let texture_change = if level > 0.0 {
            let previous = state
                .texture_by_site
                .0
                .entry(k.clone())
                .or_insert(f.roughness);
            let change = 0.4 * (f.roughness - *previous).abs() * level;
            *previous = smooth(*previous, f.roughness, dt, 0.65);
            change
        } else {
            state.texture_by_site.0.remove(&k);
            0.0
        };
        let feature_surprise = if opts.multisensory_novelty {
            max(
                texture_change,
                max(
                    0.6 * (f.movement - m.motion_reference).abs(),
                    0.8 * (f.vib - m.vib_reference).abs(),
                ),
            )
        } else {
            0.0
        };
        references.insert(
            k,
            Reference {
                erotic_adapt: or(m.erotic_adapt, 0.0),
                adapt: if opts.adaptation { m.adapt } else { 0.0 },
                novelty: clamp(max(
                    feature_surprise,
                    (level - (if opts.habituation { m.reference } else { 0.0 })).abs(),
                )),
            },
        );
        m.adapt = if opts.adaptation {
            smooth(m.adapt, level, dt, if level > m.adapt { 2.5 } else { 3.0 })
        } else {
            0.0
        };
        m.reference = smooth(m.reference, level, dt, 0.65);
        m.motion_reference = smooth(m.motion_reference, f.movement, dt, 0.65);
        m.vib_reference = smooth(m.vib_reference, f.vib, dt, 0.65);
        let ea = or(m.erotic_adapt, 0.0);
        m.erotic_adapt = smooth(
            ea,
            f.erotic_level,
            dt,
            if f.erotic_level > ea { 25.0 } else { 12.0 },
        );
    }
    // (d) response per contact
    let mut soreness_rates: BTreeMap<String, f64> = BTreeMap::new();
    let mut contacts = Vec::with_capacity(parts.len());
    for (p, key) in parts.into_iter().zip(keys) {
        let out = respond(
            state,
            prev,
            opts,
            &p,
            &key,
            &references[&key],
            attention,
            odor_warmth,
            fluctuation,
            &mut soreness_rates,
        );
        contacts.push(ContactOut {
            input: p.c,
            key,
            ..out
        });
    }
    // (e) overload events and decay
    let mut events = Vec::new();
    for c in &contacts {
        let load = c.contact_processing.local_load;
        if !state.overload_by_site.at(&c.key) && load > 0.25 {
            state.overload_by_site.0.insert(c.key.clone(), true);
            events.push(StepEvent::LocalOverload {
                site: c.key.clone(),
                load,
                time: state.time + dt,
            });
        }
    }
    let loads = &state.local_load_by_site;
    for (k, v) in state.overload_by_site.0.iter_mut() {
        if loads.at(k) < 0.08 {
            *v = false;
        }
    }
    let dose_keys: BTreeSet<String> = state
        .soreness_dose_by_site
        .0
        .keys()
        .cloned()
        .chain(soreness_rates.keys().cloned())
        .collect();
    for key in dose_keys {
        let dose = state.soreness_dose_by_site.at(&key);
        let rate = soreness_rates.get(&key).copied().unwrap_or(0.0);
        state.soreness_dose_by_site.0.insert(
            key,
            max(
                0.0,
                dose + dt
                    * (or(rate, 0.0) - dose / (1800.0 + 5400.0 * clamp((dose - 120.0) / 500.0))),
            ),
        );
    }
    Ok(ContactsOut {
        contacts,
        fluctuation,
        body_wave,
        dynamics,
        events,
    })
}

#[allow(clippy::too_many_arguments)]
fn respond(
    state: &State,
    prev: &State,
    opts: &Options,
    p: &Peripheral,
    key: &str,
    m: &Reference,
    attention: f64,
    odor_warmth: f64,
    fluctuation: f64,
    soreness_rates: &mut BTreeMap<String, f64>,
) -> ContactOut {
    let c = &p.c;
    let r = p.r;
    let (pressure, load, movement, vib, ct, nociception, hair, hairy) = (
        p.pressure,
        p.load,
        p.movement,
        p.vib,
        p.ct,
        p.nociception,
        p.hair,
        p.hairy,
    );
    let profile = &p.contact.profile;
    let effective_inhibition = clamp(1.0 - (1.0 - c.inhibition) * (1.0 - profile.inhibition));
    let readiness = zone_response::readiness(
        p.contact.zone,
        profile,
        state.readiness_activation,
        state.genital_readiness,
        prev.lubrication,
        c.lubricant,
    );
    let readiness_discomfort = zone_response::discomfort(p.contact.zone, &readiness, p);
    let sa = load * (1.0 - 0.55 * m.adapt);
    let ra = clamp(movement + 0.8 * m.novelty);
    // Same apparent force as the JS model. Physical load and motor vibration stay intact.
    let prediction = if c.self_ && opts.prediction {
        c.prediction
    } else {
        0.0
    };
    let pressure_scale = if prediction > 0.0 && load > 0.0 {
        let fraction = 1.0 - 0.12 * prediction;
        if c.region == Region::Fingertip {
            fraction / (1.0 - 0.12 * prediction * load)
        } else {
            (1.0 - det64::pow(1.0 - load, fraction)) / load
        }
    } else {
        1.0
    };
    let perceived_ra = if prediction > 0.0 || opts.movement_response != 1.0 {
        clamp(
            movement * opts.movement_response * (1.0 - 0.55 * prediction)
                + 0.8 * m.novelty * pressure_scale,
        )
    } else {
        ra
    };
    let intensity = clamp(
        0.72 * sa * pressure_scale * opts.pressure_response
            + 0.28 * perceived_ra
            + 0.4 * vib * opts.vibration_response,
    );
    let novelty = m.novelty * (1.0 - 0.7 * prediction);
    let knismesis = clamp(
        c.tickle_sensitivity
            * r.tickle
            * (hair + 0.2 * movement)
            * det64::exp(-pressure / 3.0)
            * (1.0 - 0.4 * prediction),
    );
    let gargalesis = clamp(
        c.tickle_sensitivity
            * r.tickle
            * load
            * det64::exp(-pressure / 12.0)
            * (if c.rhythm > 0.0 {
                bell(c.rhythm, 3.0, 2.0)
            } else {
                0.0
            })
            * (1.0 - 0.9 * prediction)
            * (0.4 + 0.6 * (1.0 - c.expected)),
    );
    let tickle = max(knismesis, gargalesis);
    let softness = (1.0 - c.roughness) * det64::exp(-max(0.0, pressure - 4.0) / 10.0);
    let pressure_fit = 1.0
        + 0.3
            * profile.pressure_preference
            * (2.0 * clamp(pressure / profile.pressure_limit) - 1.0);
    let comfort = clamp((0.7 * ct + 0.3 * load * softness + 0.22 * vib * softness) * pressure_fit);
    let unwanted = if opts.context && c.force > 0.0 && !c.wanted {
        1.0
    } else {
        0.0
    };
    let trust = if opts.context { c.trust } else { 0.5 };
    let stress = if opts.context {
        clamp(
            c.stress
                + (if opts.regulation {
                    0.15 * prev.stress_trace - 0.1 * prev.soothing
                } else {
                    0.0
                })
                - 0.3 * odor_warmth,
        )
    } else {
        0.0
    };
    let threat = clamp(
        nociception * 0.8
            + unwanted * (0.5 + 0.5 * load) * (0.55 + 0.45 * r.privacy)
            + novelty * (1.0 - c.expected) * (0.2 + 0.4 * stress),
    );
    let rubbing = max(movement, clamp(c.rhythm / 1.5));
    let genital = c.region == Region::Genital;
    let post_discomfort = if genital {
        clamp(
            state.local_sensitivity_by_site.at(key)
                * c.post_sensitivity
                * (0.35 * load + 0.65 * max(vib, rubbing)),
        )
    } else {
        0.0
    };
    let lubricated = matches!(c.region, Region::Genital | Region::Anus | Region::Rectum);
    let wetness = if lubricated {
        clamp(2.0 * max(c.lubricant, if genital { prev.lubrication } else { 0.0 }))
    } else {
        1.0
    };
    let friction_discomfort = if lubricated && c.force > 0.0 {
        clamp(0.3 * (1.0 - wetness) * rubbing * load)
    } else {
        0.0
    };
    if lubricated && c.force > 0.0 {
        let e = soreness_rates.entry(key.to_string()).or_insert(0.0);
        *e = max(or(*e, 0.0), rubbing * load * (1.0 - 0.6 * wetness));
    }
    let soreness = clamp((state.soreness_dose_by_site.at(key) - 120.0) / 500.0);
    let local_load = state.local_load_by_site.at(key);
    let local_discomfort = max(
        max(
            max(max(post_discomfort, local_load), readiness_discomfort),
            friction_discomfort,
        ),
        soreness,
    );
    let valence = clamp_to(
        (if unwanted > 0.0 {
            0.0
        } else {
            comfort * (0.25 + 0.75 * trust) * (1.0 - 0.6 * stress)
        }) - unwanted * (0.55 + 0.3 * r.privacy) * (0.5 + 0.5 * load)
            - 0.8 * nociception
            - 1.4 * local_discomfort
            - 0.15 * c.roughness * load,
        -1.0,
        1.0,
    );
    let arousal = clamp(0.35 * intensity + 0.6 * threat + 0.3 * tickle + 0.25 * novelty);
    let zone_gain = if genital { c.genital_zone.gain() } else { 1.0 };
    let mechanics = if genital {
        c.genital_zone.mechanics()
    } else {
        None
    };
    let regional_weight = region_preference(c);
    let pressure_weight = mechanics.map_or(1.0, |m| m.pressure) * opts.pressure_response;
    let movement_weight = mechanics.map_or(1.0, |m| m.movement) * opts.movement_response;
    let vibration_weight = mechanics.map_or(1.0, |m| m.vibration) * opts.vibration_response;
    let interest = if c.responsive_enabled {
        prev.responsive_interest
    } else {
        0.0
    };
    let activity = if p.contact.zone.key == "genital:clitoralglans" {
        let q = clamp(max(max(c.speed / 3.0, c.rhythm / 1.5), vib / 0.45));
        q * q
    } else if p.contact.zone.key == "genital:clitoralhood" {
        let q = clamp(c.speed / 3.0);
        0.72 * (q * q)
    } else {
        0.0
    };
    let receptivity = clamp(
        c.receptivity
            + (0.5 - 0.3 * activity) * interest
            + 0.2 * prev.spontaneous_desire
            + 0.15 * max(0.0, odor_warmth),
    );
    let erotic_context = clamp(c.sexual_context + 0.2 * c.intimacy + 0.5 * interest);
    let pressure_rhythm = load * clamp(c.rhythm / 1.5);
    let stimulation_pattern =
        clamp(0.3 * load + 0.65 * vib + 0.55 * movement + 0.55 * pressure_rhythm);
    let manual_drive = if genital {
        (0.65 * movement * movement_weight
            + 0.65 * p.gentle * movement_weight
            + 0.65 * pressure_rhythm * pressure_weight)
            * (1.0 - 0.8 * nociception)
            * (0.75 + 0.25 * wetness)
    } else {
        0.0
    };
    let direct_drive = manual_drive
        + r.direct
            * (0.35 * sa * pressure_weight
                + 0.25 * sa
                + 0.75 * vib * vibration_weight
                + 0.25 * movement * movement_weight
                + 0.35 * ct
                + 0.2 * pressure_rhythm * pressure_weight);
    let associative_drive = r.associative
        * clamp(erotic_context + 0.5 * max(0.0, profile.meaning))
        * (0.3 * sa
            + 0.6
                * (ct
                    + (if genital {
                        0.0
                    } else {
                        (1.0 - r.ct) * p.gentle
                    }))
            + 0.3 * vib);
    // Preserve the prior affective cue independently of perceived force.
    let intimacy_cue = clamp((0.72 * sa + 0.28 * ra + 0.4 * vib) * (1.0 - 0.55 * prediction));
    let affectionate_drive =
        0.35 * c.intimacy * (0.4 * intimacy_cue + 0.6 * ct) * min(1.0, r.associative / 0.65);
    let gain = if c.force > 0.0 {
        zone_gain
            * regional_weight
            * profile.preference
            * c.erotic_gain
            * (c.resonance / (1.0 - 0.35 * activity))
            * (1.0 + interest * (1.0 - activity))
            * (1.0 - 0.1 * m.erotic_adapt)
    } else {
        0.0
    };
    let raw_physical = readiness.factor * gain * direct_drive;
    let raw_meaning = gain * (associative_drive + affectionate_drive);
    let saturation = max(1.0, raw_physical + raw_meaning);
    let physical_drive = raw_physical / saturation;
    let meaning_drive = raw_meaning / saturation;
    let erotic_drive = clamp(physical_drive + meaning_drive);
    let genital_reflex = if c.force > 0.0 && genital {
        clamp(
            mechanics.map_or(1.0, |m| m.reflex)
                * c.neural_integrity
                * c.genital_responsiveness
                * (0.25 * load + 0.9 * vib + 0.15 * movement + 0.15 * pressure_rhythm)
                * (1.0 - 0.8 * nociception)
                * (1.0 - 0.15 * stress),
        )
    } else {
        0.0
    };
    let body_factor_base = (1.0 - 0.5 * local_discomfort)
        * (0.4 + 0.6 * receptivity)
        * (1.0 - 0.25 * stress)
        * (1.0 - 0.8 * nociception)
        * (1.0 - 0.2 * effective_inhibition);
    let body_factor = body_factor_base
        * zone_response::ceiling_scale(
            (physical_drive + meaning_drive) * body_factor_base,
            profile.max_response,
        );
    let body_physical = physical_drive * body_factor;
    let body_meaning = meaning_drive * body_factor;
    let central_body = clamp(body_physical + body_meaning);
    let sexual_body = max(genital_reflex, central_body);
    let appraisal = clamp(
        0.45 + 0.25 * max(0.0, valence)
            + 0.15 * trust
            + 0.15 * (receptivity + activity * (0.6 - receptivity))
            - 0.35 * stress
            - 0.7 * threat
            - 0.7 * nociception
            - 0.4 * max(0.0, -valence)
            - 0.35 * max(0.0, -profile.meaning),
    );
    let pelvic = matches!(c.region, Region::Genital | Region::Anus | Region::Rectum);
    let inhibition_factor =
        min(1.0, (1.0 - c.inhibition) / (1.0 - 0.2 * activity)) * (1.0 - profile.inhibition);
    let receptivity_factor = receptivity + activity * (c.receptivity / 0.6 - c.receptivity);
    let context_factor = 1.0 - 0.6 * activity * (1.0 - clamp(c.sexual_context + 0.2 * c.intimacy));
    let capture = if genital && c.wanted {
        0.6 + 0.1 * vib * clamp(prev.arousal_level)
    } else {
        0.6
    };
    let touch_attention = attention + (1.0 - attention) * capture * intensity;
    let voluntary = attention * (1.0 - capture * intensity);
    let subjective_base = (1.0 - 0.35 * c.fatigue * voluntary)
        * receptivity_factor
        * context_factor
        * (appraisal / (1.0 - 0.3 * activity))
        * (1.0 + 0.25 * prev.sexual_body)
        * (if pelvic {
            0.85 + 0.3 * c.pelvic_function
        } else {
            1.0
        });
    let subjective_scale = zone_response::ceiling_scale(
        (physical_drive + meaning_drive) * subjective_base,
        profile.max_response,
    );
    let subjective_factor = subjective_base * subjective_scale * inhibition_factor;
    let subjective_physical = physical_drive * subjective_factor;
    let subjective_meaning = meaning_drive * subjective_factor;
    let subjective_before_inhibition =
        subjective_scale * (physical_drive + meaning_drive) * subjective_base;
    let total = subjective_physical + subjective_meaning;
    let sexual_subjective = touch_attention
        * min(
            profile.max_response,
            clamp(total) * (1.0 + 0.35 * c.variability * fluctuation),
        )
        * (1.0 - 0.8 * local_discomfort);
    let final_share = if total > 0.0 {
        sexual_subjective / total
    } else {
        0.0
    };
    let interest_target = if c.responsive_enabled && c.wanted && c.force > 0.0 {
        clamp(
            c.attraction
                * trust
                * (1.0 - c.desire_damping)
                * (1.0 - 0.5 * c.fatigue)
                * (1.0 - 0.3 * stress)
                * (1.0 - local_discomfort)
                * (1.0 - effective_inhibition)
                * (1.0 - threat)
                * (1.0 - nociception)
                * (0.8 * max(0.0, valence)
                    + 0.5 * prev.sexual_subjective
                    + 0.35 * prev.genital_response),
        )
    } else {
        0.0
    };
    let cold = clamp((30.0 - c.temp) / 12.0);
    let goosebumps = if hairy && c.force > 0.0 {
        clamp(
            0.35 * cold
                + 0.45 * novelty
                + 0.35 * threat
                + 0.25 * ct * c.intimacy
                + 0.25 * knismesis,
        )
    } else {
        0.0
    };
    ContactOut {
        contact_processing: ContactProcessing {
            zone: p.contact.zone,
            ty: p.contact.ty,
            profile: *profile,
            gain,
            raw_physical,
            raw_meaning,
            saturation,
            direct_drive,
            associative_drive,
            body_factor,
            subjective_factor,
            readiness,
            readiness_discomfort,
            effective_inhibition,
            inhibition_factor,
            physical: physical_drive,
            mental: meaning_drive,
            body_physical,
            body_meaning,
            subjective_physical,
            subjective_meaning,
            subjective_before_inhibition,
            subjective_after_inhibition: subjective_physical + subjective_meaning,
            final_subjective_physical: subjective_physical * final_share,
            final_subjective_meaning: subjective_meaning * final_share,
            appraisal,
            attention: touch_attention,
            genital_reflex,
            local_load,
            post_discomfort,
            soreness,
        },
        region: c.region,
        name: r.name,
        pressure,
        sa,
        ra,
        vib,
        ct,
        nociception,
        local_discomfort,
        intensity,
        novelty,
        tickle,
        knismesis,
        gargalesis,
        hair,
        comfort,
        valence,
        arousal,
        threat,
        sexual_body,
        sexual_subjective,
        genital_reflex,
        central_body,
        manual_drive,
        stimulation_pattern,
        interest_target,
        effective_receptivity: receptivity,
        erotic_drive,
        direct_drive,
        associative_drive,
        erotic_context,
        erotic_adapt: m.erotic_adapt,
        goosebumps,
        localization_sigma_mm: r.sigma / (0.5 + 0.5 * max(0.01, intensity)),
        withdraw: clamp(max(nociception, threat * 0.9)),
        orient: novelty,
        relax: clamp(valence * (1.0 - threat)),
        input: Normal::default(),
        key: String::new(),
    }
}
