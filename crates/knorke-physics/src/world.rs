//! The world: owns the bodies and the contact cache, applies commands at the sync point and
//! advances one tick per [`World::step`].

use crate::body::{Body, BodyDesc, BodyHandle, BodyKind, Settings};
use crate::command::{Command, Event, Explosion, PressureWave};
use crate::dim::{Bounds, Dim, Vector};
use crate::environment::{Wind, projected_measure};
use crate::joint::{Joint, JointDesc, JointHandle};
use crate::shape::{Manifold, ShapeOps};
use crate::solver::{self, Contact, Pass, Soft, SolverBody};
use crate::{INVALID_BODY, UNKNOWN_BODY, UNKNOWN_JOINT};
use alloc::vec::Vec;
use knorke_observe::{Inspect, Probe, Sink, Visitor, counter, scope};
use knorke_types::{
    Diagnostic, EventQueue, Parallel, Reader, Slots, Snapshot, SnapshotError, SnapshotValue, Tick,
    Writer,
};

/// What [`World::apply`] created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Created<D: Dim> {
    /// The command created nothing.
    Nothing,
    /// A new body.
    Body(BodyHandle<D>),
    /// A new joint.
    Joint(JointHandle<D>),
}

/// Pairs per narrowphase chunk (ADR 0008: fixed chunk length, ≥ ~10 µs of work).
const NARROW_CHUNK: usize = 64;

/// One body in the broadphase: its bounds, sorted along the first axis.
#[derive(Clone, Copy, Debug)]
struct Proxy<V> {
    bounds: Bounds<V>,
    index: u32,
}

/// A physics world, 3D by default. Choose [`World2`](crate::World2) explicitly for 2D.
///
/// State (saved by [`Snapshot`]): settings, bodies (with sleep state) and the contact
/// cache with its warm-start impulses. Everything else is scratch, rebuilt every step and
/// kept only for its capacity.
pub struct World<D: Dim = crate::D3> {
    settings: Settings<D>,
    bodies: Slots<Body<D>>,
    joints: Slots<Joint<D>>,
    contacts: Vec<Contact<D>>,
    scratch: Scratch<D>,
}

struct Scratch<D: Dim> {
    proxies: Vec<Proxy<D::Vector>>,
    sweep: Vec<f32>,
    pairs: Vec<(u32, u32)>,
    chunks: Vec<Vec<Contact<D>>>,
    merged: Vec<Contact<D>>,
    ended: Vec<(u32, u32, bool)>,
    statics: Vec<u32>,
    joint_kill: Vec<JointHandle<D>>,
    solver: Vec<SolverBody<D>>,
    map: Vec<u32>,
    solve_list: Vec<u32>,
    parent: Vec<u32>,
    flag: Vec<bool>,
    island_sleep: Vec<f32>,
}

impl<D: Dim> Default for Scratch<D> {
    fn default() -> Self {
        Self {
            proxies: Vec::new(),
            sweep: Vec::new(),
            pairs: Vec::new(),
            chunks: Vec::new(),
            merged: Vec::new(),
            ended: Vec::new(),
            statics: Vec::new(),
            joint_kill: Vec::new(),
            solver: Vec::new(),
            map: Vec::new(),
            solve_list: Vec::new(),
            parent: Vec::new(),
            flag: Vec::new(),
            island_sleep: Vec::new(),
        }
    }
}

fn find(parent: &mut [u32], mut i: u32) -> u32 {
    while parent[i as usize] != i {
        let p = parent[i as usize];
        parent[i as usize] = parent[p as usize];
        i = p;
    }
    i
}

fn union(parent: &mut [u32], a: u32, b: u32) {
    let ra = find(parent, a);
    let rb = find(parent, b);
    // The smaller index becomes the root: independent of visiting order.
    if ra < rb {
        parent[rb as usize] = ra;
    } else if rb < ra {
        parent[ra as usize] = rb;
    }
}

impl<D: Dim> World<D> {
    /// Empty world.
    ///
    /// # Panics
    /// If the settings are out of range (non-positive `dt`, zero sub-steps, ...).
    pub fn new(settings: Settings<D>) -> Self {
        settings
            .validate()
            .expect("knorke.physics: invalid settings");
        Self {
            settings,
            bodies: Slots::default(),
            joints: Slots::default(),
            contacts: Vec::new(),
            scratch: Scratch::default(),
        }
    }

    /// The settings.
    pub fn settings(&self) -> &Settings<D> {
        &self.settings
    }

    /// Changes gravity.
    pub fn set_gravity(&mut self, gravity: D::Vector) {
        self.settings.gravity = gravity;
        for (_, b) in self.bodies.iter_mut() {
            b.wake();
        }
    }

    /// A body.
    pub fn body(&self, h: BodyHandle<D>) -> Option<&Body<D>> {
        self.bodies.get(h)
    }

    /// All bodies in slot order.
    pub fn bodies(&self) -> impl Iterator<Item = (BodyHandle<D>, &Body<D>)> {
        self.bodies.iter()
    }

    /// The current handle of slot `index`, if a body lives there (for adapters that carry
    /// plain indices, e.g. `knorke-collision`'s `Body`).
    pub fn handle_at(&self, index: u32) -> Option<BodyHandle<D>> {
        self.bodies.handle_at(index)
    }

    /// Number of bodies.
    pub fn len(&self) -> usize {
        self.bodies.len()
    }

    /// `true` without bodies.
    pub fn is_empty(&self) -> bool {
        self.bodies.is_empty()
    }

    /// The cached contacts as (body a, body b, manifold) – for debug drawing and tools.
    pub fn contacts(
        &self,
    ) -> impl Iterator<Item = (BodyHandle<D>, BodyHandle<D>, Manifold<D>)> + '_ {
        self.contacts.iter().filter_map(|c| {
            let a = self.bodies.handle_at(c.a)?;
            let b = self.bodies.handle_at(c.b)?;
            let mut m = Manifold::<D> {
                normal: c.normal,
                ..Manifold::default()
            };
            for p in c.points() {
                m.push(p.point, p.separation, p.id);
            }
            Some((a, b, m))
        })
    }

    /// Adds a body.
    pub fn insert(&mut self, desc: &BodyDesc<D>) -> Result<BodyHandle<D>, Diagnostic> {
        desc.validate()
            .map_err(|m| Diagnostic::error(INVALID_BODY, m))?;
        Ok(self.bodies.insert(Body::from_desc(desc)))
    }

    /// Removes a body and its contacts; bodies touching it wake up.
    pub fn remove(&mut self, h: BodyHandle<D>) -> Option<Body<D>> {
        if !self.bodies.contains(h) {
            return None;
        }
        let i = h.index();
        self.wake_touching(i);
        self.contacts.retain(|c| c.a != i && c.b != i);
        let mut kill = core::mem::take(&mut self.scratch.joint_kill);
        kill.clear();
        for (jh, j) in self.joints.iter() {
            if j.a == h || j.b == Some(h) {
                kill.push(jh);
            }
        }
        for jh in &kill {
            if let Some(j) = self.joints.remove(*jh) {
                for other in [Some(j.a), j.b].into_iter().flatten() {
                    if let Some(b) = self.bodies.get_mut(other) {
                        b.wake();
                    }
                }
            }
        }
        self.scratch.joint_kill = kill;
        self.bodies.remove(h)
    }

    fn wake_touching(&mut self, i: u32) {
        for c in &self.contacts {
            let other = if c.a == i {
                c.b
            } else if c.b == i {
                c.a
            } else {
                continue;
            };
            if let Some(h) = self.bodies.handle_at(other)
                && let Some(b) = self.bodies.get_mut(h)
            {
                b.wake();
            }
        }
    }

    fn get_mut(&mut self, h: BodyHandle<D>) -> Result<&mut Body<D>, Diagnostic> {
        self.bodies
            .get_mut(h)
            .ok_or_else(|| Diagnostic::error(UNKNOWN_BODY, "knorke.physics: no such body"))
    }

    /// Adds a linear impulse at world point `at` (`None` = centre of mass) and wakes the
    /// body. No effect on static and kinematic bodies.
    pub fn apply_impulse(
        &mut self,
        h: BodyHandle<D>,
        impulse: D::Vector,
        at: Option<D::Vector>,
    ) -> Result<(), Diagnostic> {
        let b = self.get_mut(h)?;
        impulse_at(b, impulse, at);
        Ok(())
    }

    /// Sets the velocity and wakes the body (a throw from the hand; driving a kinematic
    /// body). Static bodies ignore it.
    pub fn set_velocity(
        &mut self,
        h: BodyHandle<D>,
        linear: D::Vector,
        angular: D::Angular,
    ) -> Result<(), Diagnostic> {
        let b = self.get_mut(h)?;
        if b.kind != BodyKind::Static {
            b.linear_velocity = linear;
            if b.inv_inertia != D::Inertia::ZERO || b.kind == BodyKind::Kinematic {
                b.angular_velocity = angular;
            }
            b.wake();
        }
        Ok(())
    }

    /// Moves a body without simulating the way; it and its neighbours wake.
    pub fn teleport(
        &mut self,
        h: BodyHandle<D>,
        position: D::Vector,
        rotation: D::Rotation,
    ) -> Result<(), Diagnostic> {
        let b = self.get_mut(h)?;
        b.position = position;
        b.rotation = D::normalize(rotation);
        b.wake();
        self.wake_touching(h.index());
        Ok(())
    }

    /// Applies an explosion to every dynamic body within its radius. Returns how many were
    /// hit. Cost: one closest-point test per body, plus one ray against static bodies per
    /// hit body with `occlusion`.
    pub fn explode(&mut self, e: &Explosion<D>) -> usize {
        self.blast(e, false, None)
    }

    /// Applies a pressure pulse, interpreting the explosion's strength as impulse
    /// per projected area in 3D or per projected width in 2D.
    pub fn explode_pressure(&mut self, e: &Explosion<D>) -> usize {
        self.blast(e, true, None)
    }

    /// Applies the radial front swept between two ages in seconds. Call once per tick with
    /// consecutive age intervals, starting at zero. Targets are sampled at their current
    /// pose: a body that moves ahead of the front can encounter it again.
    pub fn apply_pressure_wave(
        &mut self,
        wave: &PressureWave<D>,
        previous_age: f32,
        age: f32,
    ) -> usize {
        if !(wave.speed.is_finite()
            && wave.speed > 0.0
            && previous_age >= 0.0
            && age.is_finite()
            && age > previous_age)
        {
            return 0;
        }
        let inner = wave.speed * previous_age;
        let outer = wave.speed * age;
        if inner >= wave.pulse.radius || outer <= inner {
            return 0;
        }
        self.blast(&wave.pulse, true, Some((inner, outer)))
    }

    fn blast(&mut self, e: &Explosion<D>, pressure: bool, front: Option<(f32, f32)>) -> usize {
        if !(e.center.is_finite()
            && e.radius.is_finite()
            && e.radius > 0.0
            && e.impulse.is_finite())
        {
            return 0;
        }
        let mut hits = 0;
        let walls = crate::QueryFilter {
            static_only: true,
            ..crate::QueryFilter::all()
        };
        for index in 0..self.bodies.index_bound() {
            let Some(h) = self.bodies.handle_at(index) else {
                continue;
            };
            let Some(b) = self.bodies.get(h) else {
                continue;
            };
            if b.kind != BodyKind::Dynamic || b.sensor {
                continue;
            }
            let cp = b.shape.closest_point(b.position, b.rotation, e.center);
            let d = cp - e.center;
            let dist = d.length();
            if dist >= e.radius {
                continue;
            }
            if let Some((inner, outer)) = front
                && (dist > outer || (inner > 0.0 && dist <= inner))
            {
                continue;
            }
            let dir = if dist > 1e-6 {
                d * (1.0 / dist)
            } else {
                let from_center = b.position - e.center;
                let l = from_center.length();
                if l > 1e-6 {
                    from_center * (1.0 / l)
                } else {
                    continue;
                }
            };
            // Stop a little short: a body resting on the ground has its closest point on it.
            let reach = 1.0 - 2.0 * self.settings.linear_slop / dist;
            if e.occlusion && reach > 0.0 && self.raycast(e.center, d, reach, &walls).is_some() {
                continue;
            }
            let mut strength = e.impulse * (1.0 - dist / e.radius);
            if pressure {
                strength *= projected_measure(b, dir);
            }
            if !strength.is_finite() {
                continue;
            }
            let impulse = dir * strength;
            if impulse.is_finite()
                && let Some(b) = self.bodies.get_mut(h)
            {
                impulse_at(b, impulse, Some(cp));
                hits += 1;
            }
        }
        hits
    }

    /// Applies drag at the centre of mass for one tick. With metre units the
    /// effective drag factor is 0.6 (half the reference density times drag coefficient).
    /// Call at the sync point before stepping.
    pub fn apply_wind(&mut self, wind: &Wind<D>, seconds: f32) -> usize {
        if !(seconds.is_finite() && seconds > 0.0) {
            return 0;
        }
        let mut affected = 0;
        for (_, body) in self.bodies.iter_mut() {
            if body.kind != BodyKind::Dynamic || body.sensor {
                continue;
            }
            let air = wind.velocity_at(body.position);
            if air == D::Vector::ZERO {
                continue;
            }
            let relative = air - body.linear_velocity;
            let speed = relative.length();
            if !(speed > 0.0 && speed.is_finite()) {
                continue;
            }
            let area = projected_measure(body, relative * (1.0 / speed));
            let drag = f64::from(0.6 * body.inv_mass)
                * f64::from(area)
                * f64::from(speed)
                * f64::from(seconds);
            if !(drag > 0.0 && drag.is_finite()) {
                continue;
            }
            let velocity = body.linear_velocity + relative * ((drag / (1.0 + drag)) as f32);
            if velocity.is_finite() && velocity != body.linear_velocity {
                body.linear_velocity = velocity;
                body.wake();
                affected += 1;
            }
        }
        affected
    }

    /// Applies one command. Returns what [`Command::Insert`] and [`Command::InsertJoint`]
    /// created.
    pub fn apply(&mut self, cmd: &Command<D>) -> Result<Created<D>, Diagnostic> {
        match cmd {
            Command::Insert(d) => return self.insert(d).map(Created::Body),
            Command::InsertJoint(d) => return self.insert_joint(d).map(Created::Joint),
            Command::RemoveJoint(h) => {
                self.remove_joint(*h).ok_or_else(|| {
                    Diagnostic::error(UNKNOWN_JOINT, "knorke.physics: no such joint")
                })?;
            }
            Command::SetGrabTarget { joint, target } => self.set_grab_target(*joint, *target)?,
            Command::Remove(h) => {
                self.remove(*h).ok_or_else(|| {
                    Diagnostic::error(UNKNOWN_BODY, "knorke.physics: no such body")
                })?;
            }
            Command::Impulse { body, impulse, at } => self.apply_impulse(*body, *impulse, *at)?,
            Command::SetVelocity {
                body,
                linear,
                angular,
            } => self.set_velocity(*body, *linear, *angular)?,
            Command::Teleport {
                body,
                position,
                rotation,
            } => self.teleport(*body, *position, *rotation)?,
            Command::Explode(e) => {
                self.explode(e);
            }
            Command::ExplodePressure(e) => {
                self.explode_pressure(e);
            }
            Command::ApplyPressureWave {
                wave,
                previous_age,
                age,
            } => {
                self.apply_pressure_wave(wave, *previous_age, *age);
            }
            Command::ApplyWind { wind, seconds } => {
                self.apply_wind(wind, *seconds);
            }
            Command::SetGravity(g) => self.set_gravity(*g),
        }
        Ok(Created::Nothing)
    }

    /// Adds a joint; its bodies wake up.
    pub fn insert_joint(&mut self, desc: &JointDesc<D>) -> Result<JointHandle<D>, Diagnostic> {
        let invalid = |m: &'static str| Diagnostic::error(INVALID_BODY, m);
        let (a, b) = match *desc {
            JointDesc::Grab { body, .. } => (body, None),
            JointDesc::Distance { a, b, .. } => (a, b),
        };
        let ba = self
            .bodies
            .get(a)
            .ok_or_else(|| Diagnostic::error(UNKNOWN_BODY, "knorke.physics: no such body"))?;
        if ba.kind != BodyKind::Dynamic {
            return Err(invalid(
                "knorke.physics: a joint's first body must be dynamic",
            ));
        }
        let pose_a = (ba.position, ba.rotation);
        let pose_b = match b {
            Some(hb) if hb == a => {
                return Err(invalid(
                    "knorke.physics: a joint needs two different bodies",
                ));
            }
            Some(hb) => {
                let bb = self.bodies.get(hb).ok_or_else(|| {
                    Diagnostic::error(UNKNOWN_BODY, "knorke.physics: no such body")
                })?;
                Some((bb.position, bb.rotation))
            }
            None => None,
        };
        let j = Joint::from_desc(desc, pose_a, pose_b).map_err(invalid)?;
        for h in [Some(a), b].into_iter().flatten() {
            if let Some(body) = self.bodies.get_mut(h) {
                body.wake();
            }
        }
        Ok(self.joints.insert(j))
    }

    /// Removes a joint; its bodies wake up.
    pub fn remove_joint(&mut self, h: JointHandle<D>) -> Option<Joint<D>> {
        let j = self.joints.remove(h)?;
        for other in [Some(j.a), j.b].into_iter().flatten() {
            if let Some(b) = self.bodies.get_mut(other) {
                b.wake();
            }
        }
        Some(j)
    }

    /// A joint.
    pub fn joint(&self, h: JointHandle<D>) -> Option<&Joint<D>> {
        self.joints.get(h)
    }

    /// All joints in slot order.
    pub fn joints(&self) -> impl Iterator<Item = (JointHandle<D>, &Joint<D>)> {
        self.joints.iter()
    }

    /// Moves the target of a grab joint and wakes the held body.
    pub fn set_grab_target(
        &mut self,
        h: JointHandle<D>,
        target: D::Vector,
    ) -> Result<(), Diagnostic> {
        let j = self
            .joints
            .get_mut(h)
            .ok_or_else(|| Diagnostic::error(UNKNOWN_JOINT, "knorke.physics: no such joint"))?;
        if !target.is_finite() {
            return Err(Diagnostic::error(
                INVALID_BODY,
                "knorke.physics: grab target not finite",
            ));
        }
        j.target = target;
        let a = j.a;
        if let Some(b) = self.bodies.get_mut(a) {
            b.wake();
        }
        Ok(())
    }

    /// Applies commands in order; failures go to `diagnostics`, the rest still apply.
    pub fn apply_all(&mut self, cmds: &[Command<D>], diagnostics: &mut impl Sink<Diagnostic>) {
        for c in cmds {
            if let Err(d) = self.apply(c) {
                diagnostics.emit(d);
            }
        }
    }

    /// Advances one tick of `settings.dt` seconds. Contact begin/end go to `events` stamped
    /// with `tick`. The narrowphase runs on `par` in fixed chunks; the result is the same on
    /// any number of threads.
    pub fn step(
        &mut self,
        tick: Tick,
        par: &impl Parallel,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<D>>,
    ) {
        let mut p = probe.scope(scope!("knorke.physics", "step"));
        self.broadphase(&mut *p);
        self.narrowphase(par, &mut *p, tick, events);
        self.solve_tick(tick, &mut *p, events);
    }

    fn solve_tick(
        &mut self,
        tick: Tick,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<D>>,
    ) {
        self.islands_wake();
        self.solve(probe);
        self.finish(tick, events);
        self.sleep();
    }

    fn broadphase(&mut self, probe: &mut impl Probe) {
        let mut probe = probe.scope(scope!("knorke.physics", "broadphase"));
        let dt = self.settings.dt;
        let half_spec = 0.5 * self.settings.speculative_distance;
        let bound = self.bodies.index_bound() as usize;
        let s = &mut self.scratch;
        s.proxies.clear();
        s.statics.clear();
        s.sweep.clear();
        s.sweep.resize(bound, 0.0);
        for (h, b) in self.bodies.iter() {
            if b.kind == BodyKind::Static && !b.sensor {
                s.statics.push(h.index());
            }
            let i = h.index();
            let mut grow = half_spec;
            if b.is_active() {
                // How far any surface point can travel this step.
                let sweep = (b.linear_velocity.length()
                    + b.angular_velocity.length() * b.shape.extent())
                    * dt;
                s.sweep[i as usize] = sweep;
                grow += sweep;
            }
            s.proxies.push(Proxy {
                bounds: b.shape.bounds(b.position, b.rotation).expand(grow),
                index: i,
            });
        }
        s.proxies.sort_unstable_by(|a, b| {
            a.bounds
                .min
                .first()
                .total_cmp(&b.bounds.min.first())
                .then(a.index.cmp(&b.index))
        });
        s.pairs.clear();
        for i in 0..s.proxies.len() {
            let pi = s.proxies[i];
            let max_x = pi.bounds.max.first();
            for pj in &s.proxies[i + 1..] {
                if pj.bounds.min.first() > max_x {
                    break;
                }
                if !pi.bounds.overlaps(&pj.bounds) {
                    continue;
                }
                let (ia, ib) = if pi.index < pj.index {
                    (pi.index, pj.index)
                } else {
                    (pj.index, pi.index)
                };
                let (Some(a), Some(b)) = (body_at(&self.bodies, ia), body_at(&self.bodies, ib))
                else {
                    continue;
                };
                if should_collide(a, b) {
                    s.pairs.push((ia, ib));
                }
            }
        }
        s.pairs.sort_unstable();
        probe.count(
            counter!("knorke.physics", "pairs", "pairs"),
            s.pairs.len() as f64,
        );
    }

    fn narrowphase(
        &mut self,
        par: &impl Parallel,
        probe: &mut impl Probe,
        tick: Tick,
        events: &mut EventQueue<Event<D>>,
    ) {
        let mut probe = probe.scope(scope!("knorke.physics", "narrowphase"));
        let s = &mut self.scratch;
        let n_chunks = knorke_types::chunk_count(s.pairs.len(), NARROW_CHUNK);
        if s.chunks.len() < n_chunks {
            // A chunk yields at most one contact per pair: full size at once, so a chunk
            // that sees more contacts than ever before does not grow later.
            s.chunks
                .resize_with(n_chunks, || Vec::with_capacity(NARROW_CHUNK));
        }
        let bodies = &self.bodies;
        let sweep = &s.sweep;
        let spec = self.settings.speculative_distance;
        par.for_each_chunk_with(
            &s.pairs,
            NARROW_CHUNK,
            &mut s.chunks[..n_chunks],
            |_, pairs, out| {
                out.clear();
                let mut m = Manifold::<D>::default();
                for &(ia, ib) in pairs {
                    let (Some(a), Some(b)) = (body_at(bodies, ia), body_at(bodies, ib)) else {
                        continue;
                    };
                    let margin = spec + sweep[ia as usize] + sweep[ib as usize];
                    D::Shape::collide(
                        &a.shape, a.position, a.rotation, &b.shape, b.position, b.rotation, margin,
                        &mut m,
                    );
                    if m.count == 0 {
                        continue;
                    }
                    let mut c = Contact::<D> {
                        a: ia,
                        b: ib,
                        normal: m.normal,
                        count: m.count as u8,
                        friction: (a.friction * b.friction).sqrt(),
                        restitution: if a.restitution > b.restitution {
                            a.restitution
                        } else {
                            b.restitution
                        },
                        rolling: {
                            let ra = a.rolling_resistance * a.shape.extent();
                            let rb = b.rolling_resistance * b.shape.extent();
                            if ra > rb { ra } else { rb }
                        },
                        sensor: a.sensor || b.sensor,
                        ..Contact::default()
                    };
                    for (cp, mp) in c.points.iter_mut().zip(m.points()) {
                        cp.point = mp.point;
                        cp.separation = mp.separation;
                        cp.id = mp.id;
                    }
                    out.push(c);
                }
            },
        );

        // Merge with the cache (both sorted by pair): warm-start impulses by point id, keep
        // the contacts of pairs that were not tested because neither body moves.
        s.merged.clear();
        s.ended.clear();
        let old = &self.contacts;
        let mut oi = 0;
        let push_old =
            |o: &Contact<D>, merged: &mut Vec<Contact<D>>, ended: &mut Vec<(u32, u32, bool)>| {
                let active = |i| body_at(bodies, i).is_some_and(Body::is_active);
                if !active(o.a) && !active(o.b) {
                    let mut keep = *o;
                    keep.was_touching = keep.touching;
                    merged.push(keep);
                } else if o.touching {
                    ended.push((o.a, o.b, o.sensor));
                }
            };
        for chunk in &s.chunks[..n_chunks] {
            for c in chunk {
                while oi < old.len() && (old[oi].a, old[oi].b) < (c.a, c.b) {
                    push_old(&old[oi], &mut s.merged, &mut s.ended);
                    oi += 1;
                }
                let mut c = *c;
                if oi < old.len() && (old[oi].a, old[oi].b) == (c.a, c.b) {
                    let o = &old[oi];
                    c.was_touching = o.touching;
                    c.rolling_impulse = o.rolling_impulse;
                    for p in &mut c.points[..usize::from(c.count)] {
                        if let Some(q) = o.points().iter().find(|q| q.id == p.id) {
                            p.normal_impulse = q.normal_impulse;
                            p.tangent_impulse = q.tangent_impulse;
                        }
                    }
                    oi += 1;
                }
                s.merged.push(c);
            }
        }
        while oi < old.len() {
            push_old(&old[oi], &mut s.merged, &mut s.ended);
            oi += 1;
        }
        core::mem::swap(&mut self.contacts, &mut s.merged);
        for &(a, b, sensor) in &s.ended {
            if let (Some(ha), Some(hb)) = (self.bodies.handle_at(a), self.bodies.handle_at(b)) {
                events.push(tick, end_event(&self.bodies, ha, hb, sensor));
            }
        }
        probe.count(
            counter!("knorke.physics", "contacts", "contacts"),
            self.contacts.len() as f64,
        );
    }

    /// Islands over touching dynamic bodies; an island with one awake member wakes whole.
    fn islands_wake(&mut self) {
        let bound = self.bodies.index_bound();
        let s = &mut self.scratch;
        s.parent.clear();
        s.parent.extend(0..bound);
        for c in &self.contacts {
            if c.sensor {
                continue;
            }
            let (Some(a), Some(b)) = (body_at(&self.bodies, c.a), body_at(&self.bodies, c.b))
            else {
                continue;
            };
            if a.is_dynamic() && b.is_dynamic() {
                union(&mut s.parent, c.a, c.b);
            }
        }
        for (_, j) in self.joints.iter() {
            let (Some(a), Some(hb)) = (self.bodies.get(j.a), j.b) else {
                continue;
            };
            if a.is_dynamic() && self.bodies.get(hb).is_some_and(Body::is_dynamic) {
                union(&mut s.parent, j.a.index(), hb.index());
            }
        }
        if !self.settings.sleeping {
            for (_, b) in self.bodies.iter_mut() {
                b.wake();
            }
            return;
        }
        s.flag.clear();
        s.flag.resize(bound as usize, false);
        for (h, b) in self.bodies.iter() {
            if b.is_dynamic() && !b.asleep {
                let r = find(&mut s.parent, h.index());
                s.flag[r as usize] = true;
            }
        }
        for c in &self.contacts {
            if c.sensor {
                continue;
            }
            let (Some(a), Some(b)) = (body_at(&self.bodies, c.a), body_at(&self.bodies, c.b))
            else {
                continue;
            };
            // A moving kinematic body wakes what it touches.
            if a.kind == BodyKind::Kinematic && a.is_active() && b.is_dynamic() {
                let r = find(&mut s.parent, c.b);
                s.flag[r as usize] = true;
            } else if b.kind == BodyKind::Kinematic && b.is_active() && a.is_dynamic() {
                let r = find(&mut s.parent, c.a);
                s.flag[r as usize] = true;
            }
        }
        for i in 0..bound {
            let Some(h) = self.bodies.handle_at(i) else {
                continue;
            };
            let r = find(&mut s.parent, i);
            if s.flag[r as usize]
                && let Some(b) = self.bodies.get_mut(h)
                && b.asleep
            {
                b.wake();
            }
        }
    }

    fn solve(&mut self, probe: &mut impl Probe) {
        let _s = probe.scope(scope!("knorke.physics", "solve"));
        let st = self.settings;
        let s = &mut self.scratch;
        let bound = self.bodies.index_bound() as usize;
        s.map.clear();
        s.map.resize(bound, 0);
        s.solver.clear();
        s.solver.push(SolverBody::fixed());
        for (h, b) in self.bodies.iter() {
            if !b.is_active() {
                continue;
            }
            s.map[h.index() as usize] = s.solver.len() as u32;
            s.solver.push(SolverBody {
                v: b.linear_velocity,
                w: b.angular_velocity,
                dp: D::Vector::ZERO,
                dq: D::IDENTITY,
                inv_mass: b.inv_mass,
                inv_i: D::world_inertia(b.rotation, b.inv_inertia),
                dynamic: b.is_dynamic(),
                gravity_scale: b.gravity_scale,
                linear_damping: b.linear_damping,
                angular_damping: b.angular_damping,
            });
        }
        s.solve_list.clear();
        for (k, c) in self.contacts.iter_mut().enumerate() {
            c.sa = s.map[c.a as usize];
            c.sb = s.map[c.b as usize];
            if (c.sa == 0 && c.sb == 0) || c.sensor {
                continue;
            }
            let (Some(a), Some(b)) = (body_at(&self.bodies, c.a), body_at(&self.bodies, c.b))
            else {
                continue;
            };
            let (sa, sb) = (s.solver[c.sa as usize], s.solver[c.sb as usize]);
            solver::prepare(c, &sa, &sb, a.position, b.position);
            s.solve_list.push(k as u32);
        }

        for (_, j) in self.joints.iter_mut() {
            j.sa = self
                .bodies
                .get(j.a)
                .map_or(0, |_| s.map[j.a.index() as usize]);
            j.sb =
                j.b.filter(|hb| self.bodies.contains(*hb))
                    .map_or(0, |hb| s.map[hb.index() as usize]);
            if j.sa == 0 && j.sb == 0 {
                continue;
            }
            let pa = self.bodies.get(j.a).map(|b| (b.position, b.rotation));
            let pb =
                j.b.and_then(|hb| self.bodies.get(hb))
                    .map(|b| (b.position, b.rotation));
            if let Some(pa) = pa {
                j.prepare(pa, pb);
            }
        }

        let n = st.substeps;
        let h = st.dt / n as f32;
        let inv_h = 1.0 / h;
        let hertz = det_min(st.contact_hertz, 0.25 * inv_h);
        let pass = Pass {
            inv_h,
            use_bias: true,
            soft: Soft::new(hertz, st.contact_damping_ratio, h),
            static_soft: Soft::new(2.0 * hertz, st.contact_damping_ratio, h),
            max_push: st.max_push_velocity,
        };
        let relax = Pass {
            use_bias: false,
            ..pass
        };
        let joint_soft = Soft::new(2.0 * hertz, 2.0, h);
        let max_rotation = 0.25 * core::f32::consts::PI;
        for _ in 0..n {
            // Integrate velocities.
            for sb in &mut s.solver[1..] {
                if !sb.dynamic {
                    continue;
                }
                sb.v += st.gravity * (h * sb.gravity_scale);
                sb.v = sb.v * (1.0 / (1.0 + h * sb.linear_damping));
                sb.w = sb.w * (1.0 / (1.0 + h * sb.angular_damping));
                let v2 = sb.v.length_squared();
                if v2 > st.max_speed * st.max_speed {
                    sb.v = sb.v * (st.max_speed / v2.sqrt());
                }
                let w2 = sb.w.length_squared();
                let max_w = max_rotation * inv_h;
                if w2 > max_w * max_w {
                    sb.w = sb.w * (max_w / w2.sqrt());
                }
            }
            for (_, j) in self.joints.iter() {
                if j.sa != 0 || j.sb != 0 {
                    solver::with_pair(&mut s.solver, j.sa, j.sb, |a, b| j.warm_start(a, b));
                }
            }
            for &k in &s.solve_list {
                let c = &self.contacts[k as usize];
                solver::with_pair(&mut s.solver, c.sa, c.sb, |a, b| {
                    solver::warm_start(c, a, b)
                });
            }
            for (_, j) in self.joints.iter_mut() {
                if j.sa != 0 || j.sb != 0 {
                    let (sa, sb) = (j.sa, j.sb);
                    solver::with_pair(&mut s.solver, sa, sb, |a, b| {
                        j.solve(a, b, h, inv_h, true, joint_soft)
                    });
                }
            }
            for &k in &s.solve_list {
                let c = &mut self.contacts[k as usize];
                let (sa, sb) = (c.sa, c.sb);
                solver::with_pair(&mut s.solver, sa, sb, |a, b| solver::solve(c, a, b, &pass));
            }
            // Integrate positions.
            for sb in &mut s.solver[1..] {
                sb.dp += sb.v * h;
                sb.dq = D::integrate(sb.dq, sb.w, h);
            }
            for (_, j) in self.joints.iter_mut() {
                if j.sa != 0 || j.sb != 0 {
                    let (sa, sb) = (j.sa, j.sb);
                    solver::with_pair(&mut s.solver, sa, sb, |a, b| {
                        j.solve(a, b, h, inv_h, false, joint_soft)
                    });
                }
            }
            for &k in &s.solve_list {
                let c = &mut self.contacts[k as usize];
                let (sa, sb) = (c.sa, c.sb);
                solver::with_pair(&mut s.solver, sa, sb, |a, b| solver::solve(c, a, b, &relax));
            }
        }
        for &k in &s.solve_list {
            let c = &mut self.contacts[k as usize];
            let (sa, sb) = (c.sa, c.sb);
            solver::with_pair(&mut s.solver, sa, sb, |a, b| {
                solver::restitution(c, a, b, st.restitution_threshold)
            });
        }
        // Continuous collision: a dynamic body that moved farther than half its thinnest
        // width is swept against static bodies and stopped at the first touch.
        for i in 0..bound {
            let si = s.map[i] as usize;
            if si == 0 {
                continue;
            }
            let Some(b) = body_at(&self.bodies, i as u32) else {
                continue;
            };
            let dp = s.solver[si].dp;
            if !b.is_dynamic() || b.sensor || dp.length() <= 0.5 * b.shape.inner_extent() {
                continue;
            }
            let rot = D::normalize(D::compose(s.solver[si].dq, b.rotation));
            if let Some(t) = sweep_static(&self.bodies, &s.statics, b, rot, dp, st.linear_slop) {
                s.solver[si].dp = dp * t;
            }
        }
        // Write back.
        for i in 0..bound {
            let si = s.map[i] as usize;
            if si == 0 {
                continue;
            }
            let Some(hd) = self.bodies.handle_at(i as u32) else {
                continue;
            };
            let sb = s.solver[si];
            if let Some(b) = self.bodies.get_mut(hd) {
                b.position += sb.dp;
                b.rotation = D::normalize(D::compose(sb.dq, b.rotation));
                b.linear_velocity = sb.v;
                b.angular_velocity = sb.w;
            }
        }
    }

    /// Touching flags and begin/end events.
    fn finish(&mut self, tick: Tick, events: &mut EventQueue<Event<D>>) {
        let slop = self.settings.linear_slop;
        for c in &mut self.contacts {
            if c.sa == 0 && c.sb == 0 {
                continue; // not solved: keeps its flag
            }
            let (Some(ha), Some(hb)) = (self.bodies.handle_at(c.a), self.bodies.handle_at(c.b))
            else {
                continue;
            };
            if c.sensor {
                let inside = c.points().iter().any(|p| p.separation < 0.0);
                if inside != c.was_touching {
                    let (sensor, visitor) = sensor_pair(&self.bodies, ha, hb);
                    events.push(
                        tick,
                        if inside {
                            Event::Entered { sensor, visitor }
                        } else {
                            Event::Left { sensor, visitor }
                        },
                    );
                }
                c.touching = inside;
                continue;
            }
            let mut touching = false;
            let mut speed = 0.0f32;
            let mut impulse = 0.0f32;
            let mut point = D::Vector::ZERO;
            for p in c.points() {
                touching |= p.separation < slop || p.max_normal_impulse > 0.0;
                if -p.relative_velocity > speed {
                    speed = -p.relative_velocity;
                }
                impulse += p.max_normal_impulse;
                point += p.point;
            }
            c.touching = touching;
            if touching && !c.was_touching {
                events.push(
                    tick,
                    Event::Began {
                        a: ha,
                        b: hb,
                        point: point * (1.0 / f32::from(c.count)),
                        normal: c.normal,
                        speed,
                        impulse,
                    },
                );
            } else if !touching && c.was_touching {
                events.push(tick, Event::Ended { a: ha, b: hb });
            }
        }
    }

    fn sleep(&mut self) {
        if !self.settings.sleeping {
            return;
        }
        let st = self.settings;
        let s = &mut self.scratch;
        let bound = self.bodies.index_bound() as usize;
        s.island_sleep.clear();
        s.island_sleep.resize(bound, f32::MAX);
        for (h, b) in self.bodies.iter_mut() {
            if !b.is_dynamic() || b.asleep {
                continue;
            }
            let v = b.linear_velocity.length_squared();
            let w = b.angular_velocity.length_squared() * b.shape.extent() * b.shape.extent();
            let tol = st.sleep_velocity * st.sleep_velocity;
            if v > tol || w > tol {
                b.sleep_time = 0.0;
            } else {
                b.sleep_time += st.dt;
            }
            let r = find(&mut s.parent, h.index()) as usize;
            if b.sleep_time < s.island_sleep[r] {
                s.island_sleep[r] = b.sleep_time;
            }
        }
        for (h, b) in self.bodies.iter_mut() {
            if !b.is_dynamic() || b.asleep {
                continue;
            }
            let r = find(&mut s.parent, h.index()) as usize;
            if s.island_sleep[r] >= st.time_to_sleep {
                b.asleep = true;
                b.linear_velocity = D::Vector::ZERO;
                b.angular_velocity = D::Angular::ZERO;
            }
        }
    }

    /// Number of awake dynamic bodies.
    pub fn awake_count(&self) -> usize {
        self.bodies
            .iter()
            .filter(|(_, b)| b.is_dynamic() && !b.asleep)
            .count()
    }

    pub(crate) fn raw_contacts(&self) -> &[Contact<D>] {
        &self.contacts
    }

    pub(crate) fn raw_bodies(&self) -> &Slots<Body<D>> {
        &self.bodies
    }
}

#[inline]
fn det_min(a: f32, b: f32) -> f32 {
    knorke_math::det::min(a, b)
}

#[inline]
fn body_at<D: Dim>(bodies: &Slots<Body<D>>, i: u32) -> Option<&Body<D>> {
    bodies.handle_at(i).and_then(|h| bodies.get(h))
}

fn should_collide<D: Dim>(a: &Body<D>, b: &Body<D>) -> bool {
    if a.sensor || b.sensor {
        // A sensor watches dynamic and kinematic bodies, never another sensor or a wall.
        let other = if a.sensor { b } else { a };
        if (a.sensor && b.sensor) || other.kind == BodyKind::Static {
            return false;
        }
    } else if !(a.is_dynamic() || b.is_dynamic()) {
        return false;
    }
    if !(a.is_active() || b.is_active()) {
        return false;
    }
    (a.groups & b.mask) != 0 && (b.groups & a.mask) != 0
}

fn impulse_at<D: Dim>(b: &mut Body<D>, impulse: D::Vector, at: Option<D::Vector>) {
    if b.kind != BodyKind::Dynamic {
        return;
    }
    b.linear_velocity += impulse * b.inv_mass;
    if let Some(p) = at {
        let i = D::world_inertia(b.rotation, b.inv_inertia);
        b.angular_velocity += D::apply_inertia(i, D::cross(p - b.position, impulse));
    }
    b.wake();
}

/// The `Ended` or `Left` event for a pair that stopped touching.
fn end_event<D: Dim>(
    bodies: &Slots<Body<D>>,
    a: BodyHandle<D>,
    b: BodyHandle<D>,
    sensor: bool,
) -> Event<D> {
    if sensor {
        let (sensor, visitor) = sensor_pair(bodies, a, b);
        Event::Left { sensor, visitor }
    } else {
        Event::Ended { a, b }
    }
}

fn sensor_pair<D: Dim>(
    bodies: &Slots<Body<D>>,
    a: BodyHandle<D>,
    b: BodyHandle<D>,
) -> (BodyHandle<D>, BodyHandle<D>) {
    if bodies.get(a).is_some_and(|x| x.sensor) {
        (a, b)
    } else {
        (b, a)
    }
}

/// Fraction of `dp` that `b` (at its start position, orientation `rot`) can move before
/// touching a static body, or `None` if nothing is in the way.
fn sweep_static<D: Dim>(
    bodies: &Slots<Body<D>>,
    statics: &[u32],
    b: &Body<D>,
    rot: D::Rotation,
    dp: D::Vector,
    skin: f32,
) -> Option<f32> {
    let start = b.shape.bounds(b.position, rot);
    let reach = Bounds {
        min: start.min.cmin(start.min + dp),
        max: start.max.cmax(start.max + dp),
    };
    let mut best: Option<f32> = None;
    for &k in statics {
        let Some(w) = body_at(bodies, k) else {
            continue;
        };
        if (w.groups & b.mask) == 0
            || (b.groups & w.mask) == 0
            || !w.shape.bounds(w.position, w.rotation).overlaps(&reach)
        {
            continue;
        }
        if let Some(touch) = crate::query::cast_pieces::<D>(
            (&b.shape, b.position, rot),
            (&w.shape, w.position, w.rotation),
            dp,
            1.0,
            skin,
            false,
        ) && best.is_none_or(|x| touch.t < x)
        {
            best = Some(touch.t);
        }
    }
    best
}

impl Default for World<crate::D3> {
    fn default() -> Self {
        Self::new(Settings::new(knorke_math::Vec3::new(0.0, 0.0, -9.81)))
    }
}

impl World<crate::D3> {
    /// Updates a dynamic cup's mass and inertia for its carried liquid.
    /// The load is approximated as a level cuboid about the dry centre of mass.
    /// Call at the sync point after transfer and apply any impact impulse separately.
    pub fn set_cup_load(
        &mut self,
        handle: BodyHandle<crate::D3>,
        dry_density: f32,
        liquid_density: f32,
        volume: f32,
    ) -> Result<(), Diagnostic> {
        use knorke_math::Vec3;
        let body = self.get_mut(handle)?;
        let error = || {
            Diagnostic::error(
                crate::liquid::INVALID_LIQUID,
                "knorke.physics: invalid cup load",
            )
        };
        let crate::Shape3::Cup(cup) = body.shape else {
            return Err(error());
        };
        if body.kind != BodyKind::Dynamic
            || !dry_density.is_finite()
            || dry_density <= 0.0
            || !liquid_density.is_finite()
            || liquid_density < 0.0
            || !(0.0..=cup.capacity()).contains(&volume)
        {
            return Err(error());
        }
        let (dry_mass, dry_inertia) = body.shape.mass(dry_density);
        let mass = liquid_density * volume;
        let reciprocal = (dry_mass + mass).recip();
        let h = cup.inner_half();
        let half_z = volume / (8.0 * h * h);
        let z = cup.floor_z() + half_z;
        let square = h * h;
        let wet_inertia = Vec3::new(
            square + half_z * half_z,
            square + half_z * half_z,
            2.0 * square,
        ) * (mass / 3.0)
            + Vec3::new(z * z, z * z, 0.0) * mass;
        let inverse_inertia = (dry_inertia + wet_inertia).recip_or_zero();
        if !reciprocal.is_finite() || reciprocal <= 0.0 || !inverse_inertia.is_finite() {
            return Err(error());
        }
        if body.inv_mass != reciprocal
            || (body.inv_inertia != Vec3::ZERO && body.inv_inertia != inverse_inertia)
        {
            body.inv_mass = reciprocal;
            if body.inv_inertia != Vec3::ZERO {
                body.inv_inertia = inverse_inertia;
            }
            body.wake();
        }
        Ok(())
    }

    /// Advances a +Z-up liquid domain and the rigid world together. Buoyancy
    /// estimates immersion from the body's vertical bounds at its centre cell.
    /// Contact friction uses the wetness at terrain contact points.
    pub fn step_with_liquid(
        &mut self,
        liquid: &mut crate::liquid::Liquid,
        tick: Tick,
        par: &impl Parallel,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<crate::D3>>,
    ) -> Result<(), Diagnostic> {
        self.step_coupled_liquid(liquid, tick, par, probe, events)
    }

    /// Advances a volumetric +Z-up liquid and the 3D rigid world together.
    /// Samples immersion in the volume and lubricates contacts near wet voxels.
    pub fn step_with_liquid_volume(
        &mut self,
        liquid: &mut crate::liquid::Liquid3,
        tick: Tick,
        par: &impl Parallel,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<crate::D3>>,
    ) -> Result<(), Diagnostic> {
        self.step_coupled_liquid(liquid, tick, par, probe, events)
    }

    fn step_coupled_liquid(
        &mut self,
        liquid: &mut impl crate::liquid::CoupledLiquid,
        tick: Tick,
        par: &impl Parallel,
        probe: &mut impl Probe,
        events: &mut EventQueue<Event<crate::D3>>,
    ) -> Result<(), Diagnostic> {
        use knorke_math::{Vec3, det};
        let dt = self.settings.dt;
        let gravity = det::max(-self.settings.gravity.z, 0.0);
        let mut p = probe.scope(scope!("knorke.physics", "step"));
        {
            let _p = p.scope(scope!("knorke.physics", "liquid"));
            if liquid.prepare_bodies() {
                for (_, body) in self.bodies.iter() {
                    if body.kind != BodyKind::Static && !body.sensor {
                        liquid.displace(body, dt);
                    }
                }
            }
            liquid.advance(dt, gravity)?;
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
        if liquid.wetting() {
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
                    factor += liquid.contact_ratio(point.point);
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

impl<D: Dim> Snapshot for World<D> {
    const ID: &'static str = D::SECTION;
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.settings);
        w.put(&self.bodies);
        w.put(&self.joints);
        w.put(&self.contacts);
    }

    fn restore(&mut self, _version: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.settings = r.get()?;
        self.settings.validate().map_err(SnapshotError::Invalid)?;
        self.bodies.get_into(r)?;
        self.joints.get_into(r)?;
        r.get_into_vec(&mut self.contacts)?;
        for (_, j) in self.joints.iter() {
            j.validate().map_err(SnapshotError::Invalid)?;
            let a_ok = self
                .bodies
                .get(j.a)
                .is_some_and(|b| b.kind == BodyKind::Dynamic);
            let b_ok = j.b.is_none_or(|hb| hb != j.a && self.bodies.contains(hb));
            if !(a_ok && b_ok) {
                return Err(SnapshotError::Invalid(
                    "knorke.physics: joint refers to a missing or non-dynamic body",
                ));
            }
        }
        for (_, b) in self.bodies.iter() {
            b.validate().map_err(SnapshotError::Invalid)?;
        }
        let mut prev: Option<(u32, u32)> = None;
        for c in &self.contacts {
            if c.a >= c.b || prev.is_some_and(|p| p >= (c.a, c.b)) {
                return Err(SnapshotError::Invalid(
                    "knorke.physics: contacts not sorted by distinct pairs",
                ));
            }
            prev = Some((c.a, c.b));
            if body_at(&self.bodies, c.a).is_none() || body_at(&self.bodies, c.b).is_none() {
                return Err(SnapshotError::Invalid(
                    "knorke.physics: contact refers to a missing body",
                ));
            }
        }
        Ok(())
    }
}

impl<D: Dim> Inspect for World<D> {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("bodies", self.bodies.len() as u64);
        v.field("awake", self.awake_count() as u64);
        v.field("contacts", self.contacts.len() as u64);
        v.field("joints", self.joints.len() as u64);
        v.field("substeps", u64::from(self.settings.substeps));
        if !v.wants_detail() {
            return;
        }
        v.begin_list("body");
        for (h, b) in self.bodies.iter() {
            v.begin_object("");
            v.field("handle", h);
            v.field(
                "kind",
                match b.kind {
                    BodyKind::Static => "static",
                    BodyKind::Kinematic => "kinematic",
                    BodyKind::Dynamic => "dynamic",
                },
            );
            v.field("asleep", b.asleep);
            v.field("speed", b.linear_velocity.length());
            v.field("user_data", b.user_data);
            v.end();
        }
        v.end();
    }
}
