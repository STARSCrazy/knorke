//! Particles and weather emitters. Particles are camera-facing squares (see `Renderer::draw_particles`).
//! Emitters keep no simulation state: particle i of an emitter is born at i / rate and its position at
//! time t is a pure function of (emitter parameters, seed, i, t), so the same time gives the same picture
//! at any frame rate.

use std::collections::BTreeMap;

use crate::grid::GridMap;
use crate::view::View;
use knorke_math::Srgba8;
use knorke_math::Vec3;

/// Ignores light (sparks, glows).
pub const PARTICLE_EMISSIVE: u32 = 1;
/// Adds its colour to what is behind instead of covering it.
pub const PARTICLE_ADDITIVE: u32 = 2;
/// Particles drawn per frame at most (pr_draw_particles and emitters together); later ones are dropped.
pub const PARTICLE_BUDGET: usize = 4096;
/// Particles one emitter generates per frame at most (before indoor culling and the frame budget).
pub const EMIT_MAX: usize = 1 << 16;

/// Sparks rising from a point.
pub const EMIT_SPARKS: i32 = 0;
/// Smoke rising and spreading.
pub const EMIT_SMOKE: i32 = 1;
/// Rain falling in a box around a centre.
pub const EMIT_RAIN: i32 = 2;
/// Snow falling in a box around a centre.
pub const EMIT_SNOW: i32 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
/// A camera-facing square in the world.
pub struct Particle {
    /// Centre in world space.
    pub position: Vec3,
    /// Edge length in world units.
    pub size: f32,
    /// Tints the texture; alpha is ignored (see `alpha`).
    pub color: Srgba8,
    /// Texture id, -1 = solid square.
    pub texture: i32,
    /// `PARTICLE_*` flags.
    pub flags: u32,
    /// 0..1; below 1 (or with PARTICLE_ADDITIVE) the particle is blended.
    pub alpha: f32,
}

/// Drops thrown up all at once, such as where a foot hits water. Like an emitter it keeps no
/// state: where each drop is follows from the time alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    /// Where they start, on the surface they fall back to.
    pub at: Vec3,
    /// How far around it.
    pub wide: f32,
    /// The speed they have in the mean; `loose` = how much each differs from it, sideways and up.
    pub speed: Vec3,
    /// See `speed`.
    pub loose: f32,
    /// How many.
    pub drops: u32,
    /// Size of a large one.
    pub size: f32,
    /// When, in seconds.
    pub born: f64,
    /// Tells it from the others.
    pub seed: u32,
}

impl Burst {
    /// The drops in the air at `time`: where, how large and how opaque.
    pub fn drops(&self, time: f64) -> impl Iterator<Item = (Vec3, f32, f32)> + '_ {
        const PULL: f32 = 9.81;
        let age = (time - self.born) as f32;
        (0..self.drops).filter_map(move |i| {
            let r = |k| hash01(self.seed, i64::from(i), k);
            let (s, c) = (core::f32::consts::TAU * r(0)).sin_cos();
            let way = Vec3::new(c, 0.0, s);
            // few fly far
            let far = self.loose * r(1) * r(1);
            let speed = self.speed * (0.4 + 0.8 * r(2)) + way * far;
            let up = speed.y + self.loose * 0.8 * r(3) * r(3);
            let long = 2.0 * up / PULL;
            if !(age >= 0.0 && age < long) {
                return None;
            }
            let from = self.at + way * (self.wide * r(4).sqrt());
            let at = from
                + Vec3::new(
                    speed.x * age,
                    up * age - 0.5 * PULL * age * age,
                    speed.z * age,
                );
            // torn apart on its way
            let left = 1.0 - age / long;
            Some((at, self.size * (0.35 + 0.65 * r(5)), 0.35 + 0.55 * left))
        })
    }

    /// The spray between the drops at `time`: where, how wide and how opaque; for a texture of
    /// many fine drops.
    pub fn spray(&self, time: f64) -> impl Iterator<Item = (Vec3, f32, f32)> + '_ {
        const PULL: f32 = 6.0;
        let age = (time - self.born) as f32;
        (0..2 + self.drops / 25).filter_map(move |i| {
            let r = |k: u32| hash01(self.seed, i64::from(i), 20 + k);
            let up = self.speed.y * (0.35 + 0.45 * r(0));
            // fine drops hang in the air longer
            let long = 2.0 * up / PULL + 0.1;
            if !(age >= 0.0 && age < long) {
                return None;
            }
            let (s, c) = (core::f32::consts::TAU * r(1)).sin_cos();
            let way = Vec3::new(c, 0.0, s) * (self.wide + 0.25 * self.loose * r(2) * age);
            let along = Vec3::new(self.speed.x, 0.0, self.speed.z) * (0.5 * age);
            let high = Vec3::new(0.0, up * age - 0.5 * PULL * age * age + 0.02, 0.0);
            let (new, left) = ((age / 0.05).clamp(0.0, 1.0), 1.0 - age / long);
            let wide = self.wide * (1.2 + r(3)) + 0.5 * self.loose * age;
            Some((self.at + way + along + high, wide, 0.55 * new * left))
        })
    }

    /// Whether the last drop has fallen at `time`.
    pub fn over(&self, time: f64) -> bool {
        let up = 1.2 * self.speed.y + 0.8 * self.loose;
        !((time - self.born) as f32 <= 2.0 * up / 9.81 + 0.3)
    }
}

/// Air that rises in water from one place. Like a [`Burst`] it keeps no state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bubbles {
    /// Where it gets into the water.
    pub at: Vec3,
    /// How far around it.
    pub wide: f32,
    /// How many.
    pub count: u32,
    /// Width of a large one.
    pub size: f32,
    /// Seconds from the first to the last.
    pub long: f32,
    /// Height of the surface, where they burst.
    pub to: f32,
    /// When, in seconds.
    pub born: f64,
    /// Tells it from the others.
    pub seed: u32,
}

impl Bubbles {
    /// Units a second: from a millimetre to a centimetre wide all rise about as fast.
    const RISES: f32 = 0.3;

    /// The bubbles in the water at `time`: where, how large and how opaque.
    pub fn rising(&self, time: f64) -> impl Iterator<Item = (Vec3, f32, f32)> + '_ {
        let since = (time - self.born) as f32;
        (0..self.count).filter_map(move |i| {
            let r = |k: u32| hash01(self.seed, i64::from(i), 40 + k);
            let age = since - self.long * r(0);
            // few are large; from a centimetre on they rise with the root of their width (Davies
            // and Taylor 1950)
            let size = self.size * (0.2 + 0.8 * r(1) * r(1));
            let fast = Self::RISES.max(0.707 * (9.81 * size).sqrt()) * (0.85 + 0.3 * r(2));
            let (s, c) = (core::f32::consts::TAU * r(3)).sin_cos();
            let far = self.wide * r(4).sqrt() + 0.05 * age.max(0.0).sqrt() * r(5);
            let from = self.at + Vec3::new(c * far, self.wide * (r(6) - 0.5), s * far);
            let high = from.y + fast * age;
            if !(age >= 0.0 && high < self.to) {
                return None;
            }
            // they wind their way up
            let (s, c) = (core::f32::consts::TAU * (r(7) + age * (3.0 + 2.0 * r(8)))).sin_cos();
            let sways = 0.6 * size;
            let at = Vec3::new(from.x + c * sways, high, from.z + s * sways);
            Some((at, size, 0.85 * (age / 0.1).min(1.0)))
        })
    }

    /// Whether the last one has burst at `time`.
    pub fn over(&self, time: f64) -> bool {
        let way = self.to - self.at.y + self.wide;
        let slowest = 0.85 * Self::RISES;
        !((time - self.born) as f32 <= self.long + way.max(0.0) / slowest)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// A persistent particle source (see `Renderer::create_emitter`).
pub struct Emitter {
    /// `EMIT_*` kind.
    pub kind: i32,
    /// Sparks and smoke: source; rain and snow: centre of the box they fill (usually the camera).
    pub position: Vec3,
    /// Box size; sparks and smoke start anywhere inside it.
    pub box_size: Vec3,
    /// Particles born per second.
    pub rate: f32,
    /// Rise or fall speed in world units per second; <= 0 = default of the kind.
    pub speed: f32,
    /// Particle size in world units; <= 0 = default of the kind.
    pub size: f32,
    /// Particle colour; alpha is ignored.
    pub color: Srgba8,
    /// Texture id, -1 = solid squares.
    pub texture: i32,
    /// Horizontal drift in world units per second.
    pub wind: [f32; 2],
    /// Seed of the particle sequence.
    pub seed: u32,
}

/// A generated particle plus its height factor (rain streaks are taller than wide).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitted {
    /// The particle.
    pub particle: Particle,
    /// Height divided by width.
    pub stretch: f32,
}

/// Number in [0, 1) from (seed, index, channel); integer hash (splitmix64), the same everywhere.
pub fn hash01(seed: u32, i: i64, k: u32) -> f32 {
    let z = ((seed as u64) << 32 ^ (k as u64))
        .wrapping_add((i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    knorke_types::unit_f32(knorke_types::splitmix64(z))
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Default speed, size and lifetime of a kind (lifetime of rain and snow: time to fall through the box).
fn defaults(e: &Emitter) -> Option<(f32, f32, f32)> {
    let or = |v: f32, d: f32| if v > 0.0 { v } else { d };
    let fall = |speed: f32| {
        if e.box_size.y > 0.0 {
            e.box_size.y / speed
        } else {
            2.0
        }
    };
    Some(match e.kind {
        EMIT_SPARKS => (or(e.speed, 1.5), or(e.size, 0.04), 1.0),
        EMIT_SMOKE => (or(e.speed, 0.4), or(e.size, 0.25), 3.0),
        EMIT_RAIN => {
            let s = or(e.speed, 8.0);
            (s, or(e.size, 0.02), fall(s))
        }
        EMIT_SNOW => {
            let s = or(e.speed, 1.0);
            (s, or(e.size, 0.05), fall(s))
        }
        _ => return None,
    })
}

/// Checked parameters of an emitter: (speed, size, lifetime); None if it can emit nothing.
fn params(e: &Emitter) -> Option<(f32, f32, f32)> {
    let (speed, size, life) = defaults(e)?;
    let ok = e.rate.is_finite()
        && e.rate > 0.0
        && speed.is_finite()
        && size.is_finite()
        && life.is_finite()
        && life > 0.0
        && finite(e.position)
        && finite(e.box_size)
        && e.wind[0].is_finite()
        && e.wind[1].is_finite();
    ok.then_some((speed, size, life))
}

/// The living particles of `e` at `time`, oldest first, at most `max` (the newest are dropped).
pub fn emit(e: &Emitter, time: f64, max: usize, out: &mut Vec<Emitted>) {
    let Some((lo, hi)) = emit_range(e, time) else {
        return;
    };
    let mut i = lo;
    while i <= hi && out.len() < max {
        if let Some(p) = emit_one(e, time, i) {
            out.push(p);
        }
        i += 1;
    }
}

/// Where a particle covers the screen: the pixels with centres in `x0..x1` × `y0..y1`
/// (whole numbers, at least one pixel, not clipped to the image), its view depth and the
/// rectangle its texture spans (`left`, `top`, `width`, `height` in pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleRect {
    /// First pixel column.
    pub x0: f32,
    /// One past the last pixel column.
    pub x1: f32,
    /// First pixel row.
    pub y0: f32,
    /// One past the last pixel row.
    pub y1: f32,
    /// View depth of the centre.
    pub z: f32,
    /// Left edge of the texture.
    pub left: f32,
    /// Top edge of the texture.
    pub top: f32,
    /// Texture width.
    pub width: f32,
    /// Texture height.
    pub height: f32,
}

/// The screen rectangle of `p` drawn `stretch` times taller than wide in a `width x height`
/// image; None behind the near plane, off screen or for unusable numbers. The one placement
/// every renderer uses.
pub fn particle_rect(
    view: &View,
    width: usize,
    height: usize,
    p: &Particle,
    stretch: f32,
) -> Option<ParticleRect> {
    let vp = view.to_view(p.position);
    let z = vp.z;
    if z.is_nan()
        || z < view.near
        || p.size.is_nan()
        || p.size <= 0.0
        || p.alpha.is_nan()
        || p.alpha <= 0.0
    {
        return None;
    }
    let hw = p.size * 0.5 * view.focal / z;
    let hh = hw * stretch;
    let sx = view.cx + vp.x * view.focal / z;
    let sy = view.cy - vp.y * view.focal / z;
    if !(hw.is_finite() && hh.is_finite() && sx.is_finite() && sy.is_finite()) {
        return None;
    }
    // pixel centres inside the rectangle; at least one pixel
    let span = |c: f32, h: f32| {
        let (a, b) = ((c - h - 0.5).ceil(), (c + h - 0.5).ceil());
        if b > a {
            (a, b)
        } else {
            ((c - 0.5).round(), (c - 0.5).round() + 1.0)
        }
    };
    let (x0, x1) = span(sx, hw);
    let (y0, y1) = span(sy, hh);
    if x1 <= 0.0 || y1 <= 0.0 || x0 >= width as f32 || y0 >= height as f32 {
        return None;
    }
    Some(ParticleRect {
        x0,
        x1,
        y0,
        y1,
        z,
        left: sx - hw,
        top: sy - hh,
        width: 2.0 * hw,
        height: 2.0 * hh,
    })
}

/// Persistent emitters by id (ids never reused): the particle part of a scene.
#[derive(Clone, Debug, Default)]
pub struct Emitters {
    items: BTreeMap<u32, Emitter>,
    next: u32,
}

impl Emitters {
    /// Creates an emitter; its id (never reused).
    pub fn create(&mut self, e: Emitter) -> u32 {
        let id = self.next;
        self.next = id.wrapping_add(1);
        self.items.insert(id, e);
        id
    }

    /// Replaces an emitter (rate, place, colour, ...) and keeps its id; false for an unknown or
    /// destroyed id.
    pub fn set(&mut self, id: u32, e: Emitter) -> bool {
        match self.items.get_mut(&id) {
            Some(slot) => {
                *slot = e;
                true
            }
            None => false,
        }
    }

    /// Removes an emitter; false for an unknown or destroyed id.
    pub fn destroy(&mut self, id: u32) -> bool {
        self.items.remove(&id).is_some()
    }

    /// Emitter `id`, if it exists.
    pub fn get(&self, id: u32) -> Option<Emitter> {
        self.items.get(&id).copied()
    }

    /// No emitter.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The particles of every emitter at `time`, in id order, oldest first, into `out` (cleared
    /// first): at most [`EMIT_MAX`] living particles per emitter, then with a grid rain and snow
    /// are left out under roofs, below floors and inside solid cells. The one generation every
    /// renderer uses; allocates only while `out` grows.
    pub fn particles(&self, time: f64, grid: Option<&GridMap>, out: &mut Vec<Emitted>) {
        out.clear();
        for e in self.items.values() {
            let Some((lo, hi)) = emit_range(e, time) else {
                continue;
            };
            let weather = e.kind == EMIT_RAIN || e.kind == EMIT_SNOW;
            // generation stops as soon as the cap is full (same result as generating all and
            // dropping the rest)
            let (mut i, mut n) = (lo, 0usize);
            while i <= hi && n < EMIT_MAX {
                if let Some(p) = emit_one(e, time, i) {
                    n += 1;
                    if !(weather && grid.is_some_and(|g| indoors(g, p.particle.position))) {
                        out.push(p);
                    }
                }
                i += 1;
            }
        }
    }
}

/// Indices of the particles of `e` that may be alive at `time` (inclusive), oldest first; None for
/// unusable parameters. Feed them to `emit_one`.
pub fn emit_range(e: &Emitter, time: f64) -> Option<(i64, i64)> {
    let (_, _, life) = params(e)?;
    if !time.is_finite() {
        return None;
    }
    let rate = e.rate as f64;
    let (hi, lo) = (time * rate, (time - life as f64) * rate);
    if hi.abs() > 1e15 || lo.abs() > 1e15 {
        return None;
    }
    Some((lo.floor() as i64 + 1, hi.floor() as i64))
}

/// Particle `i` of `e` (born at i / rate) at `time`; None before its birth, after its lifetime or for
/// unusable parameters.
pub fn emit_one(e: &Emitter, time: f64, i: i64) -> Option<Emitted> {
    let (speed, size, life) = params(e)?;
    let age = time - i as f64 / e.rate as f64;
    if age.is_nan() || age < 0.0 || age >= life as f64 {
        return None;
    }
    let age = age as f32;
    let t = (age / life).min(1.0);
    let h = |k: u32| hash01(e.seed, i, k);
    let bx = Vec3::new(
        e.box_size.x.max(0.0),
        e.box_size.y.max(0.0),
        e.box_size.z.max(0.0),
    );
    let corner = e.position - bx * 0.5;
    let start = corner + Vec3::new(h(0) * bx.x, h(1) * bx.y, h(2) * bx.z);
    let wind = Vec3::new(e.wind[0], 0.0, e.wind[1]) * age;
    let base = Particle {
        position: start,
        size,
        color: e.color,
        texture: e.texture,
        flags: 0,
        alpha: 1.0,
    };
    let (particle, stretch) = match e.kind {
        EMIT_SPARKS => {
            let v = Vec3::new(
                (h(3) - 0.5) * speed * 0.5,
                speed * (0.6 + 0.4 * h(4)),
                (h(5) - 0.5) * speed * 0.5,
            );
            let pos = start + v * age + wind + Vec3::new(0.0, -0.6 * age * age, 0.0);
            (
                Particle {
                    position: pos,
                    flags: PARTICLE_EMISSIVE | PARTICLE_ADDITIVE,
                    alpha: 1.0 - t,
                    ..base
                },
                1.0,
            )
        }
        EMIT_SMOKE => {
            let drift = Vec3::new(
                (h(3) - 0.5) * 0.3,
                speed * (0.8 + 0.4 * h(4)),
                (h(5) - 0.5) * 0.3,
            ) * age;
            (
                Particle {
                    position: start + drift + wind,
                    size: size * (1.0 + 2.0 * t),
                    alpha: 0.6 * (1.0 - t),
                    ..base
                },
                1.0,
            )
        }
        _ => {
            // rain / snow: start at the top of the box and fall; wrap sideways so the box stays filled
            let wrap = |v: f32, lo: f32, len: f32| {
                if len > 0.0 {
                    lo + (v - lo).rem_euclid(len)
                } else {
                    lo
                }
            };
            let sway = if e.kind == EMIT_SNOW {
                0.15 * (age * 1.7 + h(6) * std::f32::consts::TAU).sin()
            } else {
                0.0
            };
            let x = wrap(start.x + wind.x + sway, corner.x, bx.x);
            let z = wrap(start.z + wind.z, corner.z, bx.z);
            let y = corner.y + bx.y - speed * age;
            let rain = e.kind == EMIT_RAIN;
            (
                Particle {
                    position: Vec3::new(x, y, z),
                    alpha: if rain { 0.75 } else { 1.0 },
                    ..base
                },
                if rain { 6.0 } else { 1.0 },
            )
        }
    };
    Some(Emitted { particle, stretch })
}

/// True if a rain or snow particle at `p` is covered in its column: below a textured ceiling or a
/// textured floor of a higher span, or inside the solid (below the lowest floor, between spans, or a
/// column without spans). Above the topmost span it is open air. Outside the map nothing is culled.
pub fn indoors(grid: &GridMap, p: Vec3) -> bool {
    let s = grid.cell_size;
    if s.is_nan() || s <= 0.0 {
        return false;
    }
    let (cx, cz) = ((p.x / s).floor() as i64, (p.z / s).floor() as i64);
    if grid.cell(cx, cz).is_none() {
        return false;
    }
    let mut first = true;
    for sp in grid.spans(cx, cz) {
        let c = grid.cell_at(cx, cz, sp.level).unwrap();
        let (floor, ceil) = sp.heights(p.x / s - cx as f32, p.z / s - cz as f32);
        if c.ceiling_texture >= 0 && p.y < ceil {
            return true; // a roof overhead
        }
        // below this span's floor: the lowest floor, a textured floor, or inside the solid between spans
        if p.y < floor && (first || c.floor_texture >= 0 || !in_open_span(grid, cx, cz, p)) {
            return true;
        }
        first = false;
    }
    first // a column without spans is solid
}

/// p is inside one of the open spans of its column.
fn in_open_span(grid: &GridMap, cx: i64, cz: i64, p: Vec3) -> bool {
    grid.span_containing(cx, cz, p).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sparks() -> Emitter {
        Emitter {
            kind: EMIT_SPARKS,
            position: Vec3::new(0.0, 0.0, 0.0),
            box_size: Vec3::new(0.2, 0.0, 0.2),
            rate: 40.0,
            speed: 0.0,
            size: 0.0,
            color: Srgba8::rgb(0xff, 0xaa, 0x33),
            texture: -1,
            wind: [0.0, 0.0],
            seed: 7,
        }
    }

    #[test]
    fn emit_is_pure() {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        emit(&sparks(), 2.5, 1000, &mut a);
        emit(&sparks(), 2.5, 1000, &mut b);
        assert!(!a.is_empty());
        assert_eq!(a, b);
    }

    #[test]
    fn emit_bad_input_is_empty() {
        let mut v = Vec::new();
        emit(
            &Emitter {
                rate: f32::NAN,
                ..sparks()
            },
            1.0,
            100,
            &mut v,
        );
        emit(
            &Emitter {
                kind: 99,
                ..sparks()
            },
            1.0,
            100,
            &mut v,
        );
        emit(&sparks(), f64::INFINITY, 100, &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn hash_in_range() {
        for i in -50..50 {
            let h = hash01(3, i * 1_000_003, 2);
            assert!((0.0..1.0).contains(&h));
        }
    }

    #[test]
    fn bubbles_rise_to_the_surface_and_burst_there() {
        let b = Bubbles {
            at: Vec3::new(1.0, -2.0, 3.0),
            wide: 0.1,
            count: 40,
            size: 0.03,
            long: 0.5,
            to: 0.0,
            born: 7.0,
            seed: 3,
        };
        let mean = |time: f64| {
            let all: Vec<f32> = b.rising(time).map(|(at, ..)| at.y).collect();
            assert!(all.iter().all(|&y| (-2.2..0.0).contains(&y)));
            all.iter().sum::<f32>() / all.len() as f32
        };
        // about a third of a metre a second
        let fast = (mean(9.0) - mean(8.0)) as f64;
        assert!((0.25..0.45).contains(&fast), "{fast}");
        assert_eq!(b.rising(6.9).count(), 0);
        assert!(!b.over(12.0) && b.over(17.0) && b.rising(17.0).count() == 0);
    }

    #[test]
    fn a_burst_goes_up_and_comes_down_where_it_started() {
        let b = Burst {
            at: Vec3::new(1.0, 2.0, 3.0),
            wide: 0.1,
            speed: Vec3::new(0.0, 2.0, 0.0),
            loose: 1.0,
            drops: 40,
            size: 0.02,
            born: 5.0,
            seed: 3,
        };
        let count = |t| b.drops(t).count();
        assert_eq!((count(4.9), count(5.05), count(6.0)), (0, 40, 0));
        assert!(!b.over(5.1) && b.over(6.0));
        assert!((0..60).all(|k| b.drops(5.0 + 0.01 * f64::from(k)).all(|d| d.0.y >= 2.0)));
    }
}
