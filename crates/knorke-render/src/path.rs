//! The light of a scene traced ray by ray (Unreal: Path Tracer): slow, noisy with few samples, but
//! without the shortcuts of a renderer that has to be fast, so it says what a picture should look like.
//!
//! It reads what the renderers read: meshes and grid rooms with their textures and `Surface`s
//! (metallic-roughness as in glTF, GGX), sun, point lights and ambient light, in the renderers' units: a
//! white matte surface that faces a light of strength 1 has the linear colour 1. Shadows are hard,
//! as sun and lamps have no size; everything else that surfaces throw onto each other is there.
//!
//! Left out: sprites, particles, backdrops, stains, hairs, fog, the sea, posed meshes (only the
//! GPU bends those), what [`Finish`](knorke_scene3d::textures::Finish) adds, additive draws, and
//! the shadow-only faces that a grid puts around its rooms.

use knorke_math::{LinearRgba, Srgba8, Vec3, Vec3Ext};
use knorke_scene3d::blend::{BLEND_ADD, BLEND_NONE};
use knorke_scene3d::light::{Sun, color_scaled, frame_color, light_basis};
use knorke_scene3d::{
    Cone, ConeShape, DrawItem, DrawList, MeshDraw, PointLight, Scene3d, Texture, Vertex, View,
};
use knorke_types::{Parallel, Seed, splitmix64, unit_f32};

/// Pixels that are traced as one piece of work.
const CHUNK: usize = 64;
/// Triangles that are cheaper to test than to split.
const LEAF: usize = 4;
const BINS: usize = 16;
/// From this depth on nodes are halved by count, which bounds the depth and so the walk's stack.
const EVEN_FROM: usize = 32;

/// How [`PathTracer::trace`] draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathOptions {
    /// Paths per pixel: four times as many halve the noise.
    pub samples: u32,
    /// How often light may bounce, at most; dim paths end earlier, at no cost to the mean.
    pub bounces: u32,
    /// What lies around the scene and lights it: straight up, level with the eye and below. `None`:
    /// the scene's ambient light from all sides.
    pub around: Option<[LinearRgba; 3]>,
}

impl Default for PathOptions {
    fn default() -> Self {
        Self {
            samples: 64,
            bounces: 16,
            around: None,
        }
    }
}

/// A triangle's look, the same for all of it.
#[derive(Clone, Copy)]
struct Look {
    /// The frame of an animation that shows.
    texture: i32,
    repeat: bool,
    cull: bool,
    cast: bool,
    /// Share of the draw's light.
    light: f32,
    /// Opacity of a transparent draw; `None` = the texture's holes are cut out.
    glass: Option<f32>,
}

struct Triangle {
    corner: Vec3,
    edges: [Vec3; 2],
    face: Vec3,
    /// Per corner.
    normals: [Vec3; 3],
    uv: [[f32; 2]; 3],
    look: Look,
}

impl Triangle {
    fn middle(&self) -> Vec3 {
        self.corner + (self.edges[0] + self.edges[1]) * (1.0 / 3.0)
    }

    /// Where the ray meets it: distance and the shares of the second and third corner.
    fn meet(&self, from: Vec3, along: Vec3) -> Option<(f32, [f32; 2])> {
        let [a, b] = self.edges;
        let p = along.cross(b);
        let det = a.dot(p);
        if det == 0.0 {
            return None;
        }
        let s = from - self.corner;
        let u = s.dot(p) / det;
        let q = s.cross(a);
        let v = along.dot(q) / det;
        // a hair wider, so no ray slips between neighbours
        let inside = u >= -1e-6 && v >= -1e-6 && u + v <= 1.0 + 1e-6;
        inside.then(|| (b.dot(q) / det, [u, v]))
    }
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: Vec3,
    hi: Vec3,
}

impl Bounds {
    const NONE: Self = Self {
        lo: Vec3::splat(f32::INFINITY),
        hi: Vec3::splat(f32::NEG_INFINITY),
    };

    fn with(self, o: Self) -> Self {
        Self {
            lo: self.lo.min(o.lo),
            hi: self.hi.max(o.hi),
        }
    }

    fn of(t: &Triangle) -> Self {
        let [a, b] = t.edges.map(|e| t.corner + e);
        Self {
            lo: t.corner.min(a).min(b),
            hi: t.corner.max(a).max(b),
        }
    }

    /// Half its surface; 0 when it holds nothing.
    fn area(&self) -> f32 {
        let d = self.hi - self.lo;
        if d.x < 0.0 {
            return 0.0;
        }
        d.x * d.y + d.y * d.z + d.z * d.x
    }

    /// Distance at which a ray enters, if it does before `far`.
    fn enter(&self, from: Vec3, by: Vec3, far: f32) -> Option<f32> {
        let (mut near, mut far) = (0.0_f32, far);
        for (lo, hi, o, inv) in [
            (self.lo.x, self.hi.x, from.x, by.x),
            (self.lo.y, self.hi.y, from.y, by.y),
            (self.lo.z, self.hi.z, from.z, by.z),
        ] {
            let (a, b) = ((lo - o) * inv, (hi - o) * inv);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (near <= far).then_some(near)
    }
}

/// A box over triangles (`count` from `first` on) or over the two nodes from `first` on (`count` 0).
struct Node {
    bounds: Bounds,
    first: u32,
    count: u32,
}

struct Lamp {
    light: PointLight,
    cone: Option<ConeShape>,
    color: [f32; 3],
}

struct Hit<'a> {
    distance: f32,
    shares: [f32; 2],
    triangle: &'a Triangle,
}

/// Random numbers of one pixel.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        unit_f32(splitmix64(self.0))
    }
}

fn tint(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x * b.x, a.y * b.y, a.z * b.z)
}

fn rgb(c: LinearRgba) -> Vec3 {
    Vec3::new(c.r, c.g, c.b)
}

fn most(c: Vec3) -> f32 {
    c.x.max(c.y).max(c.z)
}

/// How much of a white surrounding a surface mirrors, `AmbientSpecular` of the GPU renderer's
/// `scene3d_light.hlsli` (Karis 2014). The matte light gets the rest, or grazing views would send
/// on more than comes in.
fn mirrors(f0: Vec3, rough: f32, ndv: f32) -> Vec3 {
    let x = 1.0 - rough;
    let a = (x * x).min((-9.28 * ndv).exp2()) * x + 0.0425 - 0.0275 * rough;
    f0 * (1.04 - 0.572 * rough - 1.04 * a) + Vec3::splat(1.04 * a - 0.04 + 0.022 * rough)
}

fn fresnel(f0: Vec3, cos: f32) -> Vec3 {
    f0 + (Vec3::ONE - f0) * (1.0 - cos.clamp(0.0, 1.0)).powi(5)
}

/// A surface at one place, the normal on the side it is seen from.
struct Skin {
    normal: Vec3,
    matte: Vec3,
    f0: Vec3,
    /// Of the microfacets (roughness squared); `None` = matte alone.
    alpha: Option<f32>,
}

impl Skin {
    /// The light sent on towards `view` of what comes from `to` (units), times pi, and how likely
    /// [`scatter`](Self::scatter) picks `to`.
    fn send(&self, view: Vec3, to: Vec3) -> (Vec3, f32) {
        use std::f32::consts::PI;
        let ndl = self.normal.dot(to);
        if ndl <= 0.0 {
            return (Vec3::ZERO, 0.0);
        }
        let Some(alpha) = self.alpha else {
            return (self.matte, ndl / PI);
        };
        let half = (view + to).normalized();
        let ndv = self.normal.dot(view).max(1e-4);
        let (ndh, vdh) = (self.normal.dot(half).max(0.0), view.dot(half).max(0.0));
        let a2 = alpha * alpha;
        let d = ndh * ndh * (a2 - 1.0) + 1.0;
        let spread = a2 / (d * d);
        // Smith's masking, for the eye alone and for both together
        let mask = |c: f32| (c * c * (1.0 - a2) + a2).sqrt();
        let both = 0.5 / (ndl * mask(ndv) + ndv * mask(ndl));
        let f = fresnel(self.f0, vdh);
        let send = self.matte + f * (spread * both);
        let mirrored = self.mirrored(ndv);
        let seen = spread / PI / (2.0 * (ndv + mask(ndv)));
        (send, mirrored * seen + (1.0 - mirrored) * ndl / PI)
    }

    /// Share of the paths that are mirrored rather than scattered.
    fn mirrored(&self, ndv: f32) -> f32 {
        let f = most(fresnel(self.f0, ndv));
        let rest = most(self.matte) * (1.0 - f);
        (f / (f + rest).max(1e-6)).clamp(0.1, 1.0)
    }

    fn scatter(&self, view: Vec3, dice: &mut Dice) -> Vec3 {
        let (right, up) = light_basis(self.normal);
        let (a, b) = (dice.roll(), dice.roll());
        let (sin, cos) = (std::f32::consts::TAU * b).sin_cos();
        if let Some(alpha) = self.alpha
            && dice.roll() < self.mirrored(self.normal.dot(view).max(1e-4))
        {
            // a facet as the eye sees them (Heitz 2018, "Sampling the GGX Distribution of
            // Visible Normals")
            let local = Vec3::new(view.dot(right), view.dot(up), view.dot(self.normal));
            let v = Vec3::new(alpha * local.x, alpha * local.y, local.z.max(1e-4)).normalized();
            let flat = v.x * v.x + v.y * v.y;
            let t1 = if flat > 0.0 {
                Vec3::new(-v.y, v.x, 0.0) * (1.0 / flat.sqrt())
            } else {
                Vec3::new(1.0, 0.0, 0.0)
            };
            let t2 = v.cross(t1);
            let (x, y) = (a.sqrt() * cos, a.sqrt() * sin);
            let s = 0.5 * (1.0 + v.z);
            let y = (1.0 - s) * (1.0 - x * x).max(0.0).sqrt() + s * y;
            let n = t1 * x + t2 * y + v * (1.0 - x * x - y * y).max(0.0).sqrt();
            let n = Vec3::new(alpha * n.x, alpha * n.y, n.z.max(0.0)).normalized();
            let facet = right * n.x + up * n.y + self.normal * n.z;
            return (facet * (2.0 * view.dot(facet)) - view).normalized();
        }
        let r = a.sqrt();
        (right * (r * cos) + up * (r * sin) + self.normal * (1.0 - a).max(0.0).sqrt()).normalized()
    }
}

/// The triangles of a frame in a tree of boxes, and its lights.
pub struct PathTracer<'s> {
    scene: &'s Scene3d,
    triangles: Vec<Triangle>,
    nodes: Vec<Node>,
    sun: Option<(Sun, Vec3)>,
    lamps: Vec<Lamp>,
}

impl<'s> PathTracer<'s> {
    /// Takes what `list` draws of `scene` at `time` (after [`Scene3d::prepare`]).
    pub fn new(scene: &'s Scene3d, list: &DrawList, time: f64) -> Self {
        let mut triangles = Vec::new();
        for item in list.items() {
            match item {
                DrawItem::Grid(grid) => {
                    if let Some(grid) = scene.grids.get(*grid) {
                        let (w, d) = (grid.map.width, grid.map.depth);
                        let columns = (0..w * d).filter_map(|i| grid.mesh().column(i % w, i / w));
                        for q in columns.flat_map(|(quads, _)| quads) {
                            let q = scene.textures.resolve_quad(q, time);
                            let look = Look {
                                texture: q.texture,
                                repeat: q.wrap,
                                cull: true,
                                cast: true,
                                light: q.light,
                                glass: (q.alpha < 1.0).then_some(q.alpha),
                            };
                            for corners in [[0, 1, 2], [0, 2, 3]] {
                                let at = corners.map(|k| q.corners[k]);
                                let uv = corners.map(|k| q.uv[k]);
                                add(&mut triangles, scene, at, uv, [q.normal; 3], look);
                            }
                        }
                    }
                }
                DrawItem::Mesh(mesh, how) if how.blend != BLEND_ADD => {
                    if let Some(mesh) = scene.meshes.get(*mesh) {
                        let (texture, off) = scene.textures.resolve(how.texture, time);
                        let look = mesh_look(how, texture);
                        let off = off.unwrap_or_default();
                        for (i, t) in mesh.vertices().as_chunks::<3>().0.iter().enumerate() {
                            let smooth =
                                |all: &[Vec3]| std::array::from_fn(|k| all[3 * i + k].normalized());
                            let normals =
                                mesh.vertex_normals().map_or([mesh.normals()[i]; 3], smooth);
                            let at = t.map(|v: Vertex| Vec3::new(v.x, v.y, v.z));
                            let uv = t.map(|v| [v.u + off[0], v.v + off[1]]);
                            add(&mut triangles, scene, at, uv, normals, look);
                        }
                    }
                }
                _ => {}
            }
        }
        let mut nodes = vec![Node {
            bounds: Bounds::NONE,
            first: 0,
            count: 0,
        }];
        split(&mut nodes, 0, &mut triangles, 0, 0);
        let lights = &scene.lights;
        Self {
            scene,
            triangles,
            nodes,
            sun: lights
                .sun
                .filter(|s| s.strength > 0.0)
                .map(|s| (s, s.dir.normalized())),
            lamps: lights
                .iter()
                .filter_map(|(_, light)| {
                    Some(Lamp {
                        light: *light,
                        cone: light.cone.as_ref().map(Cone::shape),
                        color: frame_color(light, time)?,
                    })
                })
                .collect(),
        }
    }

    /// Draws a picture `width` pixels wide into `out`, linear and row by row, seen by `view`. The
    /// same `seed` gives the same bits on any number of threads.
    pub fn trace(
        &self,
        view: &View,
        width: usize,
        options: &PathOptions,
        seed: Seed,
        parallel: &impl Parallel,
        out: &mut [LinearRgba],
    ) {
        let ambient = {
            let [r, g, b] = color_scaled(self.scene.lights.ambient.0, self.scene.lights.ambient.1);
            Vec3::new(r, g, b)
        };
        let around = options.around.map_or([ambient; 3], |a| a.map(rgb));
        parallel.for_each_chunk_mut(out, CHUNK, |c, pixels| {
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let k = c * CHUNK + i;
                let mut dice = Dice(seed.derive(k as u64).0);
                let mut sum = Vec3::ZERO;
                for _ in 0..options.samples {
                    let x = ((k % width) as f32 + dice.roll() - view.cx) / view.focal;
                    let y = (view.cy - (k / width) as f32 - dice.roll()) / view.focal;
                    let along = view.forward + view.right * x + view.up * y;
                    let from = view.eye + along * view.near;
                    sum += self.path(
                        from,
                        along.normalized(),
                        options.bounces,
                        &around,
                        &mut dice,
                    );
                }
                let mean = sum * (1.0 / options.samples.max(1) as f32);
                *pixel = LinearRgba::new(mean.x, mean.y, mean.z, 1.0);
            }
        });
    }

    /// The light that arrives at `from` against the direction `along`.
    fn path(
        &self,
        mut from: Vec3,
        mut along: Vec3,
        bounces: u32,
        around: &[Vec3; 3],
        dice: &mut Dice,
    ) -> Vec3 {
        let (mut light, mut share) = (Vec3::ZERO, Vec3::ONE);
        let mut bounce = 0;
        loop {
            let Some(hit) = self.nearest(from, along) else {
                return light + tint(share, sky(around, along));
            };
            let t = hit.triangle;
            let at = from + along * hit.distance;
            // off the surface by more than rounding moves a point this far out
            let off = 1e-4 * (1.0 + at.x.abs().max(at.y.abs()).max(at.z.abs()));
            let (color, solid) = self.texel(t, hit.shares);
            if solid < 1.0 && dice.roll() >= solid {
                from = at + along * off;
                continue;
            }
            let view = along * -1.0;
            let face = if t.face.dot(view) < 0.0 {
                t.face * -1.0
            } else {
                t.face
            };
            let [u, v] = hit.shares;
            let [a, b, c] = t.normals;
            let normal = (a * (1.0 - u - v) + b * u + c * v).normalized();
            let normal = if t.face.dot(view) < 0.0 {
                normal * -1.0
            } else {
                normal
            };
            let surface = self.scene.textures.surfaces().get(t.look.texture as usize);
            let [_, rougher, metallic] = self.mapped(t, hit.shares);
            let (metal, rough) = match surface.copied().flatten() {
                Some(s) => (
                    s.metallic.clamp(0.0, 1.0) * metallic,
                    Some((s.roughness * rougher).clamp(0.045, 1.0)),
                ),
                None => (0.0, None),
            };
            // between vertices it may point away from the eye
            let normal = if normal.dot(view) > 0.0 { normal } else { face };
            let f0 = Vec3::splat(0.04).lerp(color, metal);
            let kept = rough.map_or(Vec3::ZERO, |r| mirrors(f0, r, normal.dot(view)));
            let skin = Skin {
                normal,
                matte: tint(color * (1.0 - metal), Vec3::ONE - kept),
                f0,
                alpha: rough.map(|r| r * r),
            };
            share *= t.look.light;
            let out = at + face * off;
            light += tint(share, self.direct(&skin, out, face, view));
            light += tint(share, self.glow(t, hit.shares, color));

            if bounce == bounces {
                return light;
            }
            bounce += 1;
            let to = skin.scatter(view, dice);
            let (send, chance) = skin.send(view, to);
            if chance <= 0.0 || face.dot(to) <= 0.0 {
                return light;
            }
            let ndl = skin.normal.dot(to);
            share = tint(share, send) * (ndl / (std::f32::consts::PI * chance));
            // Russian roulette: a dim path ends, the few that go on carry the others' light
            if bounce > 2 {
                let on = most(share).min(1.0);
                if dice.roll() >= on {
                    return light;
                }
                share *= 1.0 / on;
            }
            (from, along) = (out, to);
        }
    }

    /// Light of sun and lamps on `skin` at `at`, sent on towards `view`.
    fn direct(&self, skin: &Skin, at: Vec3, face: Vec3, view: Vec3) -> Vec3 {
        let lit = |to: Vec3, far: f32, color: [f32; 3], shadows: bool| {
            let ndl = skin.normal.dot(to);
            if ndl <= 0.0 || face.dot(to) <= 0.0 {
                return Vec3::ZERO;
            }
            let open = if shadows { self.open(at, to, far) } else { 1.0 };
            let [r, g, b] = color;
            tint(skin.send(view, to).0, Vec3::new(r, g, b)) * (ndl * open)
        };
        let mut light = Vec3::ZERO;
        if let Some((sun, dir)) = &self.sun {
            let color = color_scaled(sun.color, sun.strength);
            light += lit(*dir * -1.0, f32::INFINITY, color, sun.shadows);
        }
        for lamp in &self.lamps {
            let to = lamp.light.pos - at;
            let d = to.length();
            let cone = lamp.cone.map_or(1.0, |c| c.factor(to, d));
            let reach = lamp.light.reach(d) * cone;
            if reach > 0.0 && d > 0.0 {
                let color = lamp.color.map(|c| c * reach);
                light += lit(to * (1.0 / d), d, color, lamp.light.shadows);
            }
        }
        light
    }

    /// The bytes of `texture` where a triangle's own texture is seen.
    fn bytes(&self, t: &Triangle, [u, v]: [f32; 2], texture: i32) -> [u8; 4] {
        let mix = |k: usize| t.uv[0][k] * (1.0 - u - v) + t.uv[1][k] * u + t.uv[2][k] * v;
        let texture = &self.scene.textures.as_slice()[texture as usize];
        let sample = if t.look.repeat {
            Texture::sample
        } else {
            Texture::sample_clamp
        };
        sample(texture, mix(0), mix(1))
    }

    /// What the map of its surface says there ([`Textures::set_surface_map`](knorke_scene3d::Textures::set_surface_map)).
    fn mapped(&self, t: &Triangle, shares: [f32; 2]) -> [f32; 3] {
        let map = self.scene.textures.surface_maps()[t.look.texture as usize];
        map.map_or([1.0; 3], |map| {
            let [r, g, b, _] = self.bytes(t, shares, map);
            [r, g, b].map(|v| f32::from(v) / 255.0)
        })
    }

    /// The light the texel gives off by itself; `color` is its own.
    fn glow(&self, t: &Triangle, shares: [f32; 2], color: Vec3) -> Vec3 {
        let Some(glow) = self.scene.textures.glows()[t.look.texture as usize] else {
            return Vec3::ZERO;
        };
        let of = glow.map.map_or(color, |map| {
            let [r, g, b, a] = self.bytes(t, shares, map);
            rgb(Srgba8 { r, g, b, a }.to_linear())
        });
        of * glow.strength
    }

    /// Linear colour and opacity of a triangle's texel.
    fn texel(&self, t: &Triangle, shares: [f32; 2]) -> (Vec3, f32) {
        let [r, g, b, a] = self.bytes(t, shares, t.look.texture);
        let color = Srgba8 { r, g, b, a }.to_linear();
        let solid = match t.look.glass {
            Some(alpha) => color.a * alpha,
            None => f32::from(a >= 128),
        };
        (rgb(color), solid)
    }

    fn nearest(&self, from: Vec3, along: Vec3) -> Option<Hit<'_>> {
        let mut hit = None;
        self.walk(from, along, f32::INFINITY, |triangle, distance, shares| {
            if triangle.look.cull && triangle.face.dot(along) >= 0.0 {
                return None;
            }
            hit = Some(Hit {
                distance,
                shares,
                triangle,
            });
            Some(distance)
        });
        hit
    }

    /// Share of the light that comes through from a light `far` away in direction `to`.
    fn open(&self, at: Vec3, to: Vec3, far: f32) -> f32 {
        let mut open = 1.0;
        self.walk(at, to, far, |t, _, shares| {
            if t.look.cast {
                open *= 1.0 - self.texel(t, shares).1;
            }
            (open <= 0.0).then_some(0.0)
        });
        open
    }

    /// Shows `visit` the triangles a ray meets before `far` in no order; it may return a nearer `far`.
    fn walk<'a>(
        &'a self,
        from: Vec3,
        along: Vec3,
        mut far: f32,
        mut visit: impl FnMut(&'a Triangle, f32, [f32; 2]) -> Option<f32>,
    ) {
        let by = Vec3::new(1.0 / along.x, 1.0 / along.y, 1.0 / along.z);
        let enter = |i: u32, far| self.nodes[i as usize].bounds.enter(from, by, far);
        // one waits per level of the tree
        let mut waiting = [(0, 0.0); 2 * EVEN_FROM];
        let mut n = usize::from(enter(0, far).is_some());
        while n > 0 {
            n -= 1;
            let (i, near) = waiting[n];
            if near > far {
                continue;
            }
            let node = &self.nodes[i as usize];
            let first = node.first as usize;
            for t in &self.triangles[first..][..node.count as usize] {
                if let Some((distance, shares)) = t.meet(from, along)
                    && distance > 0.0
                    && distance < far
                {
                    far = visit(t, distance, shares).unwrap_or(far);
                }
            }
            if node.count == 0 && !self.triangles.is_empty() {
                let [a, b] = [node.first, node.first + 1].map(|i| (i, enter(i, far)));
                // the nearer one goes last, on top
                let nearer = a.1.unwrap_or(f32::INFINITY) < b.1.unwrap_or(f32::INFINITY);
                for (i, near) in if nearer { [b, a] } else { [a, b] } {
                    if let Some(near) = near {
                        waiting[n] = (i, near);
                        n += 1;
                    }
                }
            }
        }
    }
}

fn mesh_look(how: &MeshDraw, texture: i32) -> Look {
    Look {
        texture,
        repeat: true,
        cull: how.cull,
        cast: how.cast,
        light: how.light,
        glass: (how.blend != BLEND_NONE).then_some(how.alpha),
    }
}

fn add(
    triangles: &mut Vec<Triangle>,
    scene: &Scene3d,
    at: [Vec3; 3],
    uv: [[f32; 2]; 3],
    normals: [Vec3; 3],
    look: Look,
) {
    let edges = [at[1] - at[0], at[2] - at[0]];
    // the front by the order of the corners, as `mesh::face_normal`
    let face = edges[1].cross(edges[0]).normalized();
    if face != Vec3::ZERO && scene.textures.get(look.texture).is_some() {
        triangles.push(Triangle {
            corner: at[0],
            edges,
            face,
            normals,
            uv,
            look,
        });
    }
}

/// Fills node `at` with `own`, the triangles from `first` on, and splits them where the surface area
/// heuristic says that rays then meet the fewest.
fn split(nodes: &mut Vec<Node>, at: usize, own: &mut [Triangle], first: u32, depth: usize) {
    let bounds = own.iter().fold(Bounds::NONE, |b, t| b.with(Bounds::of(t)));
    let whole = Node {
        bounds,
        first,
        count: own.len() as u32,
    };
    if own.len() <= LEAF {
        nodes[at] = whole;
        return;
    }
    let mid = match best_split(own, &bounds) {
        Some(goes_left) if depth < EVEN_FROM => {
            let mut mid = 0;
            for i in 0..own.len() {
                if goes_left(&own[i]) {
                    own.swap(i, mid);
                    mid += 1;
                }
            }
            mid
        }
        _ => own.len() / 2,
    };
    let children = nodes.len();
    for _ in 0..2 {
        nodes.push(Node {
            bounds,
            first: 0,
            count: 0,
        });
    }
    nodes[at] = Node {
        first: children as u32,
        count: 0,
        ..whole
    };
    let (left, right) = own.split_at_mut(mid);
    split(nodes, children, left, first, depth + 1);
    split(nodes, children + 1, right, first + mid as u32, depth + 1);
}

fn axis(v: Vec3, k: usize) -> f32 {
    [v.x, v.y, v.z][k]
}

/// Which triangles go left at the cheapest border between [`BINS`] equal slices of an axis; `None`
/// if none has triangles on both sides.
fn best_split(own: &[Triangle], bounds: &Bounds) -> Option<impl Fn(&Triangle) -> bool + use<>> {
    let mut best = None;
    let mut cheapest = f32::INFINITY;
    for k in 0..3 {
        let lo = axis(bounds.lo, k);
        let scale = BINS as f32 / (axis(bounds.hi, k) - lo);
        if !scale.is_finite() {
            continue;
        }
        let slice =
            move |t: &Triangle| (((axis(t.middle(), k) - lo) * scale) as usize).min(BINS - 1);
        let mut bins = [(Bounds::NONE, 0u32); BINS];
        for t in own {
            let bin = &mut bins[slice(t)];
            *bin = (bin.0.with(Bounds::of(t)), bin.1 + 1);
        }
        let join = |b: &[(Bounds, u32)]| {
            b.iter()
                .fold((Bounds::NONE, 0), |a, b| (a.0.with(b.0), a.1 + b.1))
        };
        for border in 1..BINS {
            let (l, r) = (join(&bins[..border]), join(&bins[border..]));
            let cost = l.0.area() * l.1 as f32 + r.0.area() * r.1 as f32;
            if l.1 > 0 && r.1 > 0 && cost < cheapest {
                cheapest = cost;
                best = Some(move |t: &Triangle| slice(t) < border);
            }
        }
    }
    best
}

/// What lies around, seen along `d`: `EnvAlong` of the GPU renderer's `scene3d_light.hlsli`.
fn sky([zenith, horizon, ground]: &[Vec3; 3], d: Vec3) -> Vec3 {
    if d.y >= 0.0 {
        horizon.lerp(*zenith, d.y.sqrt())
    } else {
        horizon.lerp(*ground, (-8.0 * d.y).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_scene3d::textures::Surface;
    use knorke_scene3d::{Camera, Mesh};
    use knorke_types::Serial;

    const W: usize = 16;

    fn quad(at: Vec3, right: Vec3, up: Vec3) -> Mesh {
        let v = |p: Vec3| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.5,
            v: 0.5,
        };
        let [a, b, c, d] = [at, at + right, at + right + up, at + up].map(v);
        Mesh::new(&[a, d, c, a, c, b])
    }

    /// A wide floor with a box on it, of `shade` and `surface`, seen from above.
    fn scene(shade: u8, surface: Option<Surface>) -> (Scene3d, DrawList) {
        let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
        let white = Texture::from_rgba(1, 1, &[shade, shade, shade, 255]).unwrap();
        let white = scene.textures.add(white);
        scene.textures.set_surface(white, surface);
        let v = Vec3::new;
        for mesh in [
            quad(v(-50., 0., 50.), v(100., 0., 0.), v(0., 0., -100.)),
            quad(v(-1., 0., 0.), v(2., 0., 0.), v(0., 2., 0.)),
            quad(v(1., 0., 0.), v(0., 0., -2.), v(0., 2., 0.)),
            quad(v(-1., 0., -2.), v(0., 0., 2.), v(0., 2., 0.)),
            quad(v(-1., 2., 0.), v(2., 0., 0.), v(0., 0., -2.)),
        ] {
            let mesh = scene.meshes.insert(mesh);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
        }
        (scene, list)
    }

    fn picture((scene, list): &(Scene3d, DrawList), samples: u32) -> Vec<LinearRgba> {
        let camera = Camera {
            position: Vec3::new(0.0, 3.0, 5.0),
            pitch: -0.45,
            ..Camera::default()
        };
        let options = PathOptions {
            samples,
            // the box is open behind: light finds its way out of it
            bounces: 100,
            ..PathOptions::default()
        };
        let mut out = vec![LinearRgba::BLACK; W * W];
        PathTracer::new(scene, list, 0.0).trace(
            &View::new(&camera, W, W, 0.0),
            W,
            &options,
            Seed(7),
            &Serial,
            &mut out,
        );
        out
    }

    #[test]
    fn a_white_scene_in_white_light_cannot_be_seen() {
        let mut matte = scene(255, None);
        matte.0.lights.ambient = (Srgba8::WHITE, 1.0);
        for (i, c) in picture(&matte, 16).iter().enumerate() {
            assert!((c.r - 1.0).abs() < 1e-3 && c.r == c.b, "{i}: {c:?}");
        }
        // what mirrors loses a little: light that facets throw onto each other is not followed
        for (roughness, metallic, least) in [(0.1, 1.0, 0.98), (0.4, 0.0, 0.93), (0.5, 1.0, 0.85)] {
            let mut shiny = scene(
                255,
                Some(Surface {
                    roughness,
                    metallic,
                    ..Surface::default()
                }),
            );
            shiny.0.lights.ambient = (Srgba8::WHITE, 1.0);
            let all = picture(&shiny, 256);
            let mean = all.iter().map(|c| c.r).sum::<f32>() / all.len() as f32;
            assert!(
                (least..1.01).contains(&mean),
                "{roughness} {metallic}: {mean}"
            );
        }
    }

    #[test]
    fn a_matte_floor_under_the_sun_has_its_closed_form() {
        let mut scene = scene(128, None);
        scene.1 = {
            let mut floor = DrawList::new();
            floor.push(scene.1.items()[0]);
            floor
        };
        scene.0.lights.ambient = (Srgba8::WHITE, 0.25);
        scene.0.lights.sun = Some(Sun {
            dir: Vec3::new(0.6, -0.8, 0.0),
            color: Srgba8::WHITE,
            strength: 0.5,
            shadows: true,
            ..Sun::default()
        });
        let base = Srgba8::rgb(128, 128, 128).to_linear().r;
        // the lower half, all floor
        for c in &picture(&scene, 4)[W * W / 2..] {
            let want = base * (0.5 * 0.8 + 0.25);
            assert!((c.r - want).abs() < 1e-5, "{c:?} {want}");
        }
    }

    #[test]
    fn the_tree_finds_what_a_look_at_every_triangle_finds() {
        let (mut scene, mut list) = scene(200, None);
        let mut dice = Dice(3);
        let mut place = |by: f32| Vec3::new(dice.roll() - 0.5, dice.roll() - 0.5, dice.roll()) * by;
        for _ in 0..300 {
            let mesh = scene
                .meshes
                .insert(quad(place(8.0), place(1.0), place(1.0)));
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(0, 1.0, false)));
        }
        let tracer = PathTracer::new(&scene, &list, 0.0);
        let mut met = 0;
        for _ in 0..500 {
            let (from, along) = (place(20.0), place(2.0).normalized());
            let hit = tracer.nearest(from, along).map(|h| h.distance);
            let each = tracer.triangles.iter().filter_map(|t| t.meet(from, along));
            let nearest = each.map(|m| m.0).filter(|&d| d > 0.0).reduce(f32::min);
            assert_eq!(hit, nearest);
            met += usize::from(hit.is_some());
        }
        assert!((50..450).contains(&met), "{met}");
    }
}
