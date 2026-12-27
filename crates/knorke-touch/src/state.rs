//! Model state (JS `state.js`): initial values and the snapshot format.
//!
//! JS keeps the state flat on the `Model` instance and forks it per step; here [`State`] is a
//! plain `Clone` value. The step computes on a copy and reads the start-of-step values from
//! the untouched original (JS `state._previous`).

use crate::params::Normal;
use knorke_math::dynamics::Dwell;
use knorke_types::{Reader, Snapshot, SnapshotError, SnapshotValue, Writer};
use std::collections::BTreeMap;

/// Implements `SnapshotValue` field by field.
macro_rules! snap_struct {
    ($t:ident { $($f:ident),+ $(,)? }) => {
        impl SnapshotValue for $t {
            fn put(&self, w: &mut Writer<'_>) {
                $(w.put(&self.$f);)+
            }
            fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
                Ok(Self { $($f: r.get()?,)+ })
            }
        }
    };
}

/// Implements `SnapshotValue` for a fieldless enum as `u8`.
macro_rules! snap_enum {
    ($t:ident, $what:literal, [$($v:ident),+]) => {
        impl SnapshotValue for $t {
            const MIN_ENCODED_LEN: usize = 1;
            fn put(&self, w: &mut Writer<'_>) {
                w.put(&(*self as u8));
            }
            fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
                const ALL: &[$t] = &[$($t::$v),+];
                ALL.get(r.get::<u8>()? as usize).copied().ok_or(SnapshotError::Invalid($what))
            }
        }
    };
}

impl SnapshotValue for Normal {
    fn put(&self, w: &mut Writer<'_>) {
        self.save(w);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Normal::load(r)
    }
}

/// String-keyed map (JS object with caller-defined keys, e.g. contact sites), sorted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SiteMap<T>(pub BTreeMap<String, T>);

impl<T: SnapshotValue> SnapshotValue for SiteMap<T> {
    fn put(&self, w: &mut Writer<'_>) {
        w.put_len(self.0.len());
        for (k, v) in &self.0 {
            crate::params::put_str(w, k);
            w.put(v);
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let n = r.get_len()?;
        r.check_len(n, 4)?;
        let mut m = BTreeMap::new();
        for _ in 0..n {
            let k = crate::params::get_str(r)?;
            m.insert(k, r.get()?);
        }
        Ok(SiteMap(m))
    }
}

impl<T: Copy + Default> SiteMap<T> {
    /// `map[key] || default`.
    pub fn at(&self, key: &str) -> T {
        self.0.get(key).copied().unwrap_or_default()
    }
}

/// Adaptation memory per site (JS `memory[k]`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct SiteMemory {
    pub adapt: f64,
    pub reference: f64,
    pub motion_reference: f64,
    pub vib_reference: f64,
    pub erotic_adapt: f64,
}
snap_struct!(SiteMemory {
    adapt,
    reference,
    motion_reference,
    vib_reference,
    erotic_adapt
});

/// Refractory recovery after an event (JS `recovery`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct Recovery {
    pub active: bool,
    pub remaining: f64,
    pub duration: f64,
    pub retention: f64,
}
snap_struct!(Recovery {
    active,
    remaining,
    duration,
    retention
});

/// Qualitative cycle phase (JS `cycle.phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum CyclePhase {
    Rest,
    Excitement,
    Plateau,
    Near,
    Orgasm,
    Resolution,
}
snap_enum!(
    CyclePhase,
    "knorke.touch: cycle phase",
    [Rest, Excitement, Plateau, Near, Orgasm, Resolution]
);

impl CyclePhase {
    /// JS key.
    pub fn key(self) -> &'static str {
        [
            "rest",
            "excitement",
            "plateau",
            "near",
            "orgasm",
            "resolution",
        ][self as usize]
    }
    /// German label (`dynamics.phase`).
    pub fn label(self) -> &'static str {
        [
            "Ruhezustand",
            "Erregungsphase",
            "Plateauphase",
            "Orgasmusnähe",
            "Orgasmusphase",
            "Rückbildungsphase",
        ][self as usize]
    }
}

/// Phase of the event automaton (JS `climax.phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum ClimaxPhase {
    Building,
    Orgasm,
    Recovery,
}
snap_enum!(
    ClimaxPhase,
    "knorke.touch: climax phase",
    [Building, Orgasm, Recovery]
);

impl ClimaxPhase {
    /// JS key.
    pub fn key(self) -> &'static str {
        ["building", "orgasm", "recovery"][self as usize]
    }
}

/// What committed the event (JS `commitSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum CommitSource {
    Touch,
    NonTouch,
}
snap_enum!(
    CommitSource,
    "knorke.touch: commit source",
    [Touch, NonTouch]
);

impl CommitSource {
    /// JS key.
    pub fn key(self) -> &'static str {
        ["touch", "nonTouch"][self as usize]
    }
}

/// Non-touch source signals (JS `sourceSignals`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct SourceSignals {
    pub visual: f64,
    pub audio: f64,
    pub odor: f64,
    pub fantasy: f64,
    pub memory: f64,
    pub anticipation: f64,
    pub wet_sound: f64,
}
snap_struct!(SourceSignals {
    visual,
    audio,
    odor,
    fantasy,
    memory,
    anticipation,
    wet_sound
});

/// Ingredients of the event automaton (JS `climax.ingredients`). The optional fields are
/// added later in the step (`annotateIngredients`, `time` on trigger), like in JS.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct Ingredients {
    pub physical_orgasm_supported: bool,
    pub subjective: f64,
    pub body: f64,
    pub genital: f64,
    pub direct_stimulation: f64,
    pub manual_stimulation: f64,
    pub vibration: f64,
    pub pattern: f64,
    pub inhibition: f64,
    pub source_drive: f64,
    pub source_signals: SourceSignals,
    pub attention: f64,
    pub threat: f64,
    pub pain: f64,
    pub threshold: f64,
    pub activation: f64,
    pub enabled: bool,
    pub build_seconds: Option<f64>,
    pub charge: f64,
    pub blocked: bool,
    pub local_discomfort: Option<f64>,
    pub edge_credit: Option<f64>,
    pub tension: Option<f64>,
    pub committed: Option<bool>,
    pub time: Option<f64>,
}
snap_struct!(Ingredients {
    physical_orgasm_supported,
    subjective,
    body,
    genital,
    direct_stimulation,
    manual_stimulation,
    vibration,
    pattern,
    inhibition,
    source_drive,
    source_signals,
    attention,
    threat,
    pain,
    threshold,
    activation,
    enabled,
    build_seconds,
    charge,
    blocked,
    local_discomfort,
    edge_credit,
    tension,
    committed,
    time
});

/// Bounded experiential proxies (JS `experienceFactors`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct ExperienceFactors {
    pub presence: f64,
    pub energy: f64,
    pub damping: f64,
    pub pelvic_function: f64,
}
snap_struct!(ExperienceFactors {
    presence,
    energy,
    damping,
    pelvic_function
});

/// Factors of the event intensity (JS `intensityFactors`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[allow(missing_docs)]
pub struct IntensityFactors {
    pub presence: f64,
    pub energy: f64,
    pub damping: f64,
    pub pelvic_function: f64,
    pub plateau: f64,
    pub tension: f64,
    pub edge_credit: f64,
    pub hold_credit: f64,
    pub extra_sites: f64,
    pub mental_context: f64,
    pub lubrication: f64,
    pub raw: f64,
}
snap_struct!(IntensityFactors {
    presence,
    energy,
    damping,
    pelvic_function,
    plateau,
    tension,
    edge_credit,
    hold_credit,
    extra_sites,
    mental_context,
    lubrication,
    raw
});

/// Event automaton state (JS `climax`). `Option` fields are absent in JS until first set.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub struct Climax {
    pub phase: ClimaxPhase,
    pub charge: f64,
    pub count: f64,
    pub remaining: f64,
    pub last_event_time: Option<f64>,
    pub proximity: f64,
    pub intensity: f64,
    pub peak_intensity: f64,
    pub activation: f64,
    pub ingredients: Option<Ingredients>,
    pub trigger_ingredients: Option<Ingredients>,
    pub tension: f64,
    pub edge_credit: f64,
    pub edge_armed: bool,
    pub idle_seconds: f64,
    pub hold_credit: f64,
    pub committed: bool,
    pub commit_remaining: f64,
    pub experience_factors: Option<ExperienceFactors>,
    pub threshold: Option<f64>,
    pub recovery_seconds: Option<f64>,
    pub plateau_ceiling: Option<f64>,
    pub activation_threshold_met: Option<bool>,
    pub build_rate: Option<f64>,
    pub commit_source: Option<CommitSource>,
    pub commit_input: Option<Box<Normal>>,
    pub commit_ingredients: Option<Ingredients>,
    pub episode_variation: Option<f64>,
    pub duration: Option<f64>,
    pub envelope_decay: Option<f64>,
    pub motor_delay: Option<f64>,
    pub intensity_factors: Option<IntensityFactors>,
    pub motor_active: Option<bool>,
}

impl SnapshotValue for Box<Normal> {
    fn put(&self, w: &mut Writer<'_>) {
        self.save(w);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(Box::new(Normal::load(r)?))
    }
}

snap_struct!(Climax {
    phase,
    charge,
    count,
    remaining,
    last_event_time,
    proximity,
    intensity,
    peak_intensity,
    activation,
    ingredients,
    trigger_ingredients,
    tension,
    edge_credit,
    edge_armed,
    idle_seconds,
    hold_credit,
    committed,
    commit_remaining,
    experience_factors,
    threshold,
    recovery_seconds,
    plateau_ceiling,
    activation_threshold_met,
    build_rate,
    commit_source,
    commit_input,
    commit_ingredients,
    episode_variation,
    duration,
    envelope_decay,
    motor_delay,
    intensity_factors,
    motor_active
});

impl Default for Climax {
    fn default() -> Self {
        Self {
            phase: ClimaxPhase::Building,
            charge: 0.0,
            count: 0.0,
            remaining: 0.0,
            last_event_time: None,
            proximity: 0.0,
            intensity: 0.0,
            peak_intensity: 0.0,
            activation: 0.0,
            ingredients: None,
            trigger_ingredients: None,
            tension: 0.0,
            edge_credit: 0.0,
            edge_armed: false,
            idle_seconds: 0.0,
            hold_credit: 0.0,
            committed: false,
            commit_remaining: 0.0,
            experience_factors: None,
            threshold: None,
            recovery_seconds: None,
            plateau_ceiling: None,
            activation_threshold_met: None,
            build_rate: None,
            commit_source: None,
            commit_input: None,
            commit_ingredients: None,
            episode_variation: None,
            duration: None,
            envelope_decay: None,
            motor_delay: None,
            intensity_factors: None,
            motor_active: None,
        }
    }
}

/// Number of non-touch sources.
pub const SOURCES: usize = 6;
/// Number of regions.
pub const REGIONS: usize = 20;

/// Complete simulation state (JS `initialState`). The per-step output (`state.last`) is not
/// part of it; [`crate::Model::step`] returns it.
#[derive(Clone, Debug, PartialEq)]
#[allow(missing_docs)]
pub struct State {
    /// Context of the last step (JS `background`), the fallback for globals.
    pub background: Normal,
    pub time: f64,
    pub memory: SiteMap<SiteMemory>,
    pub texture_by_site: SiteMap<f64>,
    pub valence: f64,
    pub arousal: f64,
    pub threat: f64,
    pub soothing: f64,
    pub stress_trace: f64,
    pub reward_trace: f64,
    pub sympathetic: f64,
    pub parasympathetic: f64,
    pub responsive_interest: f64,
    pub spontaneous_desire: f64,
    pub recovery: Recovery,
    pub cycle: Dwell<CyclePhase, f64>,
    pub genital_direct: f64,
    pub genital_central: f64,
    pub genital_responsiveness: f64,
    pub genital_response: f64,
    pub engorgement: f64,
    pub readiness_activation: f64,
    pub genital_readiness: f64,
    pub lubrication: f64,
    pub plateau_memory: f64,
    pub local_sensitivity: f64,
    pub recovery_retention: f64,
    pub sexual_body: f64,
    pub sexual_subjective: f64,
    pub arousal_level: f64,
    pub arousal_build: f64,
    pub arousal_sustain: f64,
    /// Goosebumps per region (JS `gooseMemory`), indexed by `Region as usize`; `None` until
    /// the first step (JS: key absent).
    pub goose_memory: Option<[f64; REGIONS]>,
    pub climax: Climax,
    /// Habituation per source (JS `sourceMemory[key].adapt`), indexed by `Source as usize`.
    pub source_memory: [f64; SOURCES],
    pub local_sensitivity_by_site: SiteMap<f64>,
    pub local_load_by_site: SiteMap<f64>,
    pub soreness_dose_by_site: SiteMap<f64>,
    pub local_recovery_by_site: SiteMap<f64>,
    pub overload_by_site: SiteMap<bool>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            background: Normal::default(),
            time: 0.0,
            memory: SiteMap::default(),
            texture_by_site: SiteMap::default(),
            valence: 0.0,
            arousal: 0.0,
            threat: 0.0,
            soothing: 0.0,
            stress_trace: 0.0,
            reward_trace: 0.0,
            sympathetic: 0.0,
            parasympathetic: 0.0,
            responsive_interest: 0.0,
            spontaneous_desire: 0.0,
            recovery: Recovery::default(),
            cycle: Dwell::new(CyclePhase::Rest),
            genital_direct: 0.0,
            genital_central: 0.0,
            genital_responsiveness: 0.7,
            genital_response: 0.0,
            engorgement: 0.0,
            readiness_activation: 0.0,
            genital_readiness: 0.0,
            lubrication: 0.0,
            plateau_memory: 0.0,
            local_sensitivity: 0.0,
            recovery_retention: 0.0,
            sexual_body: 0.0,
            sexual_subjective: 0.0,
            arousal_level: 0.0,
            arousal_build: 0.0,
            arousal_sustain: 0.0,
            goose_memory: None,
            climax: Climax::default(),
            source_memory: [0.0; SOURCES],
            local_sensitivity_by_site: SiteMap::default(),
            local_load_by_site: SiteMap::default(),
            soreness_dose_by_site: SiteMap::default(),
            local_recovery_by_site: SiteMap::default(),
            overload_by_site: SiteMap::default(),
        }
    }
}

// Version 2 appends the active texture references to the original state layout.
macro_rules! state_fields {
    ($($field:ident),+ $(,)?) => {
        impl State {
            fn read_fields(r: &mut Reader<'_>, version: u16) -> Result<Self, SnapshotError> {
                Ok(Self {
                    $($field: r.get()?,)+
                    texture_by_site: if version == 1 { SiteMap::default() } else { r.get()? },
                })
            }
        }
        impl SnapshotValue for State {
            fn put(&self, w: &mut Writer<'_>) {
                $(w.put(&self.$field);)+
                w.put(&self.texture_by_site);
            }
            fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
                Self::read_fields(r, Self::VERSION)
            }
        }
    };
}
state_fields!(
    background,
    time,
    memory,
    valence,
    arousal,
    threat,
    soothing,
    stress_trace,
    reward_trace,
    sympathetic,
    parasympathetic,
    responsive_interest,
    spontaneous_desire,
    recovery,
    cycle,
    genital_direct,
    genital_central,
    genital_responsiveness,
    genital_response,
    engorgement,
    readiness_activation,
    genital_readiness,
    lubrication,
    plateau_memory,
    local_sensitivity,
    recovery_retention,
    sexual_body,
    sexual_subjective,
    arousal_level,
    arousal_build,
    arousal_sustain,
    goose_memory,
    climax,
    source_memory,
    local_sensitivity_by_site,
    local_load_by_site,
    soreness_dose_by_site,
    local_recovery_by_site,
    overload_by_site
);

impl Snapshot for State {
    const ID: &'static str = "knorke.touch";
    const VERSION: u16 = 2;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(self);
    }

    fn restore(&mut self, version: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        if version != 1 && version != Self::VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                id: Self::ID,
                version,
            });
        }
        let s = State::read_fields(r, version)?;
        // Values that would break invariants of the step later.
        if s.background.zone_profiles.validate().is_err() {
            return Err(SnapshotError::Invalid(
                "knorke.touch: invalid zone profiles",
            ));
        }
        *self = s;
        Ok(())
    }
}
