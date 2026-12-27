//! Input parameters (JS `input.js`: `defaults`, `normalize`, `contactFields`, `globalKeys`).
//!
//! JS passes loose objects; here a [`Params`] holds every key as `Option` (`None` = key
//! absent) and a [`Normal`] is the normalized, complete record (`normalize({...defaults, ...c})`).
//! One table below defines name, type, default and whether the key is per contact.

use crate::data::{ContactType, GenitalZone, Region};
use crate::error::StepError;
use crate::math::{clamp, clamp_to};
use crate::zone_profiles::ZoneProfiles;
use knorke_types::{Reader, SnapshotError, Writer};

/// One loose parameter value (what a JS object property may hold).
#[derive(Clone, Debug, PartialEq)]
pub enum ParamValue {
    /// Number.
    Num(f64),
    /// Boolean.
    Bool(bool),
    /// String.
    Str(String),
    /// `null`.
    Null,
    /// `zoneProfiles` object.
    Profiles(ZoneProfiles),
}

/// A field type of the parameter table.
pub trait Field: Sized + Clone + PartialEq {
    /// From a loose value; `None` if the type does not fit.
    fn from_param(v: ParamValue) -> Option<Self>;
    /// Snapshot write.
    fn put(&self, w: &mut Writer<'_>);
    /// Snapshot read.
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError>;
}

impl Field for f64 {
    fn from_param(v: ParamValue) -> Option<Self> {
        match v {
            ParamValue::Num(n) => Some(n),
            _ => None,
        }
    }
    fn put(&self, w: &mut Writer<'_>) {
        w.put(self);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        r.get()
    }
}

impl Field for bool {
    fn from_param(v: ParamValue) -> Option<Self> {
        match v {
            ParamValue::Bool(b) => Some(b),
            _ => None,
        }
    }
    fn put(&self, w: &mut Writer<'_>) {
        w.put(self);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        r.get()
    }
}

impl Field for Option<f64> {
    fn from_param(v: ParamValue) -> Option<Self> {
        match v {
            ParamValue::Num(n) => Some(Some(n)),
            ParamValue::Null => Some(None),
            _ => None,
        }
    }
    fn put(&self, w: &mut Writer<'_>) {
        w.put(self);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        r.get()
    }
}

impl Field for Option<String> {
    fn from_param(v: ParamValue) -> Option<Self> {
        match v {
            ParamValue::Str(s) => Some(Some(s)),
            ParamValue::Null => Some(None),
            _ => None,
        }
    }
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.is_some());
        if let Some(s) = self {
            put_str(w, s);
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(if r.get::<bool>()? {
            Some(get_str(r)?)
        } else {
            None
        })
    }
}

macro_rules! enum_field {
    ($t:ty, $what:literal) => {
        impl Field for $t {
            fn from_param(v: ParamValue) -> Option<Self> {
                match v {
                    ParamValue::Str(s) => <$t>::from_key(&s),
                    _ => None,
                }
            }
            fn put(&self, w: &mut Writer<'_>) {
                w.put(&(*self as u8));
            }
            fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
                <$t>::from_index(r.get()?).ok_or(SnapshotError::Invalid($what))
            }
        }
    };
}
enum_field!(Region, "knorke.touch: unknown region");
enum_field!(GenitalZone, "knorke.touch: unknown genital zone");
enum_field!(ContactType, "knorke.touch: unknown contact type");

impl Field for ZoneProfiles {
    fn from_param(v: ParamValue) -> Option<Self> {
        match v {
            ParamValue::Profiles(p) => Some(p),
            _ => None,
        }
    }
    fn put(&self, w: &mut Writer<'_>) {
        self.save(w);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        ZoneProfiles::load(r)
    }
}

/// Writes a length-prefixed UTF-8 string.
pub(crate) fn put_str(w: &mut Writer<'_>, s: &str) {
    w.put_len(s.len());
    w.put_bytes(s.as_bytes());
}

/// Reads a string written by [`put_str`].
pub(crate) fn get_str(r: &mut Reader<'_>) -> Result<String, SnapshotError> {
    let n = r.get_len()?;
    let bytes = r.take(n)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| SnapshotError::Invalid("knorke.touch: string"))
}

macro_rules! params {
    ($($js:literal $field:ident : $t:ty = $default:expr, $contact:literal;)+) => {
        /// Loose parameters: every key optional (`None` = absent in the JS object).
        #[derive(Clone, Debug, Default, PartialEq)]
        #[allow(missing_docs)]
        pub struct Params { $(pub $field: Option<$t>,)+ }

        /// Normalized parameters (complete; JS `normalize` result).
        #[derive(Clone, Debug, PartialEq)]
        #[allow(missing_docs)]
        pub struct Normal { $(pub $field: $t,)+ }

        impl Default for Normal {
            /// JS `defaults`.
            fn default() -> Self {
                Self { $($field: $default,)+ }
            }
        }

        impl Params {
            /// Sets the key `js` (JS name) from a loose value.
            pub fn set(&mut self, js: &str, v: ParamValue) -> Result<(), StepError> {
                match js {
                    $($js => {
                        self.$field = Some(<$t as Field>::from_param(v)
                            .ok_or_else(|| StepError::invalid(js))?);
                    })+
                    _ => return Err(StepError::unknown_key(js)),
                }
                Ok(())
            }

            /// `{...self, ...over}`.
            pub fn merged(&self, over: &Params) -> Params {
                Params { $($field: over.$field.clone().or_else(|| self.$field.clone()),)+ }
            }

            /// Only the global (non-contact) keys of `self`.
            pub fn globals(&self) -> Params {
                Params { $($field: if $contact { None } else { self.$field.clone() },)+ }
            }

            /// JS legacy rule: a global key that all contacts share with the same value.
            pub fn common_globals(contacts: &[Params]) -> Params {
                let mut out = Params::default();
                if let Some(first) = contacts.first() {
                    $(if !$contact {
                        if let Some(v) = &first.$field {
                            if contacts.iter().all(|c| c.$field.as_ref() == Some(v)) {
                                out.$field = Some(v.clone());
                            }
                        }
                    })+
                }
                out
            }
        }

        impl Normal {
            /// `{...self, ...p}` (not yet validated).
            pub fn overlay(&self, p: &Params) -> Normal {
                Normal { $($field: p.$field.clone().unwrap_or_else(|| self.$field.clone()),)+ }
            }

            /// JS `explicit[key] ?? common[key] ?? previous[key]` for the global keys; contact
            /// keys from `defaults` (context = `normalize(globals)`).
            pub fn context_from(explicit: &Params, common: &Params, previous: &Normal) -> Normal {
                let d = Normal::default();
                Normal { $($field: if $contact { d.$field } else {
                    explicit.$field.clone().or_else(|| common.$field.clone())
                        .unwrap_or_else(|| previous.$field.clone())
                },)+ }
            }

            pub(crate) fn save(&self, w: &mut Writer<'_>) {
                $(Field::put(&self.$field, w);)+
            }

            pub(crate) fn load(r: &mut Reader<'_>) -> Result<Normal, SnapshotError> {
                Ok(Normal { $($field: <$t as Field>::get(r)?,)+ })
            }

            /// Numeric fields as (JS name, value), for output and tests.
            pub fn visit(&self, mut f: impl FnMut(&'static str, ParamValue)) {
                $(f($js, to_value(&self.$field));)+
            }
        }
    };
}

fn to_value<T: Clone + 'static>(v: &T) -> ParamValue {
    let any: &dyn core::any::Any = v;
    if let Some(n) = any.downcast_ref::<f64>() {
        ParamValue::Num(*n)
    } else if let Some(b) = any.downcast_ref::<bool>() {
        ParamValue::Bool(*b)
    } else if let Some(o) = any.downcast_ref::<Option<f64>>() {
        o.map_or(ParamValue::Null, ParamValue::Num)
    } else if let Some(o) = any.downcast_ref::<Option<String>>() {
        o.clone().map_or(ParamValue::Null, ParamValue::Str)
    } else if let Some(r) = any.downcast_ref::<Region>() {
        ParamValue::Str(r.key().into())
    } else if let Some(g) = any.downcast_ref::<GenitalZone>() {
        ParamValue::Str(g.key().into())
    } else if let Some(c) = any.downcast_ref::<ContactType>() {
        ParamValue::Str(c.key().into())
    } else if let Some(p) = any.downcast_ref::<ZoneProfiles>() {
        ParamValue::Profiles(p.clone())
    } else {
        ParamValue::Null
    }
}

// Order = JS `defaults` key order. Last column: contact field (`contactFields`).
params! {
    "visualStimulus" visual_stimulus: f64 = 0.0, false;
    "audioStimulus" audio_stimulus: f64 = 0.0, false;
    "odorStimulus" odor_stimulus: f64 = 0.0, false;
    "fantasyStimulus" fantasy_stimulus: f64 = 0.0, false;
    "memoryStimulus" memory_stimulus: f64 = 0.0, false;
    "anticipationStimulus" anticipation_stimulus: f64 = 0.0, false;
    "visualPreference" visual_preference: f64 = 0.7, false;
    "audioPreference" audio_preference: f64 = 0.7, false;
    "odorPreference" odor_preference: f64 = 0.7, false;
    "mentalPreference" mental_preference: f64 = 0.55, false;
    "cueValence" cue_valence: f64 = 1.0, false;
    "wetSoundAttitude" wet_sound_attitude: f64 = 0.0, false;
    "odorValence" odor_valence: f64 = 0.5, false;
    "distraction" distraction: f64 = 0.0, false;
    "sourceWanted" source_wanted: bool = true, false;
    "mentalOrgasmEnabled" mental_orgasm_enabled: bool = false, false;
    "usePopulationPriors" use_population_priors: bool = false, false;
    "regionPreference" region_preference: Option<f64> = None, true;
    "contactType" contact_type: ContactType = ContactType::Auto, true;
    "zoneProfiles" zone_profiles: ZoneProfiles = ZoneProfiles::default(), false;
    "lubricant" lubricant: f64 = 0.0, true;
    "spontaneousDrive" spontaneous_drive: f64 = 0.0, false;
    "desireDamping" desire_damping: f64 = 0.0, false;
    "vascularCapacity" vascular_capacity: f64 = 1.0, false;
    "neuralIntegrity" neural_integrity: f64 = 1.0, false;
    "lubricationCapacity" lubrication_capacity: f64 = 1.0, false;
    "fatigue" fatigue: f64 = 0.0, false;
    "orgasmDamping" orgasm_damping: f64 = 0.0, false;
    "pelvicFunction" pelvic_function: f64 = 0.5, false;
    "pelvicTension" pelvic_tension: f64 = 0.0, false;
    "acuteTension" acute_tension: f64 = 0.0, false;
    "retainedActivation" retained_activation: f64 = 0.0, false;
    "postSensitivity" post_sensitivity: f64 = 0.5, false;
    "plateauDynamics" plateau_dynamics: f64 = 0.0, false;
    "region" region: Region = Region::Forearm, true;
    "genitalZone" genital_zone: GenitalZone = GenitalZone::Generic, true;
    "variability" variability: f64 = 0.6, false;
    "force" force: f64 = 0.4, true;
    "area" area: f64 = 4.0, true;
    "speed" speed: f64 = 3.0, true;
    "temp" temp: f64 = 32.0, true;
    "vibration" vibration: f64 = 0.0, true;
    "freq" freq: f64 = 250.0, true;
    "roughness" roughness: f64 = 0.05, true;
    "trust" trust: f64 = 0.8, false;
    "wanted" wanted: bool = true, true;
    "expected" expected: f64 = 0.8, true;
    "self" self_: bool = false, true;
    "prediction" prediction: f64 = 1.0, true;
    "stress" stress: f64 = 0.2, false;
    "sensitivity" sensitivity: f64 = 1.0, true;
    "rhythm" rhythm: f64 = 0.0, true;
    "intimacy" intimacy: f64 = 0.0, true;
    "resonance" resonance: f64 = 0.5, true;
    "tickleSensitivity" tickle_sensitivity: f64 = 1.0, true;
    "receptivity" receptivity: f64 = 0.6, false;
    "inhibition" inhibition: f64 = 0.2, false;
    "sexualContext" sexual_context: f64 = 0.0, false;
    "eroticGain" erotic_gain: f64 = 1.0, true;
    "orgasmEnabled" orgasm_enabled: bool = false, false;
    "orgasmThreshold" orgasm_threshold: f64 = 0.8, false;
    "recoverySeconds" recovery_seconds: f64 = 30.0, false;
    "genitalResponsiveness" genital_responsiveness: f64 = 0.7, false;
    "responsiveEnabled" responsive_enabled: bool = false, false;
    "attraction" attraction: f64 = 0.6, false;
    "orgasmPleasure" orgasm_pleasure: f64 = 0.7, false;
    "orgasmBuildSeconds" orgasm_build_seconds: f64 = 180.0, false;
    "orgasmDuration" orgasm_duration: f64 = 20.0, false;
    "site" site: Option<String> = None, true;
}

fn finite(v: f64, key: &str) -> Result<f64, StepError> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(StepError::invalid(key))
    }
}

/// JS `site` pattern `^([a-z]+)(-(left|right|front|back))?$`.
fn valid_site(s: &str) -> bool {
    let (base, side) = match s.split_once('-') {
        Some((b, side)) => (b, Some(side)),
        None => (s, None),
    };
    !base.is_empty()
        && base.bytes().all(|b| b.is_ascii_lowercase())
        && side.is_none_or(|x| matches!(x, "left" | "right" | "front" | "back"))
}

/// JS `normalize`: validates and clamps a complete record (idempotent).
pub fn normalize(mut n: Normal) -> Result<Normal, StepError> {
    if !n.lubricant.is_finite() || n.lubricant < 0.0 || n.lubricant > 1.0 {
        return Err(StepError::new(
            "knorke.touch.input.lubricant",
            "invalid lubricant value",
        ));
    }
    n.zone_profiles.validate()?;
    for (key, v) in [
        ("visualStimulus", &mut n.visual_stimulus),
        ("audioStimulus", &mut n.audio_stimulus),
        ("odorStimulus", &mut n.odor_stimulus),
        ("fantasyStimulus", &mut n.fantasy_stimulus),
        ("memoryStimulus", &mut n.memory_stimulus),
        ("anticipationStimulus", &mut n.anticipation_stimulus),
        ("visualPreference", &mut n.visual_preference),
        ("audioPreference", &mut n.audio_preference),
        ("odorPreference", &mut n.odor_preference),
        ("mentalPreference", &mut n.mental_preference),
        ("distraction", &mut n.distraction),
    ] {
        *v = clamp(finite(*v, key)?);
    }
    n.cue_valence = clamp_to(finite(n.cue_valence, "cueValence")?, -1.0, 1.0);
    n.wet_sound_attitude = clamp_to(finite(n.wet_sound_attitude, "wetSoundAttitude")?, -1.0, 1.0);
    n.odor_valence = clamp_to(finite(n.odor_valence, "odorValence")?, -1.0, 1.0);
    if let Some(p) = n.region_preference {
        n.region_preference = Some(clamp(finite(p, "regionPreference")?));
    }
    if let Some(site) = &n.site
        && !valid_site(site)
    {
        return Err(StepError::new(
            "knorke.touch.input.site",
            "invalid contact site",
        ));
    }
    for (key, v, lo, hi) in [
        ("spontaneousDrive", &mut n.spontaneous_drive, 0.0, 1.0),
        ("desireDamping", &mut n.desire_damping, 0.0, 1.0),
        ("vascularCapacity", &mut n.vascular_capacity, 0.0, 1.0),
        ("neuralIntegrity", &mut n.neural_integrity, 0.0, 1.0),
        ("lubricationCapacity", &mut n.lubrication_capacity, 0.0, 1.0),
        ("fatigue", &mut n.fatigue, 0.0, 1.0),
        ("orgasmDamping", &mut n.orgasm_damping, 0.0, 1.0),
        ("pelvicFunction", &mut n.pelvic_function, 0.0, 1.0),
        ("pelvicTension", &mut n.pelvic_tension, 0.0, 1.0),
        ("acuteTension", &mut n.acute_tension, 0.0, 1.0),
        ("retainedActivation", &mut n.retained_activation, 0.0, 1.0),
        ("postSensitivity", &mut n.post_sensitivity, 0.0, 1.0),
        ("plateauDynamics", &mut n.plateau_dynamics, 0.0, 1.0),
        ("variability", &mut n.variability, 0.0, 1.0),
        ("force", &mut n.force, 0.0, 30.0),
        ("area", &mut n.area, 0.1, 100.0),
        ("speed", &mut n.speed, 0.0, 40.0),
        ("temp", &mut n.temp, 18.0, 42.0),
        ("vibration", &mut n.vibration, 0.0, 1.0),
        ("freq", &mut n.freq, 1.0, 500.0),
        ("roughness", &mut n.roughness, 0.0, 1.0),
        ("trust", &mut n.trust, 0.0, 1.0),
        ("expected", &mut n.expected, 0.0, 1.0),
        ("prediction", &mut n.prediction, 0.0, 1.0),
        ("stress", &mut n.stress, 0.0, 1.0),
        ("sensitivity", &mut n.sensitivity, 0.25, 2.0),
        ("rhythm", &mut n.rhythm, 0.0, 6.0),
        ("intimacy", &mut n.intimacy, 0.0, 1.0),
        ("resonance", &mut n.resonance, 0.0, 1.0),
        ("tickleSensitivity", &mut n.tickle_sensitivity, 0.25, 2.0),
        ("receptivity", &mut n.receptivity, 0.0, 1.0),
        ("inhibition", &mut n.inhibition, 0.0, 1.0),
        ("sexualContext", &mut n.sexual_context, 0.0, 1.0),
        ("eroticGain", &mut n.erotic_gain, 0.0, 2.0),
        ("orgasmThreshold", &mut n.orgasm_threshold, 0.5, 0.95),
        ("recoverySeconds", &mut n.recovery_seconds, 5.0, 120.0),
        (
            "genitalResponsiveness",
            &mut n.genital_responsiveness,
            0.0,
            1.0,
        ),
        ("attraction", &mut n.attraction, 0.0, 1.0),
        ("orgasmPleasure", &mut n.orgasm_pleasure, 0.0, 1.0),
        (
            "orgasmBuildSeconds",
            &mut n.orgasm_build_seconds,
            15.0,
            1800.0,
        ),
        ("orgasmDuration", &mut n.orgasm_duration, 2.0, 40.0),
    ] {
        *v = clamp_to(finite(*v, key)?, lo, hi);
    }
    Ok(n)
}

/// JS `contactKey`: site or region, plus `:<zone>` for a non-generic genital zone.
pub fn contact_key(c: &Normal) -> String {
    let mut k = c.site.clone().unwrap_or_else(|| c.region.key().to_string());
    if c.region == Region::Genital && c.genital_zone != GenitalZone::Generic {
        k.push(':');
        k.push_str(c.genital_zone.key());
    }
    k
}
