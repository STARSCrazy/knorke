//! Bodies, their description for insertion, and world settings.

use crate::dim::{Dim, Vector};
use crate::shape::ShapeOps;
use knorke_types::{Handle, Reader, SnapshotError, SnapshotValue, Writer};

/// Identity of a body in a [`World`](crate::World).
pub type BodyHandle<D> = Handle<Body<D>>;

/// How a body moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    /// Never moves (ground, walls). Infinite mass.
    Static,
    /// Moves with the velocity the host sets, pushes dynamic bodies, is not pushed back
    /// (lifts, doors, a carried object). Infinite mass.
    Kinematic,
    /// Moved by gravity, contacts, impulses and explosions.
    Dynamic,
}

/// What to insert: shape, placement, motion and material. Build with
/// [`BodyDesc::dynamic`], [`BodyDesc::fixed`] or [`BodyDesc::kinematic`] and the `with_*`
/// methods.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyDesc<D: Dim> {
    /// Kind.
    pub kind: BodyKind,
    /// Shape; the body origin is its centre of mass.
    pub shape: D::Shape,
    /// Position of the centre of mass.
    pub position: D::Vector,
    /// Orientation.
    pub rotation: D::Rotation,
    /// Initial linear velocity (a throw).
    pub linear_velocity: D::Vector,
    /// Initial angular velocity.
    pub angular_velocity: D::Angular,
    /// Mass per area (2D) or volume (3D); ignored for static and kinematic bodies.
    pub density: f32,
    /// Coulomb friction coefficient; a pair uses the geometric mean.
    pub friction: f32,
    /// Bounciness 0..1; a pair uses the larger value.
    pub restitution: f32,
    /// Rolling resistance (dimensionless, ~0.01–0.1): makes balls and rolling capsules
    /// come to rest. A pair uses the larger value times the shape's extent.
    pub rolling_resistance: f32,
    /// Linear velocity damping per second (air drag; a top-down world uses it as ground
    /// friction).
    pub linear_damping: f32,
    /// Angular velocity damping per second.
    pub angular_damping: f32,
    /// Multiplies the world's gravity for this body.
    pub gravity_scale: f32,
    /// Collision groups this body belongs to (bits).
    pub groups: u32,
    /// Groups this body collides with. Two bodies collide if each one's groups meet the
    /// other's mask.
    pub mask: u32,
    /// Rotation locked (infinite inertia), e.g. an upright character.
    pub fixed_rotation: bool,
    /// A sensor: no collision response, only `Event::Entered`/`Event::Left` for dynamic and
    /// kinematic bodies that overlap it (pick-up zones, alarm areas). Queries skip sensors
    /// unless their filter asks for them.
    pub sensor: bool,
    /// Host data, e.g. an entity id. Not interpreted.
    pub user_data: u64,
}

impl<D: Dim> BodyDesc<D> {
    fn new(kind: BodyKind, shape: D::Shape) -> Self {
        Self {
            kind,
            shape,
            position: D::Vector::ZERO,
            rotation: D::IDENTITY,
            linear_velocity: D::Vector::ZERO,
            angular_velocity: D::Angular::ZERO,
            density: 1.0,
            friction: 0.6,
            restitution: 0.0,
            rolling_resistance: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            gravity_scale: 1.0,
            groups: 1,
            mask: u32::MAX,
            fixed_rotation: false,
            sensor: false,
            user_data: 0,
        }
    }

    /// A dynamic body.
    pub fn dynamic(shape: D::Shape) -> Self {
        Self::new(BodyKind::Dynamic, shape)
    }
    /// A static body.
    pub fn fixed(shape: D::Shape) -> Self {
        Self::new(BodyKind::Static, shape)
    }
    /// A kinematic body.
    pub fn kinematic(shape: D::Shape) -> Self {
        Self::new(BodyKind::Kinematic, shape)
    }
    /// At `position`.
    pub fn at(mut self, position: D::Vector) -> Self {
        self.position = position;
        self
    }
    /// Rotated by `rotation`.
    pub fn rotated(mut self, rotation: D::Rotation) -> Self {
        self.rotation = rotation;
        self
    }
    /// Moving with `linear` and `angular` velocity.
    pub fn moving(mut self, linear: D::Vector, angular: D::Angular) -> Self {
        self.linear_velocity = linear;
        self.angular_velocity = angular;
        self
    }
    /// With density, friction and restitution.
    pub fn material(mut self, density: f32, friction: f32, restitution: f32) -> Self {
        self.density = density;
        self.friction = friction;
        self.restitution = restitution;
        self
    }
    /// With rolling resistance.
    pub fn rolling_resistance(mut self, r: f32) -> Self {
        self.rolling_resistance = r;
        self
    }
    /// With linear and angular damping.
    pub fn damping(mut self, linear: f32, angular: f32) -> Self {
        self.linear_damping = linear;
        self.angular_damping = angular;
        self
    }
    /// With collision groups and mask.
    pub fn filter(mut self, groups: u32, mask: u32) -> Self {
        self.groups = groups;
        self.mask = mask;
        self
    }
    /// With gravity scale.
    pub fn gravity_scale(mut self, scale: f32) -> Self {
        self.gravity_scale = scale;
        self
    }
    /// With rotation locked.
    pub fn fixed_rotation(mut self) -> Self {
        self.fixed_rotation = true;
        self
    }
    /// As a sensor.
    pub fn sensor(mut self) -> Self {
        self.sensor = true;
        self
    }
    /// With host data.
    pub fn user_data(mut self, data: u64) -> Self {
        self.user_data = data;
        self
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        self.shape.validate()?;
        let fin = |v: f32| v.is_finite();
        if !(self.position.is_finite()
            && D::rotation_is_finite(self.rotation)
            && self.linear_velocity.is_finite()
            && self.angular_velocity.is_finite())
        {
            return Err("knorke.physics: body placement or velocity not finite");
        }
        if !(fin(self.density) && self.density > 0.0)
            || !(fin(self.friction) && self.friction >= 0.0)
            || !(fin(self.restitution) && self.restitution >= 0.0)
            || !(fin(self.rolling_resistance) && self.rolling_resistance >= 0.0)
            || !(fin(self.linear_damping) && self.linear_damping >= 0.0)
            || !(fin(self.angular_damping) && self.angular_damping >= 0.0)
            || !fin(self.gravity_scale)
        {
            return Err("knorke.physics: body material out of range");
        }
        Ok(())
    }
}

/// A body in a world.
#[derive(Clone, Debug, PartialEq)]
pub struct Body<D: Dim> {
    pub(crate) kind: BodyKind,
    pub(crate) shape: D::Shape,
    pub(crate) position: D::Vector,
    pub(crate) rotation: D::Rotation,
    pub(crate) linear_velocity: D::Vector,
    pub(crate) angular_velocity: D::Angular,
    pub(crate) inv_mass: f32,
    pub(crate) inv_inertia: D::Inertia,
    pub(crate) friction: f32,
    pub(crate) restitution: f32,
    pub(crate) rolling_resistance: f32,
    pub(crate) linear_damping: f32,
    pub(crate) angular_damping: f32,
    pub(crate) gravity_scale: f32,
    pub(crate) groups: u32,
    pub(crate) mask: u32,
    pub(crate) user_data: u64,
    pub(crate) sensor: bool,
    pub(crate) sleep_time: f32,
    pub(crate) asleep: bool,
}

impl<D: Dim> Body<D> {
    pub(crate) fn from_desc(d: &BodyDesc<D>) -> Self {
        let (inv_mass, inv_inertia) = if d.kind == BodyKind::Dynamic {
            let (m, i) = d.shape.mass(d.density);
            let inv_i = if d.fixed_rotation {
                D::Inertia::ZERO
            } else {
                i.recip_or_zero()
            };
            (if m > 0.0 { 1.0 / m } else { 0.0 }, inv_i)
        } else {
            (0.0, D::Inertia::ZERO)
        };
        Self {
            kind: d.kind,
            shape: d.shape.clone(),
            position: d.position,
            rotation: D::normalize(d.rotation),
            linear_velocity: if d.kind == BodyKind::Static {
                D::Vector::ZERO
            } else {
                d.linear_velocity
            },
            angular_velocity: if d.kind == BodyKind::Static || d.fixed_rotation {
                D::Angular::ZERO
            } else {
                d.angular_velocity
            },
            inv_mass,
            inv_inertia,
            friction: d.friction,
            restitution: d.restitution,
            rolling_resistance: d.rolling_resistance,
            linear_damping: d.linear_damping,
            angular_damping: d.angular_damping,
            gravity_scale: d.gravity_scale,
            groups: d.groups,
            mask: d.mask,
            user_data: d.user_data,
            sensor: d.sensor,
            sleep_time: 0.0,
            asleep: false,
        }
    }

    /// Kind.
    pub fn kind(&self) -> BodyKind {
        self.kind
    }
    /// Shape.
    pub fn shape(&self) -> &D::Shape {
        &self.shape
    }
    /// Position of the centre of mass.
    pub fn position(&self) -> D::Vector {
        self.position
    }
    /// Orientation.
    pub fn rotation(&self) -> D::Rotation {
        self.rotation
    }
    /// Linear velocity.
    pub fn linear_velocity(&self) -> D::Vector {
        self.linear_velocity
    }
    /// Angular velocity.
    pub fn angular_velocity(&self) -> D::Angular {
        self.angular_velocity
    }
    /// Mass (`f32::INFINITY` for static and kinematic bodies).
    pub fn mass(&self) -> f32 {
        if self.inv_mass > 0.0 {
            1.0 / self.inv_mass
        } else {
            f32::INFINITY
        }
    }
    /// `true` while asleep (not simulated until something touches it).
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }
    /// Host data.
    pub fn user_data(&self) -> u64 {
        self.user_data
    }
    /// `true` for a sensor.
    pub fn is_sensor(&self) -> bool {
        self.sensor
    }
    /// Collision groups and mask.
    pub fn filter(&self) -> (u32, u32) {
        (self.groups, self.mask)
    }
    /// The point of the body closest to `x` (`x` itself if inside).
    pub fn closest_point(&self, x: D::Vector) -> D::Vector {
        self.shape.closest_point(self.position, self.rotation, x)
    }

    pub(crate) fn is_dynamic(&self) -> bool {
        self.kind == BodyKind::Dynamic
    }

    /// Takes part in the solver this step: an awake dynamic body or a moving kinematic one.
    pub(crate) fn is_active(&self) -> bool {
        match self.kind {
            BodyKind::Dynamic => !self.asleep,
            BodyKind::Kinematic => {
                self.linear_velocity != D::Vector::ZERO || self.angular_velocity != D::Angular::ZERO
            }
            BodyKind::Static => false,
        }
    }

    pub(crate) fn wake(&mut self) {
        if self.kind == BodyKind::Dynamic {
            self.asleep = false;
            self.sleep_time = 0.0;
        }
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        self.shape.validate()?;
        if !(self.position.is_finite()
            && D::rotation_is_finite(self.rotation)
            && self.linear_velocity.is_finite()
            && self.angular_velocity.is_finite()
            && self.inv_mass.is_finite()
            && self.inv_mass >= 0.0
            && self.inv_inertia.is_finite()
            && self.sleep_time.is_finite())
        {
            return Err("knorke.physics: body state not finite");
        }
        if self.kind != BodyKind::Dynamic && (self.inv_mass != 0.0 || self.asleep) {
            return Err("knorke.physics: static or kinematic body with mass or asleep");
        }
        Ok(())
    }
}

/// World settings. Defaults are for metres, kilograms and seconds at 60 ticks per second;
/// [`Settings::for_length_unit`] scales the length-based values for other units (e.g. one
/// unit = one tile).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings<D: Dim> {
    /// Seconds per [`World::step`](crate::World::step).
    pub dt: f32,
    /// Solver sub-steps per step (4 is stable for stacks; more is stiffer).
    pub substeps: u32,
    /// Gravity (acceleration).
    pub gravity: D::Vector,
    /// Allowed penetration; contacts closer than this count as touching.
    pub linear_slop: f32,
    /// Contacts are created this far before touching; grows with speed (ADR 0033).
    pub speculative_distance: f32,
    /// Stiffness of contacts in Hz (capped at a quarter of the sub-step rate).
    pub contact_hertz: f32,
    /// Damping ratio of contacts.
    pub contact_damping_ratio: f32,
    /// Most speed at which overlapping bodies are pushed apart.
    pub max_push_velocity: f32,
    /// Below this approach speed nothing bounces.
    pub restitution_threshold: f32,
    /// Bodies slower than this start to fall asleep.
    pub sleep_velocity: f32,
    /// Seconds an island must stay slow before it sleeps.
    pub time_to_sleep: f32,
    /// Speed limit (also an invariant).
    pub max_speed: f32,
    /// Whether islands fall asleep at all.
    pub sleeping: bool,
}

impl<D: Dim> Settings<D> {
    /// Metres; `gravity` as given.
    pub fn new(gravity: D::Vector) -> Self {
        Self {
            dt: 1.0 / 60.0,
            substeps: 4,
            gravity,
            linear_slop: 0.005,
            speculative_distance: 0.02,
            contact_hertz: 30.0,
            contact_damping_ratio: 10.0,
            max_push_velocity: 3.0,
            restitution_threshold: 1.0,
            sleep_velocity: 0.05,
            time_to_sleep: 0.5,
            max_speed: 400.0,
            sleeping: true,
        }
    }

    /// Length-based values scaled for `unit` (world units per metre).
    pub fn for_length_unit(mut self, unit: f32) -> Self {
        self.linear_slop *= unit;
        self.speculative_distance *= unit;
        self.max_push_velocity *= unit;
        self.restitution_threshold *= unit;
        self.sleep_velocity *= unit;
        self.max_speed *= unit;
        self
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        let pos = |v: f32| v.is_finite() && v > 0.0;
        if !(pos(self.dt)
            && self.substeps >= 1
            && self.substeps <= 64
            && self.gravity.is_finite()
            && pos(self.linear_slop)
            && pos(self.speculative_distance)
            && pos(self.contact_hertz)
            && pos(self.contact_damping_ratio)
            && pos(self.max_push_velocity)
            && self.restitution_threshold.is_finite()
            && self.sleep_velocity.is_finite()
            && self.time_to_sleep.is_finite()
            && pos(self.max_speed))
        {
            return Err("knorke.physics: settings out of range");
        }
        Ok(())
    }
}

impl SnapshotValue for BodyKind {
    const MIN_ENCODED_LEN: usize = 1;
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&match self {
            BodyKind::Static => 0u8,
            BodyKind::Kinematic => 1,
            BodyKind::Dynamic => 2,
        });
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        match r.get::<u8>()? {
            0 => Ok(BodyKind::Static),
            1 => Ok(BodyKind::Kinematic),
            2 => Ok(BodyKind::Dynamic),
            _ => Err(SnapshotError::Invalid("knorke.physics: body kind tag")),
        }
    }
}

knorke_types::by_fields! { [D: Dim] Body<D> {
    kind, shape, position, rotation, linear_velocity, angular_velocity, inv_mass, inv_inertia,
    friction, restitution, rolling_resistance, linear_damping, angular_damping, gravity_scale,
    groups, mask, user_data, sensor, sleep_time, asleep
} }

knorke_types::by_fields! { [D: Dim] BodyDesc<D> {
    kind, shape, position, rotation, linear_velocity, angular_velocity, density, friction,
    restitution, rolling_resistance, linear_damping, angular_damping, gravity_scale, groups, mask, fixed_rotation,
    sensor, user_data
} }

knorke_types::by_fields! { [D: Dim] Settings<D> {
    dt, substeps, gravity, linear_slop, speculative_distance, contact_hertz,
    contact_damping_ratio, max_push_velocity, restitution_threshold, sleep_velocity,
    time_to_sleep, max_speed, sleeping
} }
