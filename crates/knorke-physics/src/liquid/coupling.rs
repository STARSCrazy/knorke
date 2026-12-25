//! Two-way coupling of a liquid domain with the 3D rigid world: displacement by moving
//! bodies, buoyancy and drag, lubricated contact friction.

use super::{Liquid, LiquidDomain, LiquidHeightfield};
use crate::world::{body_at, impulse_at};
use crate::{Body, BodyKind, D3, Event, Jets, ShapeOps, Vector, World};
use knorke_math::{Vec3, det};
use knorke_observe::{Probe, scope};
use knorke_types::{Diagnostic, DiagnosticCode, EventQueue, Parallel, Tick};

/// [`World::step_with_liquid`] got gravity pointing upward (+Z). Liquid domains settle along
/// −Z only; a lateral component (a tilted frame) acts on the bodies, not on the liquid.
pub const UNSUPPORTED_GRAVITY: DiagnosticCode =
    DiagnosticCode::new("knorke.physics.liquid.unsupported_gravity");

/// What the world needs from a liquid during a coupled step. Sealed: the module is private,
/// so only [`Liquid`] and [`LiquidHeightfield`] implement it.
pub trait Coupled {
    /// Starts collecting moving-body occupancy; `false` if the domain ignores displacement.
    fn prepare_bodies(&mut self) -> bool {
        false
    }
    /// Records the space a non-static body occupies this tick.
    fn displace(&mut self, _body: &Body<D3>, _dt: f32) {}
    /// Buoyancy and drag impulse on a dynamic body.
    fn impulse(&self, body: &Body<D3>, gravity: f32, dt: f32) -> Vec3;
    /// Whether contacts can be lubricated at all.
    fn wetting(&self) -> bool;
    /// Friction factor at a contact point produced by the narrowphase.
    fn contact_ratio(&self, point: Vec3) -> f32;
}

impl Coupled for LiquidHeightfield {
    fn impulse(&self, body: &Body<D3>, gravity: f32, dt: f32) -> Vec3 {
        self.body_impulse(body, gravity, dt)
    }
    fn wetting(&self) -> bool {
        self.wetting_enabled()
    }
    fn contact_ratio(&self, point: Vec3) -> f32 {
        self.friction_ratio_at(knorke_math::At::new(point))
    }
}

impl Coupled for Liquid {
    fn prepare_bodies(&mut self) -> bool {
        self.begin_displacement()
    }

    fn displace(&mut self, body: &Body<D3>, dt: f32) {
        self.displace_body(body, dt);
    }

    fn impulse(&self, body: &Body<D3>, gravity: f32, dt: f32) -> Vec3 {
        let bounds = body.shape().bounds(body.position(), body.rotation());
        let centre = (bounds.min + bounds.max) * 0.5;
        let offset = (bounds.max - bounds.min) * 0.25;
        // A body that displaces has pushed the liquid out of its own cells: what stands
        // beside it at the same height carries it.
        let beside = self
            .displaces()
            .then(|| offset * 2.0 + Vec3::splat(self.cell_edge()));
        let mut wet = 0;
        for x in [-offset.x, offset.x] {
            for y in [-offset.y, offset.y] {
                // four heights: with fewer a floating body never comes to rest
                for z in [-1.5, -0.5, 0.5, 1.5].map(|k| k * offset.z) {
                    let at = |x, y| self.contains_raw(centre + Vec3::new(x, y, z));
                    let around = |out: Vec3| at(out.x.copysign(x), y) || at(x, out.y.copysign(y));
                    wet += u8::from(at(x, y) || beside.is_some_and(around));
                }
            }
        }
        let immersed = f32::from(wet) * 0.0625;
        let volume = body.shape().mass(1.0).0 * immersed;
        let material = self.material();
        let drag = if self.viscosity_enabled() && wet != 0 {
            let viscosity = material.viscosity / material.density;
            let strength = body.mass() * (dt * immersed * (1.0 + viscosity)).clamp(0.0, 1.0);
            let flow = self.velocity_raw(body.position()) - body.linear_velocity();
            // Pushing through the liquid costs with the square of the speed: without it
            // a light body shoots out of the water again and again.
            let span = bounds.max - bounds.min;
            let push = |flow: f32, span: f32| {
                let mass = 0.5 * material.density * volume / span * flow.abs() * dt;
                flow * det::min(
                    strength + body.mass() * mass / (body.mass() + mass),
                    body.mass(),
                )
            };
            Vec3::new(
                push(flow.x, span.x),
                push(flow.y, span.y),
                push(flow.z, span.z),
            )
        } else {
            Vec3::ZERO
        };
        drag + Vec3::new(0.0, 0.0, gravity * dt * material.density * volume)
    }

    fn wetting(&self) -> bool {
        self.adhesion_depth() > 0.0
    }

    fn contact_ratio(&self, point: Vec3) -> f32 {
        // The narrowphase may put the contact just inside one of the walls.
        // Probe the immediately adjacent free voxels as well as the contact.
        let epsilon = 0.02 * self.cell_edge();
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
        .map(|offset| self.friction_ratio_raw(point + offset))
        .fold(1.0, |a, b| {
            if (b - 1.0).abs() > (a - 1.0).abs() {
                b
            } else {
                a
            }
        })
    }
}

impl World<D3> {
    /// Advances a liquid domain ([`Liquid`] or [`LiquidHeightfield`]) and the rigid world
    /// together, in this order: moving bodies displace liquid, the liquid steps, dynamic
    /// bodies get buoyancy and drag, then broadphase and narrowphase run, contacts near wet
    /// cells are lubricated with the material's friction ratio, and the solver finishes the
    /// tick. Gravity comes from the world settings: the liquid uses its −Z component, a lateral
    /// component (for example a scene simulated in a tilted frame) acts on the bodies only;
    /// upward gravity is rejected ([`UNSUPPORTED_GRAVITY`]).
    pub fn step_with_liquid(
        &mut self,
        liquid: &mut impl LiquidDomain,
        tick: Tick,
        par: &impl Parallel,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<D3>>,
    ) -> Result<(), Diagnostic> {
        self.step_with_puddles(Some(liquid), &[], tick, par, probe, events)
    }

    /// The same where also the puddles of `jets` are slippery; without a domain the liquid is
    /// `None::<&mut Liquid>`.
    pub fn step_with_puddles(
        &mut self,
        mut liquid: Option<&mut impl LiquidDomain>,
        jets: &[Jets],
        tick: Tick,
        par: &impl Parallel,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<D3>>,
    ) -> Result<(), Diagnostic> {
        let g = self.settings.gravity;
        if g.z > 0.0 {
            return Err(Diagnostic::error(
                UNSUPPORTED_GRAVITY,
                "knorke.physics.liquid: gravity must not point upward",
            ));
        }
        let dt = self.settings.dt;
        let gravity = det::max(-g.z, 0.0); // -0.0 for zero gravity becomes +0.0
        let mut p = probe.scope(scope!("knorke.physics", "step"));
        if let Some(liquid) = &mut liquid {
            let _p = p.scope(scope!("knorke.physics", "liquid"));
            if liquid.prepare_bodies() {
                for (_, body) in self.bodies.iter() {
                    if body.kind != BodyKind::Static && !body.sensor {
                        liquid.displace(body, dt);
                    }
                }
            }
            liquid.step(dt, gravity)?;
            for (_, body) in self.bodies.iter_mut() {
                if body.kind == BodyKind::Dynamic && !body.sensor {
                    let impulse = liquid.impulse(body, gravity, dt);
                    if impulse != Vec3::ZERO && impulse.is_finite() {
                        impulse_at(body, impulse, None);
                    }
                }
            }
        }
        self.broadphase(&mut *p);
        self.narrowphase(par, &mut *p, tick, events);
        let liquid = liquid.filter(|l| l.wetting());
        if liquid.is_some() || !jets.is_empty() {
            for contact in &mut self.contacts {
                if contact.sensor {
                    continue;
                }
                let (Some(a), Some(b)) = (
                    body_at(&self.bodies, contact.a),
                    body_at(&self.bodies, contact.b),
                ) else {
                    continue;
                };
                let dry = (a.friction * b.friction).sqrt();
                let mut factor = 0.0;
                for point in contact.points() {
                    let at = point.point;
                    let wet = liquid.as_ref().map_or(1.0, |l| l.contact_ratio(at));
                    factor += jets.iter().fold(wet, |f, j| f * j.grip(at));
                }
                let friction = dry * (factor / f32::from(contact.count));
                if contact.friction != friction {
                    contact.friction = friction;
                    for point in &mut contact.points[..usize::from(contact.count)] {
                        point.tangent_impulse = [0.0; 2];
                    }
                }
            }
        }
        self.solve_tick(tick, &mut *p, events);
        Ok(())
    }
}
