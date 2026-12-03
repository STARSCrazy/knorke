//! Deterministic 3D liquid volumes ([`Liquid3`]) and optional 2.5D heightfields
//! ([`Liquid`]), with +Z up. [`Drop`] is shared by jets, impacts and containers.
//! [`Nozzle`] drives pressure-fed flow and [`JetPulse`] supports prescribed
//! sources. [`CupWater`] and [`BodyFilm`] are host-owned components for moving
//! vessels and surface patches. The renderer consumes separate optical samples.

use alloc::{vec, vec::Vec};
use knorke_math::{At, GridFrame, IVec2, Tile, Vec2, Vec3, World2, det};
use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::{
    Column, Diagnostic, DiagnosticCode, Reader, Snapshot, SnapshotError, SnapshotValue, Writer,
};

mod cup_water;
mod film;
mod optics;
mod spray;
mod volume;
pub use cup_water::CupWater;
pub use film::BodyFilm;
pub use optics::{Interface, OpticalMaterial, Optics, Transport};
pub use spray::{JetPulse, Nozzle};
pub use volume::Liquid3;

/// Liquid input is outside the supported numeric range or domain capacity.
pub const INVALID_LIQUID: DiagnosticCode = DiagnosticCode::new("knorke.physics.invalid_liquid");
/// A liquid cell or airborne parcel escaped its valid simulation range.
pub const INVALID_LIQUID_STATE: DiagnosticCode =
    DiagnosticCode::new("knorke.physics.invalid_liquid_state");

fn invalid(message: &'static str) -> Diagnostic {
    Diagnostic::error(INVALID_LIQUID, message)
}

// Keep intermediate products finite, including area, acceleration and impulses.
const LIMIT: f32 = 1.0e12;

fn bounded(value: f32) -> bool {
    value.abs() <= LIMIT
}

fn amount(value: f32) -> bool {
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
    /// Index of refraction and optical attenuation.
    pub optical: OpticalMaterial,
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
        optical: OpticalMaterial::WATER,
    };

    fn valid(self) -> bool {
        amount(self.density)
            && self.density > 0.0
            && amount(self.viscosity)
            && amount(self.surface_tension)
            && amount(self.adhesion)
            && (0.0..=1.0).contains(&self.cohesion)
            && amount(self.friction_ratio)
            && self.optical.valid()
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
    /// Number of airborne integration passes per tick. Zero disables drop emission.
    pub drop_substeps: u8,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            flow: true,
            viscosity: true,
            capillarity: true,
            wetting: true,
            drop_substeps: 4,
        }
    }
}

/// A point parcel in world coordinates with a fixed liquid volume.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drop {
    /// World position of the centre.
    pub position: Vec3,
    /// World velocity.
    pub velocity: Vec3,
    /// Conserved volume in cubic world units.
    pub volume: f32,
}

impl Drop {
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
}

/// Liquid carried by a moving container. The host owns the pose and determines
/// the world-space outlet using the container geometry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reservoir {
    capacity: f32,
    volume: f32,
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
            return Err(invalid("knorke.physics: invalid refill volume"));
        }
        let next = det::min(self.capacity, self.volume + volume);
        let accepted = next - self.volume;
        self.volume = next;
        Ok(accepted)
    }

    /// Emits up to the requested volume from the supplied outlet. A full
    /// airborne pool leaves the container unchanged. The reservoir and receiving
    /// domain must contain the same material.
    pub fn release(&mut self, liquid: &mut Liquid, mut drop: Drop) -> Result<f32, Diagnostic> {
        if !amount(drop.volume) {
            return Err(invalid("knorke.physics: invalid outlet volume"));
        }
        let remaining = det::max(self.volume - drop.volume, 0.0);
        drop.volume = self.volume - remaining;
        if drop.volume > 0.0 {
            liquid.emit(drop)?;
            self.volume = remaining;
        }
        Ok(drop.volume)
    }
}

impl SnapshotValue for Reservoir {
    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.capacity);
        writer.put(&self.volume);
    }

    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Self::new(reader.get()?, reader.get()?).ok_or(SnapshotError::Invalid(
            "knorke.physics: invalid liquid reservoir",
        ))
    }
}

impl Reservoir {
    /// Releases water into a 3D voxel at the outlet position. A full cell
    /// leaves the remaining water in the reservoir.
    pub fn release_into_volume(
        &mut self,
        liquid: &mut Liquid3,
        outlet: Vec3,
        requested: f32,
    ) -> Result<f32, Diagnostic> {
        if !amount(requested) {
            return Err(invalid("knorke.physics: invalid outlet volume"));
        }
        let accepted = liquid.pour_at(outlet, det::min(self.volume, requested))?;
        self.volume = det::max(self.volume - accepted, 0.0);
        Ok(accepted)
    }

    /// Releases an airborne parcel at a moving outlet in a 3D volume.
    /// The reservoir and receiving volume must use the same material.
    pub fn release_drop_into_volume(
        &mut self,
        liquid: &mut Liquid3,
        mut drop: Drop,
    ) -> Result<f32, Diagnostic> {
        if !amount(drop.volume) {
            return Err(invalid("knorke.physics: invalid outlet volume"));
        }
        let remaining = det::max(self.volume - drop.volume, 0.0);
        drop.volume = self.volume - remaining;
        if drop.volume > 0.0 {
            liquid.emit(drop)?;
            self.volume = remaining;
        }
        Ok(drop.volume)
    }
}

pub(crate) trait CoupledLiquid {
    fn prepare_bodies(&mut self) -> bool {
        false
    }
    fn displace(&mut self, _body: &crate::Body<crate::D3>, _dt: f32) {}
    fn advance(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic>;
    fn impulse(&self, body: &crate::Body<crate::D3>, gravity: f32, dt: f32) -> Vec3;
    fn wetting(&self) -> bool;
    fn contact_ratio(&self, point: Vec3) -> f32;
}

impl CoupledLiquid for Liquid {
    fn advance(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        self.step(dt, gravity)
    }
    fn impulse(&self, body: &crate::Body<crate::D3>, gravity: f32, dt: f32) -> Vec3 {
        self.body_impulse(body, gravity, dt)
    }
    fn wetting(&self) -> bool {
        self.wetting_enabled()
    }
    fn contact_ratio(&self, point: Vec3) -> f32 {
        self.contact_friction_ratio(point)
    }
}

/// Scene configuration is fixed for the lifetime of a domain and supplied again on replay.
/// The snapshot contains cell depths and airborne parcels. Restore uses preallocated buffers.
pub struct Liquid {
    frame: GridFrame,
    width: usize,
    terrain: Vec<f32>,
    depths: Vec<f32>,
    drops: Vec<Drop>,
    drop_limit: usize,
    material: Material,
    options: Options,
    work_depths: Vec<f32>,
    restore_drops: Vec<Drop>,
}

impl Liquid {
    /// Heights are row-major. The pool capacity is fixed at creation.
    pub fn new(
        frame: GridFrame,
        width: usize,
        heights: &[f32],
        drop_limit: usize,
        material: Material,
        options: Options,
    ) -> Result<Self, Diagnostic> {
        let valid_size = |size| (1.0e-6..=LIMIT).contains(&size);
        if width == 0
            || heights.is_empty()
            || !heights.len().is_multiple_of(width)
            || heights.len() > i32::MAX as usize
            || !frame.is_valid()
            || !bounded(frame.origin.x)
            || !bounded(frame.origin.y)
            || !valid_size(frame.cell_size.x)
            || !valid_size(frame.cell_size.y)
            || !heights.iter().copied().all(bounded)
            || !material.valid()
        {
            return Err(invalid("knorke.physics: invalid liquid domain"));
        }
        let drop_limit = if options.drop_substeps == 0 {
            0
        } else {
            drop_limit
        };
        Ok(Self {
            frame,
            width,
            terrain: heights.to_vec(),
            depths: vec![0.0; heights.len()],
            drops: Vec::with_capacity(drop_limit),
            drop_limit,
            material,
            options,
            work_depths: vec![0.0; heights.len()],
            restore_drops: Vec::with_capacity(drop_limit),
        })
    }

    /// Grid mapping used by the terrain.
    pub fn frame(&self) -> GridFrame {
        self.frame
    }
    /// Material of this domain.
    pub fn material(&self) -> Material {
        self.material
    }
    /// Airborne parcels, in emission order.
    pub fn drops(&self) -> &[Drop] {
        &self.drops
    }

    /// Row-major liquid depths, including the adhesive film.
    pub fn depths(&self) -> &[f32] {
        &self.depths
    }

    fn area(&self) -> f32 {
        self.frame.cell_size.x * self.frame.cell_size.y
    }

    fn index(&self, cell: At<Tile, IVec2>) -> Option<usize> {
        let x = usize::try_from(cell.value.x).ok()?;
        let y = usize::try_from(cell.value.y).ok()?;
        (x < self.width && y < self.depths.len() / self.width).then(|| y * self.width + x)
    }

    fn index_at(&self, position: Vec3) -> Option<usize> {
        self.index(
            self.frame
                .cell_of(At::new(Vec2::new(position.x, position.y))),
        )
    }

    /// Includes the adhesive film.
    pub fn depth(&self, cell: At<Tile, IVec2>) -> Option<f32> {
        Some(self.depths[self.index(cell)?])
    }

    /// Free-surface elevation, or terrain elevation in a dry cell.
    pub fn surface(&self, cell: At<Tile, IVec2>) -> Option<f32> {
        let index = self.index(cell)?;
        Some(self.surface_at(index))
    }

    fn surface_at(&self, index: usize) -> f32 {
        self.terrain[index] + self.depths[index]
    }

    /// Fraction of the surface covered by the retained film.
    pub fn wetness(&self, cell: At<Tile, IVec2>) -> Option<f32> {
        let depth = self.depth(cell)?;
        Some(if self.options.wetting && self.material.adhesion > 0.0 {
            (depth / self.material.adhesion).clamp(0.0, 1.0)
        } else {
            0.0
        })
    }

    /// Dry or lubricated Coulomb coefficient for the host's contact material.
    pub fn friction_at(&self, point: At<World2, Vec2>, dry: f32) -> f32 {
        let wetness = self.wetness(self.frame.cell_of(point)).unwrap_or(0.0);
        dry * (1.0 + wetness * (self.material.friction_ratio - 1.0))
    }

    pub(crate) fn wetting_enabled(&self) -> bool {
        self.options.wetting && self.material.adhesion > 0.0
    }

    pub(crate) fn contact_friction_ratio(&self, point: Vec3) -> f32 {
        let cell = self.frame.cell_of(At::new(Vec2::new(point.x, point.y)));
        let Some(index) = self.index(cell) else {
            return 1.0;
        };
        let terrain = self.terrain[index];
        let wet_height = self.surface_at(index) + self.material.adhesion;
        if point.z < terrain - self.material.adhesion || point.z > wet_height {
            return 1.0;
        }
        let wetness = self.wetness(cell).unwrap_or(0.0);
        1.0 + wetness * (self.material.friction_ratio - 1.0)
    }

    /// Total volume on the terrain and in the airborne pool.
    pub fn volume(&self) -> f64 {
        let depth: f64 = self.depths.iter().map(|&x| f64::from(x)).sum();
        depth * f64::from(self.area()) + self.drops.iter().map(|p| f64::from(p.volume)).sum::<f64>()
    }

    /// Validates volume bounds and that every airborne parcel is inside the domain.
    /// Register with the host's invariant set under [`INVALID_LIQUID_STATE`].
    pub fn check_state(&self, violations: &mut Violations<'_>) {
        for (index, &depth) in self.depths.iter().enumerate() {
            if !amount(depth) {
                violations.report(
                    alloc::format!("liquid cell {index} has invalid depth {depth}"),
                    None,
                );
            }
        }
        for (index, &drop) in self.drops.iter().enumerate() {
            if !self.valid_drop(drop) {
                violations.report(alloc::format!("liquid drop {index} is out of range"), None);
            }
        }
    }

    fn gradient(&self, cell: At<Tile, IVec2>) -> Option<Vec2> {
        let centre = self.surface(cell)?;
        let difference = |offset: IVec2, spacing| {
            let before = self.surface(At::new(cell.value - offset));
            let after = self.surface(At::new(cell.value + offset));
            let span = (u8::from(before.is_some()) + u8::from(after.is_some())).max(1);
            (after.unwrap_or(centre) - before.unwrap_or(centre)) / (f32::from(span) * spacing)
        };
        Some(Vec2::new(
            difference(IVec2::new(1, 0), self.frame.cell_size.x),
            difference(IVec2::new(0, 1), self.frame.cell_size.y),
        ))
    }

    /// Upward unit normal from neighbouring free-surface heights.
    pub fn normal(&self, cell: At<Tile, IVec2>) -> Option<Vec3> {
        let slope = self.gradient(cell)?;
        let normal = Vec3::new(-slope.x, -slope.y, 1.0);
        Some(normal * (1.0 / normal.length()))
    }

    /// Approximate concentration of light on a horizontal receiver plane.
    /// Returns one when disabled, on the domain boundary, or without three
    /// adjacent wet samples above the receiver.
    pub fn caustic_gain(
        &self,
        cell: At<Tile, IVec2>,
        light: Vec3,
        receiver_z: f32,
        optics: Optics,
    ) -> f32 {
        if !optics.caustics || !optics.refraction || light.z >= 0.0 || self.index(cell).is_none() {
            return 1.0;
        }
        let sample_surface = |sample| {
            let height = self.surface(sample)?;
            let normal = self.normal(sample)?;
            if self.depth(sample)? <= 0.0 || height <= receiver_z {
                return None;
            }
            let xy = self.frame.center(sample).value;
            Some((Vec3::new(xy.x, xy.y, height), normal))
        };
        let Some(origin) = sample_surface(cell) else {
            return 1.0;
        };
        let Some(x) = sample_surface(At::new(cell.value + IVec2::new(1, 0))) else {
            return 1.0;
        };
        let Some(y) = sample_surface(At::new(cell.value + IVec2::new(0, 1))) else {
            return 1.0;
        };
        self.material.optical.projected_caustic_gain(
            [origin, x, y],
            light,
            (Vec3::new(0.0, 0.0, receiver_z), Vec3::new(0.0, 0.0, 1.0)),
            optics,
        )
    }

    pub(crate) fn body_impulse(
        &self,
        body: &crate::Body<crate::D3>,
        gravity: f32,
        dt: f32,
    ) -> Vec3 {
        use crate::ShapeOps;
        let position = body.position();
        let point = At::new(Vec2::new(position.x, position.y));
        let cell = self.frame.cell_of(point);
        let Some(index) = self.index(cell) else {
            return Vec3::ZERO;
        };
        let depth = self.depths[index];
        let film = if self.options.wetting {
            self.material.adhesion
        } else {
            0.0
        };
        if depth <= film {
            return Vec3::ZERO;
        }
        let bounds = body.shape().bounds(position, body.rotation());
        let bottom = det::max(bounds.min.z, self.terrain[index]);
        let top = det::min(bounds.max.z, self.surface_at(index));
        let fraction = (top - bottom) / (bounds.max.z - bounds.min.z);
        if !fraction.is_finite() || fraction <= 0.0 {
            return Vec3::ZERO;
        }
        let volume = body.shape().mass(1.0).0 * fraction;
        let buoyancy = self.material.density * gravity * volume * dt;
        let drag = if self.options.viscosity {
            let slope = if self.options.flow {
                self.gradient(cell).unwrap_or(Vec2::ZERO)
            } else {
                Vec2::ZERO
            };
            let speed = (gravity * depth).sqrt();
            let flow = slope * (-speed / (1.0 + slope.length()));
            let relative = Vec3::new(flow.x, flow.y, 0.0) - body.linear_velocity();
            let viscosity = self.material.viscosity / self.material.density;
            relative * (body.mass() * (fraction * dt * (1.0 + viscosity)).clamp(0.0, 1.0))
        } else {
            Vec3::ZERO
        };
        drag + Vec3::new(0.0, 0.0, buoyancy)
    }

    /// Deposits water for one tick using row-major rainfall rates in world
    /// length per second. Supply zero for covered cells. Rain joins the surface
    /// and adhesive film directly; visual drops may be drawn independently.
    /// An invalid rate or depth leaves every cell unchanged.
    pub fn rain(&mut self, dt: f32, rates: impl Column<f32>) -> Result<(), Diagnostic> {
        let invalid = || invalid("knorke.physics: invalid rain rate, timestep, or coverage");
        if !(0.0..=1.0).contains(&dt) || rates.len() != self.depths.len() {
            return Err(invalid());
        }
        for (index, (&depth, next)) in self.depths.iter().zip(&mut self.work_depths).enumerate() {
            let rate = *rates.get(index).ok_or_else(invalid)?;
            *next = depth + dt * rate;
            if !amount(rate) || !amount(*next) {
                return Err(invalid());
            }
        }
        core::mem::swap(&mut self.depths, &mut self.work_depths);
        Ok(())
    }

    /// Source at the sync point, in cubic world units.
    pub fn pour(&mut self, cell: At<Tile, IVec2>, volume: f32) -> Result<(), Diagnostic> {
        let index = self
            .index(cell)
            .ok_or_else(|| invalid("knorke.physics: source outside liquid domain"))?;
        let next = self.depths[index] + volume / self.area();
        if !amount(volume) || !amount(next) {
            return Err(invalid("knorke.physics: invalid source volume"));
        }
        self.depths[index] = next;
        Ok(())
    }

    /// Removes up to the requested volume. Returns the volume actually removed.
    pub fn drain(&mut self, cell: At<Tile, IVec2>, volume: f32) -> Result<f32, Diagnostic> {
        let index = self
            .index(cell)
            .ok_or_else(|| invalid("knorke.physics: drain outside liquid domain"))?;
        if !amount(volume) {
            return Err(invalid("knorke.physics: invalid drain volume"));
        }
        let depth = self.depths[index];
        self.depths[index] = det::max(depth - volume / self.area(), 0.0);
        Ok((depth - self.depths[index]) * self.area())
    }

    fn valid_drop(&self, drop: Drop) -> bool {
        let p = drop.position;
        let v = drop.velocity;
        [p.x, p.y, p.z, v.x, v.y, v.z].into_iter().all(bounded)
            && self.index_at(p).is_some()
            && amount(drop.volume)
            && drop.volume > 0.0
            && amount(drop.volume / self.area())
    }

    /// Emits a parcel at the sync point. On capacity exhaustion the source keeps its volume.
    pub fn emit(&mut self, drop: Drop) -> Result<(), Diagnostic> {
        if self.drops.len() == self.drop_limit || !self.valid_drop(drop) {
            return Err(invalid("knorke.physics: invalid drop or drop pool full"));
        }
        self.drops.push(drop);
        Ok(())
    }

    /// Moves a parcel from a reservoir cell into the air, for example from a
    /// recirculating fountain. Leaves the reservoir untouched if emission fails.
    pub fn pump(&mut self, reservoir: At<Tile, IVec2>, drop: Drop) -> Result<(), Diagnostic> {
        let index = self
            .index(reservoir)
            .ok_or_else(|| invalid("knorke.physics: reservoir outside liquid domain"))?;
        let depth = drop.volume / self.area();
        let remaining = self.depths[index] - depth;
        if remaining < 0.0 || remaining == self.depths[index] {
            return Err(invalid(
                "knorke.physics: insufficient usable reservoir volume",
            ));
        }
        self.emit(drop)?;
        self.depths[index] = remaining;
        Ok(())
    }

    /// Advances a fixed tick. Flow is a conservative downhill relaxation of free-surface
    /// heights, with a limiter at dry fronts. It assumes constant density.
    pub fn step(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        if !(0.0..=1.0).contains(&dt) || !amount(gravity) {
            return Err(invalid(
                "knorke.physics: invalid liquid timestep or gravity",
            ));
        }
        if dt == 0.0 {
            return Ok(());
        }
        if !self.drops.is_empty() {
            let substeps = self.options.drop_substeps;
            let sub_dt = dt / f32::from(substeps);
            for _ in 0..substeps {
                self.step_drops(sub_dt, gravity);
            }
        }
        if self.options.flow && gravity > 0.0 {
            let mobility = if self.options.viscosity {
                1.0 / (1.0 + 1000.0 * self.material.viscosity / self.material.density)
            } else {
                1.0
            };
            let x = (mobility * gravity * dt / self.frame.cell_size.x).clamp(0.0, 1.0);
            let y = (mobility * gravity * dt / self.frame.cell_size.y).clamp(0.0, 1.0);
            self.work_depths.fill(0.0);
            for cell in 0..self.depths.len() {
                if cell % self.width + 1 < self.width {
                    self.exchange(cell, cell + 1, x);
                }
                if cell + self.width < self.depths.len() {
                    self.exchange(cell, cell + self.width, y);
                }
            }
            for (depth, &delta) in self.depths.iter_mut().zip(&self.work_depths) {
                *depth = (*depth + delta).clamp(0.0, LIMIT);
            }
        }
        Ok(())
    }

    fn exchange(&mut self, a: usize, b: usize, rate: f32) {
        let head = self.surface_at(a) - self.surface_at(b);
        let (source, target) = if head >= 0.0 { (a, b) } else { (b, a) };
        let film = if self.options.wetting {
            self.material.adhesion
        } else {
            0.0
        };
        let pinning = if self.options.capillarity && self.depths[target] <= film {
            let cohesion = if self.depths[target] > 0.0 {
                self.material.cohesion
            } else {
                1.0
            };
            self.material.surface_tension * cohesion
        } else {
            0.0
        };
        // Every cell has at most four incident edges. Reserve one quarter of
        // its stock and capacity per edge so simultaneous fluxes stay bounded.
        let available = 0.25 * det::max(self.depths[source] - film, 0.0);
        let capacity = 0.25 * (LIMIT - self.depths[target]);
        let transfer = det::min(
            det::min(available, capacity),
            // A cell has at most four neighbours. This weight damps even the
            // highest spatial frequency without alternating its sign.
            0.125 * rate * det::max(head.abs() - pinning, 0.0),
        );
        self.work_depths[source] -= transfer;
        self.work_depths[target] += transfer;
    }

    fn step_drops(&mut self, dt: f32, gravity: f32) {
        let mut kept = 0;
        for i in 0..self.drops.len() {
            let mut drop = self.drops[i];
            drop.velocity.z = (drop.velocity.z - gravity * dt).clamp(-LIMIT, LIMIT);
            let mut next = drop.position + drop.velocity * dt;
            next.z = next.z.clamp(-LIMIT, LIMIT);
            // Reflect at the sides of the closed domain. Terrain contact is sampled
            // once per substep, so small obstacles need a finer timestep.
            if !bounded(next.x) || !bounded(next.y) || self.index_at(next).is_none() {
                next.x = drop.position.x;
                next.y = drop.position.y;
                drop.velocity.x = -drop.velocity.x;
                drop.velocity.y = -drop.velocity.y;
            }
            let cell = self
                .index_at(next)
                .expect("drop is inside the closed domain");
            let surface = self.surface_at(cell);
            if next.z <= surface {
                let depth = self.depths[cell] + drop.volume / self.area();
                if amount(depth) {
                    self.depths[cell] = depth;
                    continue;
                }
                next.z = surface.clamp(-LIMIT, LIMIT);
                drop.velocity = Vec3::ZERO;
            }
            drop.position = next;
            self.drops[kept] = drop;
            kept += 1;
        }
        self.drops.truncate(kept);
    }
}

impl Inspect for Liquid {
    fn inspect(&self, visitor: &mut dyn Visitor) {
        visitor.field("cells", self.depths.len() as u64);
        visitor.field("drops", self.drops.len() as u64);
        visitor.field("drop_capacity", self.drop_limit as u64);
        visitor.field("volume", self.volume());
    }
}

impl Snapshot for Liquid {
    const ID: &'static str = "knorke.physics.liquid";
    const VERSION: u16 = 1;

    fn save(&self, writer: &mut Writer<'_>) {
        writer.put_slice(&self.depths);
        writer.put_len(self.drops.len());
        for drop in &self.drops {
            writer.put(&drop.position);
            writer.put(&drop.velocity);
            writer.put(&drop.volume);
        }
    }

    fn restore(&mut self, _version: u16, reader: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let invalid = SnapshotError::Invalid("knorke.physics: invalid liquid snapshot");
        if reader.get_len()? != self.depths.len() {
            return Err(invalid);
        }
        for depth in &mut self.work_depths {
            *depth = reader.get()?;
            if !amount(*depth) {
                return Err(invalid);
            }
        }
        let count = reader.get_len()?;
        if count > self.drop_limit {
            return Err(invalid);
        }
        self.restore_drops.clear();
        for _ in 0..count {
            let drop = Drop {
                position: reader.get()?,
                velocity: reader.get()?,
                volume: reader.get()?,
            };
            if !self.valid_drop(drop) {
                return Err(invalid);
            }
            self.restore_drops.push(drop);
        }
        if reader.remaining() != 0 {
            return Err(invalid);
        }
        core::mem::swap(&mut self.depths, &mut self.work_depths);
        core::mem::swap(&mut self.drops, &mut self.restore_drops);
        Ok(())
    }
}
