//! Gameplay environmental effects, evaluated at the physics sync point.

use crate::{Body, CastHit, Dim, QueryFilter, ShapeOps, Vector, World};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// Airflow with quadratic drag. Hosts control timing and direction each tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wind<D: Dim> {
    origin: D::Vector,
    velocity: D::Vector,
    length: f32,
    inlet_radius: f32,
    outlet_radius: f32,
    uniform: bool,
}

impl<D: Dim> Wind<D> {
    /// Uniform wind, for example a storm with host-controlled gusts.
    pub fn uniform(velocity: D::Vector) -> Self {
        Self {
            uniform: true,
            ..Self::jet(D::Vector::ZERO, velocity, 0.0, 0.0, 0.0)
        }
    }

    /// Airflow with finite reach and a tapered envelope, along `velocity`.
    /// A breath can use a small inlet and a spreading outlet. Equal radii give a
    /// cylindrical stream. Length must be positive for a localized flow.
    pub fn jet(
        origin: D::Vector,
        velocity: D::Vector,
        length: f32,
        inlet_radius: f32,
        outlet_radius: f32,
    ) -> Self {
        Self {
            origin,
            velocity,
            length,
            inlet_radius,
            outlet_radius,
            uniform: false,
        }
    }

    /// Air velocity at the given world position. Jet flow fades at its sides and end.
    pub fn velocity_at(&self, position: D::Vector) -> D::Vector {
        if self.uniform {
            return self.velocity;
        }
        let speed = self.velocity.length();
        if !(speed > 0.0 && speed.is_finite() && self.length > 0.0 && self.length.is_finite()) {
            return D::Vector::ZERO;
        }
        let axis = self.velocity * (1.0 / speed);
        let offset = position - self.origin;
        let distance = offset.dot(axis);
        let along = distance / self.length;
        if !(0.0..1.0).contains(&along) {
            return D::Vector::ZERO;
        }
        let radius = self.inlet_radius * (1.0 - along) + self.outlet_radius * along;
        if !(radius > 0.0 && radius.is_finite()) {
            return D::Vector::ZERO;
        }
        let sideways = (offset - axis * distance).length() / radius;
        self.velocity * ((1.0 - sideways).clamp(0.0, 1.0) * (1.0 - along))
    }
}

/// Width in 2D and bounding rectangle area normal to flow in 3D.
pub(crate) fn projected_measure<D: Dim>(body: &Body<D>, direction: D::Vector) -> f32 {
    let width = |axis: D::Vector| {
        let mut low = f32::INFINITY;
        let mut high = f32::NEG_INFINITY;
        for i in 0..body.shape.piece_count() {
            let (shape, offset) = body.shape.piece(i);
            let center = D::rotate(body.rotation, offset);
            let radius = shape.core_radius();
            let a = shape.core_support(center, body.rotation, -axis).dot(axis) - radius;
            let b = shape.core_support(center, body.rotation, axis).dot(axis) + radius;
            low = knorke_math::det::min(low, a);
            high = knorke_math::det::max(high, b);
        }
        high - low
    };
    let [first, second] = D::tangents(direction);
    let measure = width(first);
    if second == D::Vector::ZERO {
        measure
    } else {
        measure * width(second)
    }
}

/// A host-owned body temperature with lumped heat capacity in joules per kelvin.
/// Include it in the snapshot of the component's owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalBody {
    kelvin: f32,
    capacity: f32,
}

impl ThermalBody {
    /// Temperature must be finite and at least zero, capacity finite and positive.
    pub fn new(kelvin: f32, capacity: f32) -> Option<Self> {
        (kelvin.is_finite() && kelvin >= 0.0 && capacity.is_finite() && capacity > 0.0)
            .then_some(Self { kelvin, capacity })
    }

    /// Current absolute temperature.
    pub fn kelvin(self) -> f32 {
        self.kelvin
    }

    /// Adds or removes energy in joules. Temperature is bounded below by zero kelvin.
    pub fn add_energy(&mut self, joules: f32) {
        let next = self.kelvin + joules / self.capacity;
        if next.is_finite() {
            self.kelvin = knorke_math::det::max(0.0, next);
        }
    }

    /// Exchanges heat with a reservoir at `ambient_kelvin`. Conductance is in watts
    /// per kelvin. The exponential solution approaches the reservoir without overshoot.
    pub fn exchange(&mut self, ambient_kelvin: f32, conductance: f32, seconds: f32) {
        if ambient_kelvin.is_finite()
            && ambient_kelvin >= 0.0
            && conductance.is_finite()
            && conductance > 0.0
            && seconds.is_finite()
            && seconds > 0.0
        {
            let exponent = -f64::from(conductance) * f64::from(seconds) / f64::from(self.capacity);
            let exchanged = -knorke_math::det64::exp_m1(exponent);
            let difference = f64::from(ambient_kelvin) - f64::from(self.kelvin);
            self.kelvin = (f64::from(self.kelvin) + difference * exchanged) as f32;
        }
    }
}

/// A localized hot or cold reservoir. Coupling fades linearly to zero at its radius.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThermalZone<D: Dim> {
    /// Centre in world space.
    pub center: D::Vector,
    /// Radius in world units.
    pub radius: f32,
    /// Reservoir temperature in kelvin.
    pub kelvin: f32,
    /// Peak thermal conductance in watts per kelvin.
    pub conductance: f32,
}

impl<D: Dim> ThermalZone<D> {
    /// Exchanges heat at a world position for one tick.
    pub fn exchange_at(&self, position: D::Vector, body: &mut ThermalBody, seconds: f32) {
        let distance = (position - self.center).length();
        if self.radius.is_finite() && distance < self.radius {
            body.exchange(
                self.kelvin,
                self.conductance * (1.0 - distance / self.radius),
                seconds,
            );
        }
    }
}

impl SnapshotValue for ThermalBody {
    const MIN_ENCODED_LEN: usize = 8;

    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.kelvin);
        writer.put(&self.capacity);
    }

    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Self::new(reader.get()?, reader.get()?).ok_or(SnapshotError::Invalid(
            "knorke.physics: invalid thermal body",
        ))
    }
}

/// A straight, opaque-hit beam in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laser<D: Dim> {
    /// Start of the beam.
    pub origin: D::Vector,
    /// Aim vector, normalized by the trace.
    pub direction: D::Vector,
    /// Maximum world-space distance.
    pub range: f32,
    /// Energy emitted per second in watts.
    pub power: f32,
}

/// Beam contact and incident energy for one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaserHit<D: Dim> {
    /// Nearest blocking surface.
    pub contact: CastHit<D>,
    /// Joules arriving at that surface. Multiply by material absorptivity before heating.
    pub incident_energy: f32,
}

impl<D: Dim> Laser<D> {
    /// Returns the first solid hit during an exposure of `seconds`.
    pub fn trace(
        &self,
        world: &World<D>,
        filter: &QueryFilter<D>,
        seconds: f32,
    ) -> Option<LaserHit<D>> {
        let length = self.direction.length();
        let incident_energy = self.power * seconds;
        if !(self.origin.is_finite()
            && length > 0.0
            && length.is_finite()
            && self.range > 0.0
            && self.range.is_finite()
            && seconds > 0.0
            && self.power > 0.0
            && incident_energy.is_finite())
        {
            return None;
        }
        let contact = world.raycast(
            self.origin,
            self.direction * (1.0 / length),
            self.range,
            &QueryFilter {
                sensors: false,
                ..*filter
            },
        )?;
        Some(LaserHit {
            contact,
            incident_energy,
        })
    }
}

knorke_types::by_fields! { [D: Dim] Wind<D> { origin, velocity, length, inlet_radius, outlet_radius, uniform } }
knorke_types::by_fields! { [D: Dim] ThermalZone<D> { center, radius, kelvin, conductance } }
knorke_types::by_fields! { [D: Dim] Laser<D> { origin, direction, range, power } }
