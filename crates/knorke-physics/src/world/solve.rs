//! Soft-step solver over sub-steps, restitution, continuous collision against static
//! bodies, write-back and the touching flags with their begin/end events.

use super::*;
use knorke_math::det;

impl<D: Dim> World<D> {
    pub(super) fn solve(&mut self, probe: &mut impl Probe) {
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
        let hertz = det::min(st.contact_hertz, 0.25 * inv_h);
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
    pub(super) fn finish(&mut self, tick: Tick, events: &mut EventQueue<Event<D>>) {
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
