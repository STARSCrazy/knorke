//! Islands over touching dynamic bodies and joints: wake whole islands, put slow islands
//! to sleep. Union-find with the smaller index as root, independent of visiting order.

use super::*;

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
    /// Islands over touching dynamic bodies; an island with one awake member wakes whole.
    pub(super) fn islands_wake(&mut self) {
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

    pub(super) fn sleep(&mut self) {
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
}
