//! Chained spatial buckets. The exact voxel key is checked even after a hash
//! collision. The traversal order depends on voxel and particle index only.
use super::*;
use alloc::vec;
use knorke_math::{At, GridFrame3, IVec3};

const EMPTY: u32 = u32::MAX;
pub(super) struct Grid {
    frame: GridFrame3,
    head: Vec<u32>,
    next: Vec<u32>,
    cell: Vec<IVec3>,
}
impl Grid {
    pub(super) fn new(count: usize, r: f32) -> Self {
        Self {
            frame: GridFrame3::cube(Vec3::ZERO, 3. * r),
            head: vec![EMPTY; (count * 2).next_power_of_two()],
            next: Vec::with_capacity(count),
            cell: Vec::with_capacity(count),
        }
    }
    fn slot(&self, p: IVec3) -> usize {
        let hash = (p.x as u32).wrapping_mul(73856093)
            ^ (p.y as u32).wrapping_mul(19349663)
            ^ (p.z as u32).wrapping_mul(83492791);
        hash as usize & (self.head.len() - 1)
    }
    fn build(&mut self, grains: &[Grain]) {
        self.head.fill(EMPTY);
        self.next.clear();
        self.cell.clear();
        for (i, g) in grains.iter().enumerate() {
            let c = self.frame.cell_of(At::new(g.position)).value;
            let k = self.slot(c);
            self.cell.push(c);
            self.next.push(self.head[k]);
            self.head[k] = i as u32;
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Bridge {
    pub a: u32,
    pub b: u32,
    pub shear: Vec3,
}
by_fields! {Bridge { a,b,shear };}

fn limit(v: Vec3, max: f32) -> Vec3 {
    let l = v.length_squared();
    if l > max * max {
        v * (max / l.sqrt())
    } else {
        v
    }
}

impl Grains {
    pub(super) fn contacts(&mut self, h: f32) {
        self.grid.build(&self.grains);
        self.next_wet.clear();
        for a in 0..self.grains.len() {
            let c = self.grid.cell[a];
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        let key = IVec3::new(
                            c.x.wrapping_add(x),
                            c.y.wrapping_add(y),
                            c.z.wrapping_add(z),
                        );
                        let mut j = self.grid.head[self.grid.slot(key)];
                        // Descending chains let us stop as soon as the pair has been seen.
                        while j != EMPTY && j as usize > a {
                            let b = j as usize;
                            if self.grid.cell[b] == key {
                                self.pair(a, b, h);
                            }
                            j = self.grid.next[b];
                        }
                    }
                }
            }
        }
        self.next_wet.sort_unstable_by_key(|e| (e.a, e.b));
        core::mem::swap(&mut self.wet, &mut self.next_wet);
    }
    fn pair(&mut self, i: usize, j: usize, h: f32) {
        let (left, right) = self.grains.split_at_mut(j);
        let a = &mut left[i];
        let b = &mut right[0];
        let w = a.inverse_mass + b.inverse_mass;
        if w == 0. {
            return;
        }
        let d = a.position - b.position;
        let size = self.radius * 2.;
        let ma = a.material;
        let mb = b.material;
        let cohesion = det::min(ma.cohesion, mb.cohesion);
        let reach = if cohesion > 0. {
            size * (1. + det::min(ma.gap, mb.gap))
        } else {
            size
        };
        let sq = d.length_squared();
        if sq > reach * reach {
            return;
        }
        let len = sq.sqrt();
        let normal = if len > 1e-8 {
            d / len
        } else {
            Vec3::new(1., 0., 0.)
        };
        let depth = size - len;
        let key = (i as u32, j as u32);
        let prior = if cohesion > 0. {
            self.wet
                .binary_search_by_key(&key, |e| (e.a, e.b))
                .ok()
                .map(|k| self.wet[k].shear)
        } else {
            None
        };
        if depth < 0. && prior.is_none() {
            return;
        }
        let mut hold = cohesion * h * h;
        let relative = d - (self.old[i] - self.old[j]);
        let spin = (a.spin + b.spin) * (self.radius * h);
        let slip = relative - normal * normal.dot(relative) - spin.cross(normal);
        let mut shear = Vec3::ZERO;
        if hold > 0. {
            if self.next_wet.len() < self.cap.bridges {
                let memory = prior.unwrap_or(Vec3::ZERO);
                let yield_limit = size * det::min(ma.yield_distance, mb.yield_distance);
                shear = limit(memory - normal * memory.dot(normal) + slip, yield_limit);
            } else {
                self.stats.overflow += 1;
                if depth < 0. {
                    return;
                }
                hold = 0.;
            }
        }
        self.stats.contacts += 1;
        let load = det::max(0., depth) + hold;
        // A solid sphere has I=2mr²/5. Tangential displacement is shared by
        // translation and rotation, giving an effective inverse mass of 3.5 w.
        let friction = (ma.friction * mb.friction).sqrt() * load;
        let drag = limit((slip + shear * 0.1) / 3.5, friction);
        // Store only residual elastic slip. Keeping the displacement we just
        // removed would wind up resting contacts and drive the pile apart.
        if hold > 0. {
            let residual = limit(
                shear - drag * 3.5,
                size * det::min(ma.yield_distance, mb.yield_distance),
            );
            self.next_wet.push(Bridge {
                a: key.0,
                b: key.1,
                shear: residual,
            });
        }
        let delta = normal * det::max(-hold, depth) - drag;
        let wa = a.inverse_mass / w;
        let wb = b.inverse_mass / w;
        a.position += delta * wa;
        b.position -= delta * wb;
        let turn = normal.cross(drag) * (2.5 / (self.radius * h));
        a.spin += turn * wa;
        b.spin += turn * wb;
        let brake = limit(
            a.spin - b.spin,
            det::max(ma.rolling, mb.rolling) * 2.5 * load / (self.radius * h),
        );
        a.spin -= brake * wa;
        b.spin += brake * wb;
    }
}

pub(super) fn surface(g: &mut Grain, old: Vec3, n: Vec3, depth: f32, r: f32, h: f32) -> Vec3 {
    let travel = g.position - old;
    let slip = travel - n * n.dot(travel) - g.spin.cross(n) * (r * h);
    let drag = limit(slip / 3.5, g.material.friction * depth);
    g.spin += n.cross(drag) * (2.5 / (r * h));
    g.spin -= limit(g.spin, g.material.rolling * 2.5 * depth / (r * h));
    let delta = n * depth - drag;
    g.position += delta;
    delta
}
