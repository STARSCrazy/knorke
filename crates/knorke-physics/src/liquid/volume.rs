//! Bounded three-dimensional liquid volumes in a +Z-up world.

use super::{CoupledLiquid, Drop, Material, Options, amount, invalid};
use alloc::{vec, vec::Vec};
use knorke_math::{At, GridFrame, Vec2, Vec3, det};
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
pub struct Liquid3 {
    frame: GridFrame,
    origin_z: f32,
    size: [usize; 3],
    solid: Vec<bool>,
    fill: Vec<f32>,
    delta: Vec<f32>,
    drops: Vec<Drop>,
    drop_scratch: Vec<Drop>,
    material: Material,
    options: Options,
    momentum: Option<Momentum>,
    drying_rate: f32,
    evaporated: f64,
    impact_spray: bool,
}

impl Liquid3 {
    /// Constructs a volume. The XY frame must have square cells. Their width
    /// is also the vertical cell spacing. All state buffers are allocated here.
    pub fn new(
        frame: GridFrame,
        origin_z: f32,
        size: [usize; 3],
        solid: impl Column<bool>,
        material: Material,
        options: Options,
    ) -> Result<Self, Diagnostic> {
        let error = || invalid("knorke.physics: invalid 3D liquid volume");
        let count = size[0]
            .checked_mul(size[1])
            .and_then(|n| n.checked_mul(size[2]))
            .ok_or_else(error)?;
        if count == 0
            || count != solid.len()
            || count > i32::MAX as usize
            || !frame.is_valid()
            || frame.cell_size.x != frame.cell_size.y
            || !(1.0e-6..=1.0e6).contains(&frame.cell_size.x)
            || !origin_z.is_finite()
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
            origin_z,
            size,
            solid: walls,
            fill: vec![0.0; count],
            delta: vec![0.0; count],
            drops: Vec::new(),
            drop_scratch: Vec::new(),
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
            return Err(invalid("knorke.physics: invalid 3D drying rate"));
        }
        self.drying_rate = rate;
        Ok(self)
    }

    /// Cumulative water removed by drying, in cubic world units.
    pub fn evaporated_volume(&self) -> f64 {
        self.evaporated
    }

    /// Approximate velocity from adjacent grid faces at a world point.
    pub fn velocity_at(&self, position: Vec3) -> Vec3 {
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
    pub(super) fn free_drop_slots(&self) -> usize {
        self.drops.capacity() - self.drops.len()
    }

    /// Reserves an airborne parcel pool at scene setup. Zero keeps voxel-only
    /// transport. `Options::drop_substeps == 0` disables emission.
    pub fn with_drop_capacity(mut self, capacity: usize) -> Self {
        if self.options.drop_substeps != 0 {
            self.drops.reserve_exact(capacity);
            self.drop_scratch.reserve_exact(capacity);
        }
        self
    }

    /// Parcels currently airborne, in emission order.
    pub fn drops(&self) -> &[Drop] {
        &self.drops
    }

    fn valid_drop(&self, drop: Drop) -> bool {
        let p = drop.position;
        let v = drop.velocity;
        [p.x, p.y, p.z, v.x, v.y, v.z]
            .into_iter()
            .all(super::bounded)
            && amount(drop.volume)
            && drop.volume > 0.0
            && self
                .point(p)
                .and_then(|(cell, _)| self.fill(cell))
                .is_some()
    }

    /// Emits a 3D parcel from a free cell. On failure the source keeps its water.
    pub fn emit(&mut self, drop: Drop) -> Result<(), Diagnostic> {
        if self.drops.len() == self.drops.capacity() || !self.valid_drop(drop) {
            return Err(invalid("knorke.physics: invalid 3D parcel or pool full"));
        }
        self.drops.push(drop);
        Ok(())
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> Option<usize> {
        let [w, h, d] = self.size;
        (x < w && y < h && z < d).then(|| (z * h + y) * w + x)
    }

    fn point(&self, p: Vec3) -> Option<([usize; 3], f32)> {
        let xy = self.frame.cell_of(At::new(Vec2::new(p.x, p.y))).value;
        let z = (p.z - self.origin_z) / self.frame.cell_size.x;
        if !p.x.is_finite() || !p.y.is_finite() || !(0.0..self.size[2] as f32).contains(&z) {
            return None;
        }
        let layer = z as usize;
        Some((
            [
                usize::try_from(xy.x).ok()?,
                usize::try_from(xy.y).ok()?,
                layer,
            ],
            z - layer as f32,
        ))
    }

    /// Width, height and depth in cells.
    pub fn size(&self) -> [usize; 3] {
        self.size
    }

    /// World-space origin and edge length of a voxel.
    pub fn cell_geometry(&self, [x, y, z]: [usize; 3]) -> Option<(Vec3, f32)> {
        self.index([x, y, z])?;
        let xy = self
            .frame
            .corner(At::new(knorke_math::IVec2::new(x as i32, y as i32)))
            .value;
        let edge = self.frame.cell_size.x;
        Some((Vec3::new(xy.x, xy.y, self.origin_z + z as f32 * edge), edge))
    }

    /// Shared liquid material, including optical coefficients.
    pub fn material(&self) -> Material {
        self.material
    }

    fn cell_volume(&self) -> f64 {
        let edge = f64::from(self.frame.cell_size.x);
        edge * edge * edge
    }

    /// Total liquid in cubic world units, including falling parcels and films.
    pub fn volume(&self) -> f64 {
        self.fill.iter().map(|&f| f64::from(f)).sum::<f64>() * self.cell_volume()
            + self
                .drops
                .iter()
                .map(|drop| f64::from(drop.volume))
                .sum::<f64>()
    }

    /// Liquid fraction in an open voxel. Solid and out-of-volume cells return `None`.
    pub fn fill(&self, cell: [usize; 3]) -> Option<f32> {
        let index = self.index(cell)?;
        (!self.solid[index]).then_some(self.fill[index])
    }

    /// Fraction in the voxel at this world position. Solid and exterior return zero.
    pub fn fill_at(&self, position: Vec3) -> f32 {
        self.point(position)
            .and_then(|(cell, _)| self.fill(cell))
            .unwrap_or(0.0)
    }

    /// Whether a position lies within the occupied bottom fraction of its voxel.
    pub fn contains(&self, position: Vec3) -> bool {
        self.point(position)
            .is_some_and(|(cell, height)| self.fill(cell).is_some_and(|f| f > height))
    }

    /// True for a solid cell at this world position. The domain exterior is open
    /// to queries and closed to the fluid solver.
    pub fn solid_at(&self, position: Vec3) -> bool {
        self.point(position)
            .and_then(|(cell, _)| self.index(cell))
            .is_some_and(|index| self.solid[index])
    }

    /// Outward normal of the nearest face of an occupied voxel fraction.
    /// Useful at a ray-entry point for approximate 3D reflection and refraction.
    pub fn surface_normal(&self, position: Vec3) -> Option<Vec3> {
        let (cell, height) = self.point(position)?;
        let fill = self.fill(cell)?;
        if height >= fill {
            return None;
        }
        let (origin, edge) = self.cell_geometry(cell)?;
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

    /// Adds water up to the cell's free capacity. Returns the volume accepted,
    /// allowing taps or moving reservoirs to keep any rejected water.
    pub fn pour(&mut self, cell: [usize; 3], volume: f32) -> Result<f32, Diagnostic> {
        self.change(cell, volume, true)
    }

    /// Adds water at a moving outlet in world space.
    pub fn pour_at(&mut self, position: Vec3, volume: f32) -> Result<f32, Diagnostic> {
        let (cell, _) = self
            .point(position)
            .ok_or_else(|| invalid("knorke.physics: outlet outside liquid volume"))?;
        self.pour(cell, volume)
    }

    /// Removes up to the requested volume from a cell.
    pub fn drain(&mut self, cell: [usize; 3], volume: f32) -> Result<f32, Diagnostic> {
        self.change(cell, volume, false)
    }

    /// Removes up to the requested volume from the open voxel at a world point.
    pub fn drain_at(&mut self, position: Vec3, volume: f32) -> Result<f32, Diagnostic> {
        let (cell, _) = self
            .point(position)
            .ok_or_else(|| invalid("knorke.physics: drain outside liquid volume"))?;
        self.drain(cell, volume)
    }

    fn change(&mut self, cell: [usize; 3], volume: f32, add: bool) -> Result<f32, Diagnostic> {
        let index = self
            .index(cell)
            .filter(|&i| !self.solid[i])
            .ok_or_else(|| {
                invalid("knorke.physics: source or drain is outside open liquid cells")
            })?;
        if !amount(volume) {
            return Err(invalid(
                "knorke.physics: invalid 3D liquid source or drain volume",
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
        let error = || invalid("knorke.physics: invalid 3D rain rates or timestep");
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
                (old + dt * rate / self.frame.cell_size.x).clamp(0.0, 1.0)
            };
            self.delta[index] = next;
            accepted += f64::from(next - old);
        }
        self.fill[top..].copy_from_slice(&self.delta[top..]);
        Ok(accepted * self.cell_volume())
    }

    /// Advances one tick. Gravity transfers water into lower empty capacity,
    /// followed by simultaneous level exchange between supported neighbours.
    pub fn step(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        if !(0.0..=1.0).contains(&dt) || !amount(gravity) {
            return Err(invalid(
                "knorke.physics: invalid 3D liquid timestep or gravity",
            ));
        }
        if dt == 0.0 {
            return Ok(());
        }
        if !self.drops.is_empty() {
            let substeps = self.options.drop_substeps;
            for _ in 0..substeps {
                self.step_drops(dt / f32::from(substeps), gravity);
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
        let rate = (gravity * dt * dt / self.frame.cell_size.x)
            .clamp(0.0, 1.0)
            .sqrt();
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
                    momentum.fall(
                        lower,
                        self.fill[upper],
                        room,
                        self.frame.cell_size.x,
                        dt,
                        gravity,
                        mobility,
                    )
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
                self.frame.cell_size.x,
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
                self.edge(i, i + 1, plane, rate);
            }
            if (i / w) % h + 1 < h {
                self.edge(i, i + w, plane, rate);
            }
        }
        for (f, &delta) in self.fill.iter_mut().zip(&self.delta) {
            *f = (*f + delta).clamp(0.0, 1.0);
        }
        Ok(())
    }

    fn dry(&mut self, dt: f32) {
        let plane = self.size[0] * self.size[1];
        let fraction = self.drying_rate * dt / self.frame.cell_size.x;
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

    fn edge(&mut self, a: usize, b: usize, plane: usize, rate: f32) {
        if self.solid[a] || self.solid[b] {
            return;
        }
        let head = self.fill[a] - self.fill[b];
        let (source, target) = if head >= 0.0 { (a, b) } else { (b, a) };
        if !self.supported(source, plane) {
            return;
        }
        let edge = self.frame.cell_size.x;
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

    /// Friction multiplier at an immersed or wetted point in the volume.
    pub fn friction_ratio_at(&self, position: Vec3) -> f32 {
        if !self.options.wetting || self.material.adhesion == 0.0 {
            return 1.0;
        }
        let Some((cell, height)) = self.point(position) else {
            return 1.0;
        };
        let fraction = self.fill(cell).unwrap_or(0.0);
        let film = self.material.adhesion / self.frame.cell_size.x;
        let wetness = if height <= fraction + film {
            (fraction / film).clamp(0.0, 1.0)
        } else {
            0.0
        };
        1.0 + wetness * (self.material.friction_ratio - 1.0)
    }
}

impl CoupledLiquid for Liquid3 {
    fn prepare_bodies(&mut self) -> bool {
        if let Some(momentum) = &mut self.momentum {
            momentum.begin();
            true
        } else {
            false
        }
    }
    fn displace(&mut self, body: &crate::Body<crate::D3>, dt: f32) {
        self.displace_body(body, dt);
    }
    fn advance(&mut self, dt: f32, gravity: f32) -> Result<(), Diagnostic> {
        self.step(dt, gravity)
    }

    fn impulse(&self, body: &crate::Body<crate::D3>, gravity: f32, dt: f32) -> Vec3 {
        use crate::ShapeOps;
        let bounds = body.shape().bounds(body.position(), body.rotation());
        let centre = (bounds.min + bounds.max) * 0.5;
        let offset = (bounds.max - bounds.min) * 0.25;
        let mut wet = 0;
        for x in [-offset.x, offset.x] {
            for y in [-offset.y, offset.y] {
                for z in [-offset.z, offset.z] {
                    wet += u8::from(self.contains(centre + Vec3::new(x, y, z)));
                }
            }
        }
        let immersed = f32::from(wet) * 0.125;
        let volume = body.shape().mass(1.0).0 * immersed;
        let drag = if self.options.viscosity && wet != 0 {
            let viscosity = self.material.viscosity / self.material.density;
            let strength = body.mass() * (dt * immersed * (1.0 + viscosity)).clamp(0.0, 1.0);
            (self.velocity_at(body.position()) - body.linear_velocity()) * strength
        } else {
            Vec3::ZERO
        };
        drag + Vec3::new(0.0, 0.0, gravity * dt * self.material.density * volume)
    }

    fn wetting(&self) -> bool {
        self.options.wetting && self.material.adhesion > 0.0
    }

    fn contact_ratio(&self, point: Vec3) -> f32 {
        // The narrowphase may put the contact just inside one of the walls.
        // Probe the immediately adjacent free voxels as well as the contact.
        let epsilon = 0.02 * self.frame.cell_size.x;
        [
            Vec3::ZERO,
            Vec3::new(epsilon, 0.0, 0.0),
            Vec3::new(-epsilon, 0.0, 0.0),
            Vec3::new(0.0, epsilon, 0.0),
            Vec3::new(0.0, -epsilon, 0.0),
            Vec3::new(0.0, 0.0, epsilon),
            Vec3::new(0.0, 0.0, -epsilon),
        ]
        .into_iter()
        .map(|offset| self.friction_ratio_at(point + offset))
        .fold(1.0, |a, b| {
            if (b - 1.0).abs() > (a - 1.0).abs() {
                b
            } else {
                a
            }
        })
    }
}

impl Snapshot for Liquid3 {
    const ID: &'static str = "knorke.physics.liquid3";
    const VERSION: u16 = 2;

    fn save(&self, writer: &mut Writer<'_>) {
        writer.put_slice(&self.fill);
        writer.put_len(self.drops.len());
        for drop in &self.drops {
            writer.put(&drop.position);
            writer.put(&drop.velocity);
            writer.put(&drop.volume);
        }
        writer.put(&self.evaporated);
        writer.put(&self.momentum.is_some());
        if let Some(momentum) = &self.momentum {
            momentum.save(writer);
        }
    }

    fn restore(&mut self, version: u16, reader: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let error = SnapshotError::Invalid("knorke.physics: invalid 3D liquid snapshot");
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
        if count > self.drop_scratch.capacity() || count > self.drops.capacity() {
            return Err(error);
        }
        self.drop_scratch.clear();
        for _ in 0..count {
            let drop = Drop {
                position: reader.get()?,
                velocity: reader.get()?,
                volume: reader.get()?,
            };
            if !self.valid_drop(drop) {
                return Err(error);
            }
            self.drop_scratch.push(drop);
        }
        if !(1..=2).contains(&version) {
            return Err(error);
        }
        let evaporated = if version >= 2 {
            reader.get::<f64>()?
        } else {
            0.0
        };
        if !evaporated.is_finite() || evaporated < 0.0 {
            return Err(error);
        }
        if version >= 2 && reader.get::<bool>()? {
            let Some(momentum) = &mut self.momentum else {
                return Err(error);
            };
            momentum.read(reader)?;
        } else if reader.remaining() == 0
            && let Some(momentum) = &mut self.momentum
        {
            momentum.clear();
        }
        if reader.remaining() != 0 {
            return Err(error);
        }
        core::mem::swap(&mut self.fill, &mut self.delta);
        core::mem::swap(&mut self.drops, &mut self.drop_scratch);
        self.evaporated = evaporated;
        Ok(())
    }
}
