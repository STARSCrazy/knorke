//! The space a world simulates in: [`D2`] or [`D3`]. The solver, broadphase, sleeping,
//! snapshots and commands are written once against [`Dim`]; only shapes and contact
//! generation differ per space (ADR 0033).

use crate::shape::ShapeOps;
use core::fmt::Debug;
use core::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};
use knorke_math::{Mat3, Quat, Rot2, Vec2, Vec3};
use knorke_types::SnapshotValue;

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::D2 {}
    impl Sealed for super::D3 {}
}

/// A vector of the simulated space (positions, velocities) or of its angular quantities
/// (`f32` in 2D, [`Vec3`] in 3D).
pub trait Vector:
    Copy
    + Default
    + PartialEq
    + Debug
    + Send
    + Sync
    + 'static
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<f32, Output = Self>
    + Neg<Output = Self>
    + AddAssign
    + SubAssign
    + SnapshotValue
{
    /// Zero.
    const ZERO: Self;
    /// Dot product.
    fn dot(self, o: Self) -> f32;
    /// Squared length.
    #[inline]
    fn length_squared(self) -> f32 {
        self.dot(self)
    }
    /// Length.
    #[inline]
    fn length(self) -> f32 {
        self.length_squared().sqrt()
    }
    /// `true` if every component is finite.
    fn is_finite(self) -> bool;
    /// Component-wise minimum (no `f32::min`, ADR 0011).
    fn cmin(self, o: Self) -> Self;
    /// Component-wise maximum.
    fn cmax(self, o: Self) -> Self;
    /// All components `v`.
    fn splat(v: f32) -> Self;
    /// First component: the sweep axis of the broadphase.
    fn first(self) -> f32;
    /// `true` if every component of `self` is `<=` the one of `o`.
    fn all_le(self, o: Self) -> bool;
    /// Component-wise `1/x`, with 0 for components that are not positive.
    fn recip_or_zero(self) -> Self;
}

#[inline]
fn recip(x: f32) -> f32 {
    if x > 0.0 { 1.0 / x } else { 0.0 }
}

#[inline]
fn lt_min(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}
#[inline]
fn gt_max(a: f32, b: f32) -> f32 {
    if b > a { b } else { a }
}

impl Vector for f32 {
    const ZERO: Self = 0.0;
    #[inline]
    fn dot(self, o: Self) -> f32 {
        self * o
    }
    #[inline]
    fn is_finite(self) -> bool {
        f32::is_finite(self)
    }
    #[inline]
    fn cmin(self, o: Self) -> Self {
        lt_min(self, o)
    }
    #[inline]
    fn cmax(self, o: Self) -> Self {
        gt_max(self, o)
    }
    #[inline]
    fn splat(v: f32) -> Self {
        v
    }
    #[inline]
    fn first(self) -> f32 {
        self
    }
    #[inline]
    fn all_le(self, o: Self) -> bool {
        self <= o
    }
    #[inline]
    fn recip_or_zero(self) -> Self {
        recip(self)
    }
}

impl Vector for Vec2 {
    const ZERO: Self = Vec2::ZERO;
    #[inline]
    fn dot(self, o: Self) -> f32 {
        Vec2::dot(self, o)
    }
    #[inline]
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
    #[inline]
    fn cmin(self, o: Self) -> Self {
        Vec2::min(self, o)
    }
    #[inline]
    fn cmax(self, o: Self) -> Self {
        Vec2::max(self, o)
    }
    #[inline]
    fn splat(v: f32) -> Self {
        Vec2::splat(v)
    }
    #[inline]
    fn first(self) -> f32 {
        self.x
    }
    #[inline]
    fn all_le(self, o: Self) -> bool {
        self.x <= o.x && self.y <= o.y
    }
    #[inline]
    fn recip_or_zero(self) -> Self {
        Vec2::new(recip(self.x), recip(self.y))
    }
}

impl Vector for Vec3 {
    const ZERO: Self = Vec3::ZERO;
    #[inline]
    fn dot(self, o: Self) -> f32 {
        Vec3::dot(self, o)
    }
    #[inline]
    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
    #[inline]
    fn cmin(self, o: Self) -> Self {
        Vec3::min(self, o)
    }
    #[inline]
    fn cmax(self, o: Self) -> Self {
        Vec3::max(self, o)
    }
    #[inline]
    fn splat(v: f32) -> Self {
        Vec3::splat(v)
    }
    #[inline]
    fn first(self) -> f32 {
        self.x
    }
    #[inline]
    fn all_le(self, o: Self) -> bool {
        self.x <= o.x && self.y <= o.y && self.z <= o.z
    }
    #[inline]
    fn recip_or_zero(self) -> Self {
        Vec3::new(recip(self.x), recip(self.y), recip(self.z))
    }
}

/// The simulated space. Implemented by [`D2`] and [`D3`] only.
pub trait Dim: Copy + Debug + Default + PartialEq + Send + Sync + 'static + sealed::Sealed {
    /// Snapshot section id of a world in this space.
    const SECTION: &'static str;
    /// Friction directions per contact (1 in 2D, 2 in 3D).
    const TANGENTS: usize;
    /// Positions, velocities, forces.
    type Vector: Vector;
    /// Angular velocity and torque: `f32` (about z) in 2D, [`Vec3`] in 3D.
    type Angular: Vector;
    /// Orientation: [`Rot2`] or [`Quat`].
    type Rotation: Copy + PartialEq + Debug + Send + Sync + 'static + SnapshotValue;
    /// Inverse inertia in the body frame: `f32` in 2D, the principal values ([`Vec3`]) in 3D.
    type Inertia: Vector;
    /// Inverse inertia in the world frame: `f32` or [`Mat3`].
    type WorldInertia: Copy + Debug + Send + Sync;
    /// The shapes of this space.
    type Shape: ShapeOps<Self>;

    /// No rotation.
    const IDENTITY: Self::Rotation;

    /// `r × v`.
    fn cross(r: Self::Vector, v: Self::Vector) -> Self::Angular;
    /// `ω × r`: the velocity a rotation adds at offset `r`.
    fn cross_wr(w: Self::Angular, r: Self::Vector) -> Self::Vector;
    /// Rotates `v` by `q`.
    fn rotate(q: Self::Rotation, v: Self::Vector) -> Self::Vector;
    /// Rotates `v` by the inverse of `q`.
    fn inv_rotate(q: Self::Rotation, v: Self::Vector) -> Self::Vector;
    /// `a · b`: `a` after `b`.
    fn compose(a: Self::Rotation, b: Self::Rotation) -> Self::Rotation;
    /// `q` advanced by angular velocity `w` over `dt`.
    fn integrate(q: Self::Rotation, w: Self::Angular, dt: f32) -> Self::Rotation;
    /// `q` scaled back to unit length.
    fn normalize(q: Self::Rotation) -> Self::Rotation;
    /// `true` if `q` is finite.
    fn rotation_is_finite(q: Self::Rotation) -> bool;
    /// Body-frame inverse inertia in the world frame of orientation `q`.
    fn world_inertia(q: Self::Rotation, local: Self::Inertia) -> Self::WorldInertia;
    /// `I⁻¹ · a`.
    fn apply_inertia(i: Self::WorldInertia, a: Self::Angular) -> Self::Angular;
    /// Unit friction directions perpendicular to the unit normal `n` (the second is unused
    /// in 2D).
    fn tangents(n: Self::Vector) -> [Self::Vector; 2];

    /// Points of a full simplex (a triangle in 2D, a tetrahedron in 3D).
    const SIMPLEX: usize;

    /// Barycentric weights of the point of tetrahedron `w` closest to the origin (3D only;
    /// the 2D simplex never has four points).
    fn closest_tetrahedron(w: &[Self::Vector; 4]) -> [f32; 4];

    /// Solves `K x = rhs` for the point mass matrix of one body at offset `r`:
    /// `K P = m⁻¹ P + (I⁻¹ (r × P)) × r`. Zero if `K` is singular.
    fn solve_point(
        inv_mass: f32,
        inv_i: Self::WorldInertia,
        r: Self::Vector,
        rhs: Self::Vector,
    ) -> Self::Vector;

    /// Normalised linear interpolation of rotations (`t = 0` → `a`), shortest way.
    fn nlerp(a: Self::Rotation, b: Self::Rotation, t: f32) -> Self::Rotation;
}

/// Two dimensions: [`Vec2`] positions, [`Rot2`] orientation, angular velocity about z.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D2;

/// Three dimensions: [`Vec3`] positions, [`Quat`] orientation. 2.5D (top-down with height)
/// is a 3D world with gravity along the height axis.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct D3;

impl Dim for D2 {
    const SECTION: &'static str = "knorke.physics.2d";
    const TANGENTS: usize = 1;
    type Vector = Vec2;
    type Angular = f32;
    type Rotation = Rot2;
    type Inertia = f32;
    type WorldInertia = f32;
    type Shape = crate::Shape2;
    const IDENTITY: Rot2 = Rot2::IDENTITY;

    #[inline]
    fn cross(r: Vec2, v: Vec2) -> f32 {
        r.perp_dot(v)
    }
    #[inline]
    fn cross_wr(w: f32, r: Vec2) -> Vec2 {
        Vec2::new(-w * r.y, w * r.x)
    }
    #[inline]
    fn rotate(q: Rot2, v: Vec2) -> Vec2 {
        q.rotate(v)
    }
    #[inline]
    fn inv_rotate(q: Rot2, v: Vec2) -> Vec2 {
        q.inv_rotate(v)
    }
    #[inline]
    fn compose(a: Rot2, b: Rot2) -> Rot2 {
        a * b
    }
    #[inline]
    fn integrate(q: Rot2, w: f32, dt: f32) -> Rot2 {
        q.integrate(w, dt)
    }
    #[inline]
    fn normalize(q: Rot2) -> Rot2 {
        q.normalize()
    }
    #[inline]
    fn rotation_is_finite(q: Rot2) -> bool {
        q.c.is_finite() && q.s.is_finite()
    }
    #[inline]
    fn world_inertia(_: Rot2, local: f32) -> f32 {
        local
    }
    #[inline]
    fn apply_inertia(i: f32, a: f32) -> f32 {
        i * a
    }
    #[inline]
    fn tangents(n: Vec2) -> [Vec2; 2] {
        // Right of the normal, as in Box2D.
        [Vec2::new(n.y, -n.x), Vec2::ZERO]
    }

    const SIMPLEX: usize = 3;

    fn closest_tetrahedron(_: &[Vec2; 4]) -> [f32; 4] {
        unreachable!("knorke.physics: no tetrahedron in 2D")
    }

    fn solve_point(inv_mass: f32, inv_i: f32, r: Vec2, rhs: Vec2) -> Vec2 {
        let k11 = inv_mass + inv_i * r.y * r.y;
        let k12 = -inv_i * r.x * r.y;
        let k22 = inv_mass + inv_i * r.x * r.x;
        let det = k11 * k22 - k12 * k12;
        if det == 0.0 {
            return Vec2::ZERO;
        }
        let inv = 1.0 / det;
        Vec2::new(
            inv * (k22 * rhs.x - k12 * rhs.y),
            inv * (k11 * rhs.y - k12 * rhs.x),
        )
    }

    fn nlerp(a: Rot2, b: Rot2, t: f32) -> Rot2 {
        Rot2 {
            c: a.c + (b.c - a.c) * t,
            s: a.s + (b.s - a.s) * t,
        }
        .normalize()
    }
}

impl Dim for D3 {
    const SECTION: &'static str = "knorke.physics.3d";
    const TANGENTS: usize = 2;
    type Vector = Vec3;
    type Angular = Vec3;
    type Rotation = Quat;
    type Inertia = Vec3;
    type WorldInertia = Mat3;
    type Shape = crate::Shape3;
    const IDENTITY: Quat = Quat::IDENTITY;

    #[inline]
    fn cross(r: Vec3, v: Vec3) -> Vec3 {
        r.cross(v)
    }
    #[inline]
    fn cross_wr(w: Vec3, r: Vec3) -> Vec3 {
        w.cross(r)
    }
    #[inline]
    fn rotate(q: Quat, v: Vec3) -> Vec3 {
        q.rotate(v)
    }
    #[inline]
    fn inv_rotate(q: Quat, v: Vec3) -> Vec3 {
        q.inv_rotate(v)
    }
    #[inline]
    fn compose(a: Quat, b: Quat) -> Quat {
        a * b
    }
    #[inline]
    fn integrate(q: Quat, w: Vec3, dt: f32) -> Quat {
        q.integrate(w, dt)
    }
    #[inline]
    fn normalize(q: Quat) -> Quat {
        q.normalize()
    }
    #[inline]
    fn rotation_is_finite(q: Quat) -> bool {
        q.x.is_finite() && q.y.is_finite() && q.z.is_finite() && q.w.is_finite()
    }
    #[inline]
    fn world_inertia(q: Quat, local: Vec3) -> Mat3 {
        q.to_mat3().sandwich_diagonal(local)
    }
    #[inline]
    fn apply_inertia(i: Mat3, a: Vec3) -> Vec3 {
        i.mul_vec(a)
    }
    #[inline]
    fn tangents(n: Vec3) -> [Vec3; 2] {
        // Deterministic orthonormal basis: pick the axis least aligned with `n`.
        let t1 = if n.x.abs() >= 0.577_350_3 {
            Vec3::new(n.y, -n.x, 0.0)
        } else {
            Vec3::new(0.0, n.z, -n.y)
        };
        let t1 = t1 * (1.0 / t1.length());
        [t1, n.cross(t1)]
    }

    const SIMPLEX: usize = 4;

    fn closest_tetrahedron(w: &[Vec3; 4]) -> [f32; 4] {
        let [a, b, c, d] = *w;
        let vol = |p: Vec3, q: Vec3, r: Vec3, s: Vec3| (q - p).dot((r - p).cross(s - p));
        let total = vol(a, b, c, d);
        if total != 0.0 {
            let o = Vec3::ZERO;
            let l = [
                vol(o, b, c, d) / total,
                vol(a, o, c, d) / total,
                vol(a, b, o, d) / total,
                vol(a, b, c, o) / total,
            ];
            if l.iter().all(|x| *x >= 0.0) {
                return l;
            }
        }
        // Outside (or flat): the closest of the four faces.
        let faces = [[0usize, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
        let mut best = [0.0; 4];
        let mut best_d = f32::MAX;
        for f in faces {
            let tri = crate::gjk::closest_triangle(w[f[0]], w[f[1]], w[f[2]]);
            let p = w[f[0]] * tri[0] + w[f[1]] * tri[1] + w[f[2]] * tri[2];
            let dd = p.length_squared();
            if dd < best_d {
                best_d = dd;
                best = [0.0; 4];
                for k in 0..3 {
                    best[f[k]] = tri[k];
                }
            }
        }
        best
    }

    fn solve_point(inv_mass: f32, inv_i: Mat3, r: Vec3, rhs: Vec3) -> Vec3 {
        let col = |e: Vec3| e * inv_mass + inv_i.mul_vec(r.cross(e)).cross(r);
        let k = Mat3 {
            cols: [
                col(Vec3::new(1.0, 0.0, 0.0)),
                col(Vec3::new(0.0, 1.0, 0.0)),
                col(Vec3::new(0.0, 0.0, 1.0)),
            ],
        };
        k.inverse().map_or(Vec3::ZERO, |m| m.mul_vec(rhs))
    }

    fn nlerp(a: Quat, b: Quat, t: f32) -> Quat {
        let b = if a.dot(b) < 0.0 {
            Quat::from_xyzw(-b.x, -b.y, -b.z, -b.w)
        } else {
            b
        };
        Quat::from_xyzw(
            a.x + (b.x - a.x) * t,
            a.y + (b.y - a.y) * t,
            a.z + (b.z - a.z) * t,
            a.w + (b.w - a.w) * t,
        )
        .normalize()
    }
}

/// An axis-aligned bounding box in the space of `V`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds<V> {
    /// Lower corner.
    pub min: V,
    /// Upper corner.
    pub max: V,
}

impl<V: Vector> Bounds<V> {
    /// Grown by `m` on every side.
    #[inline]
    pub fn expand(self, m: f32) -> Self {
        Self {
            min: self.min - V::splat(m),
            max: self.max + V::splat(m),
        }
    }

    /// `true` if the boxes overlap or touch.
    #[inline]
    pub fn overlaps(&self, o: &Self) -> bool {
        self.min.all_le(o.max) && o.min.all_le(self.max)
    }
}
