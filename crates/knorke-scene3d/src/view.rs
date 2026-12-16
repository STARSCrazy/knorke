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
        }
    }

    /// World point to view space (x right, y up, z depth along the view direction).
    pub fn to_view(&self, p: Vec3) -> Vec3 {
        let d = p - self.eye;
        Vec3::new(d.dot(self.right), d.dot(self.up), d.dot(self.forward))
    }

    /// World direction of the ray through the center of pixel (x, y).
    pub fn ray(&self, x: usize, y: usize) -> Vec3 {
        let sx = (x as f32 + 0.5 - self.cx) / self.focal;
        let sy = (self.cy - (y as f32 + 0.5)) / self.focal;
        (self.forward + self.right * sx + self.up * sy).normalized()
    }
}
