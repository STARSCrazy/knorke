//! Rigid-body physics (ADR 0033): throwing, dropping, stacking and explosions.
//!
//! - [`World`] and [`Liquid`] default to a +Z-up 3D world (ADR 0038).
//!   A top-down camera can project the same world into 2.5D.
//! - [`World2`] is available for explicitly planar simulations.
//!
//! One solver serves both spaces ([`Dim`]); only shapes and contact generation differ
//! ([`Shape2`], [`Shape3`]). Units are free; the defaults of [`Settings`] are for metres,
//! [`Settings::for_length_unit`] rescales them.
//!
//! The engine rules apply:
//! - **Deterministic** (ADR 0003, 0011): basic arithmetic, `sqrt` and `knorke_math::det`;
//!   rotations without trigonometry; broadphase, contacts and islands in index order. The
//!   narrowphase runs on a [`Parallel`](knorke_types::Parallel) in fixed chunks, so the
//!   result does not depend on the thread count.
//! - **Input at the sync point** (ADR 0008): [`World::insert`], [`World::apply_impulse`],
//!   [`World::explode`] … between steps, or as [`Command`]s. Output as [`Event`]s in the
//!   host's `EventQueue`, never callbacks.
//! - **Snapshot** (ADR 0010): the world saves bodies, sleep state and the contact cache with
//!   its warm-start impulses – without them a restored world would diverge.
//! - **Steady state allocates nothing**: scratch buffers keep their capacity.
//! - **Observable**: `Probe` scopes per stage, `Inspect`, invariants in [`invariants`].
//!
//! Beyond the step (ADR 0034): ray and shape casts and overlaps ([`World::raycast`],
//! [`World::shape_cast`], [`World::overlap`]), sensors ([`BodyDesc::sensor`]), continuous
//! collision of fast bodies against static ones, character movement
//! ([`World::move_character`]), joints ([`JointDesc`]: grab, rope, rod, spring), poses for
//! drawing between ticks ([`Pose`]) and static walls from a cell grid
//! ([`World::insert_cells`]).
//!
//! Not (yet) here: hinges, convex hulls and meshes in 3D, a parallel solver, a shared
//! spatial index (Plan 17.8).

#![no_std]
extern crate alloc;

mod body;
mod character;
mod command;
mod cup;
mod dim;
mod environment;
mod friction;
mod gjk;
mod grid;
pub mod invariants;
mod joint;
pub mod liquid;
mod pose;
mod query;
mod shape;
mod shape2;
mod shape3;
mod solver;
mod world;

pub use body::{Body, BodyDesc, BodyHandle, BodyKind, Settings};
pub use character::{CharacterMove, CharacterSettings};
pub use command::{Command, Event, Explosion, PressureWave};
pub use cup::CupShape;
pub use dim::{Bounds, D2, D3, Dim, Vector};
pub use environment::{Laser, LaserHit, ThermalBody, ThermalZone, Wind};
pub use friction::SlidingFriction;
pub use joint::{Joint, JointDesc, JointHandle, Spring};
pub use liquid::Liquid3 as Liquid;
pub use pose::Pose;
pub use query::{CastHit, QueryFilter};
pub use shape::{MAX_POINTS, Manifold, ManifoldPoint, ShapeOps};
pub use shape2::{MAX_POLYGON_VERTICES, Polygon, Shape2};
pub use shape3::{Axis3, Shape3};
pub use world::{Created, World};

use knorke_types::DiagnosticCode;

/// A 2D world.
pub type World2 = World<D2>;
/// A 3D (and 2.5D) world.
pub type World3 = World<D3>;

/// A body description was rejected (shape size, material or placement out of range).
pub const INVALID_BODY: DiagnosticCode = DiagnosticCode::new("knorke.physics.invalid_body");
/// A command named a body that does not exist (any more).
pub const UNKNOWN_BODY: DiagnosticCode = DiagnosticCode::new("knorke.physics.unknown_body");
/// A command named a joint that does not exist (any more).
pub const UNKNOWN_JOINT: DiagnosticCode = DiagnosticCode::new("knorke.physics.unknown_joint");
