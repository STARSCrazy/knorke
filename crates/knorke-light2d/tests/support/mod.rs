//! Tolerances and short constructors shared by the CPU test binaries of knorke-light2d (each
//! includes it with `mod support;`, so items one binary does not use are fine).
#![allow(dead_code)]
// Tolerances use `f32::max`; only library code must be platform independent (ADR 0011).
#![allow(clippy::disallowed_methods)]

use knorke_math::{At, Vec2, Vec3, World2};

pub(crate) const NAN: f32 = f32::NAN;
pub(crate) const INF: f32 = f32::INFINITY;

/// Relative to `want` (absolute below 1): `|got - want| <= eps * max(|want|, 1)`.
pub(crate) fn near_eps(got: f32, want: f32, eps: f32) -> bool {
    (got - want).abs() <= eps * want.abs().max(1.0)
}

/// [`near_eps`] with `1e-5`.
pub(crate) fn near(got: f32, want: f32) -> bool {
    near_eps(got, want, 1e-5)
}

/// Symmetric: `|a - b| < eps * (1 + max(|a|, |b|))`.
pub(crate) fn approx_eps(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() < eps * (1.0 + a.abs().max(b.abs()))
}

/// [`approx_eps`] with `100 * f32::EPSILON`.
pub(crate) fn approx(a: f32, b: f32) -> bool {
    approx_eps(a, b, 100.0 * f32::EPSILON)
}

pub(crate) fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

pub(crate) fn world(x: f32, y: f32) -> At<World2, Vec2> {
    At::new(Vec2::new(x, y))
}

/// Same as [`world`]; the shorter name of the culling and obstacle tests.
pub(crate) fn at(x: f32, y: f32) -> At<World2, Vec2> {
    world(x, y)
}
