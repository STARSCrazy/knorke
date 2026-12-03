//! Broadphase: sweep and prune along the first axis over bounds grown by speculative
//! distance and sweep, pairs sorted by index.

use super::*;

/// One body in the broadphase: its bounds, sorted along the first axis.
#[derive(Clone, Copy, Debug)]
pub(super) struct Proxy<V> {
    bounds: Bounds<V>,
    index: u32,
}

impl<D: Dim> World<D> {
    pub(crate) fn broadphase(&mut self, probe: &mut impl Probe) {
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
