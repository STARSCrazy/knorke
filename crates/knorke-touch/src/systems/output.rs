//! System: result of a step (JS `systems/output.js`, `state.last`), plus [`Output::flatten`]
//! that lists every value under its JS path for comparison with the reference.

use super::autonomic::Autonomic;
use super::contacts::{ContactOut, ContactProcessing, Dynamics, StepEvent};
use crate::data::Region;
use crate::params::Normal;
use crate::state::{Climax, CyclePhase, Ingredients, Recovery, SourceSignals};
use knorke_math::dynamics::Dwell;
use std::collections::BTreeMap;

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Previous {
    pub body: f64,
    pub subjective: f64,
    pub genital: f64,
}

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TargetValues {
    pub body: f64,
    pub subjective: f64,
    pub interest: f64,
    pub valence: f64,
}

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SourceTargets {
    pub subjective: f64,
    pub body: f64,
    pub interest: f64,
}

/// JS `calculation` (its `contacts` list is derived from [`Output::contacts`]).
#[allow(missing_docs)]
#[derive(Clone, Debug)]
pub struct Calculation {
    pub context: Normal,
    pub previous: Previous,
    pub targets: TargetValues,
    pub sources: SourceTargets,
}

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Regulation {
    pub soothing: f64,
    pub stress_trace: f64,
    pub reward_trace: f64,
}

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Physiology {
    pub vascular: f64,
    pub engorgement: f64,
    pub lubrication: f64,
    pub plateau_memory: f64,
    pub local_sensitivity: f64,
    pub local_discomfort: f64,
    pub retained_activation: f64,
}

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SourcesSummary {
    pub signals: SourceSignals,
    pub sensory: f64,
    pub mental: f64,
    pub combined: f64,
    pub subjective_target: f64,
    pub body_target: f64,
    pub attention: f64,
    pub valence: f64,
    pub threat: f64,
}

#[allow(missing_docs)]
#[derive(Clone, Copy, Debug)]
pub struct MotorIntent {
    pub region: Region,
    pub withdraw: f64,
    pub orient: f64,
    pub relax: f64,
}

/// Result of one step (JS `state.last`).
#[allow(missing_docs)]
#[derive(Clone, Debug)]
pub struct Output {
    pub events: Vec<StepEvent>,
    pub calculation: Calculation,
    pub time: f64,
    pub intensity: f64,
    pub valence: f64,
    pub arousal: f64,
    pub threat: f64,
    pub nociception: f64,
    pub ct: f64,
    pub tickle: f64,
    pub orient: f64,
    pub withdraw: f64,
    pub action: &'static str,
    pub contacts: Vec<ContactOut>,
    pub autonomic: Autonomic,
    pub dynamics: Dynamics,
    pub regulation: Regulation,
    pub sexual_body: f64,
    pub sexual_subjective: f64,
    pub arousal_level: f64,
    pub arousal_build: f64,
    pub physiology: Physiology,
    pub sources: SourcesSummary,
    pub local_sensitivity_by_site: BTreeMap<String, f64>,
    pub local_load_by_site: BTreeMap<String, f64>,
    pub soreness_dose_by_site: BTreeMap<String, f64>,
    pub genital_direct: f64,
    pub genital_central: f64,
    pub spontaneous_desire: f64,
    pub responsive_interest: f64,
    pub cycle: Dwell<CyclePhase, f64>,
    pub recovery: Recovery,
    pub genital_response: f64,
    pub climax: Climax,
    pub orgasm_event: bool,
    pub motor_intent: Option<MotorIntent>,
}

/// A flattened output value.
#[derive(Clone, Debug, PartialEq)]
pub enum Flat {
    /// Number.
    Num(f64),
    /// Boolean.
    Bool(bool),
    /// String.
    Str(String),
    /// `null`.
    Null,
}

struct W {
    out: Vec<(String, Flat)>,
    path: String,
}

impl W {
    fn at(&mut self, key: &str, f: impl FnOnce(&mut W)) {
        let len = self.path.len();
        if !self.path.is_empty() {
            self.path.push('.');
        }
        self.path.push_str(key);
        f(self);
        self.path.truncate(len);
    }
    fn val(&mut self, key: &str, v: Flat) {
        self.at(key, |w| w.out.push((w.path.clone(), v)));
    }
    fn n(&mut self, key: &str, v: f64) {
        self.val(key, Flat::Num(v));
    }
    fn b(&mut self, key: &str, v: bool) {
        self.val(key, Flat::Bool(v));
    }
    fn s(&mut self, key: &str, v: &str) {
        self.val(key, Flat::Str(v.to_string()));
    }
    /// Emits only if present (JS: key absent while undefined).
    fn on(&mut self, key: &str, v: Option<f64>) {
        if let Some(v) = v {
            self.n(key, v);
        }
    }
    fn map(&mut self, key: &str, m: &BTreeMap<String, f64>) {
        self.at(key, |w| {
            for (k, v) in m {
                w.n(k, *v);
            }
        });
    }
}

fn processing(w: &mut W, p: &ContactProcessing) {
    w.s("zone", p.zone.key);
    w.s("type", p.ty.key());
    w.at("profile", |w| {
        let f = &p.profile;
        w.n("overloadRecoverySeconds", f.overload_recovery_seconds);
        w.n("pressureLimit", f.pressure_limit);
        w.n("pressurePreference", f.pressure_preference);
        w.n("vibrationLimit", f.vibration_limit);
        w.n("overloadSeconds", f.overload_seconds);
        w.n("threshold", f.threshold);
        w.n("idealLow", f.ideal_low);
        w.n("idealHigh", f.ideal_high);
        w.n("maxResponse", f.max_response);
        w.n("inhibition", f.inhibition);
        w.n("meaning", f.meaning);
        w.n("preference", f.preference);
        w.n("sensitivity", f.sensitivity);
        w.val("wanted", f.wanted.map_or(Flat::Null, Flat::Bool));
    });
    w.n("gain", p.gain);
    w.n("rawPhysical", p.raw_physical);
    w.n("rawMeaning", p.raw_meaning);
    w.n("saturation", p.saturation);
    w.n("directDrive", p.direct_drive);
    w.n("associativeDrive", p.associative_drive);
    w.n("bodyFactor", p.body_factor);
    w.n("subjectiveFactor", p.subjective_factor);
    w.at("readiness", |w| {
        let r = &p.readiness;
        w.n("activation", r.activation);
        w.n("threshold", r.threshold);
        w.n("idealLow", r.ideal_low);
        w.n("idealHigh", r.ideal_high);
        w.n("maxResponse", r.max_response);
        w.n("moisture", r.moisture);
        w.n("thresholdFactor", r.threshold_factor);
        w.n("idealFactor", r.ideal_factor);
        w.n("factor", r.factor);
        w.b("withinIdeal", r.within_ideal);
    });
    w.n("readinessDiscomfort", p.readiness_discomfort);
    w.n("effectiveInhibition", p.effective_inhibition);
    w.n("inhibitionFactor", p.inhibition_factor);
    w.n("physical", p.physical);
    w.n("mental", p.mental);
    w.n("bodyPhysical", p.body_physical);
    w.n("bodyMeaning", p.body_meaning);
    w.n("subjectivePhysical", p.subjective_physical);
    w.n("subjectiveMeaning", p.subjective_meaning);
    w.n("subjectiveBeforeInhibition", p.subjective_before_inhibition);
    w.n("subjectiveAfterInhibition", p.subjective_after_inhibition);
    w.n("finalSubjectivePhysical", p.final_subjective_physical);
    w.n("finalSubjectiveMeaning", p.final_subjective_meaning);
    w.n("appraisal", p.appraisal);
    w.n("attention", p.attention);
    w.n("genitalReflex", p.genital_reflex);
    w.n("localLoad", p.local_load);
    w.n("postDiscomfort", p.post_discomfort);
    w.n("soreness", p.soreness);
}

fn contact(w: &mut W, c: &ContactOut) {
    w.at("contactProcessing", |w| {
        processing(w, &c.contact_processing)
    });
    w.s("region", c.region.key());
    w.s("name", c.name);
    for (k, v) in [
        ("pressure", c.pressure),
        ("sa", c.sa),
        ("ra", c.ra),
        ("vib", c.vib),
        ("ct", c.ct),
        ("nociception", c.nociception),
        ("localDiscomfort", c.local_discomfort),
        ("intensity", c.intensity),
        ("novelty", c.novelty),
        ("tickle", c.tickle),
        ("knismesis", c.knismesis),
        ("gargalesis", c.gargalesis),
        ("hair", c.hair),
        ("comfort", c.comfort),
        ("valence", c.valence),
        ("arousal", c.arousal),
        ("threat", c.threat),
        ("sexualBody", c.sexual_body),
        ("sexualSubjective", c.sexual_subjective),
        ("genitalReflex", c.genital_reflex),
        ("centralBody", c.central_body),
        ("manualDrive", c.manual_drive),
        ("stimulationPattern", c.stimulation_pattern),
        ("interestTarget", c.interest_target),
        ("effectiveReceptivity", c.effective_receptivity),
        ("eroticDrive", c.erotic_drive),
        ("directDrive", c.direct_drive),
        ("associativeDrive", c.associative_drive),
        ("eroticContext", c.erotic_context),
        ("eroticAdapt", c.erotic_adapt),
        ("goosebumps", c.goosebumps),
        ("localizationSigmaMm", c.localization_sigma_mm),
        ("withdraw", c.withdraw),
        ("orient", c.orient),
        ("relax", c.relax),
    ] {
        w.n(k, v);
    }
}

fn signals(w: &mut W, s: &SourceSignals) {
    w.n("visual", s.visual);
    w.n("audio", s.audio);
    w.n("odor", s.odor);
    w.n("fantasy", s.fantasy);
    w.n("memory", s.memory);
    w.n("anticipation", s.anticipation);
    w.n("wetSound", s.wet_sound);
}

fn ingredients(w: &mut W, i: &Ingredients) {
    w.b("physicalOrgasmSupported", i.physical_orgasm_supported);
    w.n("subjective", i.subjective);
    w.n("body", i.body);
    w.n("genital", i.genital);
    w.n("directStimulation", i.direct_stimulation);
    w.n("manualStimulation", i.manual_stimulation);
    w.n("vibration", i.vibration);
    w.n("pattern", i.pattern);
    w.n("inhibition", i.inhibition);
    w.n("sourceDrive", i.source_drive);
    w.at("sourceSignals", |w| signals(w, &i.source_signals));
    w.n("attention", i.attention);
    w.n("threat", i.threat);
    w.n("pain", i.pain);
    w.n("threshold", i.threshold);
    w.n("activation", i.activation);
    w.b("enabled", i.enabled);
    w.val(
        "buildSeconds",
        i.build_seconds.map_or(Flat::Null, Flat::Num),
    );
    w.n("charge", i.charge);
    w.b("blocked", i.blocked);
    w.on("localDiscomfort", i.local_discomfort);
    w.on("edgeCredit", i.edge_credit);
    w.on("tension", i.tension);
    if let Some(c) = i.committed {
        w.b("committed", c);
    }
    w.on("time", i.time);
}

fn opt_ingredients(w: &mut W, key: &str, i: &Option<Ingredients>) {
    match i {
        Some(i) => w.at(key, |w| ingredients(w, i)),
        None => w.val(key, Flat::Null),
    }
}

fn climax(w: &mut W, e: &Climax, orgasm_event: bool) {
    w.s("phase", e.phase.key());
    w.n("charge", e.charge);
    w.n("count", e.count);
    w.n("remaining", e.remaining);
    w.val(
        "lastEventTime",
        e.last_event_time.map_or(Flat::Null, Flat::Num),
    );
    w.n("proximity", e.proximity);
    w.n("intensity", e.intensity);
    w.n("peakIntensity", e.peak_intensity);
    w.n("activation", e.activation);
    opt_ingredients(w, "ingredients", &e.ingredients);
    opt_ingredients(w, "triggerIngredients", &e.trigger_ingredients);
    w.n("tension", e.tension);
    w.n("edgeCredit", e.edge_credit);
    w.b("edgeArmed", e.edge_armed);
    w.n("idleSeconds", e.idle_seconds);
    w.n("holdCredit", e.hold_credit);
    w.b("committed", e.committed);
    w.n("commitRemaining", e.commit_remaining);
    if let Some(f) = &e.experience_factors {
        w.at("experienceFactors", |w| {
            w.n("presence", f.presence);
            w.n("energy", f.energy);
            w.n("damping", f.damping);
            w.n("pelvicFunction", f.pelvic_function);
        });
    }
    w.on("threshold", e.threshold);
    w.on("recoverySeconds", e.recovery_seconds);
    w.on("plateauCeiling", e.plateau_ceiling);
    if let Some(b) = e.activation_threshold_met {
        w.b("activationThresholdMet", b);
    }
    w.on("buildRate", e.build_rate);
    if let Some(s) = e.commit_source {
        w.s("commitSource", s.key());
    }
    if let Some(i) = &e.commit_ingredients {
        w.at("commitIngredients", |w| ingredients(w, i));
    }
    w.on("episodeVariation", e.episode_variation);
    w.on("duration", e.duration);
    w.on("envelopeDecay", e.envelope_decay);
    w.on("motorDelay", e.motor_delay);
    if let Some(f) = &e.intensity_factors {
        w.at("intensityFactors", |w| {
            w.n("presence", f.presence);
            w.n("energy", f.energy);
            w.n("damping", f.damping);
            w.n("pelvicFunction", f.pelvic_function);
            w.n("plateau", f.plateau);
            w.n("tension", f.tension);
            w.n("edgeCredit", f.edge_credit);
            w.n("holdCredit", f.hold_credit);
            w.n("extraSites", f.extra_sites);
            w.n("mentalContext", f.mental_context);
            w.n("lubrication", f.lubrication);
            w.n("raw", f.raw);
        });
    }
    if let Some(b) = e.motor_active {
        w.b("motorActive", b);
    }
    w.b("orgasmEvent", orgasm_event);
}

impl Output {
    /// Every value under its JS path (`climax.ingredients.charge`, `contacts.0.valence`),
    /// except the echoed inputs `contacts.*.input`, `calculation.context` and
    /// `climax.commitInput`.
    pub fn flatten(&self) -> Vec<(String, Flat)> {
        let mut w = W {
            out: Vec::with_capacity(512),
            path: String::new(),
        };
        w.at("events", |w| {
            for (i, e) in self.events.iter().enumerate() {
                let StepEvent::LocalOverload { site, load, time } = e;
                w.at(&i.to_string(), |w| {
                    w.s("type", "local-overload");
                    w.s("site", site);
                    w.n("load", *load);
                    w.n("time", *time);
                });
            }
        });
        w.at("calculation", |w| {
            let c = &self.calculation;
            w.at("previous", |w| {
                w.n("body", c.previous.body);
                w.n("subjective", c.previous.subjective);
                w.n("genital", c.previous.genital);
            });
            w.at("targets", |w| {
                w.n("body", c.targets.body);
                w.n("subjective", c.targets.subjective);
                w.n("interest", c.targets.interest);
                w.n("valence", c.targets.valence);
            });
            w.at("sources", |w| {
                w.n("subjective", c.sources.subjective);
                w.n("body", c.sources.body);
                w.n("interest", c.sources.interest);
            });
            w.at("contacts", |w| {
                for (i, k) in self.contacts.iter().enumerate() {
                    w.at(&i.to_string(), |w| {
                        w.s("site", &k.key);
                        processing(w, &k.contact_processing);
                        w.n("subjective", k.sexual_subjective);
                        w.n("body", k.central_body);
                    });
                }
            });
            w.at("rules", |w| {
                w.s("pool", "max-per-site; bounded-across-sites");
                w.s("step", "read-t;commit-t+dt");
            });
        });
        w.n("time", self.time);
        w.n("intensity", self.intensity);
        w.n("valence", self.valence);
        w.n("arousal", self.arousal);
        w.n("threat", self.threat);
        w.n("nociception", self.nociception);
        w.n("ct", self.ct);
        w.n("tickle", self.tickle);
        w.n("orient", self.orient);
        w.n("withdraw", self.withdraw);
        w.s("action", self.action);
        w.at("contacts", |w| {
            for (i, c) in self.contacts.iter().enumerate() {
                w.at(&i.to_string(), |w| contact(w, c));
            }
        });
        w.at("autonomic", |w| {
            let a = &self.autonomic;
            w.n("sympathetic", a.sympathetic);
            w.n("parasympathetic", a.parasympathetic);
            w.n("heartDrive", a.heart_drive);
            w.n("breathDrive", a.breath_drive);
            w.n("muscleTension", a.muscle_tension);
            w.n("goosebumps", a.goosebumps);
            w.at("goosebumpsByRegion", |w| {
                for r in Region::ALL {
                    w.n(r.key(), a.goosebumps_by_region[r as usize]);
                }
            });
        });
        w.at("dynamics", |w| {
            w.n("attention", self.dynamics.attention);
            w.n("bodyWave", self.dynamics.body_wave);
            w.s("cause", self.dynamics.cause);
            w.s("phase", self.dynamics.phase);
        });
        w.at("regulation", |w| {
            w.n("soothing", self.regulation.soothing);
            w.n("stressTrace", self.regulation.stress_trace);
            w.n("rewardTrace", self.regulation.reward_trace);
        });
        w.n("sexualBody", self.sexual_body);
        w.n("sexualSubjective", self.sexual_subjective);
        w.n("arousalLevel", self.arousal_level);
        w.n("arousalBuild", self.arousal_build);
        w.at("physiology", |w| {
            let p = &self.physiology;
            w.n("vascular", p.vascular);
            w.n("engorgement", p.engorgement);
            w.n("lubrication", p.lubrication);
            w.n("plateauMemory", p.plateau_memory);
            w.n("localSensitivity", p.local_sensitivity);
            w.n("localDiscomfort", p.local_discomfort);
            w.n("retainedActivation", p.retained_activation);
        });
        w.at("sources", |w| {
            let s = &self.sources;
            w.at("signals", |w| signals(w, &s.signals));
            w.n("sensory", s.sensory);
            w.n("mental", s.mental);
            w.n("combined", s.combined);
            w.n("subjectiveTarget", s.subjective_target);
            w.n("bodyTarget", s.body_target);
            w.n("attention", s.attention);
            w.n("valence", s.valence);
            w.n("threat", s.threat);
        });
        w.map("localSensitivityBySite", &self.local_sensitivity_by_site);
        w.map("localLoadBySite", &self.local_load_by_site);
        w.map("sorenessDoseBySite", &self.soreness_dose_by_site);
        w.n("genitalDirect", self.genital_direct);
        w.n("genitalCentral", self.genital_central);
        w.n("spontaneousDesire", self.spontaneous_desire);
        w.at("desire", |w| {
            w.n("spontaneous", self.spontaneous_desire);
            w.n("responsive", self.responsive_interest);
        });
        w.at("cycle", |w| {
            w.s("phase", self.cycle.phase.key());
            w.s("candidate", self.cycle.candidate.key());
            w.n("candidateAge", self.cycle.candidate_age);
            w.n("phaseAge", self.cycle.phase_age);
        });
        w.at("recovery", |w| {
            w.b("active", self.recovery.active);
            w.n("remaining", self.recovery.remaining);
            w.n("duration", self.recovery.duration);
            w.n("retention", self.recovery.retention);
        });
        w.n("responsiveInterest", self.responsive_interest);
        w.n("genitalResponse", self.genital_response);
        w.at("climax", |w| climax(w, &self.climax, self.orgasm_event));
        match &self.motor_intent {
            Some(m) => w.at("motorIntent", |w| {
                w.s("region", m.region.key());
                w.n("withdraw", m.withdraw);
                w.n("orient", m.orient);
                w.n("relax", m.relax);
            }),
            None => w.val("motorIntent", Flat::Null),
        }
        w.out
    }
}
