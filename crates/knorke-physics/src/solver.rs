//! Contacts and the soft-step contact solver (ADR 0033), after Box2D v3 (Erin Catto, MIT;
//! github.com/erincatto/box2d, `src/contact_solver.c`, `src/solver.c`), rewritten generic
//! over the space.
//!
//! Per step: prepare (anchors, effective masses), then per sub-step: integrate velocities,
//! warm start, solve with bias, integrate positions, relax without bias; at the end apply
//! restitution. The separation of each point is updated from the bodies' accumulated motion
//! inside the step, so contact points are computed once per step.

use crate::dim::{Dim, Vector};
use crate::shape::MAX_POINTS;
use knorke_math::det;
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// One point of a cached contact.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ContactPoint<D: Dim> {
    // From the narrowphase (state).
    pub(crate) point: D::Vector,
    pub(crate) separation: f32,
    pub(crate) id: u32,
    // Accumulated impulses (state: warm starting).
    pub(crate) normal_impulse: f32,
    pub(crate) tangent_impulse: [f32; 2],
    pub(crate) max_normal_impulse: f32,
    // Prepared per step (derived).
    pub(crate) anchor_a: D::Vector,
    pub(crate) anchor_b: D::Vector,
    pub(crate) adjusted_separation: f32,
    pub(crate) normal_mass: f32,
    pub(crate) tangent_mass: [f32; 2],
    pub(crate) relative_velocity: f32,
}

/// A contact between two bodies, by slot index (`a < b`). Sorted by `(a, b)` in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Contact<D: Dim> {
    pub(crate) a: u32,
    pub(crate) b: u32,
    pub(crate) normal: D::Vector,
    pub(crate) points: [ContactPoint<D>; MAX_POINTS],
    pub(crate) count: u8,
    pub(crate) friction: f32,
    pub(crate) restitution: f32,
    /// Rolling resistance as a length (resistance × extent).
    pub(crate) rolling: f32,
    /// Accumulated rolling impulse (state: warm starting).
    pub(crate) rolling_impulse: D::Angular,
    pub(crate) touching: bool,
    /// One side is a sensor: no response, overlap events only.
    pub(crate) sensor: bool,
    // Per step (derived).
    pub(crate) was_touching: bool,
    pub(crate) sa: u32,
    pub(crate) sb: u32,
    pub(crate) tangents: [D::Vector; 2],
}

impl<D: Dim> Default for Contact<D> {
    fn default() -> Self {
        Self {
            a: 0,
            b: 0,
            normal: D::Vector::ZERO,
            points: [ContactPoint::default(); MAX_POINTS],
            count: 0,
            friction: 0.0,
            restitution: 0.0,
            rolling: 0.0,
            rolling_impulse: D::Angular::ZERO,
            touching: false,
            sensor: false,
            was_touching: false,
            sa: 0,
            sb: 0,
            tangents: [D::Vector::ZERO; 2],
        }
    }
}

impl<D: Dim> Contact<D> {
    pub(crate) fn points(&self) -> &[ContactPoint<D>] {
        &self.points[..usize::from(self.count)]
    }
}

/// Velocity and accumulated motion of a body during one step. Index 0 is a fixed dummy for
/// static, sleeping and resting kinematic bodies.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SolverBody<D: Dim> {
    pub(crate) v: D::Vector,
    pub(crate) w: D::Angular,
    pub(crate) dp: D::Vector,
    pub(crate) dq: D::Rotation,
    pub(crate) inv_mass: f32,
    pub(crate) inv_i: D::WorldInertia,
    pub(crate) dynamic: bool,
    pub(crate) gravity_scale: f32,
    pub(crate) linear_damping: f32,
    pub(crate) angular_damping: f32,
}

impl<D: Dim> SolverBody<D> {
    pub(crate) fn fixed() -> Self {
        Self {
            v: D::Vector::ZERO,
            w: D::Angular::ZERO,
            dp: D::Vector::ZERO,
            dq: D::IDENTITY,
            inv_mass: 0.0,
            inv_i: D::world_inertia(D::IDENTITY, D::Inertia::ZERO),
            dynamic: false,
            gravity_scale: 0.0,
            linear_damping: 0.0,
            angular_damping: 0.0,
        }
    }
}

/// Soft constraint coefficients (Box2D's `b2Softness`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Soft {
    pub(crate) bias_rate: f32,
    pub(crate) mass_scale: f32,
    pub(crate) impulse_scale: f32,
}

impl Soft {
    pub(crate) fn new(hertz: f32, zeta: f32, h: f32) -> Self {
        let omega = 2.0 * core::f32::consts::PI * hertz;
        let a1 = 2.0 * zeta + h * omega;
        let a2 = h * omega * a1;
        let a3 = 1.0 / (1.0 + a2);
        Self {
            bias_rate: omega / a1,
            mass_scale: a2 * a3,
            impulse_scale: a3,
        }
    }
}

#[inline]
fn effective_mass<D: Dim>(
    a: &SolverBody<D>,
    b: &SolverBody<D>,
    ra: D::Vector,
    rb: D::Vector,
    dir: D::Vector,
) -> f32 {
    let rna = D::cross(ra, dir);
    let rnb = D::cross(rb, dir);
    let k = a.inv_mass
        + b.inv_mass
        + rna.dot(D::apply_inertia(a.inv_i, rna))
        + rnb.dot(D::apply_inertia(b.inv_i, rnb));
    if k > 0.0 { 1.0 / k } else { 0.0 }
}

#[inline]
fn relative_velocity<D: Dim>(
    a: &SolverBody<D>,
    b: &SolverBody<D>,
    ra: D::Vector,
    rb: D::Vector,
) -> D::Vector {
    (b.v + D::cross_wr(b.w, rb)) - (a.v + D::cross_wr(a.w, ra))
}

#[inline]
fn apply<D: Dim>(
    a: &mut SolverBody<D>,
    b: &mut SolverBody<D>,
    ra: D::Vector,
    rb: D::Vector,
    p: D::Vector,
) {
    a.v -= p * a.inv_mass;
    a.w -= D::apply_inertia(a.inv_i, D::cross(ra, p));
    b.v += p * b.inv_mass;
    b.w += D::apply_inertia(b.inv_i, D::cross(rb, p));
}

/// Anchors, masses and approach speeds; `pa`/`pb` are the body positions at step start.
pub(crate) fn prepare<D: Dim>(
    c: &mut Contact<D>,
    a: &SolverBody<D>,
    b: &SolverBody<D>,
    pa: D::Vector,
    pb: D::Vector,
) {
    let n = c.normal;
    c.tangents = D::tangents(n);
    let tangents = c.tangents;
    for p in &mut c.points[..usize::from(c.count)] {
        let ra = p.point - pa;
        let rb = p.point - pb;
        p.anchor_a = ra;
        p.anchor_b = rb;
        p.adjusted_separation = p.separation - (rb - ra).dot(n);
        p.normal_mass = effective_mass(a, b, ra, rb, n);
        for (t, tangent) in tangents.iter().enumerate().take(D::TANGENTS) {
            p.tangent_mass[t] = effective_mass(a, b, ra, rb, *tangent);
        }
        p.relative_velocity = relative_velocity(a, b, ra, rb).dot(n);
        p.max_normal_impulse = 0.0;
    }
}

pub(crate) fn warm_start<D: Dim>(c: &Contact<D>, a: &mut SolverBody<D>, b: &mut SolverBody<D>) {
    if c.rolling > 0.0 {
        a.w -= D::apply_inertia(a.inv_i, c.rolling_impulse);
        b.w += D::apply_inertia(b.inv_i, c.rolling_impulse);
    }
    for p in c.points() {
        let mut imp = c.normal * p.normal_impulse;
        for t in 0..D::TANGENTS {
            imp += c.tangents[t] * p.tangent_impulse[t];
        }
        apply(a, b, p.anchor_a, p.anchor_b, imp);
    }
}

/// Parameters of one solve pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pass {
    pub(crate) inv_h: f32,
    pub(crate) use_bias: bool,
    pub(crate) soft: Soft,
    pub(crate) static_soft: Soft,
    pub(crate) max_push: f32,
}

pub(crate) fn solve<D: Dim>(
    c: &mut Contact<D>,
    a: &mut SolverBody<D>,
    b: &mut SolverBody<D>,
    pass: &Pass,
) {
    let n = c.normal;
    let dp = b.dp - a.dp;
    let soft = if a.dynamic && b.dynamic {
        pass.soft
    } else {
        pass.static_soft
    };
    let count = usize::from(c.count);
    for p in &mut c.points[..count] {
        // Current separation from the motion inside the step.
        let pra = D::rotate(a.dq, p.anchor_a);
        let prb = D::rotate(b.dq, p.anchor_b);
        let d = dp + (prb - pra);
        let s = d.dot(n) + p.adjusted_separation;
        let (bias, mass_scale, impulse_scale) = if s > 0.0 {
            // Speculative: allow closing exactly the gap this sub-step.
            (s * pass.inv_h, 1.0, 0.0)
        } else if pass.use_bias {
            (
                det::max(soft.bias_rate * s, -pass.max_push),
                soft.mass_scale,
                soft.impulse_scale,
            )
        } else {
            (0.0, 1.0, 0.0)
        };
        let vn = relative_velocity(a, b, p.anchor_a, p.anchor_b).dot(n);
        let mut impulse =
            -p.normal_mass * mass_scale * (vn + bias) - impulse_scale * p.normal_impulse;
        let new = det::max(p.normal_impulse + impulse, 0.0);
        impulse = new - p.normal_impulse;
        p.normal_impulse = new;
        p.max_normal_impulse = det::max(p.max_normal_impulse, impulse);
        let (ra, rb) = (p.anchor_a, p.anchor_b);
        apply(a, b, ra, rb, n * impulse);
    }
    if c.rolling > 0.0 {
        // Angular friction (Box2D v3.1 rolling resistance), limited by the normal load.
        let mut total = 0.0;
        for p in &c.points[..count] {
            total += p.normal_impulse;
        }
        let max = c.rolling * total;
        let dw = b.w - a.w;
        let len = dw.length();
        if len > 0.0 {
            let u = dw * (1.0 / len);
            let k = u.dot(D::apply_inertia(a.inv_i, u)) + u.dot(D::apply_inertia(b.inv_i, u));
            if k > 0.0 {
                let old = c.rolling_impulse;
                let mut new = old - dw * (1.0 / k);
                let l = new.length();
                if l > max {
                    new = new * (max / l);
                }
                c.rolling_impulse = new;
                let d = new - old;
                a.w -= D::apply_inertia(a.inv_i, d);
                b.w += D::apply_inertia(b.inv_i, d);
            }
        }
    }
    for i in 0..count {
        let p = &mut c.points[i];
        let limit = c.friction * p.normal_impulse;
        for t in 0..D::TANGENTS {
            let tangent = c.tangents[t];
            let vt = relative_velocity(a, b, p.anchor_a, p.anchor_b).dot(tangent);
            let mut impulse = -p.tangent_mass[t] * vt;
            let new = (p.tangent_impulse[t] + impulse).clamp(-limit, limit);
            impulse = new - p.tangent_impulse[t];
            p.tangent_impulse[t] = new;
            let (ra, rb) = (p.anchor_a, p.anchor_b);
            apply(a, b, ra, rb, tangent * impulse);
        }
    }
}

pub(crate) fn restitution<D: Dim>(
    c: &mut Contact<D>,
    a: &mut SolverBody<D>,
    b: &mut SolverBody<D>,
    threshold: f32,
) {
    if c.restitution == 0.0 {
        return;
    }
    let n = c.normal;
    for i in 0..usize::from(c.count) {
        let p = &mut c.points[i];
        if p.relative_velocity > -threshold || p.max_normal_impulse == 0.0 {
            continue;
        }
        let vn = relative_velocity(a, b, p.anchor_a, p.anchor_b).dot(n);
        let mut impulse = -p.normal_mass * (vn + c.restitution * p.relative_velocity);
        let new = det::max(p.normal_impulse + impulse, 0.0);
        impulse = new - p.normal_impulse;
        p.normal_impulse = new;
        p.max_normal_impulse = det::max(p.max_normal_impulse, impulse);
        let (ra, rb) = (p.anchor_a, p.anchor_b);
        apply(a, b, ra, rb, n * impulse);
    }
}

/// Runs `f` on the two solver bodies of a contact. Index 0 (the fixed dummy) may appear on
/// one side; both sides on 0 never reach here.
#[inline]
pub(crate) fn with_pair<D: Dim>(
    bodies: &mut [SolverBody<D>],
    sa: u32,
    sb: u32,
    f: impl FnOnce(&mut SolverBody<D>, &mut SolverBody<D>),
) {
    let (sa, sb) = (sa as usize, sb as usize);
    let mut a = bodies[sa];
    let mut b = bodies[sb];
    f(&mut a, &mut b);
    if sa != 0 {
        bodies[sa] = a;
    }
    if sb != 0 {
        bodies[sb] = b;
    }
}

impl<D: Dim> SnapshotValue for Contact<D> {
    const MIN_ENCODED_LEN: usize = 8;
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.a);
        w.put(&self.b);
        w.put(&self.normal);
        w.put(&self.friction);
        w.put(&self.restitution);
        w.put(&self.rolling);
        w.put(&self.rolling_impulse);
        w.put(&self.touching);
        w.put(&self.sensor);
        w.put(&self.count);
        for p in self.points() {
            w.put(&p.point);
            w.put(&p.separation);
            w.put(&p.id);
            w.put(&p.normal_impulse);
            w.put(&p.tangent_impulse);
            w.put(&p.max_normal_impulse);
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut c = Contact::default();
        c.get_into(r)?;
        Ok(c)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        *self = Contact {
            a: r.get()?,
            b: r.get()?,
            normal: r.get()?,
            friction: r.get()?,
            restitution: r.get()?,
            rolling: r.get()?,
            rolling_impulse: r.get()?,
            touching: r.get()?,
            sensor: r.get()?,
            count: r.get()?,
            ..Contact::default()
        };
        if usize::from(self.count) > MAX_POINTS {
            return Err(SnapshotError::Invalid(
                "knorke.physics: contact with more than 4 points",
            ));
        }
        for p in &mut self.points[..usize::from(self.count)] {
            p.point = r.get()?;
            p.separation = r.get()?;
            p.id = r.get()?;
            p.normal_impulse = r.get()?;
            p.tangent_impulse = r.get()?;
            p.max_normal_impulse = r.get()?;
        }
        Ok(())
    }
}
