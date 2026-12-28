//! A smooth line through points and what runs along it: pipes, cables, rails, roads.

use core::f32::consts::TAU;

use knorke_math::{Quat, Vec2, Vec3, Vec3Ext};

use crate::mesh::Mesh;
use crate::sprite::Vertex;

/// A place on a [`Curve`] and which way things on it are turned there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Station {
    /// Where.
    pub at: Vec3,
    /// The way the curve runs, a unit vector.
    pub along: Vec3,
    /// Square to it.
    pub up: Vec3,
    /// From the start, along the curve.
    pub far: f32,
}

impl Station {
    /// Seen along the curve, to the right.
    pub fn right(&self) -> Vec3 {
        self.along.cross(self.up)
    }
}

/// A smooth line through its points.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    points: Vec<Vec3>,
    closed: bool,
}

impl Curve {
    /// Through `points`, from the last one back to the first if `closed`. Points on top of their neighbour are left out;
    /// with fewer than two there is no curve.
    pub fn through(points: impl IntoIterator<Item = Vec3>, closed: bool) -> Self {
        let mut points: Vec<Vec3> = points.into_iter().collect();
        points.dedup();
        while closed && points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        let closed = closed && points.len() > 2;
        Self { points, closed }
    }

    /// A cable from `a` to `b` that hangs `sag` below the middle between them.
    pub fn hanging(a: Vec3, b: Vec3, sag: f32) -> Self {
        // a parabola: as long as it sags less than a quarter of its width nobody tells it from a catenary
        let point = |k: u32| {
            let t = k as f32 / 12.0;
            a.lerp(b, t) - Vec3::new(0.0, 4.0 * sag * t * (1.0 - t), 0.0)
        };
        Self::through((0..=12).map(point), false)
    }

    fn spans(&self) -> usize {
        match self.points.len() {
            0 | 1 => 0,
            n => n - usize::from(!self.closed),
        }
    }

    /// Point `k` of the curve, going on straight beyond its ends.
    fn point(&self, k: isize) -> Vec3 {
        let n = self.points.len() as isize;
        let p = |k: isize| self.points[k as usize];
        if self.closed {
            p(k.rem_euclid(n))
        } else if k < 0 {
            p(0) * 2.0 - p(1)
        } else if k >= n {
            p(n - 1) * 2.0 - p(n - 2)
        } else {
            p(k)
        }
    }

    /// Span `k` at `t` (0..1).
    fn at(&self, k: usize, t: f32) -> Vec3 {
        // centripetal Catmull-Rom (Yuksel et al., "Parameterization and Applications of Catmull-Rom Curves", 2011):
        // no loops, however uneven the points lie
        let [a, b, c, d] = [-1, 0, 1, 2].map(|i| self.point(k as isize + i));
        let [ab, bc, cd] = [(a, b), (b, c), (c, d)].map(|(p, q)| p.distance(q).sqrt().max(1e-6));
        let from = ((b - a) * (1.0 / ab) - (c - a) * (1.0 / (ab + bc)) + (c - b) * (1.0 / bc)) * bc;
        let to = ((c - b) * (1.0 / bc) - (d - b) * (1.0 / (bc + cd)) + (d - c) * (1.0 / cd)) * bc;
        let (t2, t3) = (t * t, t * t * t);
        b * (2.0 * t3 - 3.0 * t2 + 1.0)
            + from * (t3 - 2.0 * t2 + t)
            + c * (3.0 * t2 - 2.0 * t3)
            + to * (t3 - t2)
    }

    /// Places on the curve from its start to its end, evenly spaced and at most `step` apart. `upright` keeps them
    /// level sideways, for roads and rails; else they turn no more than the curve does, for pipes and cables, which may
    /// also run straight up.
    pub fn stations(&self, step: f32, upright: bool) -> Vec<Station> {
        const FINE: usize = 32;
        let fine = self.spans() * FINE;
        if fine == 0 || !(step > 0.0) {
            return Vec::new();
        }
        let place = |k: usize| {
            let span = (k / FINE).min(self.spans() - 1);
            self.at(span, (k - span * FINE) as f32 / FINE as f32)
        };
        let mut fars = vec![0.0];
        let mut last = place(0);
        for k in 1..=fine {
            let p = place(k);
            fars.push(fars[k - 1] + p.distance(last));
            last = p;
        }
        let long = fars[fine];
        let count = (long / step).ceil().max(1.0) as usize;
        let world_up = Vec3::new(0.0, 1.0, 0.0);
        let square = |up: Vec3, along: Vec3| (up - along * up.dot(along)).normalized();
        let mut k = 0;
        let mut out: Vec<Station> = Vec::with_capacity(count + 1);
        for i in 0..=count {
            let far = long * i as f32 / count as f32;
            while k + 1 < fine && fars[k + 1] < far {
                k += 1;
            }
            let t = (far - fars[k]) / (fars[k + 1] - fars[k]).max(1e-9);
            let (a, b) = (place(k), place(k + 1));
            // the chords before and after a joint of the fine line mixed, so the way turns smoothly
            let way = |k: usize| {
                let (before, after) = match k {
                    0 if self.closed => (fine - 1, 1),
                    k if k == fine && self.closed => (fine - 1, 1),
                    k => (k.saturating_sub(1), (k + 1).min(fine)),
                };
                (place(after) - place(before)).normalized()
            };
            let along = way(k).lerp(way(k + 1), t).normalized();
            let at = a.lerp(b, t.clamp(0.0, 1.0));
            let up = match out.last() {
                Some(before) if !upright => carried(before, at, along),
                _ => square(world_up, along),
            };
            let steep = up == Vec3::default() || out.is_empty() && along.y.abs() > 0.999;
            let up = if steep {
                let before = out.last().map_or(Vec3::new(0.0, 0.0, -1.0), |s| s.up);
                square(before, along)
            } else {
                up
            };
            out.push(Station { at, along, up, far });
        }
        if self.closed {
            // the ends are one place: what is left between them goes evenly around
            let (first, end) = (out[0], out[count]);
            let twist = first
                .up
                .cross(end.up)
                .dot(end.along)
                .atan2(first.up.dot(end.up));
            for s in out.iter_mut().filter(|_| !upright) {
                s.up = Quat::from_axis_angle(s.along, -twist * s.far / long).rotate(s.up);
            }
            out[count] = Station { far: long, ..first };
        }
        out
    }
}

/// The `up` of `from` moved on to (`at`, `along`) without a turn around the curve (Wang et al., "Computation of Rotation
/// Minimizing Frames", 2008: two reflections).
fn carried(from: &Station, at: Vec3, along: Vec3) -> Vec3 {
    let mirror = |v: Vec3, by: Vec3| v - by * (2.0 * v.dot(by) / by.length_squared().max(1e-20));
    let step = at - from.at;
    let (up, way) = (mirror(from.up, step), mirror(from.along, step));
    mirror(up, along - way)
}

/// What a thing along a curve looks like cut through: x to the right, y up, seen along the curve.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// The outline, clockwise; it closes if the last point is the first.
    pub outline: Vec<Vec2>,
    /// Shaded round over its corners; else each stretch of it is flat.
    pub round: bool,
}

impl Profile {
    /// A pipe with `sides` sides.
    pub fn pipe(radius: f32, sides: u32) -> Self {
        let sides = sides.max(3);
        let point = |k: u32| {
            let (s, c) = (TAU * (k % sides) as f32 / sides as f32).sin_cos();
            Vec2::new(s * radius, c * radius)
        };
        Self {
            outline: (0..=sides).map(point).collect(),
            round: true,
        }
    }

    /// A band `wide` that shows its upper side, such as a road.
    pub fn band(wide: f32) -> Self {
        Self {
            outline: vec![Vec2::new(-0.5 * wide, 0.0), Vec2::new(0.5 * wide, 0.0)],
            round: false,
        }
    }

    /// A box `wide` and `high` over the curve, such as a rail or a wall.
    pub fn beam(wide: f32, high: f32) -> Self {
        let (x, y) = (0.5 * wide, high);
        let corners = [(-x, 0.0), (-x, y), (x, y), (x, 0.0), (-x, 0.0)];
        Self {
            outline: corners.map(|(x, y)| Vec2::new(x, y)).to_vec(),
            round: false,
        }
    }

    /// Per stretch of the outline both ends: point, normal and share of the way around.
    fn stretches(&self) -> Vec<[(Vec2, Vec2, f32); 2]> {
        let o = &self.outline;
        let n = o.len().saturating_sub(1);
        let out = |k: usize| {
            let d = o[k + 1] - o[k];
            Vec2::new(-d.y, d.x).normalize_or_zero()
        };
        let whole: f32 = o.windows(2).map(|p| p[0].distance(p[1])).sum();
        let closed = n > 1 && o[0] == o[n];
        let mut far = 0.0;
        let mut all = Vec::with_capacity(n);
        for k in 0..n {
            let own = out(k);
            let with = |other: Option<usize>| match other.filter(|_| self.round) {
                Some(j) => (own + out(j)).normalize_or_zero(),
                None => own,
            };
            let before = with(k.checked_sub(1).or(closed.then_some(n - 1)));
            let after = with(if k + 1 < n {
                Some(k + 1)
            } else {
                closed.then_some(0)
            });
            let next = far + o[k].distance(o[k + 1]);
            let share = |v: f32| v / whole.max(1e-9);
            all.push([(o[k], before, share(far)), (o[k + 1], after, share(next))]);
            far = next;
        }
        all
    }
}

impl Mesh {
    /// `profile` drawn along `stations`. The texture lies with u around the outline, 0 to 1, and v along the curve, once
    /// in every `per` world units. The ends stay open.
    pub fn along(stations: &[Station], profile: &Profile, per: f32) -> Self {
        let stretches = profile.stretches();
        let corner = |s: &Station, (p, n, u): (Vec2, Vec2, f32)| {
            let world = |v: Vec2| s.right() * v.x + s.up * v.y;
            let at = s.at + world(p);
            let v = Vertex {
                x: at.x,
                y: at.y,
                z: at.z,
                u,
                v: s.far / per,
            };
            (v, world(n))
        };
        let corner = &corner;
        let quads = stations.windows(2).flat_map(|s| {
            let (s, next) = (s[0], s[1]);
            stretches.iter().flat_map(move |&[p, q]| {
                let [a, b] = [p, q].map(|p| corner(&s, p));
                let [c, d] = [p, q].map(|p| corner(&next, p));
                [a, c, d, a, d, b]
            })
        });
        let mut mesh = Self::default();
        mesh.set_round(quads);
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    fn check(stations: &[Station], step: f32) {
        for pair in stations.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            assert!(b.far - a.far <= step * 1.0001);
            assert!(
                (a.at.distance(b.at) - (b.far - a.far)).abs() < 0.03 * step,
                "{a:?} {b:?}"
            );
            assert!(
                a.up.dot(b.up) > 0.8 && a.along.dot(b.along) > 0.8,
                "{a:?} {b:?}"
            );
            assert!(a.up.dot(a.along).abs() < 1e-3 && (a.up.length() - 1.0).abs() < 1e-3);
        }
    }

    #[test]
    fn stations_are_even_and_do_not_twist() {
        // up a mast, over its top and down again, unevenly given
        let mast = [
            v(0., 0., 0.),
            v(0., 5., 0.),
            v(0., 6., 0.),
            v(1., 7., 0.),
            v(2., 6., 1.),
            v(2., 0., 1.),
        ];
        let curve = Curve::through(mast, false);
        let s = curve.stations(0.2, false);
        check(&s, 0.2);
        assert!(s[0].at.distance(mast[0]) < 1e-5 && s[s.len() - 1].at.distance(mast[5]) < 1e-4);
        for p in mast {
            assert!(s.iter().any(|s| s.at.distance(p) < 0.11), "{p:?}");
        }
        // around a loop with ups and downs, back to where it started
        let ring = |k: usize| {
            let (s, c) = (TAU * k as f32 / 8.0).sin_cos();
            v(
                4.0 * c,
                if k.is_multiple_of(2) { 0.0 } else { 1.5 },
                4.0 * s,
            )
        };
        let ring = Curve::through((0..8).map(ring), true);
        for upright in [false, true] {
            let s = ring.stations(0.25, upright);
            check(&s, 0.25);
            assert_eq!((s[0].at, s[0].up), (s[s.len() - 1].at, s[s.len() - 1].up));
            assert!(!upright || s.iter().all(|s| s.right().y.abs() < 1e-4));
        }
        assert!(
            Curve::through([v(1., 1., 1.); 3], true)
                .stations(1.0, false)
                .is_empty()
        );
        let cable = Curve::hanging(v(0., 3., 0.), v(8., 5., 0.), 1.0).stations(0.1, false);
        let low = cable
            .iter()
            .map(|s| s.at.y - 3.0 - 0.25 * s.at.x)
            .fold(0.0, f32::min);
        assert!((low + 1.0).abs() < 1e-3, "{low}");
    }

    #[test]
    fn a_profile_turns_its_outside_out() {
        let bend = Curve::through([v(0., 0., 0.), v(0., 0., -4.), v(3., 1., -7.)], false);
        let stations = bend.stations(0.5, false);
        let pipe = Mesh::along(&stations, &Profile::pipe(0.5, 12), 2.0);
        assert_eq!(pipe.triangle_count(), (stations.len() - 1) * 24);
        let normals = pipe.vertex_normals().unwrap();
        for ((face, n), p) in pipe
            .normals()
            .iter()
            .zip(normals.chunks(3))
            .zip(pipe.vertices().chunks(3))
        {
            assert!(
                face.dot(n[0]) > 0.9 && face.dot(n[2]) > 0.9,
                "{face:?} {n:?}"
            );
            let at = v(p[0].x, p[0].y, p[0].z);
            let off = stations
                .iter()
                .map(|s| s.at.distance(at))
                .fold(9.0, f32::min);
            assert!((off - 0.5).abs() < 1e-4, "{off}");
        }
        let last = pipe.vertices().iter().map(|v| v.v).fold(0.0, f32::max);
        assert!((last - stations[stations.len() - 1].far / 2.0).abs() < 1e-5);
        let road = Mesh::along(&bend.stations(0.5, true), &Profile::band(2.0), 1.0);
        assert!(road.normals().iter().all(|n| n.y > 0.7));
        let beam = Mesh::along(&stations[..2], &Profile::beam(1.0, 1.0), 1.0);
        for (face, p) in beam.normals().iter().zip(beam.vertices().chunks(3)) {
            let mid = p
                .iter()
                .fold(v(0., -0.5, 0.25), |s, p| s + v(p.x, p.y, p.z) * (1.0 / 3.0));
            assert!(face.dot(mid) > 0.0, "{face:?} {mid:?}");
        }
    }
}
