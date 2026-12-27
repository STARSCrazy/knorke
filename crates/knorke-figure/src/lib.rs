//! A figure to play.
//!
//! - [`stroll`]: the simulation. It walks, runs, ducks, jumps, climbs, is thrown over and gets
//!   up again on whatever [`Ground`](stroll::Ground) a game has.
//!
//! With the feature `body`, for the picture only:
//!
//! - [`model`]: its body as plain data, read from a mesh file.
//! - [`motions`]: motions made for another skeleton.
//! - [`gait`]: what heels and boots make of them.
//! - [`moves`]: motions that meet what is there: up a crate, up from the floor.
//! - [`wardrobe`] and [`dress`]: a figure put together from body, clothes and hair.
//! - [`closet`]: what there is to put on, and what somebody picks.
//! - [`steer`]: which motion shows what it does, and the camera behind it.
//! - [`soak`]: where water hit it.
//! - [`trace`]: footprints, splashes and wet clothes.
//! - [`body`]: all that in a [`Scene3d`](knorke_scene3d::Scene3d), one [`Actor`](body::Actor)
//!   per figure.

#[cfg(feature = "body")]
pub mod body;
#[cfg(feature = "body")]
mod cling;
#[cfg(feature = "body")]
pub mod closet;
#[cfg(feature = "body")]
mod cut;
#[cfg(feature = "body")]
pub mod dress;
#[cfg(feature = "body")]
pub mod gait;
#[cfg(feature = "body")]
mod haar;
#[cfg(feature = "body")]
mod hang;
#[cfg(feature = "body")]
mod hat;
#[cfg(feature = "body")]
mod hips;
#[cfg(feature = "body")]
pub mod model;
#[cfg(feature = "body")]
pub mod motions;
#[cfg(feature = "body")]
pub mod moves;
#[cfg(feature = "body")]
mod near;
#[cfg(feature = "body")]
mod over;
#[cfg(feature = "body")]
mod seat;
#[cfg(feature = "body")]
pub mod soak;
#[cfg(feature = "body")]
pub mod spots;
#[cfg(feature = "body")]
pub mod steer;
pub mod stroll;
#[cfg(feature = "body")]
pub mod trace;
#[cfg(feature = "body")]
pub mod wardrobe;

/// A model, a motion or a piece of clothing that does not fit.
#[cfg(feature = "body")]
pub const FIGURE: knorke_types::DiagnosticCode =
    knorke_types::DiagnosticCode::new("knorke.figure.model");

#[cfg(feature = "body")]
fn wrong(why: impl Into<String>) -> knorke_types::Diagnostic {
    knorke_types::Diagnostic::error(FIGURE, why.into())
}
