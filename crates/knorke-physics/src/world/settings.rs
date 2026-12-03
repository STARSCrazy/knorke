//! World settings: time step, solver, contacts, sleeping.

use crate::dim::{Dim, Vector};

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

knorke_types::by_fields! { [D: Dim] Settings<D> {
    dt, substeps, gravity, linear_slop, speculative_distance, contact_hertz,
    contact_damping_ratio, max_push_velocity, restitution_threshold, sleep_velocity,
    time_to_sleep, max_speed, sleeping
} }
