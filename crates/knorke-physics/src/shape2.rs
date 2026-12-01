//! 2D shapes and their contacts: circles and convex polygons with a rounding radius (a box
//! is a polygon with four vertices, a capsule one with two). The contact routines follow
//! Box2D v3 (Erin Catto, MIT; github.com/erincatto/box2d, `src/manifold.c`), rewritten.

use crate::dim::{Bounds, D2};
use crate::shape::{Manifold, ShapeOps};
use knorke_math::{Rot2, Vec2};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// Most vertices of a [`Polygon`].
pub const MAX_POLYGON_VERTICES: usize = 8;

/// Distance below which two polygon cores count as touching for choosing between a
/// clipped edge contact and a single closest-feature point (Box2D's `0.1 * linearSlop`).
const CORE_TOUCH: f32 = 0.0005;

/// A convex polygon with rounded corners, centred on its centroid. Counter-clockwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Polygon {
    vertices: [Vec2; MAX_POLYGON_VERTICES],
    normals: [Vec2; MAX_POLYGON_VERTICES],
    count: u8,
    radius: f32,
}

impl Polygon {
    /// The vertices of the core (without rounding).
    pub fn vertices(&self) -> &[Vec2] {
        &self.vertices[..usize::from(self.count)]
    }

    /// Outward unit normal of edge `i` (from vertex `i` to `i + 1`).
    pub fn normals(&self) -> &[Vec2] {
        &self.normals[..usize::from(self.count)]
    }

    /// Rounding radius.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    fn n(&self) -> usize {
        usize::from(self.count)
    }

    /// From core vertices as given (no centring); normals computed here.
    fn from_core(points: &[Vec2], radius: f32) -> Result<Self, &'static str> {
        let n = points.len();
        if !(2..=MAX_POLYGON_VERTICES).contains(&n) {
            return Err("knorke.physics: polygon needs 2 to 8 vertices");
        }
        if !radius.is_finite() || radius < 0.0 {
            return Err("knorke.physics: polygon radius must be finite and >= 0");
        }
        let mut p = Polygon {
            vertices: [Vec2::ZERO; MAX_POLYGON_VERTICES],
            normals: [Vec2::ZERO; MAX_POLYGON_VERTICES],
            count: n as u8,
            radius,
        };
        p.vertices[..n].copy_from_slice(points);
        for i in 0..n {
            let v = p.vertices[i];
            if !(v.x.is_finite() && v.y.is_finite()) {
                return Err("knorke.physics: polygon vertex not finite");
            }
            let e = p.vertices[(i + 1) % n] - v;
            let len = e.length();
            if len <= 1e-6 {
                return Err("knorke.physics: polygon edge too short");
            }
            p.normals[i] = Vec2::new(e.y, -e.x) * (1.0 / len);
        }
        if n >= 3 {
            for i in 0..n {
                let e1 = p.vertices[(i + 1) % n] - p.vertices[i];
                let e2 = p.vertices[(i + 2) % n] - p.vertices[(i + 1) % n];
                if e1.perp_dot(e2) <= 0.0 {
                    return Err("knorke.physics: polygon must be convex and counter-clockwise");
                }
            }
        } else if radius <= 0.0 {
            return Err("knorke.physics: a two-vertex polygon (capsule) needs a radius");
        }
        Ok(p)
    }

    /// Area-weighted centroid of the core (the segment midpoint for two vertices).
    fn centroid(points: &[Vec2]) -> Vec2 {
        if points.len() == 2 {
            return (points[0] + points[1]) * 0.5;
        }
        let o = points[0];
        let mut c = Vec2::ZERO;
        let mut area = 0.0;
        for i in 1..points.len() - 1 {
            let e1 = points[i] - o;
            let e2 = points[i + 1] - o;
            let a = 0.5 * e1.perp_dot(e2);
            area += a;
            c += (e1 + e2) * (a / 3.0);
        }
        o + c * (1.0 / area)
    }
}

/// A 2D shape. The body origin is its centre of mass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape2 {
    /// A circle around the origin.
    Circle {
        /// Radius (> 0).
        radius: f32,
    },
    /// A rounded convex polygon.
    Polygon(Polygon),
}

impl Shape2 {
    /// Circle of `radius`.
    pub fn circle(radius: f32) -> Self {
        Shape2::Circle { radius }
    }

    /// Box with half extents `half`.
    pub fn cuboid(half: Vec2) -> Self {
        Self::rounded_cuboid(half, 0.0)
    }

    /// Box with half extents `half` (core) and rounded corners of `radius`.
    pub fn rounded_cuboid(half: Vec2, radius: f32) -> Self {
        let pts = [
            Vec2::new(-half.x, -half.y),
            Vec2::new(half.x, -half.y),
            Vec2::new(half.x, half.y),
            Vec2::new(-half.x, half.y),
        ];
        Shape2::Polygon(Polygon::from_core(&pts, radius).expect("knorke.physics: invalid box"))
    }

    /// Capsule along x: the segment `±half_length` rounded by `radius`.
    pub fn capsule(half_length: f32, radius: f32) -> Self {
        let pts = [Vec2::new(-half_length, 0.0), Vec2::new(half_length, 0.0)];
        Shape2::Polygon(Polygon::from_core(&pts, radius).expect("knorke.physics: invalid capsule"))
    }

    /// Convex polygon from counter-clockwise `points` (2 to 8), rounded by `radius`. The
    /// polygon is moved so its centroid is the body origin; the second value is that shift
    /// (add it to the intended body position to keep the polygon where it was drawn).
    pub fn polygon(points: &[Vec2], radius: f32) -> Result<(Self, Vec2), &'static str> {
        Polygon::from_core(points, radius)?;
        let c = Polygon::centroid(points);
        let mut moved = [Vec2::ZERO; MAX_POLYGON_VERTICES];
        for (m, p) in moved.iter_mut().zip(points) {
            *m = *p - c;
        }
        Ok((
            Shape2::Polygon(Polygon::from_core(&moved[..points.len()], radius)?),
            c,
        ))
    }
}

impl ShapeOps<D2> for Shape2 {
    fn mass(&self, density: f32) -> (f32, f32) {
        match *self {
            Shape2::Circle { radius } => {
                let m = density * core::f32::consts::PI * radius * radius;
                (m, 0.5 * m * radius * radius)
            }
            Shape2::Polygon(ref p) if p.count == 2 => capsule_mass(p, density),
            Shape2::Polygon(ref p) => polygon_mass(p, density),
        }
    }

    fn bounds(&self, p: Vec2, q: Rot2) -> Bounds<Vec2> {
        match *self {
            Shape2::Circle { radius } => Bounds {
                min: p - Vec2::splat(radius),
                max: p + Vec2::splat(radius),
            },
            Shape2::Polygon(ref poly) => {
                let mut lo = p + q.rotate(poly.vertices[0]);
                let mut hi = lo;
                for v in &poly.vertices()[1..] {
                    let w = p + q.rotate(*v);
                    lo = lo.min(w);
                    hi = hi.max(w);
                }
                Bounds {
                    min: lo - Vec2::splat(poly.radius),
                    max: hi + Vec2::splat(poly.radius),
                }
            }
        }
    }

    fn extent(&self) -> f32 {
        match *self {
            Shape2::Circle { radius } => radius,
            Shape2::Polygon(ref p) => {
                let mut m = 0.0f32;
                for v in p.vertices() {
                    let l = v.length();
                    if l > m {
                        m = l;
                    }
                }
                m + p.radius
            }
        }
    }

    fn closest_point(&self, p: Vec2, q: Rot2, x: Vec2) -> Vec2 {
        let (core, radius) = match *self {
            Shape2::Circle { radius } => (p, radius),
            Shape2::Polygon(ref poly) => {
                let l = q.inv_rotate(x - p);
                let inside = (0..poly.n())
                    .all(|i| poly.normals[i].dot(l - poly.vertices[i]) <= 0.0)
                    && poly.n() >= 3;
                if inside {
                    return x;
                }
                let mut best = poly.vertices[0];
                let mut best_d = f32::MAX;
                for i in 0..poly.n() {
                    let c =
                        closest_on_segment(poly.vertices[i], poly.vertices[(i + 1) % poly.n()], l);
                    let d = (l - c).length_squared();
                    if d < best_d {
                        best_d = d;
                        best = c;
                    }
                }
                (p + q.rotate(best), poly.radius)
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
        pa: Vec2,
        qa: Rot2,
        b: &Self,
        pb: Vec2,
        qb: Rot2,
        margin: f32,
        out: &mut Manifold<D2>,
    ) {
        out.clear();
        match (a, b) {
            (Shape2::Circle { radius: ra }, Shape2::Circle { radius: rb }) => {
                circles(pa, *ra, pb, *rb, margin, out)
            }
            (Shape2::Polygon(pa_), Shape2::Circle { radius }) => {
                polygon_circle(pa_, pa, qa, pb, *radius, margin, out)
            }
            (Shape2::Circle { radius }, Shape2::Polygon(pb_)) => {
                polygon_circle(pb_, pb, qb, pa, *radius, margin, out);
                out.flip();
            }
            (Shape2::Polygon(x), Shape2::Polygon(y)) => polygons(x, pa, qa, y, pb, qb, margin, out),
        }
    }

    fn core_support(&self, p: Vec2, q: Rot2, dir: Vec2) -> Vec2 {
        match *self {
            Shape2::Circle { .. } => p,
            Shape2::Polygon(ref poly) => {
                let l = q.inv_rotate(dir);
                let mut best = poly.vertices[0];
                let mut best_d = best.dot(l);
                for v in &poly.vertices()[1..] {
                    let d = v.dot(l);
                    if d > best_d {
                        best_d = d;
                        best = *v;
                    }
                }
                p + q.rotate(best)
            }
        }
    }

    fn core_radius(&self) -> f32 {
        match *self {
            Shape2::Circle { radius } => radius,
            Shape2::Polygon(ref p) => p.radius,
        }
    }

    fn inner_extent(&self) -> f32 {
        match *self {
            Shape2::Circle { radius } => radius,
            Shape2::Polygon(ref p) => {
                let mut m = f32::MAX;
                for (n, v) in p.normals().iter().zip(p.vertices()) {
                    let d = n.dot(*v);
                    if d < m {
                        m = d;
                    }
                }
                let core = if p.n() >= 3 && m > 0.0 { m } else { 0.0 };
                core + p.radius
            }
        }
    }

    fn validate(&self) -> Result<(), &'static str> {
        match *self {
            Shape2::Circle { radius } if radius.is_finite() && radius > 0.0 => Ok(()),
            Shape2::Circle { .. } => Err("knorke.physics: circle radius must be finite and > 0"),
            Shape2::Polygon(ref p) => Polygon::from_core(p.vertices(), p.radius).map(|_| ()),
        }
    }
}

fn capsule_mass(p: &Polygon, density: f32) -> (f32, f32) {
    let r = p.radius;
    let rr = r * r;
    let length = (p.vertices[1] - p.vertices[0]).length();
    let circle_mass = density * core::f32::consts::PI * rr;
    let box_mass = density * 2.0 * r * length;
    let lc = 4.0 * r / (3.0 * core::f32::consts::PI);
    let h = 0.5 * length;
    let circle_inertia = circle_mass * (0.5 * rr + h * h + 2.0 * h * lc);
    let box_inertia = box_mass * (4.0 * rr + length * length) / 12.0;
    (circle_mass + box_mass, circle_inertia + box_inertia)
}

fn polygon_mass(p: &Polygon, density: f32) -> (f32, f32) {
    // Rounded corners: push the vertices out (Box2D's approximation).
    let n = p.n();
    let mut v = [Vec2::ZERO; MAX_POLYGON_VERTICES];
    for (i, vi) in v.iter_mut().enumerate().take(n) {
        if p.radius > 0.0 {
            let n1 = p.normals[(i + n - 1) % n];
            let n2 = p.normals[i];
            let mid = (n1 + n2).normalize_or_zero();
            *vi = p.vertices[i] + mid * (core::f32::consts::SQRT_2 * p.radius);
        } else {
            *vi = p.vertices[i];
        }
    }
    let o = v[0];
    let mut area = 0.0;
    let mut c = Vec2::ZERO;
    let mut inertia = 0.0;
    for i in 1..n - 1 {
        let e1 = v[i] - o;
        let e2 = v[i + 1] - o;
        let d = e1.perp_dot(e2);
        let tri = 0.5 * d;
        area += tri;
        c += (e1 + e2) * (tri / 3.0);
        let intx2 = e1.x * e1.x + e2.x * e1.x + e2.x * e2.x;
        let inty2 = e1.y * e1.y + e2.y * e1.y + e2.y * e2.y;
        inertia += (0.25 / 3.0 * d) * (intx2 + inty2);
    }
    let mass = density * area;
    let c = c * (1.0 / area);
    // About `o`, shifted to the centroid; `o + c` is the origin up to rounding.
    let i_origin = density * inertia;
    (mass, i_origin - mass * c.dot(c) + mass * (o + c).dot(o + c))
}

#[inline]
fn closest_on_segment(a: Vec2, b: Vec2, x: Vec2) -> Vec2 {
    let e = b - a;
    let ll = e.dot(e);
    if ll <= 0.0 {
        return a;
    }
    let t = (x - a).dot(e) / ll;
    a + e * t.clamp(0.0, 1.0)
}

fn circles(pa: Vec2, ra: f32, pb: Vec2, rb: f32, margin: f32, out: &mut Manifold<D2>) {
    let d = pb - pa;
    let dist = d.length();
    let sep = dist - ra - rb;
    if sep > margin {
        return;
    }
    let n = if dist > f32::EPSILON {
        d * (1.0 / dist)
    } else {
        Vec2::X
    };
    let ca = pa + n * ra;
    let cb = pb - n * rb;
    out.normal = n;
    out.push((ca + cb) * 0.5, sep, 0);
}

#[allow(clippy::too_many_arguments)]
fn polygon_circle(
    poly: &Polygon,
    pa: Vec2,
    qa: Rot2,
    pb: Vec2,
    rb: f32,
    margin: f32,
    out: &mut Manifold<D2>,
) {
    let c = qa.inv_rotate(pb - pa);
    let ra = poly.radius;
    let n = poly.n();
    // Face of largest separation.
    let mut face = 0;
    let mut sep = -f32::MAX;
    for i in 0..n {
        let s = poly.normals[i].dot(c - poly.vertices[i]);
        if s > sep {
            sep = s;
            face = i;
        }
    }
    if sep - ra - rb > margin {
        return;
    }
    let v1 = poly.vertices[face];
    let v2 = poly.vertices[(face + 1) % n];
    let u1 = (c - v1).dot(v2 - v1);
    let u2 = (c - v2).dot(v1 - v2);
    let (normal, ca, cb, id) = if u1 < 0.0 && sep > f32::EPSILON {
        let d = c - v1;
        let l = d.length();
        let nrm = d * (1.0 / l);
        (nrm, v1 + nrm * ra, c - nrm * rb, face as u32)
    } else if u2 < 0.0 && sep > f32::EPSILON {
        let d = c - v2;
        let l = d.length();
        let nrm = d * (1.0 / l);
        (nrm, v2 + nrm * ra, c - nrm * rb, ((face + 1) % n) as u32)
    } else {
        let nrm = poly.normals[face];
        (
            nrm,
            c + nrm * (ra - (c - v1).dot(nrm)),
            c - nrm * rb,
            0x100 | face as u32,
        )
    };
    let s = (cb - ca).dot(normal);
    if s > margin {
        return;
    }
    out.normal = qa.rotate(normal);
    out.push(pa + qa.rotate((ca + cb) * 0.5), s, id);
}

/// Largest separation of `b`'s vertices from `a`'s edges: (edge, separation).
fn max_separation(a: &Polygon, b: &Polygon) -> (usize, f32) {
    let mut best = 0;
    let mut best_sep = -f32::MAX;
    for i in 0..a.n() {
        let n = a.normals[i];
        let v = a.vertices[i];
        let mut si = f32::MAX;
        for w in b.vertices() {
            let s = n.dot(*w - v);
            if s < si {
                si = s;
            }
        }
        if si > best_sep {
            best_sep = si;
            best = i;
        }
    }
    (best, best_sep)
}

/// Closest points of segments `p1–q1` and `p2–q2`: (point on 1, point on 2, fraction 1,
/// fraction 2, squared distance). Ericson, *Real-Time Collision Detection*, 5.1.9.
fn segment_distance(p1: Vec2, q1: Vec2, p2: Vec2, q2: Vec2) -> (Vec2, Vec2, f32, f32, f32) {
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let dd1 = d1.dot(d1);
    let dd2 = d2.dot(d2);
    let rd1 = r.dot(d1);
    let rd2 = r.dot(d2);
    let eps = 1e-12;
    let (f1, f2);
    if dd1 < eps || dd2 < eps {
        if dd1 >= eps {
            f2 = 0.0;
            f1 = (-rd1 / dd1).clamp(0.0, 1.0);
        } else if dd2 >= eps {
            f1 = 0.0;
            f2 = (rd2 / dd2).clamp(0.0, 1.0);
        } else {
            f1 = 0.0;
            f2 = 0.0;
        }
    } else {
        let d12 = d1.dot(d2);
        let denom = dd1 * dd2 - d12 * d12;
        let mut a = 0.0;
        if denom != 0.0 {
            a = ((d12 * rd2 - rd1 * dd2) / denom).clamp(0.0, 1.0);
        }
        let mut b = (d12 * a + rd2) / dd2;
        if b < 0.0 {
            b = 0.0;
            a = (-rd1 / dd1).clamp(0.0, 1.0);
        } else if b > 1.0 {
            b = 1.0;
            a = ((d12 - rd1) / dd1).clamp(0.0, 1.0);
        }
        f1 = a;
        f2 = b;
    }
    let c1 = p1 + d1 * f1;
    let c2 = p2 + d2 * f2;
    (c1, c2, f1, f2, (c1 - c2).length_squared())
}

#[allow(clippy::too_many_arguments)]
fn polygons(
    a: &Polygon,
    pa: Vec2,
    qa: Rot2,
    b: &Polygon,
    pb: Vec2,
    qb: Rot2,
    margin: f32,
    out: &mut Manifold<D2>,
) {
    // Work in A's frame.
    let q = qa.inverse() * qb;
    let p = qa.inv_rotate(pb - pa);
    let mut bl = *b;
    for i in 0..b.n() {
        bl.vertices[i] = p + q.rotate(b.vertices[i]);
        bl.normals[i] = q.rotate(b.normals[i]);
    }
    let radius = a.radius + b.radius;
    let (edge_a, sep_a) = max_separation(a, &bl);
    if sep_a - radius > margin {
        return;
    }
    let (edge_b, sep_b) = max_separation(&bl, a);
    if sep_b - radius > margin {
        return;
    }
    let flip = sep_b > CORE_TOUCH + sep_a;
    let (p1, p2, e1, sep) = if flip {
        (&bl, a, edge_b, sep_b)
    } else {
        (a, &bl, edge_a, sep_a)
    };
    let (r1, r2) = (p1.radius, p2.radius);
    let i11 = e1;
    let i12 = (e1 + 1) % p1.n();
    // Incident edge: most anti-parallel normal on the other polygon.
    let nref = p1.normals[i11];
    let mut i21 = 0;
    let mut min_dot = f32::MAX;
    for (j, nj) in p2.normals().iter().enumerate() {
        let d = nref.dot(*nj);
        if d < min_dot {
            min_dot = d;
            i21 = j;
        }
    }
    let i22 = (i21 + 1) % p2.n();
    let (v11, v12, v21, v22) = (
        p1.vertices[i11],
        p1.vertices[i12],
        p2.vertices[i21],
        p2.vertices[i22],
    );

    let feature = |x: usize, y: usize| -> u32 {
        let id = ((x as u32) << 8) | y as u32;
        if flip { id | 0x1_0000 } else { id }
    };

    if sep > CORE_TOUCH {
        // Cores apart: if the closest features are two vertices, one point along their
        // difference; otherwise an edge contact below.
        let (c1, c2, f1, f2, dd) = segment_distance(v11, v12, v21, v22);
        let vertex_pair = match (f1 == 0.0 || f1 == 1.0, f2 == 0.0 || f2 == 1.0) {
            (true, true) => Some((
                if f1 == 0.0 { i11 } else { i12 },
                if f2 == 0.0 { i21 } else { i22 },
            )),
            _ => None,
        };
        if let Some((x, y)) = vertex_pair {
            let dist = dd.sqrt();
            if dist - radius > margin {
                return;
            }
            let n = if dist > f32::EPSILON {
                (c2 - c1) * (1.0 / dist)
            } else {
                nref
            };
            let ca = c1 + n * r1;
            let cb = c2 - n * r2;
            let mut nn = n;
            if flip {
                nn = -nn;
            }
            out.normal = qa.rotate(nn);
            out.push(
                pa + qa.rotate((ca + cb) * 0.5),
                dist - radius,
                feature(x, y),
            );
            return;
        }
    }

    // Clip the incident edge to the side planes of the reference edge.
    let tangent = (v12 - v11).normalize_or_zero();
    let lower1 = 0.0;
    let upper1 = (v12 - v11).dot(tangent);
    let upper2 = (v21 - v11).dot(tangent);
    let lower2 = (v22 - v11).dot(tangent);
    let span = upper2 - lower2;
    let v_lower = if lower2 < lower1 && span > f32::EPSILON {
        v22.lerp(v21, (lower1 - lower2) / span)
    } else {
        v22
    };
    let v_upper = if upper2 > upper1 && span > f32::EPSILON {
        v22.lerp(v21, (upper1 - lower2) / span)
    } else {
        v21
    };
    let s_lower = (v_lower - v11).dot(nref);
    let s_upper = (v_upper - v11).dot(nref);
    let m_lower = v_lower + nref * (0.5 * (r1 - r2 - s_lower));
    let m_upper = v_upper + nref * (0.5 * (r1 - r2 - s_upper));
    let normal = if flip { -nref } else { nref };
    out.normal = qa.rotate(normal);
    if s_lower - radius <= margin {
        out.push(pa + qa.rotate(m_lower), s_lower - radius, feature(i11, i22));
    }
    if s_upper - radius <= margin {
        out.push(pa + qa.rotate(m_upper), s_upper - radius, feature(i12, i21));
    }
}

impl SnapshotValue for Shape2 {
    const MIN_ENCODED_LEN: usize = 5;
    fn put(&self, w: &mut Writer<'_>) {
        match self {
            Shape2::Circle { radius } => {
                w.put(&0u8);
                w.put(radius);
            }
            Shape2::Polygon(p) => {
                w.put(&1u8);
                w.put(&p.radius);
                w.put(&p.count);
                for v in p.vertices() {
                    w.put(v);
                }
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        match r.get::<u8>()? {
            0 => Ok(Shape2::Circle { radius: r.get()? }),
            1 => {
                let radius: f32 = r.get()?;
                let n = usize::from(r.get::<u8>()?);
                if n > MAX_POLYGON_VERTICES {
                    return Err(SnapshotError::Invalid(
                        "knorke.physics: polygon with more than 8 vertices",
                    ));
                }
                let mut v = [Vec2::ZERO; MAX_POLYGON_VERTICES];
                for x in v.iter_mut().take(n) {
                    *x = r.get()?;
                }
                Polygon::from_core(&v[..n], radius)
                    .map(Shape2::Polygon)
                    .map_err(SnapshotError::Invalid)
            }
            _ => Err(SnapshotError::Invalid("knorke.physics: shape tag")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collide(a: &Shape2, pa: Vec2, b: &Shape2, pb: Vec2, qb: Rot2) -> Manifold<D2> {
        let mut m = Manifold::default();
        Shape2::collide(a, pa, Rot2::IDENTITY, b, pb, qb, 0.02, &mut m);
        m
    }

    #[test]
    fn box_resting_on_box_gives_two_points() {
        let ground = Shape2::cuboid(Vec2::new(5.0, 0.5));
        let crate_ = Shape2::cuboid(Vec2::new(0.5, 0.5));
        let m = collide(
            &ground,
            Vec2::ZERO,
            &crate_,
            Vec2::new(0.3, 0.99),
            Rot2::IDENTITY,
        );
        assert_eq!(m.count, 2);
        assert!(m.normal.abs_diff_eq(Vec2::Y, 1e-6), "{:?}", m.normal);
        for p in m.points() {
            assert!((p.separation + 0.01).abs() < 1e-5, "{p:?}");
        }
    }

    #[test]
    fn far_apart_gives_nothing_and_flip_keeps_normal_from_a_to_b() {
        let c = Shape2::circle(0.5);
        let b = Shape2::cuboid(Vec2::new(0.5, 0.5));
        assert_eq!(
            collide(&c, Vec2::ZERO, &b, Vec2::new(3.0, 0.0), Rot2::IDENTITY).count,
            0
        );
        let m = collide(&c, Vec2::ZERO, &b, Vec2::new(0.99, 0.0), Rot2::IDENTITY);
        assert_eq!(m.count, 1);
        assert!(m.normal.abs_diff_eq(Vec2::X, 1e-6), "{:?}", m.normal);
        assert!((m.points[0].separation + 0.01).abs() < 1e-5);
    }

    #[test]
    fn capsule_on_box_and_rotated_box_corner() {
        let ground = Shape2::cuboid(Vec2::new(5.0, 0.5));
        let cap = Shape2::capsule(0.5, 0.25);
        let m = collide(
            &ground,
            Vec2::ZERO,
            &cap,
            Vec2::new(0.0, 0.74),
            Rot2::IDENTITY,
        );
        assert_eq!(m.count, 2);
        assert!(m.normal.abs_diff_eq(Vec2::Y, 1e-6));
        // A box balanced on its corner: one point.
        let b = Shape2::cuboid(Vec2::new(0.5, 0.5));
        let q = Rot2::from_angle(core::f32::consts::FRAC_PI_4);
        let m = collide(
            &ground,
            Vec2::ZERO,
            &b,
            Vec2::new(0.0, 0.5 + core::f32::consts::FRAC_1_SQRT_2 - 0.005),
            q,
        );
        assert_eq!(m.count, 1, "{m:?}");
    }

    #[test]
    fn masses_match_closed_forms() {
        let (m, i) = Shape2::cuboid(Vec2::new(1.0, 0.5)).mass(2.0);
        assert!((m - 4.0).abs() < 1e-5);
        assert!((i - 4.0 * (4.0 + 1.0) / 12.0).abs() < 1e-4, "{i}");
        let (m, i) = Shape2::circle(1.0).mass(1.0);
        assert!((m - core::f32::consts::PI).abs() < 1e-5);
        assert!((i - 0.5 * m).abs() < 1e-5);
    }

    #[test]
    fn polygon_is_centred() {
        let (s, shift) = Shape2::polygon(
            &[
                Vec2::new(0.0, 0.0),
                Vec2::new(2.0, 0.0),
                Vec2::new(0.0, 2.0),
            ],
            0.0,
        )
        .unwrap();
        assert!(shift.abs_diff_eq(Vec2::new(2.0 / 3.0, 2.0 / 3.0), 1e-6));
        assert!(Shape2::polygon(&[Vec2::ZERO, Vec2::Y, Vec2::X], 0.0).is_err());
        assert!(s.validate().is_ok());
    }
}
