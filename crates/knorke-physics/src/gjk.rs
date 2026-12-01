//! Distance between convex cores (GJK) and casts by conservative advancement.
//!
//! Every shape is a convex *core* (point, segment, polygon, box) plus a rounding radius. GJK
//! finds the closest points of two cores from their support functions; the surface distance
//! is the core distance minus both radii. A cast moves one shape along a straight line: the
//! distance along the line is a convex function of the parameter, so stepping by
//! `gap / closing speed` never overshoots the first touch. Rays are casts of a point.
//!
//! Closest points on simplices after Ericson, *Real-Time Collision Detection*, 5.1.5;
//! dot products only, so one routine serves 2D and 3D. Fixed iteration caps; deterministic.

use crate::dim::{Dim, Vector};

const GJK_ITERATIONS: usize = 32;
const CAST_ITERATIONS: usize = 32;

/// Closest points of two cores.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Distance<V> {
    /// Core distance (0 when the cores overlap).
    pub(crate) distance: f32,
    /// Closest point on core A.
    pub(crate) pa: V,
    /// Closest point on core B.
    pub(crate) pb: V,
}

#[derive(Clone, Copy, Default)]
struct Vertex<V> {
    a: V,
    b: V,
    w: V,
}

/// Weights of the segment point closest to the origin.
fn closest_segment<V: Vector>(a: V, b: V) -> [f32; 2] {
    let ab = b - a;
    let ll = ab.dot(ab);
    if ll <= 0.0 {
        return [1.0, 0.0];
    }
    let t = -a.dot(ab) / ll;
    if t <= 0.0 {
        [1.0, 0.0]
    } else if t >= 1.0 {
        [0.0, 1.0]
    } else {
        [1.0 - t, t]
    }
}

/// Weights of the triangle point closest to the origin.
pub(crate) fn closest_triangle<V: Vector>(a: V, b: V, c: V) -> [f32; 3] {
    let ab = b - a;
    let ac = c - a;
    let ap = -a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = -b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = -c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let sum = va + vb + vc;
    if sum == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let denom = 1.0 / sum;
    let v = vb * denom;
    let w = vc * denom;
    [1.0 - v - w, v, w]
}

/// Closest points of the cores given by the support functions `sa` and `sb`; `guess` is a
/// direction from A towards B (e.g. the difference of the centres).
pub(crate) fn distance<D: Dim>(
    sa: &impl Fn(D::Vector) -> D::Vector,
    sb: &impl Fn(D::Vector) -> D::Vector,
    guess: D::Vector,
) -> Distance<D::Vector> {
    let d0 = if guess.length_squared() > 0.0 {
        -guess
    } else {
        D::Vector::splat(1.0)
    };
    let first = {
        let a = sa(d0);
        let b = sb(-d0);
        Vertex { a, b, w: a - b }
    };
    let mut simplex = [Vertex::<D::Vector>::default(); 4];
    let mut weights = [0.0f32; 4];
    simplex[0] = first;
    weights[0] = 1.0;
    let mut n = 1;
    let mut v = first.w;
    for _ in 0..GJK_ITERATIONS {
        let vv = v.length_squared();
        if vv <= 1e-14 {
            break;
        }
        let dir = -v;
        let a = sa(dir);
        let b = sb(-dir);
        let w = a - b;
        // No more progress towards the origin.
        if vv - v.dot(w) <= 1e-6 * vv {
            break;
        }
        if simplex[..n].iter().any(|s| s.w == w) {
            break;
        }
        simplex[n] = Vertex { a, b, w };
        n += 1;
        let lam: [f32; 4] = match n {
            2 => {
                let l = closest_segment(simplex[0].w, simplex[1].w);
                [l[0], l[1], 0.0, 0.0]
            }
            3 => {
                let l = closest_triangle(simplex[0].w, simplex[1].w, simplex[2].w);
                [l[0], l[1], l[2], 0.0]
            }
            _ => D::closest_tetrahedron(&[simplex[0].w, simplex[1].w, simplex[2].w, simplex[3].w]),
        };
        // Keep the supporting vertices.
        let mut m = 0;
        for k in 0..n {
            if lam[k] > 0.0 {
                simplex[m] = simplex[k];
                weights[m] = lam[k];
                m += 1;
            }
        }
        n = m;
        v = D::Vector::ZERO;
        for k in 0..n {
            v += simplex[k].w * weights[k];
        }
        if n == D::SIMPLEX {
            // Full simplex around the origin: the cores overlap.
            v = D::Vector::ZERO;
            break;
        }
    }
    let mut pa = D::Vector::ZERO;
    let mut pb = D::Vector::ZERO;
    for k in 0..n {
        pa += simplex[k].a * weights[k];
        pb += simplex[k].b * weights[k];
    }
    let dist = v.length();
    Distance {
        distance: if dist <= 1e-7 { 0.0 } else { dist },
        pa,
        pb,
    }
}

/// First touch of A (radius `ra`, support `sa` at its start pose) moved by `dir * t`,
/// `t` in `[0, max_t]`, against B. Stops about `skin / 2` before the surfaces meet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Touch<V> {
    pub(crate) t: f32,
    /// Unit normal from A to B.
    pub(crate) normal: V,
    /// Point on B's surface.
    pub(crate) point: V,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn cast<D: Dim>(
    sa: &impl Fn(D::Vector) -> D::Vector,
    ra: f32,
    dir: D::Vector,
    max_t: f32,
    sb: &impl Fn(D::Vector) -> D::Vector,
    rb: f32,
    guess: D::Vector,
    skin: f32,
) -> Option<Touch<D::Vector>> {
    let mut t = 0.0f32;
    let mut normal = {
        let l = dir.length();
        if l > 0.0 {
            dir * (1.0 / l)
        } else {
            D::Vector::ZERO
        }
    };
    for _ in 0..CAST_ITERATIONS {
        let shift = dir * t;
        let moved = |d: D::Vector| sa(d) + shift;
        let res = distance::<D>(&moved, sb, guess - shift);
        if res.distance == 0.0 {
            // Cores overlap: touching since before `t`.
            return Some(Touch {
                t,
                normal,
                point: res.pb,
            });
        }
        normal = (res.pb - res.pa) * (1.0 / res.distance);
        let gap = res.distance - ra - rb;
        if gap <= skin {
            return Some(Touch {
                t,
                normal,
                point: res.pb - normal * rb,
            });
        }
        let closing = dir.dot(normal);
        if closing <= 0.0 {
            return None;
        }
        t += (gap - 0.5 * skin) / closing;
        if t > max_t {
            return None;
        }
    }
    // Slow convergence (grazing): report the conservative position reached.
    Some(Touch {
        t,
        normal,
        point: sb(-normal) - normal * rb,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dim::{D2, D3};
    use crate::{Shape2, Shape3, ShapeOps};
    use knorke_math::{Quat, Rot2, Vec2, Vec3};

    #[test]
    fn box_to_box_distance_2d_and_3d() {
        let b = Shape2::cuboid(Vec2::splat(0.5));
        let sa = |d| b.core_support(Vec2::ZERO, Rot2::IDENTITY, d);
        let sb = |d| b.core_support(Vec2::new(3.0, 0.5), Rot2::IDENTITY, d);
        let r = distance::<D2>(&sa, &sb, Vec2::new(3.0, 0.5));
        assert!((r.distance - 2.0).abs() < 1e-5, "{r:?}");
        let c = Shape3::cuboid(Vec3::splat(0.5));
        let q = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), core::f32::consts::FRAC_PI_4);
        let sa = |d| c.core_support(Vec3::ZERO, Quat::IDENTITY, d);
        let sb = |d| c.core_support(Vec3::new(3.0, 0.0, 0.0), q, d);
        let r = distance::<D3>(&sa, &sb, Vec3::new(3.0, 0.0, 0.0));
        let expect = 3.0 - 0.5 - core::f32::consts::FRAC_1_SQRT_2;
        assert!((r.distance - expect).abs() < 1e-5, "{r:?}");
        // Overlapping cores.
        let sb = |d| c.core_support(Vec3::new(0.5, 0.2, 0.1), q, d);
        assert_eq!(
            distance::<D3>(&sa, &sb, Vec3::new(1.0, 0.0, 0.0)).distance,
            0.0
        );
    }

    #[test]
    fn point_cast_hits_rounded_and_flat_surfaces() {
        let ray_from = Vec2::new(-5.0, 0.2);
        let point = |_: Vec2| ray_from;
        let b = Shape2::cuboid(Vec2::splat(1.0));
        let sb = |d| b.core_support(Vec2::ZERO, Rot2::IDENTITY, d);
        let hit = cast::<D2>(&point, 0.0, Vec2::X, 10.0, &sb, 0.0, Vec2::X, 1e-4).unwrap();
        assert!((hit.t - 4.0).abs() < 1e-3, "{hit:?}");
        assert!(hit.normal.abs_diff_eq(Vec2::X, 1e-3), "{hit:?}");
        let s = Shape3::sphere(1.0);
        let sb = |_: Vec3| Vec3::ZERO;
        let from = Vec3::new(0.0, 0.0, 5.0);
        let hit = cast::<D3>(
            &|_| from,
            0.0,
            Vec3::new(0.0, 0.0, -1.0),
            10.0,
            &sb,
            s.core_radius(),
            -from,
            1e-4,
        )
        .unwrap();
        assert!((hit.t - 4.0).abs() < 1e-3, "{hit:?}");
        // Missing.
        assert!(
            cast::<D3>(
                &|_| from,
                0.0,
                Vec3::new(1.0, 0.0, 0.0),
                10.0,
                &sb,
                1.0,
                -from,
                1e-4
            )
            .is_none()
        );
    }
}
