//! Narrowphase: contact manifolds per pair on the host's `Parallel` in fixed chunks, merged
//! in pair order with the contact cache (warm-start impulses by point id).

use super::*;

/// Pairs per narrowphase chunk (ADR 0008: fixed chunk length, ≥ ~10 µs of work).
const NARROW_CHUNK: usize = 64;

impl<D: Dim> World<D> {
    pub(crate) fn narrowphase(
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
                            // A passive surface contributes its material, never the size
                            // of the level tile. Keep the two dynamic levers independent.
                            let ra = a.rolling_resistance
                                * if a.is_dynamic() {
                                    a.shape.extent()
                                } else {
                                    b.shape.extent()
                                };
                            let rb = b.rolling_resistance
                                * if b.is_dynamic() {
                                    b.shape.extent()
                                } else {
                                    a.shape.extent()
                                };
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
}
