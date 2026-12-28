//! Per-frame camera basis and projection ([`View`]), computed on the CPU with the same floats
//! for every renderer (3D-2 C0): the GPU path gets the projection the CPU raster uses.
//!
//! Origin: moved out of `knorke-render/src/camera.rs` (pixelraum @ 81927d8).

use crate::camera::Camera;
use knorke_math::{Vec3, Vec3Ext};

/// Sub-pixel steps per pixel of every rasterizer (CPU and GPU snap to the same grid).
pub const SUB_PIXEL: i64 = 16;

/// Screen position of the view-space point `p` (`p.z` > 0) in 1/[`SUB_PIXEL`] pixels, and
/// `1 / p.z`. The one projection and rounding both renderers use; the GPU vertex shader repeats
/// these operations in the same order.
#[inline]
pub fn project_sub(cx: f32, cy: f32, focal: f32, p: Vec3) -> (i64, i64, f32) {
    let inv_z = 1.0 / p.z;
    let sx = cx + p.x * inv_z * focal;
    let sy = cy - p.y * inv_z * focal;
    (
        (sx * SUB_PIXEL as f32).round() as i64,
        (sy * SUB_PIXEL as f32).round() as i64,
        inv_z,
    )
}

/// Camera basis and projection for one frame.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// Eye position (snapped with `Options::snap`).
    pub eye: Vec3,
    /// View direction (unit).
    pub forward: Vec3,
    /// Right vector (unit).
    pub right: Vec3,
    /// Up vector (unit).
    pub up: Vec3,
    /// Horizontal right vector (yaw only), used for billboards.
    pub flat_right: Vec3,
    /// Near clip distance.
    pub near: f32,
    /// Pixels per unit of x/z at distance 1.
    pub focal: f32,
    /// Projection centre in pixels (image centre unless the lens is shifted).
    pub cx: f32,
    /// Projection centre y in pixels.
    pub cy: f32,
    /// Frustum side slopes (left, right, top, bottom) plus one pixel of margin, for clipping.
    pub tan_l: f32,
    /// Right side slope.
    pub tan_r: f32,
    /// Top side slope.
    pub tan_t: f32,
    /// Bottom side slope.
    pub tan_b: f32,
    /// How far behind the place it looks from the eye really is, see [`View::parallel`]; else 0.
    pub away: f32,
}

impl View {
    /// The view of `cam` for a `width x height` frame; `snap` > 0 snaps the eye to that world step.
    pub fn new(cam: &Camera, width: usize, height: usize, snap: f32) -> View {
        let (sy, cy) = cam.yaw.sin_cos();
        let (sp, cp) = cam.pitch.clamp(-1.55, 1.55).sin_cos();
        let forward = Vec3::new(sy * cp, sp, -cy * cp);
        let flat_right = Vec3::new(cy, 0.0, sy);
        let right = flat_right;
        let up = right.cross(forward);

        let mut eye = cam.position;
        if snap > 0.0 {
            // Snap the eye to a grid aligned with the horizontal view axes, so that a camera that slides
            // sideways or forward moves in whole steps and the pixels do not shimmer.
            let flat_fwd = Vec3::new(sy, 0.0, -cy);
            let a = (eye.dot(flat_right) / snap).round() * snap;
            let b = (eye.dot(flat_fwd) / snap).round() * snap;
            let c = (eye.y / snap).round() * snap;
            eye = flat_right * a + flat_fwd * b + Vec3::new(0.0, c, 0.0);
        }

        let (w, h) = (width as f32, height as f32);
        let half_h = h * 0.5;
        let fov = cam.fov_y.clamp(1.0, 170.0).to_radians();
        let focal = half_h / (fov * 0.5).tan();
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        let cx = w * 0.5 + finite(cam.shift_x).clamp(-4.0, 4.0) * w;
        let cy = half_h - finite(cam.shift_y).clamp(-4.0, 4.0) * h;
        // One extra pixel of margin keeps clipped edges outside the visible area.
        let tan_l = (cx + 1.0) / focal;
        let tan_r = (w - cx + 1.0) / focal;
        let tan_t = (cy + 1.0) / focal;
        let tan_b = (h - cy + 1.0) / focal;
        View {
            eye,
            forward,
            right,
            up,
            flat_right,
            near: cam.near.max(1e-4),
            focal,
            cx,
            cy,
            tan_l,
            tan_r,
            tan_t,
            tan_b,
            away: 0.0,
        }
    }

    /// A picture without perspective, as in a strategy game: `high` world units fill its height wherever they are, and
    /// it shows what is up to `reach` before or behind `at`, its middle. `cam` gives the turn, the tilt and the lens
    /// shift.
    ///
    /// The eye only stands very far off, 2000 times `high`, with a lens as narrow. So a thing `d` nearer than `at` is
    /// shown larger by the 2000th part of `d / high`: at the rim of a picture 1080 pixels high it is out of place by
    /// 0.27 pixels for each `high` it is nearer. Rounding adds about 0.15 pixels.
    pub fn parallel(
        cam: &Camera,
        at: Vec3,
        high: f32,
        reach: f32,
        (width, height): (usize, usize),
    ) -> View {
        let mut v = View::new(cam, width, height, 0.0);
        let away = 2000.0 * high;
        let focal = height as f32 / high * away;
        let narrow = v.focal / focal;
        v.tan_l *= narrow;
        v.tan_r *= narrow;
        v.tan_t *= narrow;
        v.tan_b *= narrow;
        v.eye = at - v.forward * away;
        v.near = (away - reach).max(0.01 * away);
        View { focal, away, ..v }
    }

    /// Where it looks from: the eye, or the middle of a [parallel](View::parallel) picture. Shadows, lamps and sight
    /// ranges go by it.
    pub fn stand(&self) -> Vec3 {
        if self.away == 0.0 {
            self.eye
        } else {
            self.eye + self.forward * self.away
        }
    }

    /// World point to view space (x right, y up, z depth along the view direction).
    pub fn to_view(&self, p: Vec3) -> Vec3 {
        let d = p - self.eye;
        Vec3::new(d.dot(self.right), d.dot(self.up), d.dot(self.forward))
    }

    /// Whether a box between two corners may show: false only if all of it lies behind the near
    /// plane or beyond one side of the picture.
    pub fn sees(&self, low: Vec3, high: Vec3) -> bool {
        let (middle, half) = ((low + high) * 0.5, (high - low) * 0.5);
        let at = middle - self.eye;
        // how far the box reaches over the plane through the eye with the inward normal `n`
        let over =
            |n: Vec3| at.dot(n) + n.x.abs() * half.x + n.y.abs() * half.y + n.z.abs() * half.z;
        // what rounding may hide
        let slack = 1e-5 * (1.0 + at.length() + half.length());
        let f = self.forward;
        !(over(f) < self.near - slack
            || over(self.right + f * self.tan_l) < -slack
            || over(f * self.tan_r - self.right) < -slack
            || over(f * self.tan_t - self.up) < -slack
            || over(self.up + f * self.tan_b) < -slack)
    }

    /// From where it [looks from](View::stand) to the nearest point of a box between two corners.
    pub fn distance(&self, low: Vec3, high: Vec3) -> f32 {
        let gap = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
        let e = self.stand();
        let off = Vec3::new(
            gap(e.x, low.x, high.x),
            gap(e.y, low.y, high.y),
            gap(e.z, low.z, high.z),
        );
        off.length()
    }

    /// World direction of the ray through the center of pixel (x, y).
    pub fn ray(&self, x: usize, y: usize) -> Vec3 {
        let sx = (x as f32 + 0.5 - self.cx) / self.focal;
        let sy = (self.cy - (y as f32 + 0.5)) / self.focal;
        (self.forward + self.right * sx + self.up * sy).normalized()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole pixels per world unit whatever the depth, and the middle in the middle.
    #[test]
    fn parallel_lines_stay_parallel() {
        let cam = Camera {
            yaw: 0.7,
            pitch: -0.6,
            ..Camera::default()
        };
        let at = Vec3::new(120.0, 3.0, -80.0);
        let view = View::parallel(&cam, at, 20.0, 60.0, (1920, 1080));
        assert!(view.stand().distance(at) < 0.01);
        let on = |p: Vec3| {
            let p = view.to_view(p);
            assert!(p.z > view.near);
            let per = view.focal / p.z;
            (view.cx + p.x * per, view.cy - p.y * per)
        };
        for deep in [-20.0, 0.0, 20.0] {
            for (x, y) in [(0.0, 0.0), (9.0, 9.0), (-17.0, -9.5)] {
                let p = at + view.forward * deep + view.right * x + view.up * y;
                let (sx, sy) = on(p);
                let off = (sx - 960.0 - 54.0 * x)
                    .abs()
                    .max((sy - 540.0 + 54.0 * y).abs());
                assert!(off < 0.7, "{deep} {x} {y}: {off}");
            }
        }
        assert!(view.sees(at - Vec3::splat(1.0), at + Vec3::splat(1.0)));
        let beside = at + view.right * 25.0;
        assert!(!view.sees(beside - Vec3::splat(1.0), beside + Vec3::splat(1.0)));
    }

    /// Whatever has a corner in the picture is seen, and of all others few are.
    #[test]
    fn sees_every_box_that_shows() {
        let mut s = 3u64;
        let mut r = |lo: f32, hi: f32| {
            s = knorke_types::splitmix64(s);
            lo + (hi - lo) * knorke_types::unit_f32(s)
        };
        let (mut inside, mut spared) = (0, 0);
        for _ in 0..4000 {
            let cam = Camera {
                position: Vec3::new(r(-9.0, 9.0), r(-9.0, 9.0), r(-9.0, 9.0)),
                yaw: r(-3.0, 3.0),
                pitch: r(-1.5, 1.5),
                shift_x: r(-0.3, 0.3),
                shift_y: r(-0.3, 0.3),
                ..Camera::default()
            };
            let view = View::new(&cam, 320, 200, 0.0);
            let low = Vec3::new(r(-20.0, 20.0), r(-20.0, 20.0), r(-20.0, 20.0));
            let high = low + Vec3::new(r(0.0, 3.0), r(0.0, 3.0), r(0.0, 3.0));
            let shows = (0..8).any(|k| {
                let pick = |bit: i32, a: f32, b: f32| if k & bit == 0 { a } else { b };
                let p = view.to_view(Vec3::new(
                    pick(1, low.x, high.x),
                    pick(2, low.y, high.y),
                    pick(4, low.z, high.z),
                ));
                let (x, y, _) = project_sub(view.cx, view.cy, view.focal, p);
                let on = |v: i64, size: i64| (0..=size * SUB_PIXEL).contains(&v);
                p.z >= view.near && on(x, 320) && on(y, 200)
            });
            let sees = view.sees(low, high);
            assert!(sees || !shows, "{low:?} {high:?}");
            inside += u32::from(shows);
            spared += u32::from(!sees);
        }
        assert!(inside > 200 && spared > 2500, "{inside} {spared}");
        let view = View::new(&Camera::default(), 320, 200, 0.0);
        let far = view.distance(Vec3::new(3.0, -1.0, -5.0), Vec3::new(9.0, 1.0, -4.0));
        assert_eq!(far, 5.0);
    }
}
