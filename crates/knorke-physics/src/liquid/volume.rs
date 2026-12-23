//! Bounded three-dimensional liquid volumes in a +Z-up world.

use super::{
    LiquidDomain, Material, Options, Parcel, amount, invalid_domain, invalid_input, pool_full,
};
use alloc::{vec, vec::Vec};
use knorke_math::{At, GridFrame3, IVec3, Vec3, Voxel, World3, det};
use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::{Column, Diagnostic, Reader, Snapshot, SnapshotError, Writer};

mod impact;
mod transport;
use transport::Momentum;

/// A rectangular volume of equal cubic cells, indexed X first, then Y, then Z.
/// Static solid cells can form shelves, pipes and overhangs. Each fluid cell
/// stores a fill fraction at constant density. Gravity settles fractions
/// downwards and horizontal exchange approximates pressure equalization.
/// The optional momentum mode stores face velocities and approximates
/// hydrostatic pressure, inertial flow and displacement by moving bodies.
///
/// Scene configuration (frame, size, solid cells, material, options, parcel capacity and the
/// `with_*` switches) is fixed for the lifetime of a domain and supplied again on replay. The
/// snapshot holds fill fractions, airborne parcels, the evaporated volume and, in inertial
/// mode, face velocities and moving-body occupancy.
pub struct Liquid {
    frame: GridFrame3,
    size: [usize; 3],
    solid: Vec<bool>,
    fill: Vec<f32>,
    delta: Vec<f32>,
    parcels: Vec<Parcel>,
    parcel_scratch: Vec<Parcel>,
    parcel_capacity: usize,
    material: Material,
    options: Options,
    momentum: Option<Momentum>,
    drying_rate: f32,
    evaporated: f64,
    impact_spray: bool,
}

impl Liquid {
    /// Constructs a volume of `size` voxels (X, Y, Z) on a frame with cubic voxels. `solid`
    /// lists X first, then Y, then Z. All state buffers are allocated here; no parcel pool
    /// until [`with_parcel_capacity`](Self::with_parcel_capacity).
    pub fn new(
        frame: GridFrame3,
        size: [usize; 3],
        solid: impl Column<bool>,
        material: Material,
        options: Options,
    ) -> Result<Self, Diagnostic> {
        let error = || invalid_domain("knorke.physics.liquid: invalid volume");
        let count = size[0]
            .checked_mul(size[1])
            .and_then(|n| n.checked_mul(size[2]))
            .ok_or_else(error)?;
        if count == 0
            || count != solid.len()
            || count > i32::MAX as usize
            || !frame.is_valid()
            || !frame.is_cubic()
            || !(1.0e-6..=1.0e6).contains(&frame.cell_size.x)
            || !material.valid()
        {
            return Err(error());
        }
        let walls: Vec<_> = solid.iter().copied().collect();
        if walls.len() != count {
            return Err(error());
        }
        Ok(Self {
            frame,
            size,
            solid: walls,
            fill: vec![0.0; count],
            delta: vec![0.0; count],
            parcels: Vec::new(),
            parcel_scratch: Vec::new(),
            parcel_capacity: 0,
            material,
            options,
            momentum: None,
            drying_rate: 0.0,
            evaporated: 0.0,
            impact_spray: true,
        })
    }

    /// Enables inertial transport and rigid-body displacement. Allocates the
    /// face velocities and pressure scratch once, at scene setup.
    pub fn with_inertial_flow(mut self) -> Self {
        self.momentum = Some(Momentum::new(self.fill.len()));
        self
    }

    /// Controls automatic dressing of impacts with airborne spray in
    /// inertial domains. Pressure impulses still propagate when disabled.
    pub fn with_impact_spray(mut self, enabled: bool) -> Self {
        self.impact_spray = enabled;
        self
    }

    /// Enables evaporation at a depth per second on exposed liquid surfaces.
    /// Zero disables drying. Evaporated volume is tracked separately.
    pub fn with_drying(mut self, rate: f32) -> Result<Self, Diagnostic> {
        if !amount(rate) {
            return Err(invalid_domain("knorke.physics.liquid: invalid drying rate"));
        }
        self.drying_rate = rate;
        Ok(self)
    }

    /// Approximate velocity from adjacent grid faces at a world point. Zero without
    /// [`with_inertial_flow`](Self::with_inertial_flow).
    pub fn velocity_at(&self, position: At<World3, Vec3>) -> Vec3 {
        self.velocity_raw(position.value)
    }

    pub(super) fn velocity_raw(&self, position: Vec3) -> Vec3 {
        let Some(momentum) = &self.momentum else {
            return Vec3::ZERO;
        };
        let Some((cell, _)) = self.point(position) else {
            return Vec3::ZERO;
        };
        let Some(index) = self.index(cell) else {
            return Vec3::ZERO;
        };
        momentum.sample(index, cell, self.size)
    }

    /// Starts collecting moving-body occupancy for this tick; `false` without inertial flow.
    pub(super) fn begin_displacement(&mut self) -> bool {
        if let Some(momentum) = &mut self.momentum {
            momentum.begin();
            true
        } else {
            false
        }
    }

    /// Whether bodies push liquid out of their cells.
    pub(super) fn displaces(&self) -> bool {
        self.momentum.is_some()
    }

    pub(super) fn viscosity_enabled(&self) -> bool {
        self.options.viscosity
    }

    pub(super) fn adhesion_depth(&self) -> f32 {
        if self.options.wetting {
            self.material.adhesion
        } else {
            0.0
        }
    }
    pub(super) fn free_parcel_slots(&self) -> usize {
        self.parcel_capacity - self.parcels.len()
    }

    /// Reserves the airborne parcel pool at scene setup. Zero keeps voxel-only transport.
    /// `Options::parcel_substeps == 0` disables emission and keeps the pool empty.
    pub fn with_parcel_capacity(mut self, capacity: usize) -> Self {
        if self.options.parcel_substeps != 0 {
            self.parcel_capacity = capacity;
            self.parcels.reserve_exact(capacity);
            self.parcel_scratch.reserve_exact(capacity);
        }
        self
    }

    /// Parcels currently airborne, in emission order.
    pub fn parcels(&self) -> &[Parcel] {
        &self.parcels
    }

    fn valid_parcel(&self, parcel: Parcel) -> bool {
        parcel.finite()
            && self
                .point(parcel.position)
                .and_then(|(cell, _)| self.fill_index(cell))
                .is_some()
    }

    /// Emits a parcel from a free cell. On failure the source keeps its water.
    pub fn emit(&mut self, parcel: Parcel) -> Result<(), Diagnostic> {
        if self.parcels.len() == self.parcel_capacity {
            return Err(pool_full());
        }
        if !self.valid_parcel(parcel) {
            return Err(invalid_input("knorke.physics.liquid: invalid parcel"));
        }
        self.parcels.push(parcel);
        Ok(())
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> Option<usize> {
        let [w, h, d] = self.size;
        (x < w && y < h && z < d).then(|| (z * h + y) * w + x)
    }

    fn voxel(&self, cell: At<Voxel, IVec3>) -> Option<[usize; 3]> {
        let c = cell.value;
        let cell = [
            usize::try_from(c.x).ok()?,
            usize::try_from(c.y).ok()?,
            usize::try_from(c.z).ok()?,
        ];
        self.index(cell).map(|_| cell)
    }

    /// The voxel of a world point and the point's height within it (0 at the bottom face,
    /// 1 at the top face).
    pub(super) fn point(&self, p: Vec3) -> Option<([usize; 3], f32)> {
        let t = self.frame.voxel(At::new(p)).value;
        if !p.x.is_finite() || !p.y.is_finite() || !(0.0..self.size[2] as f32).contains(&t.z) {
            return None;
        }
        let xy = self.frame.cell_of(At::new(p)).value;
        let layer = t.z as usize;
        Some((
            [
                usize::try_from(xy.x).ok()?,
                usize::try_from(xy.y).ok()?,
                layer,
            ],
            t.z - layer as f32,
        ))
    }

    /// Width, height and depth in voxels.
    pub fn size(&self) -> [usize; 3] {
        self.size
    }

    /// Where the voxels lie in the world.
    pub fn frame(&self) -> GridFrame3 {
        self.frame
    }

    pub(super) fn cell_edge(&self) -> f32 {
        self.frame.cell_size.x
    }

    pub(super) fn corner(&self, [x, y, z]: [usize; 3]) -> Vec3 {
        self.frame
            .corner(At::new(IVec3::new(x as i32, y as i32, z as i32)))
            .value
    }

    /// Shared liquid material.
    pub fn material(&self) -> Material {
        self.material
    }

    pub(super) fn cell_volume(&self) -> f64 {
        let edge = f64::from(self.cell_edge());
        edge * edge * edge
    }

    /// Total liquid in cubic world units, including falling parcels and films.
    pub fn volume(&self) -> f64 {
        self.fill.iter().map(|&f| f64::from(f)).sum::<f64>() * self.cell_volume()
            + self
                .parcels
                .iter()
                .map(|parcel| f64::from(parcel.volume))
                .sum::<f64>()
    }

    /// Cumulative volume in cubic world units removed by drying.
    pub fn evaporated(&self) -> f64 {
        self.evaporated
    }

    /// Liquid fraction in an open voxel. Solid and out-of-volume cells return `None`.
    pub fn fill(&self, cell: At<Voxel, IVec3>) -> Option<f32> {
        self.fill_index(self.voxel(cell)?)
    }

    pub(super) fn fill_index(&self, cell: [usize; 3]) -> Option<f32> {
        let index = self.index(cell)?;
        (!self.solid[index]).then_some(self.fill[index])
    }

    /// Fraction in the voxel at this world position. Solid and exterior return zero.
    pub fn fill_at(&self, position: At<World3, Vec3>) -> f32 {
        self.point(position.value)
            .and_then(|(cell, _)| self.fill_index(cell))
            .unwrap_or(0.0)
    }

    /// Whether a position lies within the occupied bottom fraction of its voxel.
    pub fn contains(&self, position: At<World3, Vec3>) -> bool {
        self.contains_raw(position.value)
    }

    pub(super) fn contains_raw(&self, position: Vec3) -> bool {
        self.point(position)
            .is_some_and(|(cell, height)| self.fill_index(cell).is_some_and(|f| f > height))
    }

    /// True for a solid cell at this world position. The domain exterior is open
    /// to queries and closed to the fluid solver.
    pub fn solid_at(&self, position: At<World3, Vec3>) -> bool {
        self.point(position.value)
            .and_then(|(cell, _)| self.index(cell))
            .is_some_and(|index| self.solid[index])
    }

    /// Outward normal of the nearest face of an occupied voxel fraction.
    /// Useful at a ray-entry point for approximate 3D reflection and refraction.
    pub fn surface_normal(&self, position: At<World3, Vec3>) -> Option<Vec3> {
        let position = position.value;
        let (cell, height) = self.point(position)?;
        let fill = self.fill_index(cell)?;
        if height >= fill {
            return None;
        }
        let (origin, edge) = (self.corner(cell), self.cell_edge());
        let x = (position.x - origin.x) / edge;
        let y = (position.y - origin.y) / edge;
        [
            (x, Vec3::new(-1.0, 0.0, 0.0)),
            (1.0 - x, Vec3::new(1.0, 0.0, 0.0)),
            (y, Vec3::new(0.0, -1.0, 0.0)),
            (1.0 - y, Vec3::new(0.0, 1.0, 0.0)),
            (height, Vec3::new(0.0, 0.0, -1.0)),
            (fill - height, Vec3::new(0.0, 0.0, 1.0)),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, normal)| normal)
    }

    /// Adds water up to the voxel's free capacity. Returns the volume accepted,
    /// allowing taps or moving reservoirs to keep any rejected water.
    pub fn pour(&mut self, cell: At<Voxel, IVec3>, volume: f32) -> Result<f32, Diagnostic> {
        self.change(self.voxel(cell), volume, true)
    }

    /// Adds water at a world position, for example a moving outlet.
    pub fn pour_at(&mut self, position: At<World3, Vec3>, volume: f32) -> Result<f32, Diagnostic> {
        let cell = self.point(position.value).map(|(cell, _)| cell);
        self.change(cell, volume, true)
    }

    /// Removes up to the requested volume from a voxel. Returns the volume removed.
    pub fn drain(&mut self, cell: At<Voxel, IVec3>, volume: f32) -> Result<f32, Diagnostic> {
        self.change(self.voxel(cell), volume, false)
    }

    /// Removes up to the requested volume from the open voxel at a world point.
    pub fn drain_at(&mut self, position: At<World3, Vec3>, volume: f32) -> Result<f32, Diagnostic> {
        let cell = self.point(position.value).map(|(cell, _)| cell);
        self.change(cell, volume, false)
    }

    fn change(
        &mut self,
        cell: Option<[usize; 3]>,
        volume: f32,
        add: bool,
    ) -> Result<f32, Diagnostic> {
        let index = cell
            .and_then(|cell| self.index(cell))
            .filter(|&i| !self.solid[i])
            .ok_or_else(|| {
                invalid_input("knorke.physics.liquid: source or drain outside open voxels")
            })?;
        if !amount(volume) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid source or drain volume",
            ));
        }
        let old = self.fill[index];
        let fraction = (f64::from(volume) / self.cell_volume()) as f32;
        let change = if add { fraction } else { -fraction };
        let next = (old + change).clamp(0.0, 1.0);
        self.fill[index] = next;
        Ok((f64::from((next - old).abs()) * self.cell_volume()) as f32)
    }

    /// Deposits vertically falling rain into the top open voxel of each column.
    /// A roof below the top catches the resulting downward flow. A column whose
    /// top is solid or full rejects rain. Returns the accepted volume.
    /// Rates are world length per second, in row-major XY order.
    pub fn rain(&mut self, dt: f32, rates: impl Column<f32>) -> Result<f64, Diagnostic> {
        let plane = self.size[0] * self.size[1];
        let error = || invalid_input("knorke.physics.liquid: invalid rain rates or timestep");
        if !(0.0..=1.0).contains(&dt) || rates.len() != plane {
            return Err(error());
        }
        let top = self.fill.len() - plane;
        let mut accepted = 0.0;
        for i in 0..plane {
            let rate = *rates.get(i).ok_or_else(error)?;
            if !amount(rate) {
                return Err(error());
            }
            let index = top + i;
            let old = self.fill[index];
            let next = if self.solid[index] {
                old
            } else {
                (old + dt * rate / self.cell_edge()).clamp(0.0, 1.0)
            };
            self.delta[index] = next;
            accepted += f64::from(next - old);
        }
        self.fill[top..].copy_from_slice(&self.delta[top..]);
        Ok(accepted * self.cell_volume())
    }

    /// Advances one tick; `gravity` is the acceleration along −Z. Gravity transfers water
    /// into lower empty capacity, followed by simultaneous level exchange between supported
    /// neighbours.
    pub fn step(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        if !(0.0..=1.0).contains(&dt) || !amount(gravity) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid timestep or gravity",
            ));
        }
        if dt == 0.0 {
            return Ok(());
        }
        if !self.parcels.is_empty() {
            let substeps = self.options.parcel_substeps;
            for _ in 0..substeps {
                self.step_parcels(dt / f32::from(substeps), gravity);
            }
        }
        if self.drying_rate > 0.0 {
            self.dry(dt);
        }
        if !self.options.flow || (gravity == 0.0 && self.momentum.is_none()) {
            return Ok(());
        }
        let [w, h, _] = self.size;
        let plane = w * h;
        let edge = self.cell_edge();
        let rate = (gravity * dt * dt / edge).clamp(0.0, 1.0).sqrt();
        let mobility = if self.options.viscosity {
            1.0 / (1.0 + 1000.0 * self.material.viscosity / self.material.density)
        } else {
            1.0
        };
        let rate = rate * mobility;
        if let Some(momentum) = &mut self.momentum {
            momentum.commit_occupancy();
        }
        for upper in plane..self.fill.len() {
            let lower = upper - plane;
            if !self.solid[lower] {
                let occupied = self.momentum.as_ref().map_or(0.0, |m| m.occupied(lower));
                let room = det::max(1.0 - self.fill[lower] - occupied, 0.0);
                let transfer = if let Some(momentum) = &mut self.momentum {
                    momentum.fall(lower, self.fill[upper], room, edge, dt, gravity, mobility)
                } else {
                    det::min(self.fill[upper] * rate, room)
                };
                self.fill[upper] -= transfer;
                self.fill[lower] += transfer;
            }
        }
        let adhesion = self.adhesion_depth();
        if let Some(momentum) = &mut self.momentum {
            momentum.advance(
                self.size,
                &self.solid,
                &mut self.fill,
                edge,
                dt,
                gravity,
                mobility,
                adhesion,
                if self.options.capillarity {
                    self.material.surface_tension
                } else {
                    0.0
                },
            );
            return Ok(());
        }
        self.delta.fill(0.0);
        for i in 0..self.fill.len() {
            if i % w + 1 < w {
                self.exchange(i, i + 1, plane, rate);
            }
            if (i / w) % h + 1 < h {
                self.exchange(i, i + w, plane, rate);
            }
        }
        for (f, &delta) in self.fill.iter_mut().zip(&self.delta) {
            *f = (*f + delta).clamp(0.0, 1.0);
        }
        Ok(())
    }

    fn dry(&mut self, dt: f32) {
        let plane = self.size[0] * self.size[1];
        let fraction = self.drying_rate * dt / self.cell_edge();
        let mut removed = 0.0;
        for i in 0..self.fill.len() {
            if i + plane < self.fill.len() && (self.solid[i + plane] || self.fill[i + plane] > 0.0)
            {
                continue;
            }
            let old = self.fill[i];
            self.fill[i] = det::max(old - fraction, 0.0);
            removed += f64::from(old - self.fill[i]);
        }
        self.evaporated += removed * self.cell_volume();
    }

    fn supported(&self, index: usize, plane: usize) -> bool {
        index < plane || self.solid[index - plane] || self.fill[index - plane] >= 0.99
    }

    fn exchange(&mut self, a: usize, b: usize, plane: usize, rate: f32) {
        if self.solid[a] || self.solid[b] {
            return;
        }
        let head = self.fill[a] - self.fill[b];
        let (source, target) = if head >= 0.0 { (a, b) } else { (b, a) };
        if !self.supported(source, plane) {
            return;
        }
        let edge = self.cell_edge();
        let film = if self.options.wetting {
            (self.material.adhesion / edge).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let pinning = if self.options.capillarity && self.fill[target] <= film {
            let cohesion = if self.fill[target] > 0.0 {
                self.material.cohesion
            } else {
                1.0
            };
            self.material.surface_tension * cohesion / edge
        } else {
            0.0
        };
        let stock = 0.25 * det::max(self.fill[source] - film, 0.0);
        let capacity = 0.25 * (1.0 - self.fill[target]);
        let transfer = det::min(
            det::min(stock, capacity),
            0.125 * rate * det::max(head.abs() - pinning, 0.0),
        );
        self.delta[source] -= transfer;
        self.delta[target] += transfer;
    }

    /// Factor for a dry Coulomb coefficient at an immersed or wetted point in the volume.
    pub fn friction_ratio_at(&self, position: At<World3, Vec3>) -> f32 {
        self.friction_ratio_raw(position.value)
    }

    pub(super) fn friction_ratio_raw(&self, position: Vec3) -> f32 {
        if !self.options.wetting || self.material.adhesion == 0.0 {
            return 1.0;
        }
        let Some((cell, height)) = self.point(position) else {
            return 1.0;
        };
        let fraction = self.fill_index(cell).unwrap_or(0.0);
        let film = self.material.adhesion / self.cell_edge();
        let wetness = if height <= fraction + film {
            (fraction / film).clamp(0.0, 1.0)
        } else {
            0.0
        };
        1.0 + wetness * (self.material.friction_ratio - 1.0)
    }

    /// Validates fill fractions (within `0..=1`, zero in solid voxels), airborne parcels and,
    /// in inertial mode, face velocities. Register with the host's invariant set under
    /// [`INVALID_STATE`](super::INVALID_STATE).
    pub fn check_state(&self, violations: &mut Violations<'_>) {
        for (index, (&fill, &solid)) in self.fill.iter().zip(&self.solid).enumerate() {
            if !(0.0..=1.0).contains(&fill) || (solid && fill != 0.0) {
                violations.report(
                    alloc::format!("liquid voxel {index} has invalid fill {fill}"),
                    None,
                );
            }
        }
        for (index, &parcel) in self.parcels.iter().enumerate() {
            if !self.valid_parcel(parcel) {
                violations.report(
                    alloc::format!("liquid parcel {index} is out of range"),
                    None,
                );
            }
        }
        if let Some(momentum) = &self.momentum
            && let Some(index) = momentum.first_invalid()
        {
            violations.report(
                alloc::format!("liquid face velocity {index} is out of range"),
                None,
            );
        }
        if !self.evaporated.is_finite() || self.evaporated < 0.0 {
            violations.report(
                alloc::format!("evaporated volume {} is invalid", self.evaporated),
                None,
            );
        }
    }
}

impl LiquidDomain for Liquid {
    fn material(&self) -> Material {
        Liquid::material(self)
    }
    fn parcels(&self) -> &[Parcel] {
        Liquid::parcels(self)
    }
    fn volume(&self) -> f64 {
        Liquid::volume(self)
    }
    fn emit(&mut self, parcel: Parcel) -> Result<(), Diagnostic> {
        Liquid::emit(self, parcel)
    }
    fn pour_at(&mut self, position: At<World3, Vec3>, volume: f32) -> Result<f32, Diagnostic> {
        Liquid::pour_at(self, position, volume)
    }
    fn friction_ratio_at(&self, position: At<World3, Vec3>) -> f32 {
        Liquid::friction_ratio_at(self, position)
    }
    fn step(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        Liquid::step(self, dt, gravity)
    }
    fn check_state(&self, violations: &mut Violations<'_>) {
        Liquid::check_state(self, violations);
    }
}

impl Inspect for Liquid {
    fn inspect(&self, visitor: &mut dyn Visitor) {
        visitor.field("voxels", self.fill.len() as u64);
        visitor.field("parcels", self.parcels.len() as u64);
        visitor.field("parcel_capacity", self.parcel_capacity as u64);
        visitor.field("volume", self.volume());
        visitor.field("evaporated", self.evaporated);
        visitor.field("inertial", self.momentum.is_some());
    }
}

impl Snapshot for Liquid {
    const ID: &'static str = "knorke.physics.liquid";
    const VERSION: u16 = 1;

    fn save(&self, writer: &mut Writer<'_>) {
        writer.put_slice(&self.fill);
        writer.put_len(self.parcels.len());
        for parcel in &self.parcels {
            writer.put(parcel);
        }
        writer.put(&self.evaporated);
        writer.put(&self.momentum.is_some());
        if let Some(momentum) = &self.momentum {
            momentum.save(writer);
        }
    }

    fn restore(&mut self, _version: u16, reader: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let error = SnapshotError::Invalid("knorke.physics.liquid: invalid volume snapshot");
        if reader.get_len()? != self.fill.len() {
            return Err(error);
        }
        for (value, &solid) in self.delta.iter_mut().zip(&self.solid) {
            *value = reader.get()?;
            if !(0.0..=1.0).contains(value) || (solid && *value != 0.0) {
                return Err(error);
            }
        }
        let count = reader.get_len()?;
        if count > self.parcel_capacity {
            return Err(error);
        }
        self.parcel_scratch.clear();
        for _ in 0..count {
            let parcel: Parcel = reader.get()?;
            if !self.valid_parcel(parcel) {
                return Err(error);
            }
            self.parcel_scratch.push(parcel);
        }
        let evaporated = reader.get::<f64>()?;
        if !evaporated.is_finite() || evaporated < 0.0 {
            return Err(error);
        }
        // The inertial switch is scene configuration: the snapshot must match it.
        if reader.get::<bool>()? != self.momentum.is_some() {
            return Err(error);
        }
        if let Some(momentum) = &mut self.momentum {
            momentum.read(reader)?;
        }
        if reader.remaining() != 0 {
            return Err(error);
        }
        core::mem::swap(&mut self.fill, &mut self.delta);
        core::mem::swap(&mut self.parcels, &mut self.parcel_scratch);
        self.evaporated = evaporated;
        Ok(())
    }
}
