//! Optional conservative face fluxes and moving solid occupancy.

use super::Liquid;
use alloc::{vec, vec::Vec};
use knorke_math::{At, Vec2, Vec3, det};
use knorke_types::{Reader, SnapshotError, Writer};

pub(super) struct Momentum {
    velocity: Vec<Vec3>,
    velocity_scratch: Vec<Vec3>,
    pressure: Vec<f32>,
    occupied: Vec<f32>,
    next_occupied: Vec<f32>,
    prepared: bool,
}

impl Momentum {
    pub(super) fn new(count: usize) -> Self {
        Self {
            velocity: vec![Vec3::ZERO; count],
            velocity_scratch: vec![Vec3::ZERO; count],
            pressure: vec![0.0; count],
            occupied: vec![0.0; count],
            next_occupied: vec![0.0; count],
            prepared: false,
        }
    }

    pub(super) fn begin(&mut self) {
        self.next_occupied.fill(0.0);
        self.prepared = true;
    }

    pub(super) fn commit_occupancy(&mut self) {
        if self.prepared {
            core::mem::swap(&mut self.occupied, &mut self.next_occupied);
            self.prepared = false;
        }
    }

    pub(super) fn occupied(&self, index: usize) -> f32 {
        self.occupied[index]
    }

    pub(super) fn sample(&self, index: usize, cell: [usize; 3], size: [usize; 3]) -> Vec3 {
        let current = self.velocity[index];
        let x = if cell[0] > 0 {
            self.velocity[index - 1].x
        } else {
            0.0
        };
        let y = if cell[1] > 0 {
            self.velocity[index - size[0]].y
        } else {
            0.0
        };
        let z = if cell[2] > 0 {
            self.velocity[index - size[0] * size[1]].z
        } else {
            0.0
        };
        Vec3::new(
            0.5 * (current.x + x),
            0.5 * (current.y + y),
            0.5 * (current.z + z),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn fall(
        &mut self,
        lower: usize,
        stock: f32,
        room: f32,
        edge: f32,
        dt: f32,
        gravity: f32,
        mobility: f32,
    ) -> f32 {
        let velocity = &mut self.velocity[lower].z;
        if stock <= 0.0 || room <= 0.0 {
            *velocity = 0.0;
            return 0.0;
        }
        let damping = 1.0 / (1.0 + 14.0 * dt * (1.0 - mobility));
        *velocity = ((*velocity - gravity * dt) * damping).clamp(-0.45 * edge / dt, 0.0);
        det::min(room, stock * (-*velocity * dt / edge))
    }

    pub(super) fn kick(
        &mut self,
        index: usize,
        cell: [usize; 3],
        size: [usize; 3],
        incoming: Vec3,
        fill: f32,
    ) {
        let spread = -incoming.z * fill * 0.28;
        self.velocity[index].x += spread + incoming.x * 0.15;
        self.velocity[index].y += spread + incoming.y * 0.15;
        if cell[0] > 0 {
            self.velocity[index - 1].x -= spread;
        }
        if cell[1] > 0 {
            self.velocity[index - size[0]].y -= spread;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance(
        &mut self,
        size: [usize; 3],
        solid: &[bool],
        fill: &mut [f32],
        edge: f32,
        dt: f32,
        gravity: f32,
        mobility: f32,
        adhesion: f32,
        capillary: f32,
    ) {
        let [w, h, _] = size;
        let plane = w * h;
        // Moving walls reduce usable capacity. Excess goes to the first free
        // cells around it. If all paths are full it stays under pressure.
        for i in 0..fill.len() {
            let excess = fill[i] + self.occupied[i] - 1.0;
            if excess <= 0.0 || solid[i] {
                continue;
            }
            let x = i % w;
            let y = (i / w) % h;
            let neighbors = [
                (i + plane < fill.len()).then_some(i + plane),
                (x + 1 < w).then_some(i + 1),
                (x > 0).then(|| i - 1),
                (y + 1 < h).then_some(i + w),
                (y > 0).then(|| i - w),
                (i >= plane).then(|| i - plane),
            ];
            let mut left = excess;
            for other in neighbors.into_iter().flatten().filter(|&j| !solid[j]) {
                let room = det::max(1.0 - self.occupied[other] - fill[other], 0.0);
                let flow = det::min(left, room);
                fill[i] -= flow;
                fill[other] += flow;
                left -= flow;
            }
        }
        // Hydrostatic head above each cell, in voxel units.
        for i in (0..fill.len()).rev() {
            let upper = i + plane;
            let own = fill[i] + self.occupied[i];
            self.pressure[i] = if solid[i] {
                0.0
            } else if own > 0.0 && upper < fill.len() && !solid[upper] {
                own + self.pressure[upper]
            } else {
                own
            };
        }
        // A submerged, roofed passage has no local free-surface boundary.
        // Relax its head toward the adjacent communicating water columns.
        for _ in 0..4 {
            self.next_occupied.copy_from_slice(&self.pressure);
            for i in 0..fill.len().saturating_sub(plane) {
                if solid[i] || !solid[i + plane] || fill[i] < 0.98 {
                    continue;
                }
                let x = i % w;
                let y = (i / w) % h;
                let neighbours = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < w).then_some(i + 1),
                    (y > 0).then(|| i - w),
                    (y + 1 < h).then_some(i + w),
                ];
                let mut sum = 0.0;
                let mut count = 0u8;
                for j in neighbours
                    .into_iter()
                    .flatten()
                    .filter(|&j| !solid[j] && fill[j] > 0.95)
                {
                    sum += self.next_occupied[j];
                    count += 1;
                }
                if count > 0 {
                    self.pressure[i] = sum / f32::from(count);
                }
            }
        }
        // CFL bound and implicit damping. Detaching a dry face keeps no
        // residual velocity. Pressure can move water through a full layer by
        // shifting its free surface above the connection.
        let dt_limit = (0.25 * edge / gravity).sqrt();
        let dt = det::min(dt, dt_limit);
        let maximum = 0.22 * edge / det::max(dt, 1e-8);
        let damping = 1.0 / (1.0 + dt * (0.9 + 12.0 * (1.0 - mobility)));
        for i in 0..fill.len() {
            for (axis, neighbour) in [
                (0, (i % w + 1 < w).then_some(i + 1)),
                (1, ((i / w) % h + 1 < h).then_some(i + w)),
            ] {
                let component = if axis == 0 {
                    &mut self.velocity[i].x
                } else {
                    &mut self.velocity[i].y
                };
                let Some(j) = neighbour.filter(|&j| !solid[i] && !solid[j]) else {
                    *component = 0.0;
                    continue;
                };
                if fill[i] + fill[j] < 1e-7 {
                    *component = 0.0;
                    continue;
                }
                let raw_head = self.pressure[i] - self.pressure[j];
                let target = if raw_head >= 0.0 { j } else { i };
                let film = adhesion / edge;
                let pinning = if fill[target] <= film {
                    capillary / edge
                } else {
                    0.0
                };
                let head = det::max(raw_head.abs() - pinning, 0.0).copysign(raw_head);
                *component =
                    ((*component + gravity * dt * head) * damping).clamp(-maximum, maximum);
                let (from, to) = if *component >= 0.0 { (i, j) } else { (j, i) };
                let mut top = from;
                while top + plane < fill.len() && !solid[top + plane] && fill[top + plane] > 0.0 {
                    top += plane;
                }
                let positive = *component >= 0.0;
                let mut entry = to;
                let receiver = loop {
                    let mut receiver = entry;
                    while receiver + plane < fill.len()
                        && !solid[receiver + plane]
                        && fill[receiver] + self.occupied[receiver] >= 0.999
                    {
                        receiver += plane;
                    }
                    if fill[receiver] + self.occupied[receiver] < 0.999 {
                        break receiver;
                    }
                    // A saturated conduit can deliver to the next free
                    // surface along this direction, without compressing water.
                    let x = entry % w;
                    let y = (entry / w) % h;
                    let ahead = match (axis, positive) {
                        (0, true) if x + 1 < w => Some(entry + 1),
                        (0, false) if x > 0 => Some(entry - 1),
                        (1, true) if y + 1 < h => Some(entry + w),
                        (1, false) if y > 0 => Some(entry - w),
                        _ => None,
                    };
                    let Some(ahead) = ahead.filter(|&j| !solid[j]) else {
                        break receiver;
                    };
                    entry = ahead;
                };
                let room = det::max(1.0 - fill[receiver] - self.occupied[receiver], 0.0);
                let stock = det::min(det::max(fill[top] - film, 0.0), fill[from]);
                let transferred = det::min(room, stock * (*component).abs() * dt / edge);
                fill[top] -= transferred;
                fill[receiver] += transferred;
            }
        }
    }

    pub(super) fn save(&self, writer: &mut Writer<'_>) {
        writer.put_slice(&self.velocity);
        writer.put_slice(&self.occupied);
    }

    pub(super) fn read(&mut self, reader: &mut Reader<'_>) -> Result<(), SnapshotError> {
        let error = SnapshotError::Invalid("knorke.physics.liquid: invalid momentum state");
        if reader.get_len()? != self.velocity.len() {
            return Err(error);
        }
        for value in &mut self.velocity_scratch {
            *value = reader.get()?;
            if ![value.x, value.y, value.z]
                .into_iter()
                .all(super::super::bounded)
            {
                return Err(error);
            }
        }
        if reader.get_len()? != self.occupied.len() {
            return Err(error);
        }
        for value in &mut self.next_occupied {
            *value = reader.get()?;
            if !(0.0..=1.0).contains(value) {
                return Err(error);
            }
        }
        if reader.remaining() != 0 {
            return Err(error);
        }
        core::mem::swap(&mut self.velocity, &mut self.velocity_scratch);
        core::mem::swap(&mut self.occupied, &mut self.next_occupied);
        self.prepared = false;
        Ok(())
    }

    /// Index of the first face velocity or occupancy out of range, for the invariants.
    pub(super) fn first_invalid(&self) -> Option<usize> {
        self.velocity.iter().zip(&self.occupied).position(|(v, o)| {
            ![v.x, v.y, v.z].into_iter().all(super::super::bounded) || !(0.0..=1.0).contains(o)
        })
    }
}

impl Liquid {
    pub(in crate::liquid) fn displace_body(&mut self, body: &crate::Body<crate::D3>, dt: f32) {
        use crate::ShapeOps;
        let bounds = body.shape().bounds(body.position(), body.rotation());
        let edge = self.cell_edge();
        let plane = self.frame.plane();
        let origin_z = self.frame.origin.z;
        let [width, height, depth] = self.size;
        let xy_start = plane
            .cell_of(At::new(Vec2::new(bounds.min.x, bounds.min.y)))
            .value;
        let xy_end = plane
            .cell_of(At::new(Vec2::new(bounds.max.x, bounds.max.y)))
            .value;
        let start = [
            xy_start.x.clamp(0, width as i32),
            xy_start.y.clamp(0, height as i32),
            (((bounds.min.z - origin_z) / edge) as i32).clamp(0, depth as i32),
        ];
        let end = [
            xy_end.x.saturating_add(1).clamp(0, width as i32),
            xy_end.y.saturating_add(1).clamp(0, height as i32),
            ((((bounds.max.z - origin_z) / edge) as i32).saturating_add(1)).clamp(0, depth as i32),
        ];
        let mut impact = None;
        let mut strongest = 0.0;
        for z in start[2]..end[2] {
            for y in start[1]..end[1] {
                for x in start[0]..end[0] {
                    let cell = [x as usize, y as usize, z as usize];
                    let index = self.index(cell).unwrap();
                    if self.solid[index] {
                        continue;
                    }
                    let origin = self.corner(cell);
                    let mut hits = 0;
                    for a in [0.25, 0.75] {
                        for b in [0.25, 0.75] {
                            for c in [0.25, 0.75] {
                                let sample = origin + Vec3::new(a, b, c) * edge;
                                hits += u8::from(
                                    (body.closest_point(sample) - sample).length_squared()
                                        <= edge * edge * 1e-8,
                                );
                            }
                        }
                    }
                    let mut occupied = f32::from(hits) * 0.125;
                    if hits == 0 {
                        // Keep thin vessel walls and sub-voxel bodies from
                        // disappearing between the regular occupancy probes.
                        let end = origin + Vec3::splat(edge);
                        let sample = origin + Vec3::splat(edge * 0.5);
                        for k in 0..body.shape().piece_count() {
                            let (piece, offset) = body.shape().piece(k);
                            let centre = body.position() + body.rotation().rotate(offset);
                            let nearest = piece.closest_point(centre, body.rotation(), sample);
                            if nearest.min(origin) != origin || nearest.max(end) != end {
                                continue;
                            }
                            let bounds = piece.bounds(centre, body.rotation());
                            let span = bounds.max - bounds.min;
                            let bounds_volume = span.x * span.y * span.z;
                            let intersect =
                                (bounds.max.min(end) - bounds.min.max(origin)).max(Vec3::ZERO);
                            let occupied_box =
                                (intersect.x / edge) * (intersect.y / edge) * (intersect.z / edge);
                            if bounds_volume > 0.0 {
                                occupied += occupied_box
                                    * (piece.mass(1.0).0 / bounds_volume).clamp(0.0, 1.0);
                            }
                        }
                    }
                    let momentum = self.momentum.as_mut().unwrap();
                    momentum.next_occupied[index] =
                        (momentum.next_occupied[index] + occupied).clamp(0.0, 0.98);
                    let entering = (occupied - momentum.occupied[index]) * self.fill[index];
                    if entering > strongest {
                        strongest = entering;
                        impact = Some(origin + Vec3::new(0.5, 0.5, self.fill[index] + 0.03) * edge);
                    }
                }
            }
        }
        let speed = body.linear_velocity();
        if let Some(position) = impact
            && speed.z < -0.75
        {
            self.impact(
                position,
                speed,
                strongest * (self.cell_volume() as f32) * dt * 3.0,
            );
        }
    }
}
