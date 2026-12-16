//! Particle emitters and particle drawing.

use super::*;

impl RendererCore {
    /// Draws the emitters at the current time (`set_time`), in id order. With a grid, rain and
    /// snow are left out under roofs, below floors and inside solid cells (`Emitters::particles`).
    pub fn draw_emitters(&mut self, emitters: &Emitters, store: &Textures, grid: Option<&GridMap>) {
        if !self.frame_open || emitters.is_empty() {
            return;
        }
        let mut emitted = std::mem::take(&mut self.emitted);
        emitters.particles(self.time, grid, &mut emitted);
        for p in &emitted {
            // past the budget only counted (Stats::dropped_particles)
            self.draw_particle(store, &p.particle, p.stretch);
        }
        self.emitted = emitted;
    }

    /// Camera-facing squares, depth-tested; blended with alpha < 1 or PARTICLE_ADDITIVE. No shadows;
    /// `pick` sees through them. At most PARTICLE_BUDGET per frame; the rest is dropped in drawing order.
    pub fn draw_particles(&mut self, store: &Textures, list: &[Particle]) {
        if !self.frame_open {
            return;
        }
        for (k, p) in list.iter().enumerate() {
            if self.particle_count >= PARTICLE_BUDGET {
                self.drop_particles(list.len() - k);
                return;
            }
            self.draw_particle(store, p, 1.0);
        }
    }

    /// Counts `n` particles dropped over the budget (Stats::dropped_particles).
    pub(crate) fn drop_particles(&mut self, n: usize) {
        if self.frame_open {
            self.dropped_particles = self
                .dropped_particles
                .saturating_add(n.min(u32::MAX as usize) as u32);
        }
    }

    /// One particle, `stretch` times taller than wide (rain streaks).
    pub(super) fn draw_particle(&mut self, store: &Textures, p: &Particle, stretch: f32) {
        let Some(view) = self.view else { return };
        if self.particle_count >= PARTICLE_BUDGET {
            self.drop_particles(1);
            return;
        }
        self.particle_count += 1;
        let Some(r) = particle_rect(&view, self.width, self.height, p, stretch) else {
            return;
        };
        let (x0, x1, y0, y1, z) = (r.x0, r.x1, r.y0, r.y1, r.z);
        let (w, h) = (self.width as f32, self.height as f32);
        let tex_id = if p.texture >= 0 {
            Some(self.resolve_texture(store, p.texture).0 as usize)
        } else {
            None
        };
        if tex_id.is_some_and(|t| t >= store.len()) {
            return;
        }
        let blend = if p.flags & PARTICLE_ADDITIVE != 0 {
            self.next_blend(BLEND_ADD, p.alpha)
        } else if p.alpha < 1.0 {
            self.next_blend(BLEND_ALPHA, p.alpha)
        } else {
            None
        };
        // pre-lit colour: emissive, or ambient + sun + point lights without shadows, worked out in
        // `end` once the frame's lights are known (`light_particles`); until then the pixels and
        // fragments hold the plain texel and the particle's index as their owner
        let pid = self.particle_lights.len() as u32;
        self.particle_lights.push(ParticleLight {
            pos: p.position,
            color: crate::srgb::lin_of(p.color).map(|v| v / 255.0),
            lit: self.options.lighting && p.flags & PARTICLE_EMISSIVE == 0,
        });
        let tex = tex_id.map(|t| &store.as_slice()[t]);
        let normal = -view.forward;
        let g = &mut self.gbuf;
        let (px0, px1) = (x0.max(0.0) as usize, x1.min(w) as usize);
        let (py0, py1) = (y0.max(0.0) as usize, y1.min(h) as usize);
        for py in py0..py1 {
            for px in px0..px1 {
                let i = py * self.width + px;
                if z >= g.depth[i] {
                    continue;
                }
                let texel = match tex {
                    Some(t) => t.sample_clamp(
                        (px as f32 + 0.5 - r.left) / r.width,
                        (py as f32 + 0.5 - r.top) / r.height,
                    ),
                    None => [255; 4],
                };
                let color = [texel[0], texel[1], texel[2]];
                if let Some(b) = blend {
                    let a = step_alpha(b.alpha * texel[3] as f32 / 255.0);
                    if a > 0.0 {
                        g.frags.push(
                            i,
                            Frag {
                                depth: z,
                                color,
                                mode: b.mode,
                                alpha: a,
                                light: 1.0,
                                normal,
                                order: b.order,
                                prelit: true,
                                owner: pid,
                                next: NO_FRAG,
                            },
                        );
                    }
                    continue;
                }
                if texel[3] < 128 {
                    continue;
                }
                if g.pick && !g.prelit[i] {
                    // first particle over this surface: keep it for picking (the id stays as it is)
                    g.pick_under.insert(i, (g.depth[i], g.normal[i]));
                }
                g.depth[i] = z;
                g.color[i] = color;
                g.light[i] = 1.0;
                g.prelit_any = true;
                g.prelit[i] = true;
                g.owner_any = true;
                g.owner[i] = pid;
                g.normal[i] = normal;
            }
        }
    }
}
