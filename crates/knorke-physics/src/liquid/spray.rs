//! Timed and pressure-fed sources sharing the same liquid parcel pool.

use super::{Liquid, Parcel, amount, invalid_input};
use knorke_math::{At, Vec3, World3, det};
use knorke_types::{Diagnostic, Tick, splitmix64, unit_f32};

/// Round nozzle delivering liquid from an upstream pressure difference.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nozzle {
    /// Bore diameter in world length units.
    pub diameter: f32,
    /// Length of the restrictive passage.
    pub length: f32,
    /// Pressure above ambient, in pascals for metre/kilogram units.
    pub pressure: f32,
    /// Maximum tangent of the spray cone's half-angle.
    pub spread: f32,
}

/// A specified volume, speed and cone for one emission event.
/// Use a larger volume for a short pulse, or set volume to rate times dt for
/// a continuous or slowly varying source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JetPulse {
    /// Requested liquid volume of this event.
    pub volume: f32,
    /// Speed at the outlet.
    pub speed: f32,
    /// Tangent of the cone's half-angle.
    pub spread: f32,
    /// Requested number of equal-volume parcels.
    pub parcels: u8,
}

impl Liquid {
    /// Emits one tick of a pressure-fed jet. Viscous bore losses reduce speed
    /// and flow. A Reynolds-number heuristic varies cone spread and subdivision.
    /// The volume budget remains with the source when slots are exhausted.
    pub fn spray(
        &mut self,
        nozzle: Nozzle,
        origin: At<World3, Vec3>,
        direction: Vec3,
        dt: f32,
        volume_budget: f32,
        tick: Tick,
    ) -> Result<f32, Diagnostic> {
        let error = || invalid_input("knorke.physics.liquid: invalid nozzle");
        let direction_length = direction.length();
        if !(1e-6..=1e3).contains(&nozzle.diameter)
            || !amount(nozzle.length)
            || !amount(nozzle.pressure)
            || !(0.0..=1.0).contains(&nozzle.spread)
            || !(0.0..=1.0).contains(&dt)
            || !amount(volume_budget)
            || !direction_length.is_finite()
            || direction_length <= 1e-6
        {
            return Err(error());
        }
        let material = self.material();
        let viscosity = if self.viscosity_enabled() {
            material.viscosity
        } else {
            0.0
        };
        let ideal = (2.0 * nozzle.pressure / material.density).sqrt();
        if nozzle.pressure == 0.0 || volume_budget == 0.0 || dt == 0.0 {
            return Ok(0.0);
        }
        let bore = nozzle.diameter * nozzle.diameter;
        // Solve dynamic head plus a linear viscous pressure drop. This form
        // avoids subtracting nearly equal floats for highly viscous liquids.
        let resistance = 32.0 * viscosity * nozzle.length / (material.density * bore);
        let speed = ideal * ideal / ((ideal * ideal + resistance * resistance).sqrt() + resistance);
        let target = det::min(
            volume_budget,
            core::f32::consts::FRAC_PI_4 * bore * speed * dt,
        );
        if !amount(speed) || !amount(target) {
            return Err(error());
        }
        if target == 0.0 {
            return Ok(0.0);
        }
        let breakup = (material.density * speed * nozzle.diameter / (4000.0 * viscosity + 1e-6))
            .clamp(0.0, 1.0);
        self.emit_jet(
            JetPulse {
                volume: target,
                speed,
                spread: nozzle.spread * breakup,
                parcels: 1 + (7.0 * breakup) as u8,
            },
            origin,
            direction,
            tick,
        )
    }

    /// Emits a programmed burst or one tick of a user-specified flow. Returns
    /// the emitted amount so a finite reservoir can retain rejected volume.
    pub fn emit_jet(
        &mut self,
        pulse: JetPulse,
        origin: At<World3, Vec3>,
        direction: Vec3,
        tick: Tick,
    ) -> Result<f32, Diagnostic> {
        let length = direction.length();
        if !amount(pulse.speed)
            || !amount(pulse.volume)
            || !(0.0..=1.0).contains(&pulse.spread)
            || pulse.parcels == 0
            || !length.is_finite()
            || length <= 1e-6
        {
            return Err(invalid_input("knorke.physics.liquid: invalid jet"));
        }
        let count = self.free_parcel_slots().min(usize::from(pulse.parcels));
        let fraction = pulse.volume / f32::from(pulse.parcels);
        if count == 0 || fraction == 0.0 {
            return Ok(0.0);
        }
        let axis = direction * (1.0 / length);
        let reference = if axis.z.abs() < 0.9 {
            Vec3::new(0.0, 0.0, 1.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let right = axis.cross(reference);
        let right = right * (1.0 / right.length());
        let up = right.cross(axis);
        for i in 0..count {
            let key = tick.0.wrapping_mul(256).wrapping_add(i as u64);
            let angle = core::f32::consts::TAU * unit_f32(splitmix64(key));
            let spread = pulse.spread * unit_f32(splitmix64(key ^ 0x048a_0113));
            let ray = axis + (right * det::cos(angle) + up * det::sin(angle)) * spread;
            self.emit(Parcel {
                position: origin.value,
                velocity: ray * (pulse.speed / ray.length()),
                volume: fraction,
            })?;
        }
        Ok(fraction * count as f32)
    }
}
