//! The model and one step (JS `model.js`, `prepareFrame` from `input.js`).
//!
//! One step: prepare input → copy state → systems in fixed order → commit the copy. If a step
//! fails, the old state stays unchanged.

use crate::error::StepError;
use crate::params::{Normal, Params, contact_key, normalize};
use crate::state::State;
use crate::systems::{autonomic, climax, contacts, cycle, integrate, output::*, sources, targets};
use knorke_types::{Reader, Snapshot, SnapshotError, Writer};

/// Model switches (JS `Model` options). Configuration, not part of the snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub struct Options {
    pub adaptation: bool,
    pub habituation: bool,
    pub prediction: bool,
    pub context: bool,
    pub regulation: bool,
    pub multisensory_novelty: bool,
    pub use_contact_distraction: bool,
    pub pressure_response: f64,
    pub movement_response: f64,
    pub vibration_response: f64,
    pub pause_persistence: f64,
    pub resume_plateau: bool,
    /// Noise seed (JS number; `signal` applies `ToInt32`).
    pub seed: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            adaptation: true,
            habituation: true,
            prediction: true,
            context: true,
            regulation: true,
            multisensory_novelty: false,
            use_contact_distraction: false,
            pressure_response: 1.0,
            movement_response: 1.0,
            vibration_response: 1.0,
            pause_persistence: 0.5,
            resume_plateau: false,
            seed: 41.0,
        }
    }
}

/// Input of one step (JS `Model.step` first argument).
#[derive(Clone, Debug, PartialEq)]
// One value per step, built by the caller; boxing would only add noise to the API.
#[allow(clippy::large_enum_variant)]
pub enum StepInput {
    /// JS array of contacts: a global key shared by all contacts with the same value counts
    /// as global (legacy rule).
    Legacy(Vec<Params>),
    /// JS `{ contacts, person, situation }`.
    Structured {
        /// Contacts.
        contacts: Vec<Params>,
        /// Person parameters.
        person: Params,
        /// Situation parameters.
        situation: Params,
    },
}

impl Default for StepInput {
    fn default() -> Self {
        StepInput::Legacy(Vec::new())
    }
}

/// Prepared frame: context and normalized, sorted contacts.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Normalized global context.
    pub context: Normal,
    /// Normalized contacts, sorted by contact key.
    pub inputs: Vec<Normal>,
}

/// JS `prepareFrame(input, background, previousContext)`.
///
/// Sorting: JS sorts by `contactKey.localeCompare`, ties by the `localeCompare` of the
/// contacts' JSON. For the key alphabet (`a-z`, `-`, `:`) ICU order equals byte order; ties
/// (two contacts with the same key) keep input order here (stable sort) instead of the JSON
/// order — see README.
pub fn prepare_frame(
    input: &StepInput,
    background: &Params,
    previous: &Normal,
) -> Result<Frame, StepError> {
    let (contacts, explicit, common) = match input {
        StepInput::Legacy(c) => (c, background.clone(), Params::common_globals(c)),
        StepInput::Structured {
            contacts,
            person,
            situation,
        } => (
            contacts,
            person.merged(situation).merged(background),
            Params::default(),
        ),
    };
    if contacts.len() > 20 {
        return Err(StepError::new(
            "knorke.touch.input.contacts",
            "contacts as an array, at most 20",
        ));
    }
    let context = normalize(Normal::context_from(&explicit, &common, previous))?;
    let mut inputs = contacts
        .iter()
        .map(|c| normalize(context.overlay(c)))
        .collect::<Result<Vec<_>, _>>()?;
    inputs.sort_by_cached_key(contact_key);
    Ok(Frame { context, inputs })
}

/// The TouchLab model: options plus state.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    /// Switches.
    pub options: Options,
    /// Simulation state.
    pub state: State,
}

impl Default for Model {
    fn default() -> Self {
        Self::new(Options::default())
    }
}

impl Model {
    /// New model in the initial state.
    pub fn new(options: Options) -> Self {
        Self {
            options,
            state: State::default(),
        }
    }

    /// JS `reset()`.
    pub fn reset(&mut self) {
        self.state = State::default();
    }

    /// Advances by `dt` seconds (`0 < dt <= 0.2`). Transactional: on error the state is
    /// unchanged.
    pub fn step(
        &mut self,
        input: &StepInput,
        dt: f64,
        background: &Params,
    ) -> Result<Output, StepError> {
        if !dt.is_finite() || dt <= 0.0 || dt > 0.2 {
            return Err(StepError::new(
                "knorke.touch.step.dt",
                "dt must be > 0 and <= 0.2 s",
            ));
        }
        let frame = prepare_frame(input, background, &self.state.background)?;
        let mut next = self.state.clone();
        let out = advance_frame(&mut next, &self.state, &self.options, frame, dt)?;
        self.state = next;
        Ok(out)
    }
}

impl Snapshot for Model {
    const ID: &'static str = <State as Snapshot>::ID;
    const VERSION: u16 = <State as Snapshot>::VERSION;
    fn save(&self, w: &mut Writer<'_>) {
        self.state.save(w);
    }
    fn restore(&mut self, version: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.state.restore(version, r)
    }
}

/// The pipeline of one step. Systems write into `state` (the copy) and read start-of-step
/// values from `prev`. The order is part of the model.
fn advance_frame(
    state: &mut State,
    prev: &State,
    opts: &Options,
    frame: Frame,
    dt: f64,
) -> Result<Output, StepError> {
    let Frame { context, inputs } = frame;
    state.background = context.clone();
    // 1. non-touch sources and spontaneous desire
    let s = sources::evaluate_sources(state, prev, opts, &context, dt, &inputs);
    // 2. all contacts
    let contacts::ContactsOut {
        contacts,
        fluctuation,
        body_wave,
        mut dynamics,
        events,
    } = contacts::evaluate_contacts(
        state,
        prev,
        opts,
        &inputs,
        dt,
        s.touch_attention,
        s.odor_warmth,
    )?;
    // 3. targets
    let t = targets::combine_targets(&contacts, &s);
    // 4. integrate over dt (time advances here)
    let (priority, previous_subjective) = integrate::integrate(
        state,
        prev,
        &context,
        &contacts,
        fluctuation,
        body_wave,
        &s,
        &t,
        dt,
    );
    // 5. event automaton
    let orgasm_event = climax::advance_event(
        state,
        prev,
        opts,
        &contacts,
        &context,
        t.overall_threat,
        &s,
        dt,
    );
    // 6. cycle phase
    dynamics.phase = cycle::advance_cycle(state, previous_subjective, dt);
    climax::annotate_ingredients(state, fluctuation);
    // 7. goosebumps, autonomic drives, action tendency
    let (autonomic, action) = autonomic::update_autonomic(state, &contacts, dt);
    // 8. output
    let mx = |f: fn(&contacts::ContactOut) -> f64| targets::max_of(&contacts, f);
    let motor_intent = priority.map(|i| {
        let p = &contacts[i];
        MotorIntent {
            region: p.region,
            withdraw: p.withdraw,
            orient: p.orient,
            relax: p.relax,
        }
    });
    Ok(Output {
        events,
        calculation: Calculation {
            previous: Previous {
                body: prev.sexual_body,
                subjective: prev.sexual_subjective,
                genital: prev.genital_response,
            },
            targets: TargetValues {
                body: t.body_target,
                subjective: t.subjective_target,
                interest: t.interest_target,
                valence: t.target_v,
            },
            sources: SourceTargets {
                subjective: s.source_subjective,
                body: s.source_body,
                interest: s.source_interest,
            },
            context: context.clone(),
        },
        time: state.time,
        intensity: t.overall_intensity,
        valence: state.valence,
        arousal: state.arousal,
        threat: state.threat,
        nociception: mx(|c| c.nociception),
        ct: mx(|c| c.ct),
        tickle: mx(|c| c.tickle),
        orient: mx(|c| c.orient),
        withdraw: mx(|c| c.withdraw),
        action,
        autonomic,
        dynamics,
        regulation: Regulation {
            soothing: state.soothing,
            stress_trace: state.stress_trace,
            reward_trace: state.reward_trace,
        },
        sexual_body: state.sexual_body,
        sexual_subjective: state.sexual_subjective,
        arousal_level: state.arousal_level,
        arousal_build: state.arousal_build,
        physiology: Physiology {
            vascular: state.genital_response,
            engorgement: state.engorgement,
            lubrication: state.lubrication,
            plateau_memory: state.plateau_memory,
            local_sensitivity: state.local_sensitivity,
            local_discomfort: mx(|c| c.local_discomfort),
            retained_activation: state.recovery_retention,
        },
        sources: SourcesSummary {
            signals: s.source_signals,
            sensory: s.sensory_drive,
            mental: s.mental_drive,
            combined: s.non_touch_drive,
            subjective_target: t.subjective_target,
            body_target: t.body_target,
            attention: s.attention,
            valence: s.source_valence,
            threat: s.source_threat,
        },
        local_sensitivity_by_site: state.local_sensitivity_by_site.0.clone(),
        local_load_by_site: state.local_load_by_site.0.clone(),
        soreness_dose_by_site: state.soreness_dose_by_site.0.clone(),
        genital_direct: state.genital_direct,
        genital_central: state.genital_central,
        spontaneous_desire: state.spontaneous_desire,
        responsive_interest: state.responsive_interest,
        cycle: state.cycle,
        recovery: state.recovery,
        genital_response: state.genital_response,
        climax: state.climax.clone(),
        orgasm_event,
        motor_intent,
        contacts,
    })
}

impl Model {
    /// Context of the last step; fallback for globals in the next step (JS `background`).
    pub fn background(&self) -> &Normal {
        &self.state.background
    }
}
