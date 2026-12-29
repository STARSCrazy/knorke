//! Granular media and linked particles in world coordinates (+Z up, metres).
//!
//! A separate, equal-radius CPU domain. Indices are stable for its lifetime. Add
//! grains and bonds at sync points. All geometry, including wet contact history,
//! belongs to the snapshot. Tools are tick inputs. Fractures and tool reactions
//! are outputs of the last step, consumed before the next one. No renderer state.
//! Use enough substeps to keep relative travel below a radius per substep.

use crate::{BodyDesc, D3, Manifold, Shape3, ShapeOps};
use alloc::vec::Vec;
use knorke_math::{Quat, Vec3, det};
use knorke_observe::{Inspect, Probe, Visitor, scope};
use knorke_types::{Diagnostic, DiagnosticCode, Tick, by_fields};

mod contacts;
mod snapshot;
use contacts::{Bridge, Grid};

/// Invalid setup, handle, or tick input.
pub const INVALID: DiagnosticCode = DiagnosticCode::new("knorke.physics.grains.invalid");
/// Supplied storage exhausted.
pub const FULL: DiagnosticCode = DiagnosticCode::new("knorke.physics.grains.full");
fn invalid() -> Diagnostic {
    Diagnostic::error(INVALID, "knorke.physics.grains: invalid input")
}
fn full() -> Diagnostic {
    Diagnostic::error(FULL, "knorke.physics.grains: capacity exceeded")
}
fn bounded(v: Vec3) -> bool {
    v.length_squared() <= 1.0e14
}

/// Grain contact properties. Cohesion acts only after touch. The yield distance
/// controls how far a wet shear spring can stretch before sliding plastically.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Sliding coefficient.
    pub friction: f32,
    /// Fraction of normal correction available to resist rolling.
    pub rolling: f32,
    /// Wet bridge acceleration limit in m/s². Zero disables bridges.
    pub cohesion: f32,
    /// Break gap in diameters.
    pub gap: f32,
    /// Maximum reversible shear in diameters.
    pub yield_distance: f32,
}
impl Material {
    /// Dry aggregate.
    pub const SAND: Self = Self {
        friction: 0.65,
        rolling: 0.35,
        cohesion: 0.,
        gap: 0.,
        yield_distance: 0.,
    };
    /// Stays together when unloaded.
    pub const WET: Self = Self {
        cohesion: 65.,
        gap: 0.23,
        yield_distance: 0.12,
        ..Self::SAND
    };
    /// Yields under shear and flows into a new arrangement.
    pub const MUD: Self = Self {
        friction: 0.24,
        rolling: 0.12,
        cohesion: 24.,
        gap: 0.38,
        yield_distance: 0.035,
    };
    fn valid(self) -> bool {
        (0.0..=4.0).contains(&self.friction)
            && (0.0..=1.0).contains(&self.rolling)
            && (0.0..=1e5).contains(&self.cohesion)
            && (0.0..=0.5).contains(&self.gap)
            && (0.0..=1.0).contains(&self.yield_distance)
    }
}

/// A free particle or a support with zero inverse mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grain {
    /// Centre.
    pub position: Vec3,
    /// Metres per second.
    pub velocity: Vec3,
    /// Radians per second.
    pub spin: Vec3,
    /// Inverse kilograms. Zero makes a kinematic support with prescribed velocity.
    pub inverse_mass: f32,
    /// Contact law.
    pub material: Material,
}
impl Grain {
    /// A one-kilogram grain at rest. Set inverse mass before insertion for other masses.
    pub fn new(position: Vec3, material: Material) -> Self {
        Self {
            position,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            inverse_mass: 1.,
            material,
        }
    }
    fn valid(&self) -> bool {
        bounded(self.position)
            && bounded(self.velocity)
            && bounded(self.spin)
            && (self.inverse_mass == 0. || (1e-6..=1e6).contains(&self.inverse_mass))
            && self.material.valid()
    }
}

/// Elastic connection. Compliance has units of inverse stiffness (m/N).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elastic {
    /// Zero for a rigid distance.
    pub compliance: f32,
    /// Fraction of relative axial motion removed per substep.
    pub damping: f32,
    /// Maximum tensile strain (0 disables tearing).
    pub tear: f32,
}
impl Elastic {
    /// Stiff and brittle.
    pub const GLASS: Self = Self {
        compliance: 0.000002,
        damping: 0.06,
        tear: 0.055,
    };
    /// A soft, tearable lattice.
    pub const JELLY: Self = Self {
        compliance: 0.00016,
        damping: 0.15,
        tear: 0.65,
    };
    /// Fabric edge.
    pub const CLOTH: Self = Self {
        compliance: 0.000001,
        damping: 0.06,
        tear: 0.,
    };
    fn valid(self) -> bool {
        (0.0..=100.0).contains(&self.compliance)
            && (0.0..=1.).contains(&self.damping)
            && (0.0..=100.).contains(&self.tear)
    }
}

/// Endpoints and undeformed length never change, even after rupture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bond {
    /// Ordered endpoints.
    pub a: u32,
    /// Second endpoint.
    pub b: u32,
    /// Original distance.
    pub rest: f32,
    /// Response.
    pub elastic: Elastic,
    /// Permanently disconnected.
    pub broken: bool,
}

/// One event per severed edge.
#[derive(Clone, Copy, Debug)]
pub struct Fracture {
    /// Tick of rupture.
    pub tick: Tick,
    /// Stable index in the bond slice.
    pub bond: u32,
    /// Predicted midpoint before relaxation.
    pub position: Vec3,
    /// Relative extension.
    pub strain: f32,
}

/// A translating obstacle, sampled from start to finish over one tick.
/// Set the shape and poses from the host, apply the returned reaction at the sync point.
#[derive(Clone, Copy, Debug)]
pub struct Tool {
    /// Any 3D collision shape supported by the rigid solver.
    pub shape: Shape3,
    /// Centre at start.
    pub from: Vec3,
    /// Centre at end.
    pub to: Vec3,
    /// Fixed orientation for this tick.
    pub rotation: Quat,
    /// Total reaction in N s, replaced every step.
    pub impulse: Vec3,
    /// Angular impulse about the tool centre.
    pub torque_impulse: Vec3,
}
impl Tool {
    /// Stationary obstacle until moved by the caller.
    pub fn new(shape: Shape3, at: Vec3) -> Self {
        Self {
            shape,
            from: at,
            to: at,
            rotation: Quat::IDENTITY,
            impulse: Vec3::ZERO,
            torque_impulse: Vec3::ZERO,
        }
    }
}

/// Explicit limits keep allocation and overload behaviour independent of the allocator.
#[derive(Clone, Copy)]
pub struct Capacity {
    /// Free and linked grains together.
    pub grains: usize,
    /// Permanent edges, including failed ones.
    pub bonds: usize,
    /// Simultaneous wet pairs. Zero is enough for dry sand.
    pub bridges: usize,
}

/// Per-tick observations. Overflow means additional wet contacts were treated as dry.
#[derive(Default, Debug, Clone, Copy)]
pub struct Stats {
    /// Contact resolutions across all substeps.
    pub contacts: usize,
    /// Failed bridge insertions.
    pub overflow: usize,
}

/// Reusable deterministic particle domain. No storage is used by a rigid World
/// unless the host also creates this object.
pub struct Grains {
    radius: f32,
    cap: Capacity,
    grains: Vec<Grain>,
    bonds: Vec<Bond>,
    wet: Vec<Bridge>,
    next_wet: Vec<Bridge>,
    old: Vec<Vec3>,
    lambda: Vec<f32>,
    grid: Grid,
    fractures: Vec<Fracture>,
    stats: Stats,
}
by_fields! {
    Material { friction,rolling,cohesion,gap,yield_distance };
    Grain { position,velocity,spin,inverse_mass,material };
    Elastic { compliance,damping,tear };
    Bond { a,b,rest,elastic,broken };
}
impl Grains {
    /// Reserve all simulation buffers, including contact history.
    pub fn new(radius: f32, cap: Capacity) -> Result<Self, Diagnostic> {
        if !(0.0001..=100.).contains(&radius)
            || cap.grains == 0
            || cap.grains > u32::MAX as usize / 4
            || cap.grains > isize::MAX as usize / size_of::<Grain>()
            || cap.bonds
                > (u32::MAX as usize)
                    .min(isize::MAX as usize / size_of::<Fracture>().max(size_of::<Bond>()))
            || cap.bridges > (u32::MAX as usize).min(isize::MAX as usize / size_of::<Bridge>())
        {
            return Err(invalid());
        }
        Ok(Self {
            radius,
            cap,
            grains: Vec::with_capacity(cap.grains),
            bonds: Vec::with_capacity(cap.bonds),
            wet: Vec::with_capacity(cap.bridges),
            next_wet: Vec::with_capacity(cap.bridges),
            old: Vec::with_capacity(cap.grains),
            lambda: Vec::with_capacity(cap.bonds),
            grid: Grid::new(cap.grains, radius),
            fractures: Vec::with_capacity(cap.bonds),
            stats: Stats::default(),
        })
    }
    /// Common collision radius.
    pub fn radius(&self) -> f32 {
        self.radius
    }
    /// Stable insertion order.
    pub fn particles(&self) -> &[Grain] {
        &self.grains
    }
    /// Connectivity, including failed bonds.
    pub fn bonds(&self) -> &[Bond] {
        &self.bonds
    }
    /// Change the response of an existing edge at a sync point. This never
    /// repairs a broken edge or changes its length.
    pub fn set_elastic(&mut self, edge: usize, law: Elastic) -> Result<(), Diagnostic> {
        if !law.valid() {
            return Err(invalid());
        }
        self.bonds.get_mut(edge).ok_or_else(invalid)?.elastic = law;
        Ok(())
    }
    /// Output valid until the next step or restore.
    pub fn fractures(&self) -> &[Fracture] {
        &self.fractures
    }
    /// Wet pairs after the final substep.
    pub fn bridge_count(&self) -> usize {
        self.wet.len()
    }
    /// Last completed tick.
    pub fn stats(&self) -> Stats {
        self.stats
    }
    /// Append without invalidating existing indices.
    pub fn add(&mut self, g: Grain) -> Result<u32, Diagnostic> {
        if !g.valid() {
            return Err(invalid());
        }
        if self.grains.len() >= self.cap.grains {
            return Err(full());
        }
        let id = self.grains.len() as u32;
        self.grains.push(g);
        Ok(id)
    }
    /// Set a kinematic anchor's velocity for subsequent ticks. Moving the anchor
    /// in substeps lets a linked sheet or soft solid react to the motion.
    pub fn drive(&mut self, id: u32, velocity: Vec3) -> Result<(), Diagnostic> {
        let g = self.grains.get_mut(id as usize).ok_or_else(invalid)?;
        if g.inverse_mass != 0. || !bounded(velocity) {
            return Err(invalid());
        }
        g.velocity = velocity;
        Ok(())
    }

    /// Apply a sync-point impulse in N s.
    pub fn kick(&mut self, id: u32, impulse: Vec3) -> Result<(), Diagnostic> {
        let g = self.grains.get_mut(id as usize).ok_or_else(invalid)?;
        let v = g.velocity + impulse * g.inverse_mass;
        if !bounded(v) {
            return Err(invalid());
        }
        g.velocity = v;
        Ok(())
    }
    /// Tie two distinct centres at their current separation. Supply each edge once.
    pub fn link(&mut self, a: u32, b: u32, elastic: Elastic) -> Result<(), Diagnostic> {
        let (a, b) = (a.min(b), a.max(b));
        if b as usize >= self.grains.len() || a == b || !elastic.valid() {
            return Err(invalid());
        }
        if self.bonds.len() >= self.cap.bonds {
            return Err(full());
        }
        let rest = self.grains[a as usize]
            .position
            .distance(self.grains[b as usize].position);
        if rest < 1e-6 {
            return Err(invalid());
        }
        self.bonds.push(Bond {
            a,
            b,
            rest,
            elastic,
            broken: false,
        });
        Ok(())
    }
    /// Connect a rectangular patch, rope or solid in insertion order (x fastest).
    /// Axial and diagonal braces resist stretch and shear. A failed operation
    /// leaves the original topology intact.
    pub fn lattice(
        &mut self,
        first: u32,
        size: [u32; 3],
        elastic: Elastic,
    ) -> Result<(), Diagnostic> {
        let [nx, ny, nz] = size;
        if size.contains(&0)
            || nx
                .checked_mul(ny)
                .and_then(|n| n.checked_mul(nz))
                .and_then(|n| first.checked_add(n))
                .is_none_or(|end| end as usize > self.grains.len())
            || !elastic.valid()
        {
            return Err(invalid());
        }
        let before = self.bonds.len();
        let index = |x, y, z| first + x + nx * (y + ny * z);
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let a = index(x, y, z);
                    for k in z.saturating_sub(1)..=z {
                        for j in y.saturating_sub(1)..=(y + 1).min(ny - 1) {
                            for i in x.saturating_sub(1)..=(x + 1).min(nx - 1) {
                                let b = index(i, j, k);
                                if b < a
                                    && let Err(error) = self.link(b, a, elastic)
                                {
                                    self.bonds.truncate(before);
                                    return Err(error);
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Label each connected piece by its least particle index. Wet contacts do not
    /// form structural edges. Uses caller scratch, no per-frame graph allocation.
    pub fn components(&self, labels: &mut [u32]) -> Result<usize, Diagnostic> {
        let n = self.grains.len();
        if labels.len() < n {
            return Err(invalid());
        }
        for (i, p) in labels[..n].iter_mut().enumerate() {
            *p = i as u32;
        }
        fn root(labels: &mut [u32], mut i: u32) -> u32 {
            while labels[i as usize] != i {
                labels[i as usize] = labels[labels[i as usize] as usize];
                i = labels[i as usize];
            }
            i
        }
        let mut count = n;
        for l in self.bonds.iter().filter(|l| !l.broken) {
            let a = root(labels, l.a);
            let b = root(labels, l.b);
            if a != b {
                labels[a.max(b) as usize] = a.min(b);
                count -= 1;
            }
        }
        for i in 0..n {
            labels[i] = root(labels, i as u32);
        }
        Ok(count)
    }

    /// Advance one tick on a plane at z=0. Symmetric XPBD sweeps share a
    /// multiplier within each substep. Gravity is an acceleration in world units.
    pub fn step(
        &mut self,
        tick: Tick,
        dt: f32,
        substeps: u32,
        gravity: Vec3,
        tools: &mut [Tool],
        probe: &mut impl Probe,
    ) -> Result<(), Diagnostic> {
        if !(1e-5..=0.1).contains(&dt)
            || !(1..=128).contains(&substeps)
            || !bounded(gravity)
            || tools.iter().any(|t| {
                !bounded(t.from)
                    || !bounded(t.to)
                    || !(0.999..=1.001).contains(&t.rotation.dot(t.rotation))
                    || t.shape.extent() > 1.0e6
                    || BodyDesc::<D3>::fixed(t.shape)
                        .rotated(t.rotation)
                        .validate()
                        .is_err()
            })
        {
            return Err(invalid());
        }
        let _scope = probe.scope(scope!("knorke.physics", "grains"));
        self.fractures.clear();
        self.stats = Stats::default();
        for t in tools.iter_mut() {
            t.impulse = Vec3::ZERO;
            t.torque_impulse = Vec3::ZERO;
        }
        let h = dt / substeps as f32;
        for sub in 0..substeps {
            self.old.clear();
            for g in &mut self.grains {
                self.old.push(g.position);
                if g.inverse_mass > 0. {
                    g.velocity += gravity * h;
                }
                g.position += g.velocity * h;
            }
            self.lambda.clear();
            self.lambda.resize(self.bonds.len(), 0.);
            self.solve_bonds(tick, h, false);
            self.solve_bonds(tick, h, true);
            self.contacts(h);
            for (g, &old) in self.grains.iter_mut().zip(&self.old) {
                if g.inverse_mass == 0. {
                    continue;
                }
                for tool in tools.iter_mut() {
                    let step = (tool.to - tool.from) / substeps as f32;
                    let at = tool.from + step * (sub + 1) as f32;
                    let mut m = Manifold::<D3>::default();
                    Shape3::collide(
                        &tool.shape,
                        at,
                        tool.rotation,
                        &Shape3::sphere(self.radius),
                        g.position,
                        Quat::IDENTITY,
                        0.,
                        &mut m,
                    );
                    let depth = -m.min_separation();
                    if depth > 0. {
                        let delta =
                            contacts::surface(g, old + step, m.normal, depth, self.radius, h);
                        let reaction = delta * (-1. / (g.inverse_mass * h));
                        tool.impulse += reaction;
                        tool.torque_impulse +=
                            (g.position - at - m.normal * self.radius).cross(reaction);
                    }
                }
                let depth = self.radius - g.position.z;
                if depth > 0. {
                    contacts::surface(g, old, Vec3::new(0., 0., 1.), depth, self.radius, h);
                }
                g.velocity = (g.position - old) / h;
            }
        }
        Ok(())
    }

    fn solve_bonds(&mut self, tick: Tick, h: f32, reverse: bool) {
        let n = self.bonds.len();
        for k in 0..n {
            let i = if reverse { n - 1 - k } else { k };
            let l = &mut self.bonds[i];
            if l.broken {
                continue;
            }
            let (left, right) = self.grains.split_at_mut(l.b as usize);
            let a = &mut left[l.a as usize];
            let b = &mut right[0];
            let weight = a.inverse_mass + b.inverse_mass;
            if weight == 0. {
                continue;
            }
            let d = b.position - a.position;
            let len = d.length();
            if len < 1e-8 {
                continue;
            }
            let strain = (len - l.rest) / l.rest;
            if l.elastic.tear > 0. && strain > l.elastic.tear {
                l.broken = true;
                self.fractures.push(Fracture {
                    tick,
                    bond: i as u32,
                    position: (a.position + b.position) * 0.5,
                    strain,
                });
                continue;
            }
            let axis = d / len;
            let travel = d - (self.old[l.b as usize] - self.old[l.a as usize]);
            let soft = l.elastic.compliance / (h * h);
            let damping = soft * l.elastic.damping;
            let correction = (len - l.rest - soft * self.lambda[i]
                + damping / weight * axis.dot(travel))
                / (weight + soft + damping);
            self.lambda[i] += correction;
            a.position += axis * (correction * a.inverse_mass);
            b.position -= axis * (correction * b.inverse_mass);
        }
    }
}

impl Inspect for Grains {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("particles", self.grains.len() as u64);
        v.field("bonds", self.bonds.len() as u64);
        v.field("bridges", self.wet.len() as u64);
        v.field("fractures", self.fractures.len() as u64);
        v.field("contacts", self.stats.contacts as u64);
        v.field("bridge_overflow", self.stats.overflow as u64);
    }
}
