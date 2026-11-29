//! Post-processing steps run at the end of a frame.

use super::*;

impl Renderer {
    pub(super) fn apply_outlines(&mut self) {
        let o = self.options;
        let (w, h) = (self.width, self.height);
        let g = &self.gbuf;
        let edge = &mut self.edge;
        edge.clear();
        edge.resize(w * h, false);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let z = g.depth[i];
                if !z.is_finite() {
                    continue;
                }
                let mut hit = false;
                let mut check = |j: usize, later: bool| {
                    let zq = g.depth[j];
                    // Silhouette: the neighbour is much farther away (or empty) -> this pixel is the rim.
                    if !zq.is_finite() || zq > z * (1.0 + o.outline_depth) {
                        hit = true;
                    } else if later
                        && g.normal[i].dot(g.normal[j]) < o.outline_normal
                        && (zq - z).abs() < z * o.outline_depth
                    {
                        // Crease on one side only, so a crease is one pixel wide.
                        hit = true;
                    }
                };
                if x > 0 {
                    check(i - 1, false);
                }
                if x + 1 < w {
                    check(i + 1, true);
                }
                if y > 0 {
                    check(i - w, false);
                }
                if y + 1 < h {
                    check(i + w, true);
                }
                edge[i] = hit;
            }
        }
        let c = o.outline_color;
        let rgb = [
            ((c >> 16) & 255) as u8,
            ((c >> 8) & 255) as u8,
            (c & 255) as u8,
        ];
        let mix = o.outline_mix.clamp(0.0, 1.0);
        let flat = self.palette.as_ref().map(|p| p.nearest(rgb));
        for (i, e) in edge.iter().enumerate() {
            if !*e {
                continue;
            }
            // Mixed lines depend on the pixel below, so they are looked up per pixel.
            let (rgb, idx) = if mix >= 1.0 {
                (rgb, flat)
            } else {
                let own = &self.rgba[i * 4..i * 4 + 3];
                let m: [u8; 3] = std::array::from_fn(|k| {
                    (own[k] as f32 + (rgb[k] as f32 - own[k] as f32) * mix).round() as u8
                });
                (m, self.palette.as_ref().map(|p| p.nearest(m)))
            };
            let px = match (&self.palette, idx, o.quantize) {
                (Some(p), Some(k), true) => p.colors[k as usize],
                _ => rgb,
            };
            self.rgba[i * 4..i * 4 + 4].copy_from_slice(&[px[0], px[1], px[2], 255]);
            if let Some(k) = idx {
                self.indexed[i] = k;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Camera, Renderer, Texture, Vec3, Vertex};

    /// A red triangle on an empty background; returns the colour of its rim pixels.
    fn rim(mix: f32) -> Vec<[u8; 3]> {
        let mut r = Renderer::new(32, 32).unwrap();
        r.options.outlines = true;
        r.options.background = 0xffffff;
        r.options.outline_color = 0x000000;
        r.options.outline_mix = mix;
        let t = r.add_texture(Texture::from_rgba(1, 1, &[200, 0, 0, 255]).unwrap());
        let cam = Camera {
            position: Vec3::new(0.0, 0.0, 3.0),
            ..Camera::default()
        };
        r.begin(&cam);
        let v = |x, y| Vertex {
            x,
            y,
            z: 0.0,
            u: 0.5,
            v: 0.5,
        };
        r.draw_triangles(&[v(-1.0, -1.0), v(0.0, 1.0), v(1.0, -1.0)], t, 1.0, false);
        r.end();
        let bg = r.options.background;
        let bg = [(bg >> 16) as u8, (bg >> 8) as u8, bg as u8];
        r.rgba()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2]])
            .filter(|p| *p != bg && *p != [200, 0, 0])
            .collect()
    }

    #[test]
    fn mix_one_is_flat_colour_and_below_keeps_the_hue() {
        let flat = rim(1.0);
        assert!(!flat.is_empty());
        let half = rim(0.5);
        assert!(half.iter().all(|p| *p == [100, 0, 0]), "{half:?}");
        assert_eq!(flat.len(), half.len());
    }
}
