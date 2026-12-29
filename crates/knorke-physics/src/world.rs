//! The world: owns the bodies and the contact cache, applies commands at the sync point and
//! advances one tick per [`World::step`].
//!
//! The tick runs in fixed stages, one file each: [`broadphase`] (sweep and prune),
//! [`narrowphase`] (manifolds in parallel chunks, merged with the contact cache), [`islands`]
//! (wake and sleep), [`solve`] (soft-step solver, restitution, continuous collision, events).

mod broadphase;
mod islands;
mod narrowphase;
mod settings;
mod snapshot;
mod solve;

pub use settings::Settings;

use crate::body::{Body, BodyDesc, BodyHandle, BodyKind};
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

/// A physics world, 3D by default (`World` is `World<D3>`). Choose `World<D2>` explicitly
/// for 2D.
///
/// State (saved by [`Snapshot`]): settings, bodies (with sleep state) and the contact
/// cache with its warm-start impulses. Everything else is scratch, rebuilt every step and
/// kept only for its capacity.
pub struct World<D: Dim = crate::D3> {
    pub(crate) settings: Settings<D>,
    pub(crate) bodies: Slots<Body<D>>,
    joints: Slots<Joint<D>>,
    pub(crate) contacts: Vec<Contact<D>>,
    scratch: Scratch<D>,
}

use broadphase::Proxy;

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

    /// Loaded contacts of one body after a step. Each item gives the other body,
    /// world point and estimated normal force (last substep or peak impact).
    /// Sleeping pairs retain their cached support load. Sensors carry no load.
    pub fn contact_loads(
        &self,
        body: BodyHandle<D>,
    ) -> impl Iterator<Item = (BodyHandle<D>, D::Vector, f32)> + '_ {
        let rate = self.settings.substeps as f32 / self.settings.dt;
        self.contacts
            .iter()
            .filter_map(move |c| {
                if c.sensor || !c.touching {
                    return None;
                }
                let a = self.bodies.handle_at(c.a)?;
                let b = self.bodies.handle_at(c.b)?;
                let other = if a == body {
                    b
                } else if b == body {
                    a
                } else {
                    return None;
                };
                Some((other, c))
            })
            .flat_map(move |(other, c)| {
                c.points().iter().filter_map(move |p| {
                    let force =
                        knorke_math::det::max(p.normal_impulse, p.max_normal_impulse) * rate;
                    (force > 0.0 && force.is_finite()).then_some((other, p.point, force))
                })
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

    pub(crate) fn get_mut(&mut self, h: BodyHandle<D>) -> Result<&mut Body<D>, Diagnostic> {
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

    /// Changes what a body collides with from now on, see [`BodyDesc::filter`]: what a figure
    /// carries passes through it.
    pub fn set_filter(
        &mut self,
        h: BodyHandle<D>,
        groups: u32,
        mask: u32,
    ) -> Result<(), Diagnostic> {
        let b = self.get_mut(h)?;
        (b.groups, b.mask) = (groups, mask);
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

    /// At a sync point, remove a distance joint if its extension relative to its
    /// rest length exceeds the tensile limit. The midpoint is returned once, for
    /// sound and debris. Use a compliant joint so extension survives the solve.
    /// A grab, zero-length joint or invalid limit cannot break.
    pub fn break_stretched(&mut self, h: JointHandle<D>, limit: f32) -> Option<D::Vector> {
        let j = self.joint(h)?;
        if j.kind == crate::joint::GRAB || j.length <= 0.0 || !limit.is_finite() || limit < 0.0 {
            return None;
        }
        let [a, b] = self.joint_ends(h)?;
        if (b - a).length() <= j.length * (1.0 + limit) {
            return None;
        }
        self.remove_joint(h)?;
        Some((a + b) * 0.5)
    }

    /// A joint.
    pub fn joint(&self, h: JointHandle<D>) -> Option<&Joint<D>> {
        self.joints.get(h)
    }

    /// All joints in slot order.
    pub fn joints(&self) -> impl Iterator<Item = (JointHandle<D>, &Joint<D>)> {
        self.joints.iter()
    }

    /// Where a joint holds: its anchor on the first body, and that on the second, in the
    /// world or the target of a grab. For drawing ropes.
    pub fn joint_ends(&self, h: JointHandle<D>) -> Option<[D::Vector; 2]> {
        let j = self.joints.get(h)?;
        let on = |b: BodyHandle<D>, p| {
            let b = self.bodies.get(b)?;
            Some(b.position() + D::rotate(b.rotation(), p))
        };
        let b = match j.b {
            Some(b) => on(b, j.local_b)?,
            None if j.kind == crate::joint::GRAB => j.target,
            None => j.local_b,
        };
        Some([on(j.a, j.local_a)?, b])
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

    pub(crate) fn solve_tick(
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
pub(crate) fn body_at<D: Dim>(bodies: &Slots<Body<D>>, i: u32) -> Option<&Body<D>> {
    bodies.handle_at(i).and_then(|h| bodies.get(h))
}
pub(crate) fn impulse_at<D: Dim>(b: &mut Body<D>, impulse: D::Vector, at: Option<D::Vector>) {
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
impl Default for World<crate::D3> {
    fn default() -> Self {
        Self::new(Settings::new(knorke_math::Vec3::new(0.0, 0.0, -9.81)))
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
