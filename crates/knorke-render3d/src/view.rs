//! The view uniform: camera basis and projection of a [`View`], as the vertex shader reads it.

use knorke_math::Vec3;
use knorke_scene3d::view::{View, project_sub};

/// View uniform, six `float4` (std140/HLSL layout without padding surprises):
/// eye, right, up, forward (xyz, w = 0, with forward `View::away`), projection (cx, cy, focal, near), target (width,
/// height in pixels, unused).
pub type ViewUniform = [[f32; 4]; 6];

/// The uniform of `view` for a `width x height` target: the same floats the CPU raster uses.
pub fn view_uniform(view: &View, width: u32, height: u32) -> ViewUniform {
    let v = |a: Vec3| [a.x, a.y, a.z, 0.0];
    [
        v(view.eye),
        v(view.right),
        v(view.up),
        [view.forward.x, view.forward.y, view.forward.z, view.away],
        [view.cx, view.cy, view.focal, view.near],
        [width as f32, height as f32, 0.0, 0.0],
    ]
}

/// `view` with its picture moved right by `x` pixels and down by `y`.
#[cfg(feature = "gpu")]
pub(crate) fn shifted(view: &View, x: f32, y: f32) -> View {
    View {
        cx: view.cx + x,
        cy: view.cy + y,
        tan_l: view.tan_l + x / view.focal,
        tan_r: view.tan_r - x / view.focal,
        tan_t: view.tan_t + y / view.focal,
        tan_b: view.tan_b - y / view.focal,
        ..*view
    }
}

/// `view` for a picture of `share` times the size.
#[cfg(feature = "gpu")]
pub(crate) fn shrunk(view: &View, share: f32) -> View {
    let focal = view.focal * share;
    // one pixel of margin as in `View::new`, another for the part of a pixel the picture is wider
    let wide = 2.0 / focal;
    View {
        focal,
        cx: view.cx * share,
        cy: view.cy * share,
        tan_l: view.tan_l + wide,
        tan_r: view.tan_r + wide,
        tan_t: view.tan_t + wide,
        tan_b: view.tan_b + wide,
        ..*view
    }
}

/// [`View::stand`] of the view of `u`.
pub(crate) fn stand(u: &ViewUniform) -> Vec3 {
    let at = |k: usize| u[0][k] + u[3][3] * u[3][k];
    Vec3::new(at(0), at(1), at(2))
}

/// What the vertex shader computes for a world point: view space, then the shared projection
/// in 1/16 pixels (`None` behind the near plane, where the CPU clips). Reference for the shader
/// and for the tests.
pub fn screen_sub(u: &ViewUniform, world: Vec3) -> Option<(i64, i64)> {
    let a = |i: usize| Vec3::new(u[i][0], u[i][1], u[i][2]);
    let d = world - a(0);
    let p = Vec3::new(d.dot(a(1)), d.dot(a(2)), d.dot(a(3)));
    if p.z.is_nan() || p.z < u[4][3] {
        return None;
    }
    let (x, y, _) = project_sub(u[4][0], u[4][1], u[4][2], p);
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_scene3d::camera::Camera;
    use knorke_types::{splitmix64, unit_f32};

    /// The uniform carries exactly the floats of the CPU path: for random cameras and points
    /// the shader reference lands on the same 1/16 pixel as `View::to_view` + `project_sub`.
    #[test]
    fn shader_reference_lands_on_the_cpu_sub_pixel() {
        let mut s = 7u64;
        let mut r = |lo: f32, hi: f32| {
            s = splitmix64(s);
            lo + (hi - lo) * unit_f32(s)
        };
        let mut checked = 0;
        for _ in 0..200 {
            let cam = Camera {
                position: Vec3::new(r(-20.0, 20.0), r(-2.0, 5.0), r(-20.0, 20.0)),
                yaw: r(-3.2, 3.2),
                pitch: r(-1.2, 1.2),
                fov_y: r(40.0, 100.0),
                shift_x: r(-0.3, 0.3),
                shift_y: r(-0.3, 0.3),
                ..Camera::default()
            };
            let view = View::new(&cam, 320, 180, if r(0.0, 1.0) < 0.5 { 0.0 } else { 0.25 });
            let u = view_uniform(&view, 320, 180);
            for _ in 0..50 {
                let w = Vec3::new(r(-40.0, 40.0), r(-10.0, 10.0), r(-40.0, 40.0));
                let p = view.to_view(w);
                let gpu = screen_sub(&u, w);
                if p.z >= view.near {
                    let (x, y, _) = project_sub(view.cx, view.cy, view.focal, p);
                    assert_eq!(gpu, Some((x, y)), "{cam:?} {w:?}");
                    checked += 1;
                } else {
                    assert_eq!(gpu, None);
                }
            }
        }
        assert!(checked > 2000, "{checked}");
    }
}
