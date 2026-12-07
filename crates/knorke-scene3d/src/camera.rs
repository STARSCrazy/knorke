//! Camera: position, yaw (turn), pitch (look up/down), vertical field of view.
//!
//! World axes: x east, y up, z south. Yaw 0 looks north (-z), positive yaw turns right (clockwise seen
//! from above). Positive pitch looks up.

use knorke_math::Vec3;

#[derive(Clone, Copy, Debug)]
/// A camera: position, turn, tilt, field of view, lens shift.
pub struct Camera {
    /// Eye position in world space.
    pub position: Vec3,
    /// Turn in radians (0 looks north, -z; positive turns right).
    pub yaw: f32,
    /// Tilt in radians (positive looks up).
    pub pitch: f32,
    /// Vertical field of view in degrees.
    pub fov_y: f32,
    /// Near clip distance in world units.
    pub near: f32,
    /// Lens shift: moves the projection centre (the point straight ahead) by this fraction of the image
    /// width to the right (`shift_x`) and of the image height upwards (`shift_y`). 0 = centre; +0.25 puts
    /// the horizon of a level camera a quarter of the image height above the centre. The view direction
    /// and field of view stay; the image is a crop of a larger one.
    pub shift_x: f32,
    /// Lens shift upwards as a fraction of the image height (see `shift_x`).
    pub shift_y: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::default(),
            yaw: 0.0,
            pitch: 0.0,
            fov_y: 60.0,
            near: 0.05,
            shift_x: 0.0,
            shift_y: 0.0,
        }
    }
}

impl Camera {
    /// Where `p` lies seen from above: (depth ahead along the turn, offset to the right). Pitch is
    /// ignored, so a tilting camera does not change which upright things (sprites, wall pictures)
    /// count as "too near" or "beside the view"; the host picks the limits.
    pub fn ground_offset(&self, p: Vec3) -> (f32, f32) {
        let (sy, cy) = self.yaw.sin_cos();
        let (dx, dz) = (p.x - self.position.x, p.z - self.position.z);
        (dx * sy - dz * cy, dx * cy + dz * sy)
    }

    /// The camera between `from` (t = 0) and `to` (t = 1), eased out (fast start, soft stop), for a
    /// step or a turn shown over a few frames. Yaw takes the short way round; field of view, near
    /// plane and lens shift come from `to`. The host owns the frame count and the timing.
    pub fn glide(from: &Camera, to: &Camera, t: f32) -> Camera {
        use core::f32::consts::{PI, TAU};
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let k = 1.0 - (1.0 - t) * (1.0 - t);
        let mut turn = (to.yaw - from.yaw).rem_euclid(TAU);
        if turn > PI {
            turn -= TAU;
        }
        Camera {
            position: from.position + (to.position - from.position) * k,
            yaw: from.yaw + turn * k,
            pitch: from.pitch + (to.pitch - from.pitch) * k,
            ..*to
        }
    }
}

/// Fades upright things (sprites, wall pictures) out near the camera, so nothing stands hugely
/// enlarged in the view. Hidden closer than `near` (depth ahead, seen from above), fully shown from
/// `near + fade` on, linear in between. With `flank_slope` > 0 things closer than `flank_depth`
/// are also hidden when they lie further to the side than `depth * flank_slope` (a wide lens that
/// sees beside the camera). `Default` hides nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NearFade {
    /// Depth below which a thing is hidden.
    pub near: f32,
    /// Depth over which it fades in after `near`; 0 = hard cut.
    pub fade: f32,
    /// Side limit as side offset per depth; 0 = off.
    pub flank_slope: f32,
    /// The side limit applies only closer than this depth.
    pub flank_depth: f32,
}

impl NearFade {
    /// Opacity 0..1 of a thing at `p` seen from `cam`; the host multiplies it into the alpha or
    /// leaves the thing out at 0.
    pub fn alpha(&self, cam: &Camera, p: Vec3) -> f32 {
        let (depth, side) = cam.ground_offset(p);
        if self.flank_slope > 0.0
            && depth < self.flank_depth
            && side.abs() > depth * self.flank_slope
        {
            return 0.0;
        }
        if self.fade > 0.0 {
            ((depth - self.near) / self.fade).clamp(0.0, 1.0)
        } else if depth < self.near {
            0.0
        } else {
            1.0
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::{FRAC_PI_2, PI};

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn ground_offset_follows_the_turn() {
        // Yaw 0 looks north (-z): a point to the north is ahead, one to the east is on the right.
        let cam = Camera::default();
        let (d, l) = cam.ground_offset(Vec3::new(0.0, 5.0, -2.0));
        assert!(near(d, 2.0) && near(l, 0.0));
        let (d, l) = cam.ground_offset(Vec3::new(3.0, 0.0, 0.0));
        assert!(near(d, 0.0) && near(l, 3.0));
        // Turned right to face east: east is ahead, south on the right; pitch changes nothing.
        let cam = Camera {
            yaw: FRAC_PI_2,
            pitch: 0.7,
            ..cam
        };
        let (d, l) = cam.ground_offset(Vec3::new(3.0, 0.0, 1.0));
        assert!(near(d, 3.0) && near(l, 1.0));
    }

    #[test]
    fn near_fade_hides_close_and_flank_and_fades_in() {
        let cam = Camera::default(); // looks north (-z)
        assert_eq!(
            NearFade::default().alpha(&cam, Vec3::new(0.0, 0.0, 0.0)),
            1.0
        );
        let f = NearFade {
            near: 0.5,
            fade: 1.0,
            flank_slope: 1.0,
            flank_depth: 2.0,
        };
        assert_eq!(f.alpha(&cam, Vec3::new(0.0, 0.0, -0.2)), 0.0);
        assert!(near(f.alpha(&cam, Vec3::new(0.0, 0.0, -1.0)), 0.5));
        assert_eq!(f.alpha(&cam, Vec3::new(0.0, 0.0, -3.0)), 1.0);
        // 1.8 ahead but 1.9 to the side: beyond the flank slope
        assert_eq!(f.alpha(&cam, Vec3::new(1.9, 0.0, -1.8)), 0.0);
        let hard = NearFade {
            near: 0.5,
            ..NearFade::default()
        };
        assert_eq!(hard.alpha(&cam, Vec3::new(0.0, 0.0, -0.4)), 0.0);
        assert_eq!(hard.alpha(&cam, Vec3::new(0.0, 0.0, -0.6)), 1.0);
    }

    #[test]
    fn glide_ends_on_target_eases_out_and_turns_the_short_way() {
        let from = Camera {
            yaw: PI - 0.1,
            ..Camera::default()
        };
        let to = Camera {
            position: Vec3::new(2.0, 0.0, 0.0),
            yaw: -PI + 0.1,
            fov_y: 90.0,
            ..Camera::default()
        };
        let start = Camera::glide(&from, &to, 0.0);
        assert!(near(start.position.x, 0.0) && near(start.yaw, from.yaw) && start.fov_y == 90.0);
        let end = Camera::glide(&from, &to, 1.0);
        assert!(near(end.position.x, 2.0) && near(end.yaw, PI + 0.1));
        // Halfway in time is three quarters of the way: fast start, soft stop.
        assert!(near(Camera::glide(&from, &to, 0.5).position.x, 1.5));
        assert!(near(Camera::glide(&from, &to, f32::NAN).position.x, 2.0));
    }
}
