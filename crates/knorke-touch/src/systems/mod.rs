//! The systems of one step, one module per JS file in `src/model/systems/`, called in fixed
//! order by [`crate::Model::step`].

pub mod autonomic;
pub mod climax;
pub mod contacts;
pub mod cycle;
pub mod integrate;
pub mod output;
pub mod sources;
pub mod targets;
