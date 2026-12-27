//! What somebody feels when touched, over time. [`feeling`] is the interface for games: touches
//! in, a [`Reaction`] out, once a tick. Below it lies the whole model, the Rust port of the
//! TouchLab simulation (JS `src/model/`).
//!
//! TouchLab is a qualitative perception/body model of touch, including explicit sexual
//! arousal and climax dynamics. **All region weights, thresholds and time constants are
//! uncalibrated design assumptions**; physiological findings motivate channels, not their
//! numbers. Nothing here is a biologically validated prediction.
//!
//! The port keeps every arithmetic expression in the JS order and uses deterministic `f64`
//! functions (`knorke_math::det64`), so results match the JS reference bit for bit (see
//! `tests/reference.rs`). One module per JS file; the mapping is in `rust/README.md` of TouchLab.

pub mod contact_processing;
pub mod data;
mod error;
pub mod experiments;
pub mod feeling;
pub mod math;
mod model;
pub mod params;
pub mod state;
pub mod systems;
pub mod zone_profiles;
pub mod zone_response;

pub use error::StepError;
pub use feeling::{Feel, Feeling, Person, Reaction, Touch};
pub use model::{Frame, Model, Options, StepInput, prepare_frame};
pub use params::{Normal, ParamValue, Params};
pub use state::State;
pub use systems::output::{Flat, Output};
