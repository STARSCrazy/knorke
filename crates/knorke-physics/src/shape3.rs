//! 3D shapes and their contacts: spheres, capsules and boxes. Box–box uses the separating
//! axis test over 15 axes with face clipping (Gregorius, "The Separating Axis Test",
//! GDC 2013); capsule–box samples the segment (ends and deepest point).

use crate::dim::{Bounds, D3};
use crate::shape::{Manifold, ShapeOps};
use knorke_math::{Quat, Vec3};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// A body axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis3 {
    /// Local x.
    X,
    /// Local y.
    Y,
    /// Local z.
    Z,
}

impl Axis3 {
    fn index(self) -> usize {
        match self {
            Axis3::X => 0,
            Axis3::Y => 1,
            Axis3::Z => 2,
        }
    }
    fn unit(self) -> Vec3 {
        let mut v = [0.0; 3];
        v[self.index()] = 1.0;
        Vec3::from(v)
    }
}

/// A 3D shape. The body origin is its centre of mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape3 {
    /// A sphere around the origin.
    Sphere {
        /// Radius (> 0).
        radius: f32,
    },
    /// The segment `±half_height` along a body axis, rounded by `radius`.
    Capsule {
        /// Axis of the segment.
        axis: Axis3,
        /// Half the segment length (≥ 0).
        half_height: f32,
        /// Radius (> 0).
        radius: f32,
    },
    /// A box.
    Cuboid {
        /// Half extents (> 0).
        half: Vec3,
    },
    /// A rigid open cup with five convex wall and floor pieces.
    Cup(crate::CupShape),
}

impl Shape3 {
    /// Sphere of `radius`.
    pub fn sphere(radius: f32) -> Self {
        Shape3::Sphere { radius }
    }
    /// Box with half extents `half`.
    pub fn cuboid(half: Vec3) -> Self {
        Shape3::Cuboid { half }
    }
    /// Capsule along `axis`.
    pub fn capsule(axis: Axis3, half_height: f32, radius: f32) -> Self {
        Shape3::Capsule {
            axis,
            half_height,
            radius,
        }
    }

    fn kind(&self) -> u8 {
        match self {
            Shape3::Sphere { .. } => 0,
            Shape3::Capsule { .. } => 1,
            Shape3::Cuboid { .. } => 2,
            Shape3::Cup(_) => 3,
        }
    }
}

#[inline]
fn comp(v: Vec3, i: usize) -> f32 {
    match i {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

#[inline]
fn sign(x: f32) -> f32 {
    if x >= 0.0 { 1.0 } else { -1.0 }
}

#[inline]
fn axes(q: Quat) -> [Vec3; 3] {
    q.to_mat3().cols
}

fn segment(axis: Axis3, half_height: f32, p: Vec3, q: Quat) -> (Vec3, Vec3) {
    let d = q.rotate(axis.unit()) * half_height;
    (p - d, p + d)
}

#[inline]
fn closest_on_segment(a: Vec3, b: Vec3, x: Vec3) -> Vec3 {
    let e = b - a;
    let ll = e.dot(e);
    if ll <= 0.0 {
        return a;
    }
    a + e * ((x - a).dot(e) / ll).clamp(0.0, 1.0)
}

/// Closest points of segments `p1–q1` and `p2–q2` (Ericson 5.1.9): (point 1, point 2).
fn segment_closest(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    let eps = 1e-12;
    let (s, t);
    if a <= eps && e <= eps {
        return (p1, p2);
    }
    if a <= eps {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= eps {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut ss = if denom != 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut tt = (b * ss + f) / e;
            if tt < 0.0 {
                tt = 0.0;
                ss = (-c / a).clamp(0.0, 1.0);
            } else if tt > 1.0 {
                tt = 1.0;
                ss = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = ss;
            t = tt;
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

impl ShapeOps<D3> for Shape3 {
    fn piece_count(&self) -> usize {
        if matches!(self, Self::Cup(_)) { 5 } else { 1 }
    }

    fn piece(&self, index: usize) -> (Self, Vec3) {
        if let Self::Cup(cup) = *self {
            let (offset, half) = cup.parts()[index];
            (Self::cuboid(half), offset)
        } else {
            (*self, Vec3::ZERO)
        }
    }

    fn mass(&self, density: f32) -> (f32, Vec3) {
        use core::f32::consts::PI;
        match *self {
            Shape3::Cup(cup) => {
                let mut mass = 0.0;
                let mut inertia = Vec3::ZERO;
                for (offset, half) in cup.parts() {
                    let (m, i) = Self::cuboid(half).mass(density);
                    mass += m;
                    inertia += i
                        + (Vec3::splat(offset.dot(offset))
                            - Vec3::new(
                                offset.x * offset.x,
                                offset.y * offset.y,
                                offset.z * offset.z,
                            ))
                            * m;
                }
                (mass, inertia)
            }
            Shape3::Sphere { radius } => {
                let m = density * 4.0 / 3.0 * PI * radius * radius * radius;
                (m, Vec3::splat(0.4 * m * radius * radius))
            }
            Shape3::Cuboid { half } => {
                let m = density * 8.0 * half.x * half.y * half.z;
                let (xx, yy, zz) = (half.x * half.x, half.y * half.y, half.z * half.z);
                (m, Vec3::new(yy + zz, xx + zz, xx + yy) * (m / 3.0))
            }
            Shape3::Capsule {
                axis,
                half_height,
                radius,
            } => {
                let r = radius;
                let h = 2.0 * half_height;
                let m_cyl = density * PI * r * r * h;
                let m_sph = density * 4.0 / 3.0 * PI * r * r * r;
                let along = m_cyl * r * r * 0.5 + m_sph * 0.4 * r * r;
                let across = m_cyl * (h * h / 12.0 + r * r / 4.0)
                    + m_sph * (0.4 * r * r + h * h / 4.0 + 3.0 * h * r / 8.0);
                let mut i = [across; 3];
                i[axis.index()] = along;
                (m_cyl + m_sph, Vec3::from(i))
            }
        }
    }

    fn bounds(&self, p: Vec3, q: Quat) -> Bounds<Vec3> {
        match *self {
            Shape3::Cup(cup) => {
                let mut bounds = Bounds {
                    min: Vec3::splat(f32::INFINITY),
                    max: Vec3::splat(f32::NEG_INFINITY),
                };
                for (offset, half) in cup.parts() {
                    let part = Self::cuboid(half).bounds(p + q.rotate(offset), q);
                    bounds.min = bounds.min.min(part.min);
                    bounds.max = bounds.max.max(part.max);
                }
                bounds
            }
            Shape3::Sphere { radius } => Bounds {
                min: p - Vec3::splat(radius),
                max: p + Vec3::splat(radius),
            },
            Shape3::Capsule {
                axis,
                half_height,
                radius,
            } => {
                let (a, b) = segment(axis, half_height, p, q);
                Bounds {
                    min: a.min(b) - Vec3::splat(radius),
                    max: a.max(b) + Vec3::splat(radius),
                }
            }
            Shape3::Cuboid { half } => {
                let [ax, ay, az] = axes(q);
                let e = Vec3::new(
                    ax.x.abs() * half.x + ay.x.abs() * half.y + az.x.abs() * half.z,
                    ax.y.abs() * half.x + ay.y.abs() * half.y + az.y.abs() * half.z,
                    ax.z.abs() * half.x + ay.z.abs() * half.y + az.z.abs() * half.z,
                );
                Bounds {
                    min: p - e,
                    max: p + e,
                }
            }
        }
    }

    fn extent(&self) -> f32 {
        match *self {
            Shape3::Cup(cup) => cup
                .parts()
                .into_iter()
                .map(|(offset, half)| {
                    (Vec3::new(offset.x.abs(), offset.y.abs(), offset.z.abs()) + half).length()
                })
                .fold(0.0, knorke_math::det::max),
            Shape3::Sphere { radius } => radius,
            Shape3::Capsule {
                half_height,
                radius,
                ..
            } => half_height + radius,
            Shape3::Cuboid { half } => half.length(),
        }
    }

    fn closest_point(&self, p: Vec3, q: Quat, x: Vec3) -> Vec3 {
        let (core, radius) = match *self {
            Shape3::Cup(cup) => {
                return cup
                    .parts()
                    .into_iter()
                    .map(|(offset, half)| {
                        Self::cuboid(half).closest_point(p + q.rotate(offset), q, x)
                    })
                    .min_by(|a, b| {
                        (*a - x)
                            .length_squared()
                            .total_cmp(&(*b - x).length_squared())
                    })
                    .unwrap();
            }
            Shape3::Sphere { radius } => (p, radius),
            Shape3::Capsule {
                axis,
                half_height,
                radius,
            } => {
                let (a, b) = segment(axis, half_height, p, q);
                (closest_on_segment(a, b, x), radius)
            }
            Shape3::Cuboid { half } => {
                let l = q.inv_rotate(x - p);
                let c = l.max(-half).min(half);
                return p + q.rotate(c);
            }
        };
        let d = x - core;
        let len = d.length();
        if len <= radius {
            x
        } else {
            core + d * (radius / len)
        }
    }

    fn collide(
        a: &Self,
        pa: Vec3,
        qa: Quat,
        b: &Self,
        pb: Vec3,
        qb: Quat,
        margin: f32,
        out: &mut Manifold<D3>,
    ) {
        out.clear();
        if a.piece_count() > 1 || b.piece_count() > 1 {
            collide_pieces(a, pa, qa, b, pb, qb, margin, out);
            return;
        }
        if a.kind() > b.kind() {
            collide_ordered(b, pb, qb, a, pa, qa, margin, out);
            out.flip();
        } else {
            collide_ordered(a, pa, qa, b, pb, qb, margin, out);
        }
    }

    fn core_support(&self, p: Vec3, q: Quat, dir: Vec3) -> Vec3 {
        match *self {
            Shape3::Cup(cup) => cup
                .parts()
                .into_iter()
                .map(|(offset, half)| Self::cuboid(half).core_support(p + q.rotate(offset), q, dir))
                .max_by(|a, b| a.dot(dir).total_cmp(&b.dot(dir)))
                .unwrap(),
            Shape3::Sphere { .. } => p,
            Shape3::Capsule {
                axis, half_height, ..
            } => {
                let a = q.rotate(axis.unit());
                if a.dot(dir) >= 0.0 {
                    p + a * half_height
                } else {
                    p - a * half_height
                }
            }
            Shape3::Cuboid { half } => {
                let ax = axes(q);
                let mut s = p;
                for (k, a) in ax.iter().enumerate() {
                    s += *a * (comp(half, k) * sign(a.dot(dir)));
                }
                s
            }
        }
    }

    fn core_radius(&self) -> f32 {
        match *self {
            Shape3::Sphere { radius } | Shape3::Capsule { radius, .. } => radius,
            Shape3::Cuboid { .. } | Shape3::Cup(_) => 0.0,
        }
    }

    fn inner_extent(&self) -> f32 {
        match *self {
            Shape3::Cup(cup) => cup
                .parts()
                .into_iter()
                .map(|(_, half)| Self::cuboid(half).inner_extent())
                .fold(f32::INFINITY, knorke_math::det::min),
            Shape3::Sphere { radius } | Shape3::Capsule { radius, .. } => radius,
            Shape3::Cuboid { half } => {
                let m = if half.y < half.x { half.y } else { half.x };
                if half.z < m { half.z } else { m }
            }
        }
    }

    fn validate(&self) -> Result<(), &'static str> {
        let ok = |v: f32| v.is_finite() && v > 0.0;
        match *self {
            Shape3::Cup(_) => Ok(()),
            Shape3::Sphere { radius } if ok(radius) => Ok(()),
            Shape3::Capsule {
                half_height,
                radius,
                ..
            } if ok(radius) && half_height.is_finite() && half_height >= 0.0 => Ok(()),
            Shape3::Cuboid { half } if ok(half.x) && ok(half.y) && ok(half.z) => Ok(()),
            _ => Err("knorke.physics: shape size must be finite and > 0"),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collide_pieces(
    a: &Shape3,
    pa: Vec3,
    qa: Quat,
    b: &Shape3,
    pb: Vec3,
    qb: Quat,
    margin: f32,
    out: &mut Manifold<D3>,
) {
    let mut candidates = [Manifold::default(); 25];
    let mut deepest = f32::MAX;
    for i in 0..a.piece_count() {
        let (part_a, offset_a) = a.piece(i);
        for j in 0..b.piece_count() {
            let (part_b, offset_b) = b.piece(j);
            let child = i * 5 + j;
            let candidate = &mut candidates[child];
            Shape3::collide(
                &part_a,
                pa + qa.rotate(offset_a),
                qa,
                &part_b,
                pb + qb.rotate(offset_b),
                qb,
                margin,
                candidate,
            );
            for point in &mut candidate.points[..candidate.count] {
                point.id = point.id.rotate_left(5) ^ child as u32;
            }
            if candidate.min_separation() < deepest {
                deepest = candidate.min_separation();
                *out = *candidate;
            }
        }
    }
    if out.count == 0 {
        return;
    }
    let points = || {
        candidates
            .iter()
            .filter(|m| m.normal.dot(out.normal) > 0.98)
            .flat_map(Manifold::points)
            .filter(|p| p.separation <= deepest + margin * 0.5)
    };
    // Keep an evenly spaced support footprint across the four rim pieces.
    let normal = out.normal;
    let mut combined: Manifold<D3> = Manifold {
        normal,
        ..Manifold::default()
    };
    for _ in 0..crate::MAX_POINTS {
        let mut best = None;
        let mut score = -f32::INFINITY;
        for point in points() {
            let distance = combined
                .points()
                .iter()
                .map(|p| (p.point - point.point).length_squared())
                .fold(f32::INFINITY, knorke_math::det::min);
            if distance <= 1e-10 {
                continue;
            }
            let priority = if combined.count == 0 {
                -point.separation
            } else {
                distance
            };
            if priority > score {
                score = priority;
                best = Some(point);
            }
        }
        let Some(p) = best else { break };
        combined.push(p.point, p.separation, p.id);
    }
    *out = combined;
}

/// `a.kind() <= b.kind()`.
#[allow(clippy::too_many_arguments)]
fn collide_ordered(
    a: &Shape3,
    pa: Vec3,
    qa: Quat,
    b: &Shape3,
    pb: Vec3,
    qb: Quat,
    margin: f32,
    out: &mut Manifold<D3>,
) {
    match (*a, *b) {
        (Shape3::Sphere { radius: ra }, Shape3::Sphere { radius: rb }) => {
            spheres(pa, ra, pb, rb, margin, 0, out)
        }
        (
            Shape3::Sphere { radius: ra },
            Shape3::Capsule {
                axis,
                half_height,
                radius,
            },
        ) => {
            let (s0, s1) = segment(axis, half_height, pb, qb);
            let c = closest_on_segment(s0, s1, pa);
            spheres(pa, ra, c, radius, margin, 0, out)
        }
        (Shape3::Sphere { radius }, Shape3::Cuboid { half }) => {
            if let Some((n, point, sep)) = sphere_box(pa, radius, pb, qb, half)
                && sep <= margin
            {
                out.normal = -n;
                out.push(point, sep, 0);
            }
        }
        (
            Shape3::Capsule {
                axis: xa,
                half_height: ha,
                radius: ra,
            },
            Shape3::Capsule {
                axis: xb,
                half_height: hb,
                radius: rb,
            },
        ) => {
            let (a0, a1) = segment(xa, ha, pa, qa);
            let (b0, b1) = segment(xb, hb, pb, qb);
            capsules(a0, a1, ra, b0, b1, rb, margin, out)
        }
        (
            Shape3::Capsule {
                axis,
                half_height,
                radius,
            },
            Shape3::Cuboid { half },
        ) => {
            let (s0, s1) = segment(axis, half_height, pa, qa);
            capsule_box(s0, s1, radius, pb, qb, half, margin, out);
        }
        (Shape3::Cuboid { half: ha }, Shape3::Cuboid { half: hb }) => {
            boxes(ha, pa, qa, hb, pb, qb, margin, out)
        }
        _ => unreachable!("collide_ordered: kinds out of order"),
    }
}

fn spheres(pa: Vec3, ra: f32, pb: Vec3, rb: f32, margin: f32, id: u32, out: &mut Manifold<D3>) {
    let d = pb - pa;
    let dist = d.length();
    let sep = dist - ra - rb;
    if sep > margin {
        return;
    }
    let n = if dist > f32::EPSILON {
        d * (1.0 / dist)
    } else {
        Vec3::new(0.0, 0.0, 1.0)
    };
    out.normal = n;
    out.push(((pa + n * ra) + (pb - n * rb)) * 0.5, sep, id);
}

/// Sphere at `c` against a box: (unit normal from the box to the sphere, midpoint between
/// the surfaces, separation).
fn sphere_box(c: Vec3, r: f32, pb: Vec3, qb: Quat, half: Vec3) -> Option<(Vec3, Vec3, f32)> {
    let l = qb.inv_rotate(c - pb);
    let q = l.max(-half).min(half);
    let d = l - q;
    let dist = d.length();
    let (n, surface, sep) = if dist > 1e-7 {
        let n = d * (1.0 / dist);
        (n, q, dist - r)
    } else {
        // Centre inside: leave through the nearest face.
        let mut k = 0;
        let mut depth = f32::MAX;
        for i in 0..3 {
            let di = comp(half, i) - comp(l, i).abs();
            if di < depth {
                depth = di;
                k = i;
            }
        }
        let mut nv = [0.0; 3];
        nv[k] = sign(comp(l, k));
        let n = Vec3::from(nv);
        (n, l + n * depth, -depth - r)
    };
    let sphere_surface = l - n * r;
    let mid = (surface + sphere_surface) * 0.5;
    Some((qb.rotate(n), pb + qb.rotate(mid), sep))
}

/// Signed distance of local point `l` to a box of half extents `half`.
fn box_distance(l: Vec3, half: Vec3) -> f32 {
    let q = l.max(-half).min(half);
    let d = l - q;
    let len = d.length();
    if len > 0.0 {
        return len;
    }
    let mut depth = f32::MAX;
    for i in 0..3 {
        let di = comp(half, i) - comp(l, i).abs();
        if di < depth {
            depth = di;
        }
    }
    -depth
}

#[allow(clippy::too_many_arguments)]
fn capsules(
    a0: Vec3,
    a1: Vec3,
    ra: f32,
    b0: Vec3,
    b1: Vec3,
    rb: f32,
    margin: f32,
    out: &mut Manifold<D3>,
) {
    let (c1, c2) = segment_closest(a0, a1, b0, b1);
    let d = c2 - c1;
    let dist = d.length();
    if dist - ra - rb > margin {
        return;
    }
    let da = a1 - a0;
    let db = b1 - b0;
    let n = if dist > 1e-6 {
        d * (1.0 / dist)
    } else {
        // Axes cross: any direction perpendicular to both (or to A).
        let c = da.cross(db);
        let c = if c.length_squared() > 1e-12 {
            c
        } else {
            <D3 as crate::Dim>::tangents(da.normalize_or_zero())[0]
        };
        c.normalize_or_zero()
    };
    out.normal = n;
    // Within ~6° two capsules lie along each other: two points keep them from pivoting.
    let parallel =
        da.cross(db).length_squared() <= 0.01 * da.length_squared() * db.length_squared();
    let ll = da.length_squared();
    if parallel && ll > 1e-12 {
        let s0 = ((b0 - a0).dot(da) / ll).clamp(0.0, 1.0);
        let s1 = ((b1 - a0).dot(da) / ll).clamp(0.0, 1.0);
        if (s1 - s0).abs() > 0.01 {
            for (id, s) in [(1u32, s0), (2, s1)] {
                let pa_ = a0 + da * s;
                let pb_ = closest_on_segment(b0, b1, pa_);
                let sep = (pb_ - pa_).dot(n) - ra - rb;
                if sep <= margin {
                    out.push(((pa_ + n * ra) + (pb_ - n * rb)) * 0.5, sep, id);
                }
            }
            if out.count > 0 {
                return;
            }
        }
    }
    out.push(((c1 + n * ra) + (c2 - n * rb)) * 0.5, dist - ra - rb, 0);
}

#[allow(clippy::too_many_arguments)]
fn capsule_box(
    s0: Vec3,
    s1: Vec3,
    r: f32,
    pb: Vec3,
    qb: Quat,
    half: Vec3,
    margin: f32,
    out: &mut Manifold<D3>,
) {
    // The deepest point of the segment: golden-section search on the (convex) signed
    // distance, a fixed number of steps for determinism.
    let l0 = qb.inv_rotate(s0 - pb);
    let l1 = qb.inv_rotate(s1 - pb);
    let f = |t: f32| box_distance(l0 + (l1 - l0) * t, half);
    const G: f32 = 0.618_034;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    let mut x1 = hi - G * (hi - lo);
    let mut x2 = lo + G * (hi - lo);
    let (mut f1, mut f2) = (f(x1), f(x2));
    for _ in 0..24 {
        if f1 <= f2 {
            hi = x2;
            x2 = x1;
            f2 = f1;
            x1 = hi - G * (hi - lo);
            f1 = f(x1);
        } else {
            lo = x1;
            x1 = x2;
            f1 = f2;
            x2 = lo + G * (hi - lo);
            f2 = f(x2);
        }
    }
    let t_deep = (lo + hi) * 0.5;
    let mut samples = [(0u32, 0.0f32), (1, 1.0), (2, t_deep)];
    let mut n_samples = 3;
    if t_deep < 0.02 || t_deep > 0.98 {
        n_samples = 2;
    }
    let mut found: [Option<(Vec3, Vec3, f32)>; 3] = [None; 3];
    let mut deepest = None;
    let mut best = f32::MAX;
    for (k, &(_, t)) in samples.iter().enumerate().take(n_samples) {
        let c = s0 + (s1 - s0) * t;
        found[k] = sphere_box(c, r, pb, qb, half);
        if let Some((_, _, sep)) = found[k]
            && sep < best
        {
            best = sep;
            deepest = Some(k);
        }
    }
    let Some(dk) = deepest else { return };
    if best > margin {
        return;
    }
    let n = found[dk].map_or(Vec3::ZERO, |f| f.0);
    // Normal from the capsule (A) to the box (B).
    out.normal = -n;
    samples[dk].0 |= 0x10;
    for k in 0..n_samples {
        if let Some((nk, p, sep)) = found[k]
            && sep <= margin
            && nk.dot(n) > 0.9
        {
            out.push(p, sep, samples[k].0 & 0xF);
        }
    }
}

#[derive(Clone, Copy)]
enum Axis {
    FaceA(usize),
    FaceB(usize),
    Edge(usize, usize),
}

#[allow(clippy::too_many_arguments)]
fn boxes(
    ha: Vec3,
    pa: Vec3,
    qa: Quat,
    hb: Vec3,
    pb: Vec3,
    qb: Quat,
    margin: f32,
    out: &mut Manifold<D3>,
) {
    let a = axes(qa);
    let b = axes(qb);
    let t = pb - pa;
    let proj = |ax: &[Vec3; 3], h: Vec3, l: Vec3| {
        ax[0].dot(l).abs() * h.x + ax[1].dot(l).abs() * h.y + ax[2].dot(l).abs() * h.z
    };

    let mut face_a = (-f32::MAX, 0);
    for (i, ai) in a.iter().enumerate() {
        let s = t.dot(*ai).abs() - comp(ha, i) - proj(&b, hb, *ai);
        if s > margin {
            return;
        }
        if s > face_a.0 {
            face_a = (s, i);
        }
    }
    let mut face_b = (-f32::MAX, 0);
    for (i, bi) in b.iter().enumerate() {
        let s = t.dot(*bi).abs() - proj(&a, ha, *bi) - comp(hb, i);
        if s > margin {
            return;
        }
        if s > face_b.0 {
            face_b = (s, i);
        }
    }
    let mut edge = (-f32::MAX, 0, 0, Vec3::ZERO);
    for i in 0..3 {
        for j in 0..3 {
            let l = a[i].cross(b[j]);
            let len2 = l.length_squared();
            if len2 < 1e-6 {
                continue;
            }
            let l = l * (1.0 / len2.sqrt());
            let s = t.dot(l).abs() - proj(&a, ha, l) - proj(&b, hb, l);
            if s > margin {
                return;
            }
            if s > edge.0 {
                edge = (s, i, j, l);
            }
        }
    }

    // Prefer faces (stable manifolds), A over B.
    const FACE_TOL: f32 = 0.001;
    const EDGE_TOL: f32 = 0.002;
    let (face_sep, face) = if face_b.0 > face_a.0 + FACE_TOL {
        (face_b.0, Axis::FaceB(face_b.1))
    } else {
        (face_a.0, Axis::FaceA(face_a.1))
    };
    let axis = if edge.0 > face_sep + EDGE_TOL {
        Axis::Edge(edge.1, edge.2)
    } else {
        face
    };

    match axis {
        Axis::Edge(i, j) => {
            let mut l = edge.3;
            if t.dot(l) < 0.0 {
                l = -l;
            }
            let mut ca = pa;
            for (k, ak) in a.iter().enumerate() {
                if k != i {
                    ca += *ak * (comp(ha, k) * sign(ak.dot(l)));
                }
            }
            let mut cb = pb;
            for (k, bk) in b.iter().enumerate() {
                if k != j {
                    cb -= *bk * (comp(hb, k) * sign(bk.dot(l)));
                }
            }
            let ea = a[i] * comp(ha, i);
            let eb = b[j] * comp(hb, j);
            let (c1, c2) = segment_closest(ca - ea, ca + ea, cb - eb, cb + eb);
            let sep = (c2 - c1).dot(l);
            if sep <= margin {
                out.normal = l;
                out.push(
                    (c1 + c2) * 0.5,
                    sep,
                    0x0200_0000 | ((i as u32) << 4) | j as u32,
                );
            }
        }
        Axis::FaceA(k) => face_contact((&a, ha, pa), (&b, hb, pb), k, false, margin, out),
        Axis::FaceB(k) => face_contact((&b, hb, pb), (&a, ha, pa), k, true, margin, out),
    }
}

/// Reference face `k` of box `r` against the most anti-parallel face of box `i`; the
/// incident face is clipped to the reference face's side planes.
fn face_contact(
    (ra, rh, rp): (&[Vec3; 3], Vec3, Vec3),
    (ia, ih, ip): (&[Vec3; 3], Vec3, Vec3),
    k: usize,
    ref_is_b: bool,
    margin: f32,
    out: &mut Manifold<D3>,
) {
    let n = ra[k] * sign((ip - rp).dot(ra[k]));
    let fc = rp + n * comp(rh, k);
    let (u, v) = (ra[(k + 1) % 3], ra[(k + 2) % 3]);
    let (hu, hv) = (comp(rh, (k + 1) % 3), comp(rh, (k + 2) % 3));

    let mut j = 0;
    let mut best = -1.0;
    for (m, am) in ia.iter().enumerate() {
        let d = am.dot(n).abs();
        if d > best {
            best = d;
            j = m;
        }
    }
    let ni = ia[j] * -sign(ia[j].dot(n));
    let ic = ip + ni * comp(ih, j);
    let (iu, iv) = (
        ia[(j + 1) % 3] * comp(ih, (j + 1) % 3),
        ia[(j + 2) % 3] * comp(ih, (j + 2) % 3),
    );

    let mut poly = [(Vec3::ZERO, 0u32); 8];
    let mut tmp = [(Vec3::ZERO, 0u32); 8];
    poly[0] = (ic + iu + iv, 0);
    poly[1] = (ic - iu + iv, 1);
    poly[2] = (ic - iu - iv, 2);
    poly[3] = (ic + iu - iv, 3);
    let mut len = 4;
    let planes = [(u, hu), (-u, hu), (v, hv), (-v, hv)];
    for (pi, &(pn, off)) in planes.iter().enumerate() {
        len = clip(&poly[..len], pn, pn.dot(fc) + off, pi as u32, &mut tmp);
        poly[..len].copy_from_slice(&tmp[..len]);
        if len == 0 {
            return;
        }
    }

    // Candidates below the margin, as (midpoint, separation, id).
    let mut cand = [(Vec3::ZERO, 0.0f32, 0u32); 8];
    let mut nc = 0;
    for &(p, id) in &poly[..len] {
        let s = (p - fc).dot(n);
        if s <= margin {
            cand[nc] = (p - n * (s * 0.5), s, id);
            nc += 1;
        }
    }
    if nc == 0 {
        return;
    }
    let tag = ((k as u32) << 16) | ((j as u32) << 20) | if ref_is_b { 1 << 24 } else { 0 };
    out.normal = if ref_is_b { -n } else { n };
    if nc <= 4 {
        for &(p, s, id) in &cand[..nc] {
            out.push(p, s, id | tag);
        }
        return;
    }
    // Reduce to four: deepest, farthest from it, then the largest triangle on either side.
    let mut i0 = 0;
    for i in 1..nc {
        if cand[i].1 < cand[i0].1 {
            i0 = i;
        }
    }
    let p0 = cand[i0].0;
    let mut i1 = i0;
    let mut far = -1.0;
    for (i, c) in cand.iter().enumerate().take(nc) {
        let d = (c.0 - p0).length_squared();
        if d > far {
            far = d;
            i1 = i;
        }
    }
    let p1 = cand[i1].0;
    let (mut i2, mut i3) = (i0, i0);
    let (mut amax, mut amin) = (0.0f32, 0.0f32);
    for (i, c) in cand.iter().enumerate().take(nc) {
        let area = (p1 - p0).cross(c.0 - p0).dot(n);
        if area > amax {
            amax = area;
            i2 = i;
        }
        if area < amin {
            amin = area;
            i3 = i;
        }
    }
    for i in [i0, i1, i2, i3] {
        let already = out.points().iter().any(|p| p.id == cand[i].2 | tag);
        if !already {
            out.push(cand[i].0, cand[i].1, cand[i].2 | tag);
        }
    }
}

/// Sutherland–Hodgman: keeps the part of `input` with `n·p <= d`. New vertices get ids
/// from the clipping plane and the edge's start vertex.
fn clip(input: &[(Vec3, u32)], n: Vec3, d: f32, plane: u32, out: &mut [(Vec3, u32); 8]) -> usize {
    let mut len = 0;
    let count = input.len();
    for i in 0..count {
        let (a, ida) = input[i];
        let (b, _) = input[(i + 1) % count];
        let da = n.dot(a) - d;
        let db = n.dot(b) - d;
        if da <= 0.0 && len < 8 {
            out[len] = (a, ida);
            len += 1;
        }
        if (da < 0.0) != (db < 0.0) && da != db && len < 8 {
            let t = da / (da - db);
            out[len] = (a + (b - a) * t, 0x100 | (plane << 4) | (ida & 0xF));
            len += 1;
        }
    }
    len
}

impl SnapshotValue for Axis3 {
    const MIN_ENCODED_LEN: usize = 1;
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.index() as u8));
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        match r.get::<u8>()? {
            0 => Ok(Axis3::X),
            1 => Ok(Axis3::Y),
            2 => Ok(Axis3::Z),
            _ => Err(SnapshotError::Invalid("knorke.physics: axis tag")),
        }
    }
}

impl SnapshotValue for Shape3 {
    const MIN_ENCODED_LEN: usize = 5;
    fn put(&self, w: &mut Writer<'_>) {
        match self {
            Shape3::Sphere { radius } => {
                w.put(&0u8);
                w.put(radius);
            }
            Shape3::Capsule {
                axis,
                half_height,
                radius,
            } => {
                w.put(&1u8);
                w.put(axis);
                w.put(half_height);
                w.put(radius);
            }
            Shape3::Cuboid { half } => {
                w.put(&2u8);
                w.put(half);
            }
            Shape3::Cup(cup) => {
                w.put(&3u8);
                w.put(cup);
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let s = match r.get::<u8>()? {
            0 => Shape3::Sphere { radius: r.get()? },
            1 => Shape3::Capsule {
                axis: r.get()?,
                half_height: r.get()?,
                radius: r.get()?,
            },
            2 => Shape3::Cuboid { half: r.get()? },
            3 => Shape3::Cup(r.get()?),
            _ => return Err(SnapshotError::Invalid("knorke.physics: shape tag")),
        };
        s.validate().map_err(SnapshotError::Invalid)?;
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collide(a: &Shape3, pa: Vec3, b: &Shape3, pb: Vec3, qb: Quat) -> Manifold<D3> {
        let mut m = Manifold::default();
        Shape3::collide(a, pa, Quat::IDENTITY, b, pb, qb, 0.02, &mut m);
        m
    }

    const UP: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    #[test]
    fn box_on_box_gives_four_points() {
        let ground = Shape3::cuboid(Vec3::new(5.0, 5.0, 0.5));
        let c = Shape3::cuboid(Vec3::splat(0.5));
        let m = collide(
            &ground,
            Vec3::ZERO,
            &c,
            Vec3::new(0.2, 0.1, 0.99),
            Quat::IDENTITY,
        );
        assert_eq!(m.count, 4, "{m:?}");
        assert!(m.normal.abs_diff_eq(UP, 1e-6));
        for p in m.points() {
            assert!((p.separation + 0.01).abs() < 1e-5, "{p:?}");
        }
        // Same pair the other way round: normal flips.
        let mut m2 = Manifold::default();
        Shape3::collide(
            &c,
            Vec3::new(0.2, 0.1, 0.99),
            Quat::IDENTITY,
            &ground,
            Vec3::ZERO,
            Quat::IDENTITY,
            0.02,
            &mut m2,
        );
        assert_eq!(m2.count, 4);
        assert!(m2.normal.abs_diff_eq(-UP, 1e-6));
    }

    #[test]
    fn rotated_box_on_box_clips_to_eight_and_reduces_to_four() {
        let a = Shape3::cuboid(Vec3::splat(0.5));
        let q = Quat::from_axis_angle(UP, core::f32::consts::FRAC_PI_4);
        let m = collide(&a, Vec3::ZERO, &a, Vec3::new(0.0, 0.0, 0.995), q);
        assert_eq!(m.count, 4, "{m:?}");
        assert!(m.normal.abs_diff_eq(UP, 1e-5));
    }

    #[test]
    fn edge_on_edge() {
        let a = Shape3::cuboid(Vec3::splat(0.5));
        // B rotated 45° about x and y, placed above A's top edge region.
        let q = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), core::f32::consts::FRAC_PI_4);
        let qa = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), core::f32::consts::FRAC_PI_4);
        let mut m = Manifold::default();
        let h = 0.5 * core::f32::consts::SQRT_2;
        Shape3::collide(
            &a,
            Vec3::ZERO,
            qa,
            &a,
            Vec3::new(0.0, 0.0, 2.0 * h - 0.01),
            q,
            0.02,
            &mut m,
        );
        assert_eq!(m.count, 1, "{m:?}");
        assert!(m.normal.abs_diff_eq(UP, 1e-4), "{m:?}");
        assert!((m.points[0].separation + 0.01).abs() < 1e-4);
    }

    #[test]
    fn sphere_and_capsule_on_box() {
        let ground = Shape3::cuboid(Vec3::new(5.0, 5.0, 0.5));
        let s = Shape3::sphere(0.25);
        let m = collide(
            &ground,
            Vec3::ZERO,
            &s,
            Vec3::new(1.0, 1.0, 0.74),
            Quat::IDENTITY,
        );
        assert_eq!(m.count, 1);
        assert!(m.normal.abs_diff_eq(UP, 1e-6));
        let cap = Shape3::capsule(Axis3::X, 0.5, 0.25);
        let m = collide(
            &ground,
            Vec3::ZERO,
            &cap,
            Vec3::new(0.0, 0.0, 0.74),
            Quat::IDENTITY,
        );
        assert_eq!(m.count, 2, "{m:?}");
        assert!(m.normal.abs_diff_eq(UP, 1e-6));
        // Lying capsules side by side: two points.
        let m = collide(
            &cap,
            Vec3::ZERO,
            &cap,
            Vec3::new(0.2, 0.49, 0.0),
            Quat::IDENTITY,
        );
        assert_eq!(m.count, 2, "{m:?}");
    }

    #[test]
    fn masses() {
        let (m, i) = Shape3::cuboid(Vec3::new(1.0, 0.5, 0.25)).mass(1.0);
        assert!((m - 1.0).abs() < 1e-6);
        assert!((i.x - (0.25 + 0.0625) / 3.0).abs() < 1e-6);
        let (m, i) = Shape3::sphere(1.0).mass(1.0);
        assert!((i.x - 0.4 * m).abs() < 1e-5);
        let (_, i) = Shape3::capsule(Axis3::Z, 1.0, 0.5).mass(1.0);
        assert!(i.z < i.x && i.x == i.y);
    }
}
