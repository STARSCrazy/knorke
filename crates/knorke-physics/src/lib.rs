//! Physics for the Knorke Engine: rigid bodies (ADR 0033, 0034) and liquids (ADR 0037) in a
//! +Z-up 3D world by default (ADR 0038).
//!
//! - [`World`] is the 3D rigid-body world (`World<D3>`); `World<D2>` simulates explicitly
//!   planar scenes. A top-down camera can project the 3D world into 2.5D.
//! - [`liquid`] holds the voxel volume [`Liquid`] and the heightfield [`LiquidHeightfield`],
//!   coupled to the world by [`World::step_with_liquid`].
//! - [`jet`] shoots streams that fly far, push and leave puddles.
//! - [`grains`] simulates dry and wet particles, yielding contacts, cloth,
//!   elastic lattices and irreversible fracture in a separate CPU domain.
//! - [`rod`] bends, buckles and goes into tight holes.
//! - [`cup`] holds open cups: a [`Shape3`] variant, the liquid they carry and its load.
//!
//! One solver serves both dimensions ([`Dim`]); only shapes and contact generation differ
//! ([`Shape2`], [`Shape3`]). Units are free; the defaults of [`Settings`] are for metres,
//! [`Settings::for_length_unit`] rescales them. Rigid-body positions are plain vectors in the
//! world space of their dimension; liquids, which also know voxel and ground-cell spaces,
//! type their positions as `At<World3, Vec3>` (ADR 0032).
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
//!   its warm-start impulses – without them a restored world would diverge. Liquids save
//!   their cells and airborne parcels.
//! - **Steady state allocates nothing**: scratch buffers keep their capacity.
//! - **Observable**: `Probe` scopes per stage, `Inspect`, invariants in [`invariants`] and
//!   [`LiquidDomain::check_state`].
//!
//! Beyond the step (ADR 0034): ray and shape casts and overlaps ([`World::raycast`],
//! [`World::shape_cast`], [`World::overlap`]), sensors ([`BodyDesc::sensor`]), continuous
//! collision of fast bodies against static ones, character movement
//! ([`World::move_character`]), joints ([`JointDesc`]: grab, rope, rod, spring), poses for
//! drawing between ticks ([`Pose`]) and static walls from a cell grid
//! ([`World::insert_cells`]).
//!
//! Not (yet) here: hinges, convex hulls and meshes in 3D, a parallel solver, a shared
//! spatial index (Plan 17.8). Shading of liquids lives in `knorke_lighting::optics`.

#![no_std]
extern crate alloc;

mod body;
mod character;
mod command;
pub mod cup;
mod dim;
mod environment;
mod gjk;
pub mod grains;
mod grid;
pub mod invariants;
pub mod jet;
mod joint;
pub mod liquid;
mod pose;
mod query;
pub mod rod;
mod shape;
mod shape2;
mod shape3;
mod solver;
mod world;

pub use body::{Body, BodyDesc, BodyHandle, BodyKind};
pub use character::{CharacterMove, CharacterSettings};
pub use command::{Command, Event, Explosion, PressureWave};
pub use cup::{CupShape, CupWater};
pub use dim::{Bounds, D2, D3, Dim, Vector};
pub use environment::{Laser, LaserHit, ThermalBody, ThermalZone, Wind};
pub use gjk::closest_triangle;
pub use jet::{Fluid, Jet, Jets, Puddle, Slug, Splash};
pub use joint::{Joint, JointDesc, JointHandle, Spring};
pub use liquid::{Liquid, LiquidDomain, LiquidHeightfield, Parcel};
pub use pose::Pose;
pub use query::{CastHit, QueryFilter};
pub use shape::{MAX_POINTS, Manifold, ManifoldPoint, ShapeOps};
pub use shape2::{MAX_POLYGON_VERTICES, Polygon, Shape2};
pub use shape3::{Axis3, Shape3};
pub use world::{Created, Settings, World};

use knorke_types::DiagnosticCode;

/// A body description was rejected (shape size, material or placement out of range).
pub const INVALID_BODY: DiagnosticCode = DiagnosticCode::new("knorke.physics.invalid_body");
/// A command named a body that does not exist (any more).
pub const UNKNOWN_BODY: DiagnosticCode = DiagnosticCode::new("knorke.physics.unknown_body");
/// A command named a joint that does not exist (any more).
pub const UNKNOWN_JOINT: DiagnosticCode = DiagnosticCode::new("knorke.physics.unknown_joint");
