//! Deterministic liquids in a +Z-up world (ADR 0037, 0038): the voxel volume [`Liquid`] and
//! the 2.5D heightfield [`LiquidHeightfield`] for large, mostly flat water. Both share
//! [`Material`], [`Options`], the airborne [`Parcel`] pool and the operations of
//! [`LiquidDomain`]; [`World::step_with_liquid`](crate::World::step_with_liquid) couples either
//! of them to the rigid world.
//!
//! [`Nozzle`] drives pressure-fed flow and [`JetPulse`] prescribed sources. [`Reservoir`] and
//! [`BodyFilm`] are host-owned components for containers and wetted surface patches;
//! [`CupWater`](crate::CupWater) carries liquid in a moving cup. Shading lives in
//! `knorke_lighting::optics`, not here.
//!
//! Spaces (ADR 0032): world positions are `At<World3, Vec3>`, voxels `At<Voxel, IVec3>`
//! (mapped by a [`GridFrame3`](knorke_math::GridFrame3)), heightfield cells
//! `At<Tile, IVec2>` on the ground plane (mapped by a [`GridFrame`](knorke_math::GridFrame)).
//! Velocities, directions and [`Parcel`] fields are plain world vectors.
//!
//! Gravity inside a liquid domain is an acceleration along −Z; `step` takes its magnitude.

use knorke_math::{At, Vec3, World3, det};
use knorke_observe::Violations;
use knorke_types::{Diagnostic, DiagnosticCode, Reader, SnapshotError, SnapshotValue, Writer};

mod coupling;
mod film;
mod heightfield;
mod spray;
mod volume;

pub use coupling::UNSUPPORTED_GRAVITY;
pub use film::BodyFilm;
pub use heightfield::LiquidHeightfield;
pub use spray::{JetPulse, Nozzle};
pub use volume::Liquid;

/// A liquid domain was configured out of range (grid, material, drying rate).
pub const INVALID_DOMAIN: DiagnosticCode =
    DiagnosticCode::new("knorke.physics.liquid.invalid_domain");
/// An input at the sync point was out of range or outside the domain (volume, rate,
/// timestep, gravity, position, parcel, nozzle or jet).
pub const INVALID_INPUT: DiagnosticCode =
    DiagnosticCode::new("knorke.physics.liquid.invalid_input");
/// The airborne parcel pool is full; the source keeps its liquid.
pub const POOL_FULL: DiagnosticCode = DiagnosticCode::new("knorke.physics.liquid.pool_full");
/// A liquid cell or airborne parcel left its valid range (invariant, see
/// [`LiquidDomain::check_state`]).
pub const INVALID_STATE: DiagnosticCode =
    DiagnosticCode::new("knorke.physics.liquid.invalid_state");

fn invalid_input(message: &'static str) -> Diagnostic {
    Diagnostic::error(INVALID_INPUT, message)
}

fn invalid_domain(message: &'static str) -> Diagnostic {
    Diagnostic::error(INVALID_DOMAIN, message)
}

fn pool_full() -> Diagnostic {
    Diagnostic::error(POOL_FULL, "knorke.physics.liquid: parcel pool full")
}

// Keep intermediate products finite, including area, acceleration and impulses.
const LIMIT: f32 = 1.0e12;

pub(crate) fn bounded(value: f32) -> bool {
    value.abs() <= LIMIT
}

pub(crate) fn amount(value: f32) -> bool {
    (0.0..=LIMIT).contains(&value)
}

/// Coefficients in a consistent system of units, typically metres, kilograms and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Mass per unit volume.
    pub density: f32,
    /// Dynamic viscosity. Used as damping of flow and drag on immersed bodies.
    pub viscosity: f32,
    /// Effective capillary head at a dry advancing edge, in world length units.
    pub surface_tension: f32,
    /// Depth of liquid retained on terrain by adhesion.
    pub adhesion: f32,
    /// Fraction of capillary pinning retained at the edge of a wetted cell.
    pub cohesion: f32,
    /// Ratio of fully lubricated to dry Coulomb friction. May exceed one.
    pub friction_ratio: f32,
}

impl Material {
    /// Illustrative water preset. Wet friction and capillarity depend on the surface.
    pub const WATER: Self = Self {
        density: 1000.0,
        viscosity: 0.001,
        surface_tension: 0.001,
        adhesion: 0.0002,
        cohesion: 0.25,
        friction_ratio: 0.65,
    };

    fn valid(self) -> bool {
        amount(self.density)
            && self.density > 0.0
            && amount(self.viscosity)
            && amount(self.surface_tension)
            && amount(self.adhesion)
            && (0.0..=1.0).contains(&self.cohesion)
            && amount(self.friction_ratio)
    }
}

/// Select which simulation work a domain performs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Move liquid between cells.
    pub flow: bool,
    /// Apply material-dependent damping to flow and immersed bodies.
    pub viscosity: bool,
    /// Pin shallow advancing edges using surface tension and cohesion.
    pub capillarity: bool,
    /// Retain an adhesive film and use it to determine contact friction.
    pub wetting: bool,
    /// Number of airborne integration passes per tick. Zero disables parcel emission.
    pub parcel_substeps: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            flow: true,
            viscosity: true,
            capillarity: true,
            wetting: true,
            parcel_substeps: 4,
        }
    }
}

/// A point parcel of liquid in flight, in world coordinates, with a fixed volume. Shared by
/// jets, impacts, films and containers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parcel {
    /// World position of the centre.
    pub position: Vec3,
    /// World velocity.
    pub velocity: Vec3,
    /// Conserved volume in cubic world units.
    pub volume: f32,
}

impl Parcel {
    /// Integrates the supplied scene acceleration and returns the attempted
    /// displacement. The caller resolves contact along that segment.
    pub fn drift(&mut self, acceleration: Vec3, dt: f32) -> Vec3 {
        let next = self.velocity + acceleration * dt;
        self.velocity = Vec3::new(
            next.x.clamp(-LIMIT, LIMIT),
            next.y.clamp(-LIMIT, LIMIT),
            next.z.clamp(-LIMIT, LIMIT),
        );
        self.velocity * dt
    }

    fn finite(self) -> bool {
        let (p, v) = (self.position, self.velocity);
        [p.x, p.y, p.z, v.x, v.y, v.z].into_iter().all(bounded)
            && amount(self.volume)
            && self.volume > 0.0
    }
}

impl SnapshotValue for Parcel {
    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.position);
        writer.put(&self.velocity);
        writer.put(&self.volume);
    }

    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(Self {
            position: reader.get()?,
            velocity: reader.get()?,
            volume: reader.get()?,
        })
    }
}

/// What both liquid domains offer, so hosts, [`Reservoir`], [`BodyFilm`] and
/// [`World::step_with_liquid`](crate::World::step_with_liquid) work with either. Implemented
/// by [`Liquid`] and [`LiquidHeightfield`] only (sealed).
pub trait LiquidDomain: coupling::Coupled {
    /// Material of the domain.
    fn material(&self) -> Material;
    /// Airborne parcels, in emission order.
    fn parcels(&self) -> &[Parcel];
    /// Total liquid in cubic world units, including airborne parcels.
    fn volume(&self) -> f64;
    /// Emits a parcel at the sync point. On failure the source keeps its liquid
    /// ([`POOL_FULL`], [`INVALID_INPUT`]).
    fn emit(&mut self, parcel: Parcel) -> Result<(), Diagnostic>;
    /// Adds liquid at a world position, for example a moving outlet. Returns the volume
    /// accepted; a voxel volume accepts only its free capacity.
    fn pour_at(&mut self, position: At<World3, Vec3>, volume: f32) -> Result<f32, Diagnostic>;
    /// Factor for a dry Coulomb coefficient at a contact point: one when dry, the material's
    /// `friction_ratio` when fully wetted.
    fn friction_ratio_at(&self, position: At<World3, Vec3>) -> f32;
    /// Advances one tick; `gravity` is the acceleration along −Z.
    fn step(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic>;
    /// Validates cell contents and airborne parcels. Register with the host's invariant set
    /// under [`INVALID_STATE`].
    fn check_state(&self, violations: &mut Violations<'_>);
}

/// Liquid carried by a moving container. The host owns the pose and determines
/// the world-space outlet using the container geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reservoir {
    capacity: f32,
    pub(crate) volume: f32,
}

impl Reservoir {
    /// Creates a container with capacity and initial contents in cubic world units.
    pub fn new(capacity: f32, volume: f32) -> Option<Self> {
        (amount(capacity) && amount(volume) && volume <= capacity)
            .then_some(Self { capacity, volume })
    }

    /// Volume available at the outlet.
    pub fn volume(self) -> f32 {
        self.volume
    }

    /// Adds as much of the supplied volume as fits. Returns the accepted volume.
    pub fn fill(&mut self, volume: f32) -> Result<f32, Diagnostic> {
        if !amount(volume) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid refill volume",
            ));
        }
        let next = det::min(self.capacity, self.volume + volume);
        let accepted = next - self.volume;
        self.volume = next;
        Ok(accepted)
    }

    /// Emits up to the parcel's volume as an airborne parcel. A full pool leaves the
    /// container unchanged. Reservoir and domain must contain the same material.
    pub fn release(
        &mut self,
        liquid: &mut impl LiquidDomain,
        mut parcel: Parcel,
    ) -> Result<f32, Diagnostic> {
        if !amount(parcel.volume) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid outlet volume",
            ));
        }
        let remaining = det::max(self.volume - parcel.volume, 0.0);
        parcel.volume = self.volume - remaining;
        if parcel.volume > 0.0 {
            liquid.emit(parcel)?;
            self.volume = remaining;
        }
        Ok(parcel.volume)
    }

    /// Pours up to `requested` into the domain at the outlet position. Liquid the domain
    /// does not accept (a full voxel) stays in the reservoir.
    pub fn pour_into(
        &mut self,
        liquid: &mut impl LiquidDomain,
        outlet: At<World3, Vec3>,
        requested: f32,
    ) -> Result<f32, Diagnostic> {
        if !amount(requested) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid outlet volume",
            ));
        }
        let accepted = liquid.pour_at(outlet, det::min(self.volume, requested))?;
        self.volume = det::max(self.volume - accepted, 0.0);
        Ok(accepted)
    }
}

impl SnapshotValue for Reservoir {
    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.capacity);
        writer.put(&self.volume);
    }

    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Self::new(reader.get()?, reader.get()?).ok_or(SnapshotError::Invalid(
            "knorke.physics.liquid: invalid reservoir",
        ))
    }
}
