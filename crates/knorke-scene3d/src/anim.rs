//! Frame timing of animated textures: fixed frame rates, "choppy" on purpose.

/// Animation frame for a fixed frame rate ("choppy" on purpose): which of `count` frames shows at `time`.
pub fn anim_frame(time: f64, fps: f32, count: u32) -> u32 {
    if count == 0 || fps <= 0.0 || !time.is_finite() {
        return 0;
    }
    ((time * fps as f64).floor() as i64).rem_euclid(count as i64) as u32
}

/// Round a time down to the frame grid of `fps`.
pub fn quantize_time(time: f64, fps: f32) -> f64 {
    if fps <= 0.0 {
        return time;
    }
    (time * fps as f64).floor() / fps as f64
}
