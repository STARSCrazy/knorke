//! Rotations and the 3×3 matrix: [`Rot2`] (unit complex number), [`Quat`] (unit quaternion)
//! and [`Mat3`] (column-major). Deterministic (ADR 0011): only basic arithmetic and `sqrt`,
//! except the constructors from angles, which go through [`crate::det`].

use crate::{Vec2, Vec3};
use core::ops::{Add, Mul, Sub};

/// A 2D rotation as a unit complex number `c + i·s` (`c = cos θ`, `s = sin θ`). 8 bytes.
///
/// Composing and integrating need no trigonometry, so a simulation that keeps its
/// orientation as `Rot2` stays bit-identical across platforms.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rot2 {
    /// Cosine of the angle.
    pub c: f32,
    /// Sine of the angle.
    pub s: f32,
}

impl Default for Rot2 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Rot2 {
    /// No rotation.
    pub const IDENTITY: Self = Self { c: 1.0, s: 0.0 };

    /// Rotation by `angle` radians, counter-clockwise (deterministic, ADR 0011).
    pub fn from_angle(angle: f32) -> Self {
        let (s, c) = crate::det::sin_cos(angle);
        Self { c, s }
    }

    /// Angle in radians, in `(-π, π]` (deterministic).
    pub fn angle(self) -> f32 {
        crate::det::atan2(self.s, self.c)
    }

    /// Rotates `v`.
    #[inline]
    pub fn rotate(self, v: Vec2) -> Vec2 {
        Vec2::new(self.c * v.x - self.s * v.y, self.s * v.x + self.c * v.y)
    }

    /// Rotates `v` by the inverse rotation.
    #[inline]
    pub fn inv_rotate(self, v: Vec2) -> Vec2 {
        Vec2::new(self.c * v.x + self.s * v.y, -self.s * v.x + self.c * v.y)
    }

    /// The inverse rotation.
    #[inline]
    pub fn inverse(self) -> Self {
        Self {
            c: self.c,
            s: -self.s,
        }
    }

    /// Scaled back to unit length; the identity if (near) zero.
    #[inline]
    pub fn normalize(self) -> Self {
        let len = (self.c * self.c + self.s * self.s).sqrt();
        if len > f32::EPSILON {
            let inv = 1.0 / len;
            Self {
                c: self.c * inv,
                s: self.s * inv,
            }
        } else {
            Self::IDENTITY
        }
    }

    /// Advanced by angular velocity `w` (rad/s) over `dt` seconds: `q + dt·w·i·q`,
    /// normalised (first order, exact to O(dt²) per step).
    #[inline]
    pub fn integrate(self, w: f32, dt: f32) -> Self {
        let a = w * dt;
        Self {
            c: self.c - a * self.s,
            s: self.s + a * self.c,
        }
        .normalize()
    }
}

impl Mul for Rot2 {
    type Output = Self;
    /// `self` after `o`.
    #[inline]
    fn mul(self, o: Self) -> Self {
        Self {
            c: self.c * o.c - self.s * o.s,
            s: self.s * o.c + self.c * o.s,
        }
    }
}

/// A 3D rotation as a unit quaternion `w + xi + yj + zk`. 16 bytes, layout `[x, y, z, w]`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    /// `i` component.
    pub x: f32,
    /// `j` component.
    pub y: f32,
    /// `k` component.
    pub z: f32,
    /// Real component.
    pub w: f32,
}

impl Default for Quat {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    /// No rotation.
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
        w: 1.0,
    };

    /// From components (not normalised).
    pub const fn from_xyzw(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }

    /// Rotation by `angle` radians about the unit vector `axis` (deterministic, ADR 0011).
    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let (s, c) = crate::det::sin_cos(angle * 0.5);
        Self {
            x: axis.x * s,
            y: axis.y * s,
            z: axis.z * s,
            w: c,
        }
    }

    /// The vector part.
    #[inline]
    pub const fn xyz(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }

    /// The inverse of a unit quaternion.
    #[inline]
    pub fn conjugate(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }

    /// Dot product of the four components.
    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }

    /// Scaled back to unit length; the identity if (near) zero.
    #[inline]
    pub fn normalize(self) -> Self {
        let len = self.dot(self).sqrt();
        if len > f32::EPSILON {
            let inv = 1.0 / len;
            Self {
                x: self.x * inv,
                y: self.y * inv,
                z: self.z * inv,
                w: self.w * inv,
            }
        } else {
            Self::IDENTITY
        }
    }

    /// Rotates `v`.
    #[inline]
    pub fn rotate(self, v: Vec3) -> Vec3 {
        // v' = v + 2w(u × v) + 2u × (u × v), u = vector part.
        let u = self.xyz();
        let t = u.cross(v) * 2.0;
        v + t * self.w + u.cross(t)
    }

    /// Rotates `v` by the inverse rotation.
    #[inline]
    pub fn inv_rotate(self, v: Vec3) -> Vec3 {
        self.conjugate().rotate(v)
    }

    /// Advanced by angular velocity `w` (rad/s, world frame) over `dt` seconds:
    /// `q + dt/2 · (w, 0) · q`, normalised.
    #[inline]
    pub fn integrate(self, w: Vec3, dt: f32) -> Self {
        let h = dt * 0.5;
        let d = Quat::from_xyzw(w.x * h, w.y * h, w.z * h, 0.0) * self;
        Self {
            x: self.x + d.x,
            y: self.y + d.y,
            z: self.z + d.z,
            w: self.w + d.w,
        }
        .normalize()
    }

    /// The rotation as a matrix.
    pub fn to_mat3(self) -> Mat3 {
        let Self { x, y, z, w } = self;
        let (x2, y2, z2) = (x + x, y + y, z + z);
        let (xx, yy, zz) = (x * x2, y * y2, z * z2);
        let (xy, xz, yz) = (x * y2, x * z2, y * z2);
        let (wx, wy, wz) = (w * x2, w * y2, w * z2);
        Mat3 {
            cols: [
                Vec3::new(1.0 - (yy + zz), xy + wz, xz - wy),
                Vec3::new(xy - wz, 1.0 - (xx + zz), yz + wx),
                Vec3::new(xz + wy, yz - wx, 1.0 - (xx + yy)),
            ],
        }
    }
}

impl Mul for Quat {
    type Output = Self;
    /// Hamilton product: `self` after `o`.
    #[inline]
    fn mul(self, o: Self) -> Self {
        Self {
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
        }
    }
}

/// 3×3 `f32` matrix, column-major, three [`Vec3`] columns, 36 bytes. Rotations and inertia
/// tensors.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3 {
    /// Columns.
    pub cols: [Vec3; 3],
}

impl Default for Mat3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat3 {
    /// Identity.
    pub const IDENTITY: Self = Self::from_diagonal(Vec3::ONE);
    /// All zero.
    pub const ZERO: Self = Self::from_diagonal(Vec3::ZERO);

    /// Diagonal matrix.
    pub const fn from_diagonal(d: Vec3) -> Self {
        Self {
            cols: [
                Vec3::new(d.x, 0.0, 0.0),
                Vec3::new(0.0, d.y, 0.0),
                Vec3::new(0.0, 0.0, d.z),
            ],
        }
    }

    /// Transposed.
    pub fn transpose(self) -> Self {
        let [a, b, c] = self.cols;
        Self {
            cols: [
                Vec3::new(a.x, b.x, c.x),
                Vec3::new(a.y, b.y, c.y),
                Vec3::new(a.z, b.z, c.z),
            ],
        }
    }

    /// Determinant.
    pub fn determinant(self) -> f32 {
        let [a, b, c] = self.cols;
        a.dot(b.cross(c))
    }

    /// Inverse, or `None` if the determinant is zero or not finite.
    pub fn inverse(self) -> Option<Self> {
        let [a, b, c] = self.cols;
        let det = a.dot(b.cross(c));
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inv = 1.0 / det;
        // Rows of the inverse are the cross products of the columns.
        let r0 = b.cross(c) * inv;
        let r1 = c.cross(a) * inv;
        let r2 = a.cross(b) * inv;
        Some(Self { cols: [r0, r1, r2] }.transpose())
    }

    /// `self · v`.
    #[inline]
    pub fn mul_vec(self, v: Vec3) -> Vec3 {
        self.cols[0] * v.x + self.cols[1] * v.y + self.cols[2] * v.z
    }

    /// `self · diag(d) · selfᵀ`: a body-frame diagonal tensor (e.g. inverse inertia) in the
    /// frame this rotation matrix maps into.
    pub fn sandwich_diagonal(self, d: Vec3) -> Self {
        let scaled = Self {
            cols: [self.cols[0] * d.x, self.cols[1] * d.y, self.cols[2] * d.z],
        };
        scaled * self.transpose()
    }
}

impl Mul for Mat3 {
    type Output = Self;
    #[inline]
    fn mul(self, o: Self) -> Self {
        Self {
            cols: [
                self.mul_vec(o.cols[0]),
                self.mul_vec(o.cols[1]),
                self.mul_vec(o.cols[2]),
            ],
        }
    }
}

impl Add for Mat3 {
    type Output = Self;
    #[inline]
    fn add(self, o: Self) -> Self {
        Self {
            cols: [
                self.cols[0] + o.cols[0],
                self.cols[1] + o.cols[1],
                self.cols[2] + o.cols[2],
            ],
        }
    }
}

impl Sub for Mat3 {
    type Output = Self;
    #[inline]
    fn sub(self, o: Self) -> Self {
        Self {
            cols: [
                self.cols[0] - o.cols[0],
                self.cols[1] - o.cols[1],
                self.cols[2] - o.cols[2],
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rot2_rotates_and_composes() {
        let q = Rot2::from_angle(core::f32::consts::FRAC_PI_2);
        assert!(q.rotate(Vec2::X).abs_diff_eq(Vec2::Y, 1e-6));
        assert!(q.inv_rotate(Vec2::Y).abs_diff_eq(Vec2::X, 1e-6));
        let r = q * q;
        assert!(r.rotate(Vec2::X).abs_diff_eq(-Vec2::X, 1e-6));
        assert!((q.angle() - core::f32::consts::FRAC_PI_2).abs() < 1e-6);
    }

    #[test]
    fn rot2_integration_follows_angular_velocity() {
        let mut q = Rot2::IDENTITY;
        for _ in 0..1000 {
            q = q.integrate(1.0, 0.001);
        }
        assert!((q.angle() - 1.0).abs() < 1e-3, "{}", q.angle());
    }

    #[test]
    fn quat_matches_matrix_and_inverse() {
        let q = Quat::from_axis_angle(Vec3::new(0.0, 0.6, 0.8), 1.1);
        let v = Vec3::new(0.3, -1.2, 2.0);
        let a = q.rotate(v);
        let b = q.to_mat3().mul_vec(v);
        assert!(a.abs_diff_eq(b, 1e-5));
        assert!(q.inv_rotate(a).abs_diff_eq(v, 1e-5));
        let z90 = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), core::f32::consts::FRAC_PI_2);
        assert!(
            z90.rotate(Vec3::new(1.0, 0.0, 0.0))
                .abs_diff_eq(Vec3::new(0.0, 1.0, 0.0), 1e-6)
        );
        assert!((z90 * z90.conjugate()).xyz().abs_diff_eq(Vec3::ZERO, 1e-6));
    }

    #[test]
    fn quat_integration_follows_angular_velocity() {
        let mut q = Quat::IDENTITY;
        for _ in 0..1000 {
            q = q.integrate(Vec3::new(0.0, 0.0, 1.0), 0.001);
        }
        let expect = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 1.0);
        assert!(q.dot(expect).abs() > 1.0 - 1e-6);
    }

    #[test]
    fn inverse_undoes() {
        let m = Quat::from_axis_angle(Vec3::new(0.0, 0.6, 0.8), 0.9)
            .to_mat3()
            .sandwich_diagonal(Vec3::new(1.0, 2.0, 4.0));
        let id = m * m.inverse().unwrap();
        for (i, c) in id.cols.iter().enumerate() {
            assert!(c.abs_diff_eq(Mat3::IDENTITY.cols[i], 1e-5), "{id:?}");
        }
        assert!(Mat3::ZERO.inverse().is_none());
    }

    #[test]
    fn sandwich_is_rotated_tensor() {
        let r = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 0.7).to_mat3();
        let d = Vec3::new(1.0, 2.0, 3.0);
        let m = r.sandwich_diagonal(d);
        let explicit = r * Mat3::from_diagonal(d) * r.transpose();
        for i in 0..3 {
            assert!(m.cols[i].abs_diff_eq(explicit.cols[i], 1e-6));
        }
        assert_eq!(m.transpose(), m.transpose().transpose().transpose());
    }
}
