//! Invariants (ADR 0010): checks the host registers with `knorke_observe::Invariants` and
//! runs at sync points. Each reports through its own stable code.

use crate::dim::{Dim, Vector};
use crate::world::World;
use alloc::format;
use knorke_observe::Violations;
use knorke_types::DiagnosticCode;

/// A body's position, orientation or velocity is NaN or infinite.
pub const NOT_FINITE: DiagnosticCode = DiagnosticCode::new("knorke.physics.not_finite");
/// Two bodies overlap deeper than allowed: the solver lost a contact, or something was
/// teleported into another body.
pub const DEEP_PENETRATION: DiagnosticCode = DiagnosticCode::new("knorke.physics.deep_penetration");
/// A body moves faster than the settings allow (an explosion or a solver blow-up).
pub const TOO_FAST: DiagnosticCode = DiagnosticCode::new("knorke.physics.too_fast");

/// Reports every body whose state is not finite.
pub fn check_finite<D: Dim>(world: &World<D>, v: &mut Violations<'_>) {
    for (h, b) in world.raw_bodies().iter() {
        if !(b.position.is_finite()
            && D::rotation_is_finite(b.rotation)
            && b.linear_velocity.is_finite()
            && b.angular_velocity.is_finite())
        {
            v.report(format!("body {h:?} has a non-finite state"), None);
        }
    }
}

/// Reports every cached contact with a point deeper than `max_depth` (from the last
/// narrowphase, i.e. at the start of the last step). Sensors overlap by design and are
/// skipped.
pub fn check_penetration<D: Dim>(world: &World<D>, max_depth: f32, v: &mut Violations<'_>) {
    let bodies = world.raw_bodies();
    for c in world.raw_contacts().iter().filter(|c| !c.sensor) {
        let worst = c
            .points()
            .iter()
            .map(|p| p.separation)
            .fold(f32::MAX, |a, s| if s < a { s } else { a });
        if worst < -max_depth {
            let a = bodies.handle_at(c.a);
            let b = bodies.handle_at(c.b);
            v.report(
                format!("bodies {a:?} and {b:?} overlap by {}", -worst),
                None,
            );
        }
    }
}

/// Reports every body faster than the world's `max_speed`.
pub fn check_speed<D: Dim>(world: &World<D>, v: &mut Violations<'_>) {
    let max = world.settings().max_speed;
    for (h, b) in world.raw_bodies().iter() {
        let s = b.linear_velocity.length();
        if s > max {
            v.report(format!("body {h:?} moves at {s}"), None);
        }
    }
}
