//! Impact emission, wall rebound and airborne parcel integration.

use super::Liquid;
use crate::liquid::{Parcel, amount, bounded};
use knorke_math::{At, Vec3, World3, det};

impl Liquid {
    /// Converts liquid near a surface impact into airborne spray and returns the emitted
    /// volume. Volume is removed only for emitted parcels. Viscosity and capillary head
    /// reduce breakup. Also feeds momentum into the optional flow field.
    pub fn splash(&mut self, surface: At<World3, Vec3>, incoming: Vec3, volume_budget: f32) -> f32 {
        self.impact(surface.value, incoming, volume_budget)
    }

    pub(super) fn impact(&mut self, surface: Vec3, incoming: Vec3, volume_budget: f32) -> f32 {
        let edge = self.cell_edge();
        let below = surface - Vec3::new(0.0, 0.0, edge * 0.08);
        let Some((cell, index)) = [below, surface].into_iter().find_map(|point| {
            let (cell, _) = self.point(point)?;
            let index = self.index(cell)?;
            (!self.solid[index] && self.fill[index] > 0.0).then_some((cell, index))
        }) else {
            return 0.0;
        };
        if !amount(volume_budget)
            || !bounded(incoming.length())
            || incoming.z >= 0.0
            || self.fill[index] <= 0.0
        {
            return 0.0;
        }
        let fall_speed = -incoming.z;
        if let Some(momentum) = &mut self.momentum {
            momentum.kick(index, cell, self.size, incoming, self.fill[index]);
        }
        let count = if self.impact_spray {
            self.free_parcel_slots().min(6)
        } else {
            0
        };
        if count == 0 {
            return 0.0;
        }
        let viscosity = if self.options.viscosity {
            1000.0 * self.material.viscosity / self.material.density
        } else {
            0.0
        };
        let capillary = if self.options.capillarity {
            self.material.surface_tension / edge
        } else {
            0.0
        };
        let breakup = (fall_speed / (fall_speed + 0.7 + 4.0 * capillary)) / (1.0 + 2.0 * viscosity);
        let voxel = self.cell_volume() as f32;
        let target = det::min(volume_budget * breakup, self.fill[index] * voxel * 0.24);
        let each = target / 6.0;
        if each <= 1e-8 {
            return 0.0;
        }
        let mut emitted = 0.0;
        for i in 0..count {
            let angle = core::f32::consts::TAU * i as f32 / 6.0;
            let radial = Vec3::new(det::cos(angle), det::sin(angle), 0.0);
            let parcel = Parcel {
                position: surface + radial * (0.12 * edge),
                velocity: incoming * 0.18
                    + (radial * 0.52 + Vec3::new(0.0, 0.0, 0.80)) * (fall_speed * breakup.sqrt()),
                volume: each,
            };
            if self.emit(parcel).is_ok() {
                emitted += each;
            }
        }
        self.fill[index] = det::max(self.fill[index] - emitted / voxel, 0.0);
        emitted
    }

    pub(super) fn step_parcels(&mut self, dt: f32, gravity: f32) {
        let limit = 0.45 * self.cell_edge();
        let volume = self.cell_volume();
        let mut kept = 0;
        let mut splash = None;
        let mut strongest = 0.0;
        for i in 0..self.parcels.len() {
            let mut parcel = self.parcels[i];
            // Clamp displacement so a parcel cannot skip a whole solid voxel.
            let d = parcel.drift(Vec3::new(0.0, 0.0, -gravity), dt);
            let delta = Vec3::new(
                d.x.clamp(-limit, limit),
                d.y.clamp(-limit, limit),
                d.z.clamp(-limit, limit),
            );
            let next = parcel.position + delta;
            let target = self
                .point(next)
                .and_then(|(cell, _)| self.index(cell).map(|i| (cell, i)));
            let cell = target.map(|(_, i)| i).filter(|&i| !self.solid[i]);
            if cell.is_some() && !self.contains_raw(next) {
                parcel.position = next;
            } else {
                let previous = self
                    .point(parcel.position)
                    .and_then(|(cell, _)| self.index(cell))
                    .expect("parcel starts in the liquid domain");
                let index = cell.unwrap_or(previous);
                if self.momentum.is_some()
                    && let Some((coords, j)) = target
                {
                    if cell.is_some() && self.fill[j] > 0.04 && parcel.velocity.z < -2.0 {
                        let strength = parcel.volume * -parcel.velocity.z;
                        if strength > strongest {
                            let (corner, edge) = (self.corner(coords), self.cell_edge());
                            let point =
                                Vec3::new(next.x, next.y, corner.z + (self.fill[j] + 0.03) * edge);
                            strongest = strength;
                            splash = Some((point, parcel.velocity, parcel.volume * 0.5));
                        }
                    } else if self.impact_spray
                        && self.solid[j]
                        && parcel.velocity.length_squared() > 16.0
                    {
                        let (from, _) = self.point(parcel.position).unwrap();
                        // Keep the outside part airborne after a hard strike;
                        // the rest wets the neighbouring voxel.
                        let mut normal = Vec3::ZERO;
                        if from[0] != coords[0] {
                            normal.x = -delta.x.signum();
                        }
                        if from[1] != coords[1] {
                            normal.y = -delta.y.signum();
                        }
                        if from[2] != coords[2] {
                            normal.z = -delta.z.signum();
                        }
                        let normal = normal * (1.0 / normal.length());
                        let viscosity = if self.options.viscosity {
                            1000.0 * self.material.viscosity / self.material.density
                        } else {
                            0.0
                        };
                        let adhesion = self.adhesion_depth() / self.cell_edge();
                        let rebound = parcel.volume * (0.28 / (1.0 + viscosity + 20.0 * adhesion));
                        let deposited = parcel.volume - rebound;
                        parcel.volume = rebound + self.deposit_parcel(previous, deposited, volume);
                        let impact = parcel.velocity.dot(normal);
                        parcel.velocity = (parcel.velocity - normal * (1.25 * impact)) * 0.48;
                        self.parcels[kept] = parcel;
                        kept += 1;
                        continue;
                    }
                }
                parcel.volume = self.deposit_parcel(index, parcel.volume, volume);
                if parcel.volume > 0.0 && previous != index {
                    // A saturated impact cell displaces the remainder into the
                    // free cell the approaching parcel just passed through.
                    parcel.volume = self.deposit_parcel(previous, parcel.volume, volume);
                }
                if parcel.volume == 0.0 {
                    continue;
                }
                parcel.velocity = Vec3::ZERO;
            }
            self.parcels[kept] = parcel;
            kept += 1;
        }
        self.parcels.truncate(kept);
        if let Some((position, velocity, budget)) = splash {
            self.impact(position, velocity, budget);
        }
    }

    fn deposit_parcel(&mut self, index: usize, volume: f32, cell_volume: f64) -> f32 {
        let old = self.fill[index];
        let free = f64::from(1.0 - old) * cell_volume;
        let next = (old + (f64::from(volume) / cell_volume) as f32).clamp(0.0, 1.0);
        self.fill[index] = next;
        if f64::from(volume) <= free {
            0.0
        } else {
            det::max(volume - (f64::from(next - old) * cell_volume) as f32, 0.0)
        }
    }
}
