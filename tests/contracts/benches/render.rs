//! Frame timing of the CPU pixel renderer's triangle paths (fill, texture sample, palette lookup).
//! Run: `cargo bench -p knorke-contract-tests --bench render`. Best and mean of 40 frames per scene.

#![allow(clippy::disallowed_methods)] // reads the clock on purpose

use knorke_render::{Camera, GridMap, GridMesh, Mesh, MeshDraw, Renderer, Texture, Vertex};
use std::time::Instant;

/// `n` x `n` quads (two triangles each) covering the view at depth `z`, uv repeating `rep` times.
fn quads(n: usize, z: f32, rep: f32, out: &mut Vec<Vertex>) {
    let (hw, hh) = (2.2 * z.abs() * 0.58, 1.2 * z.abs() * 0.58);
    for j in 0..n {
        for i in 0..n {
            let p = |a: usize, b: usize| {
                let (fx, fy) = (a as f32 / n as f32, b as f32 / n as f32);
                Vertex {
                    x: -hw + 2.0 * hw * fx,
                    y: -hh + 2.0 * hh * fy,
                    z,
                    u: fx * rep,
                    v: fy * rep,
                }
            };
            out.extend([
                p(i, j),
                p(i + 1, j),
                p(i + 1, j + 1),
                p(i, j),
                p(i + 1, j + 1),
                p(i, j + 1),
            ]);
        }
    }
}

/// Best and mean milliseconds of 40 runs of `f` (one warm-up run first).
fn time(mut f: impl FnMut()) -> (f64, f64) {
    f();
    let mut times = Vec::new();
    for _ in 0..40 {
        let start = Instant::now();
        f();
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    let best = times.iter().cloned().fold(f64::INFINITY, f64::min);
    (best, times.iter().sum::<f64>() / times.len() as f64)
}

/// Grid frames: quads built per frame (`draw_grid`) against the per-column cache
/// (`draw_grid_mesh`), still and with one door moving every frame (refresh included).
fn grid(noise: &[u8]) {
    let (w, h) = (320, 180);
    let mut r = Renderer::new(w, h).unwrap();
    let t = r.add_texture(Texture::from_rgba(64, 64, noise).unwrap());
    let mut g = GridMap::with_levels(64, 64, 2, 1.0);
    for (i, c) in g.cells_mut().iter_mut().enumerate() {
        c.floor_texture = t;
        c.ceiling_texture = t;
        c.side_texture = t;
        c.floor_height = (i % 5) as f32 * 0.1;
        if i % 7 == 0 {
            c.walls[i % 4].texture = t;
        }
    }
    g.cell_mut(32, 30).unwrap().walls[0].leaf_texture = t;
    let cam = Camera {
        position: knorke_render::Vec3::new(32.0, 1.0, 40.0),
        ..Camera::default()
    };
    let mut mesh = GridMesh::new();
    mesh.refresh(&mut g);
    for lighting in [false, true] {
        r.options.lighting = lighting;
        r.options.draw_distance = 24.0;
        let frame = |r: &mut Renderer, g: &GridMap, m: Option<&GridMesh>| {
            r.begin(&cam);
            match m {
                Some(m) => r.draw_grid_mesh(g, m),
                None => r.draw_grid(g),
            }
            r.end();
        };
        let label = if lighting { "casters" } else { "plain" };
        let (b, m) = time(|| frame(&mut r, &g, None));
        println!("grid {w}x{h} {label:<7} fresh       best {b:8.3} ms  mean {m:8.3} ms");
        let (b, m) = time(|| frame(&mut r, &g, Some(&mesh)));
        println!("grid {w}x{h} {label:<7} cached      best {b:8.3} ms  mean {m:8.3} ms");
        let mut open = 0.0f32;
        let (b, m) = time(|| {
            open = (open + 0.05) % 1.0;
            g.cell_mut(32, 30).unwrap().walls[0].open = open;
            mesh.refresh(&mut g);
            frame(&mut r, &g, Some(&mesh));
        });
        println!("grid {w}x{h} {label:<7} cached+door best {b:8.3} ms  mean {m:8.3} ms");
    }
}

fn main() {
    let noise: Vec<u8> = (0..64 * 64u32)
        .flat_map(|i| {
            let h = i.wrapping_mul(2_654_435_761) >> 24;
            [h as u8, (h * 3) as u8, (h * 7) as u8, 255]
        })
        .collect();
    let palette: Vec<u8> = (0..16u32)
        .flat_map(|i| [(i * 17) as u8, (i * 13) as u8, (255 - i * 15) as u8])
        .collect();
    grid(&noise);
    let cam = Camera::default();
    for (w, h) in [(160, 100), (640, 360)] {
        // small: one fine mesh (~8 px per triangle at 640x360); large: 6 layered full-view quads, back to front
        let mut small = Vec::new();
        quads(if w == 160 { 40 } else { 120 }, -2.0, 2.0, &mut small);
        let mut large = Vec::new();
        for k in 0..6 {
            quads(1, -3.0 + k as f32 * 0.1, 2.0, &mut large);
        }
        let empty = Vec::new();
        for (scene, verts) in [("empty", &empty), ("small", &small), ("large", &large)] {
            for textured in [true, false] {
                for pal in [false, true] {
                    let mut r = Renderer::new(w, h).unwrap();
                    let t = if textured {
                        r.add_texture(Texture::from_rgba(64, 64, &noise).unwrap())
                    } else {
                        r.add_texture(Texture::from_rgba(1, 1, &[200, 180, 90, 255]).unwrap())
                    };
                    if pal {
                        r.set_palette(&palette);
                        r.options.quantize = true;
                    }
                    // immediate triangles, then the same vertices as a mesh with cached normals
                    let mesh = Mesh::new(verts);
                    for cached in [false, true] {
                        let mut times = Vec::new();
                        for f in 0..41 {
                            let start = Instant::now();
                            r.begin(&cam);
                            if cached {
                                r.draw_mesh(&mesh, &MeshDraw::new(t, 1.0, false));
                            } else {
                                r.draw_triangles(verts, t, 1.0, false);
                            }
                            r.end();
                            if f > 0 {
                                times.push(start.elapsed().as_secs_f64() * 1e3);
                            }
                        }
                        let best = times.iter().cloned().fold(f64::INFINITY, f64::min);
                        let mean = times.iter().sum::<f64>() / times.len() as f64;
                        println!(
                            "{w}x{h} {scene:<5} {:<8} {:<7} {:<5} best {best:8.3} ms  mean {mean:8.3} ms",
                            if textured { "textured" } else { "flat" },
                            if pal { "palette" } else { "rgb" },
                            if cached { "mesh" } else { "tris" }
                        );
                    }
                }
            }
        }
    }
}
