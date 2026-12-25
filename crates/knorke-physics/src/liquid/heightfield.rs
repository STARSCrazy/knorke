//! 2.5D liquid heightfield: one free surface per ground cell over static terrain.

use super::{
    LIMIT, LiquidDomain, Material, Options, Parcel, amount, bounded, invalid_domain, invalid_input,
    pool_full,
};
use alloc::{vec, vec::Vec};
use knorke_math::{At, GridFrame, IVec2, Tile, Vec2, Vec3, World3, det};
use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::{Column, Diagnostic, Reader, Snapshot, SnapshotError, Writer};

/// Liquid depth over row-major terrain heights on a [`GridFrame`] in the ground plane, with
/// a bounded pool of airborne parcels. Cheaper than [`Liquid`](super::Liquid) for large,
/// mostly flat water; one free surface per cell, no overhangs.
///
/// Scene configuration (frame, terrain, material, options, parcel capacity) is fixed for the
/// lifetime of a domain and supplied again on replay. The snapshot contains cell depths and
/// airborne parcels; restore uses preallocated buffers.
pub struct LiquidHeightfield {
    frame: GridFrame,
    width: usize,
    terrain: Vec<f32>,
    depths: Vec<f32>,
    parcels: Vec<Parcel>,
    parcel_capacity: usize,
    material: Material,
    options: Options,
    creeps: bool,
    work_depths: Vec<f32>,
    restore_parcels: Vec<Parcel>,
}

impl LiquidHeightfield {
    /// Heights are row-major, `width` cells per row. No parcel pool until
    /// [`with_parcel_capacity`](Self::with_parcel_capacity).
    pub fn new(
        frame: GridFrame,
        width: usize,
        heights: &[f32],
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
            return Err(invalid_domain("knorke.physics.liquid: invalid heightfield"));
        }
        Ok(Self {
            frame,
            width,
            terrain: heights.to_vec(),
            depths: vec![0.0; heights.len()],
            parcels: Vec::new(),
            parcel_capacity: 0,
            material,
            options,
            creeps: false,
            work_depths: vec![0.0; heights.len()],
            restore_parcels: Vec::new(),
        })
    }

    /// Reserves the airborne parcel pool at scene setup. `Options::parcel_substeps == 0`
    /// disables emission and keeps the pool empty.
    pub fn with_parcel_capacity(mut self, capacity: usize) -> Self {
        if self.options.parcel_substeps != 0 {
            self.parcel_capacity = capacity;
            self.parcels.reserve_exact(capacity);
            self.restore_parcels.reserve_exact(capacity);
        }
        self
    }

    /// For what is thick, such as slime: a layer runs down a slope the slower the thinner it is
    /// (with the cube of its depth over the adhesive film, Nusselt), and drags on bodies as
    /// Stokes says instead of as water does.
    pub fn with_creeping_flow(mut self) -> Self {
        self.creeps = true;
        self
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
    pub fn parcels(&self) -> &[Parcel] {
        &self.parcels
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

    fn cell_at(&self, position: Vec3) -> At<Tile, IVec2> {
        self.frame
            .cell_of(At::new(Vec2::new(position.x, position.y)))
    }

    fn index_at(&self, position: Vec3) -> Option<usize> {
        self.index(self.cell_at(position))
    }

    /// Liquid depth, including the adhesive film.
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
        Some(if self.wetting_enabled() {
            (depth / self.material.adhesion).clamp(0.0, 1.0)
        } else {
            0.0
        })
    }

    pub(super) fn wetting_enabled(&self) -> bool {
        self.options.wetting && self.material.adhesion > 0.0
    }

    /// Factor for a dry Coulomb coefficient at a contact point. Wet only within the
    /// adhesive film around the free surface of the point's cell.
    pub fn friction_ratio_at(&self, position: At<World3, Vec3>) -> f32 {
        let point = position.value;
        let cell = self.cell_at(point);
        let Some(index) = self.index(cell) else {
            return 1.0;
        };
        let terrain = self.terrain[index];
        let wet_height = self.surface_at(index) + self.material.adhesion;
        // on a slope the ground is up to half a step off its height in the middle of the cell
        let step = if self.creeps {
            self.step_around(index)
        } else {
            0.0
        };
        if point.z < terrain - self.material.adhesion - step || point.z > wet_height + step {
            return 1.0;
        }
        let wetness = self.wetness(cell).unwrap_or(0.0);
        1.0 + wetness * (self.material.friction_ratio - 1.0)
    }

    /// Half the largest step of the terrain from a cell to those beside it.
    fn step_around(&self, index: usize) -> f32 {
        let (x, width) = (index % self.width, self.width);
        let sides = [
            (x > 0).then(|| index - 1),
            (x + 1 < width).then(|| index + 1),
            index.checked_sub(width),
            Some(index + width).filter(|&i| i < self.terrain.len()),
        ];
        let steps = sides.into_iter().flatten();
        let steps = steps.map(|i| (self.terrain[i] - self.terrain[index]).abs());
        0.5 * steps.fold(0.0, det::max)
    }

    /// Total volume on the terrain and in the airborne pool.
    pub fn volume(&self) -> f64 {
        let depth: f64 = self.depths.iter().map(|&x| f64::from(x)).sum();
        depth * f64::from(self.area())
            + self
                .parcels
                .iter()
                .map(|p| f64::from(p.volume))
                .sum::<f64>()
    }

    /// Validates depths and that every airborne parcel is inside the domain.
    /// Register with the host's invariant set under [`INVALID_STATE`](super::INVALID_STATE).
    pub fn check_state(&self, violations: &mut Violations<'_>) {
        for (index, &depth) in self.depths.iter().enumerate() {
            if !amount(depth) {
                violations.report(
                    alloc::format!("liquid cell {index} has invalid depth {depth}"),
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
    pub fn surface_normal(&self, cell: At<Tile, IVec2>) -> Option<Vec3> {
        let slope = self.gradient(cell)?;
        let normal = Vec3::new(-slope.x, -slope.y, 1.0);
        Some(normal * (1.0 / normal.length()))
    }

    /// Free-surface samples (world position, upward normal) of `cell` and its neighbours in
    /// +X and +Y, for a caustic estimate such as
    /// `knorke_lighting::optics::OpticalMaterial::projected_caustic_gain`. `None` on the
    /// domain boundary or if one of the three cells is dry.
    pub fn surface_patch(&self, cell: At<Tile, IVec2>) -> Option<[(At<World3, Vec3>, Vec3); 3]> {
        let sample = |sample: At<Tile, IVec2>| {
            if self.depth(sample)? <= 0.0 {
                return None;
            }
            let height = self.surface(sample)?;
            let normal = self.surface_normal(sample)?;
            let xy = self.frame.center(sample).value;
            Some((At::new(Vec3::new(xy.x, xy.y, height)), normal))
        };
        Some([
            sample(cell)?,
            sample(At::new(cell.value + IVec2::new(1, 0)))?,
            sample(At::new(cell.value + IVec2::new(0, 1)))?,
        ])
    }

    pub(super) fn body_impulse(
        &self,
        body: &crate::Body<crate::D3>,
        gravity: f32,
        dt: f32,
    ) -> Vec3 {
        use crate::ShapeOps;
        let position = body.position();
        let cell = self.cell_at(position);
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
            let held = if self.creeps {
                // a ball as wide as the body is on average
                let span = bounds.max - bounds.min;
                let wide = (span.x + span.y + span.z) / 3.0;
                3.0 * core::f32::consts::PI * self.material.viscosity * wide / body.mass()
            } else {
                1.0 + self.material.viscosity / self.material.density
            };
            relative * (body.mass() * (fraction * dt * held).clamp(0.0, 1.0))
        } else {
            Vec3::ZERO
        };
        drag + Vec3::new(0.0, 0.0, buoyancy)
    }

    /// Deposits water for one tick using row-major rainfall rates in world
    /// length per second. Supply zero for covered cells. Rain joins the surface
    /// and adhesive film directly; visual drops may be drawn independently.
    /// Returns the deposited volume. An invalid rate or depth leaves every cell unchanged.
    pub fn rain(&mut self, dt: f32, rates: impl Column<f32>) -> Result<f64, Diagnostic> {
        let invalid =
            || invalid_input("knorke.physics.liquid: invalid rain rate, timestep or coverage");
        if !(0.0..=1.0).contains(&dt) || rates.len() != self.depths.len() {
            return Err(invalid());
        }
        let mut deposited = 0.0;
        for (index, (&depth, next)) in self.depths.iter().zip(&mut self.work_depths).enumerate() {
            let rate = *rates.get(index).ok_or_else(invalid)?;
            *next = depth + dt * rate;
            if !amount(rate) || !amount(*next) {
                return Err(invalid());
            }
            deposited += f64::from(*next - depth);
        }
        core::mem::swap(&mut self.depths, &mut self.work_depths);
        Ok(deposited * f64::from(self.area()))
    }

    /// Adds liquid to a cell at the sync point, in cubic world units. Returns the volume
    /// accepted (all of it; a heightfield cell has no capacity limit within range).
    pub fn pour(&mut self, cell: At<Tile, IVec2>, volume: f32) -> Result<f32, Diagnostic> {
        let index = self
            .index(cell)
            .ok_or_else(|| invalid_input("knorke.physics.liquid: source outside heightfield"))?;
        self.pour_index(index, volume)
    }

    /// Adds liquid to the cell below a world position.
    pub fn pour_at(&mut self, position: At<World3, Vec3>, volume: f32) -> Result<f32, Diagnostic> {
        let index = self
            .index_at(position.value)
            .ok_or_else(|| invalid_input("knorke.physics.liquid: source outside heightfield"))?;
        self.pour_index(index, volume)
    }

    fn pour_index(&mut self, index: usize, volume: f32) -> Result<f32, Diagnostic> {
        let next = self.depths[index] + volume / self.area();
        if !amount(volume) || !amount(next) {
            return Err(invalid_input(
                "knorke.physics.liquid: invalid source volume",
            ));
        }
        self.depths[index] = next;
        Ok(volume)
    }

    /// Removes up to the requested volume. Returns the volume actually removed.
    pub fn drain(&mut self, cell: At<Tile, IVec2>, volume: f32) -> Result<f32, Diagnostic> {
        let index = self
            .index(cell)
            .ok_or_else(|| invalid_input("knorke.physics.liquid: drain outside heightfield"))?;
        if !amount(volume) {
            return Err(invalid_input("knorke.physics.liquid: invalid drain volume"));
        }
        let depth = self.depths[index];
        self.depths[index] = det::max(depth - volume / self.area(), 0.0);
        Ok((depth - self.depths[index]) * self.area())
    }

    fn valid_parcel(&self, parcel: Parcel) -> bool {
        parcel.finite()
            && self.index_at(parcel.position).is_some()
            && amount(parcel.volume / self.area())
    }

    /// Emits a parcel at the sync point. On failure the source keeps its volume.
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

    /// Moves a parcel from a reservoir cell into the air, for example from a
    /// recirculating fountain. Leaves the reservoir untouched if emission fails.
    pub fn pump(&mut self, reservoir: At<Tile, IVec2>, parcel: Parcel) -> Result<(), Diagnostic> {
        let index = self
            .index(reservoir)
            .ok_or_else(|| invalid_input("knorke.physics.liquid: reservoir outside heightfield"))?;
        let depth = parcel.volume / self.area();
        let remaining = self.depths[index] - depth;
        if remaining < 0.0 || remaining == self.depths[index] {
            return Err(invalid_input(
                "knorke.physics.liquid: insufficient usable reservoir volume",
            ));
        }
        self.emit(parcel)?;
        self.depths[index] = remaining;
        Ok(())
    }

    /// Advances a fixed tick; `gravity` is the acceleration along −Z. Flow is a conservative
    /// downhill relaxation of free-surface heights, with a limiter at dry fronts. It assumes
    /// constant density.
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
            let sub_dt = dt / f32::from(substeps);
            for _ in 0..substeps {
                self.step_parcels(sub_dt, gravity);
            }
        }
        if self.options.flow && gravity > 0.0 {
            let mobility = if self.options.viscosity {
                1.0 / (1.0 + 1000.0 * self.material.viscosity / self.material.density)
            } else {
                1.0
            };
            let size = self.frame.cell_size;
            let [x, y] = if self.creeps {
                // [`Self::exchange`] takes an eighth of it, and the cube of the depth
                let thin = 3.0 * det::max(self.material.viscosity, 1.0e-6) / self.material.density;
                [size.x, size.y].map(|c| 8.0 * gravity * dt / (thin * c * c))
            } else {
                [size.x, size.y].map(|c| (mobility * gravity * dt / c).clamp(0.0, 1.0))
            };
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
        let rate = if self.creeps {
            let depth = det::max(self.depths[source] - film, 0.0);
            det::min(rate * depth * depth * depth, 1.0)
        } else {
            rate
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

    fn step_parcels(&mut self, dt: f32, gravity: f32) {
        let mut kept = 0;
        for i in 0..self.parcels.len() {
            let mut parcel = self.parcels[i];
            parcel.velocity.z = (parcel.velocity.z - gravity * dt).clamp(-LIMIT, LIMIT);
            let mut next = parcel.position + parcel.velocity * dt;
            next.z = next.z.clamp(-LIMIT, LIMIT);
            // Reflect at the sides of the closed domain. Terrain contact is sampled
            // once per substep, so small obstacles need a finer timestep.
            if !bounded(next.x) || !bounded(next.y) || self.index_at(next).is_none() {
                next.x = parcel.position.x;
                next.y = parcel.position.y;
                parcel.velocity.x = -parcel.velocity.x;
                parcel.velocity.y = -parcel.velocity.y;
            }
            let cell = self
                .index_at(next)
                .expect("parcel is inside the closed domain");
            let surface = self.surface_at(cell);
            if next.z <= surface {
                let depth = self.depths[cell] + parcel.volume / self.area();
                if amount(depth) {
                    self.depths[cell] = depth;
                    continue;
                }
                next.z = surface.clamp(-LIMIT, LIMIT);
                parcel.velocity = Vec3::ZERO;
            }
            parcel.position = next;
            self.parcels[kept] = parcel;
            kept += 1;
        }
        self.parcels.truncate(kept);
    }
}

impl LiquidDomain for LiquidHeightfield {
    fn material(&self) -> Material {
        LiquidHeightfield::material(self)
    }
    fn parcels(&self) -> &[Parcel] {
        LiquidHeightfield::parcels(self)
    }
    fn volume(&self) -> f64 {
        LiquidHeightfield::volume(self)
    }
    fn emit(&mut self, parcel: Parcel) -> Result<(), Diagnostic> {
        LiquidHeightfield::emit(self, parcel)
    }
    fn pour_at(&mut self, position: At<World3, Vec3>, volume: f32) -> Result<f32, Diagnostic> {
        LiquidHeightfield::pour_at(self, position, volume)
    }
    fn friction_ratio_at(&self, position: At<World3, Vec3>) -> f32 {
        LiquidHeightfield::friction_ratio_at(self, position)
    }
    fn step(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        LiquidHeightfield::step(self, dt, gravity)
    }
    fn check_state(&self, violations: &mut Violations<'_>) {
        LiquidHeightfield::check_state(self, violations);
    }
}

impl Inspect for LiquidHeightfield {
    fn inspect(&self, visitor: &mut dyn Visitor) {
        visitor.field("cells", self.depths.len() as u64);
        visitor.field("parcels", self.parcels.len() as u64);
        visitor.field("parcel_capacity", self.parcel_capacity as u64);
        visitor.field("volume", self.volume());
    }
}

impl Snapshot for LiquidHeightfield {
    const ID: &'static str = "knorke.physics.liquid_heightfield";
    const VERSION: u16 = 1;

    fn save(&self, writer: &mut Writer<'_>) {
        writer.put_slice(&self.depths);
        writer.put_len(self.parcels.len());
        for parcel in &self.parcels {
            writer.put(parcel);
        }
    }

    fn restore(&mut self, _version: u16, reader: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let invalid = SnapshotError::Invalid("knorke.physics.liquid: invalid heightfield snapshot");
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
        if count > self.parcel_capacity {
            return Err(invalid);
        }
        self.restore_parcels.clear();
        for _ in 0..count {
            let parcel: Parcel = reader.get()?;
            if !self.valid_parcel(parcel) {
                return Err(invalid);
            }
            self.restore_parcels.push(parcel);
        }
        if reader.remaining() != 0 {
            return Err(invalid);
        }
        core::mem::swap(&mut self.depths, &mut self.work_depths);
        core::mem::swap(&mut self.parcels, &mut self.restore_parcels);
        Ok(())
    }
}
