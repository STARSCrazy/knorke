//! Light model both 3D light paths share (3D-3 E1): sun, point lights, the falloff and flicker
//! formulas and the pick of the point lights a frame uses. The CPU light (`knorke-lighting`) and
//! the GPU light read the same definitions, so the same scene lights the same way.
//!
//! Origin: moved out of `knorke-lighting` (`model.rs`, `LightScene::pick_lights`), there from
//! pixelraum `src/light.rs` @ 81927d8 (same author, MIT OR Apache-2.0, ADR 0013).

use knorke_math::{Srgba8, Vec3};

/// Maximum number of point lights used in one frame (the nearest visible ones).
pub const MAX_LIGHTS: usize = 16;

/// Parallel light (sun or moon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Direction the light travels (need not be normalized).
    pub dir: Vec3,
    /// Colour; alpha is ignored.
    pub color: Srgba8,
    /// Strength; 0 or less = no sun.
    pub strength: f32,
    /// Cast shadows (sun shadow map).
    pub shadows: bool,
}

/// A point light (torch, lantern) with quadratic falloff to zero at `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    /// World position.
    pub pos: Vec3,
    /// Colour; alpha is ignored.
    pub color: Srgba8,
    /// Strength before flicker.
    pub strength: f32,
    /// Reach in world units; 0 or less = no light.
    pub radius: f32,
    /// Flicker amount 0..1.
    pub flicker: f32,
    /// Seed of the flicker noise.
    pub seed: u32,
    /// Cast shadows (six cube shadow maps).
    pub shadows: bool,
}

/// sRGB colour decoded to linear 0..1 per channel (table, ADR 0013 §6) times strength (may
/// exceed 1 for strength > 1); alpha is ignored.
pub fn color_scaled(c: Srgba8, strength: f32) -> [f32; 3] {
    let l = c.to_linear();
    [l.r * strength, l.g * strength, l.b * strength]
}

/// Distance falloff `(1 - (d/r)^2)^2` inside the radius, 0 outside.
pub fn falloff(d: f32, r: f32) -> f32 {
    if !(r > 0.0) || !(d < r) {
        return 0.0;
    }
    let q = d / r;
    let t = 1.0 - q * q;
    t * t
}

/// Integer hash to 0..1 (MurmurHash3 finaliser; kept, the CPU light's flicker depends on it).
fn hash01(step: i64, seed: u32) -> f32 {
    let mut h = (step as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (seed as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    knorke_types::unit_f32(h)
}

/// Deterministic flicker noise in 0..1: a hashed value per 1/12 s step, blended linearly to the next.
pub fn noise(time: f64, seed: u32) -> f32 {
    if !time.is_finite() {
        return 0.0;
    }
    let s = time * 12.0;
    let step = s.floor();
    let t = (s - step) as f32;
    let a = hash01(step as i64, seed);
    let b = hash01(step as i64 + 1, seed);
    a + (b - a) * t
}

/// Strength of a point light at `time` (seconds), flicker applied.
pub fn flickered_strength(l: &PointLight, time: f64) -> f32 {
    l.strength * (1.0 - l.flicker.clamp(0.0, 1.0) * noise(time, l.seed))
}

/// The point lights a frame uses: those that reach the visible box `(lo, hi)`, at most
/// [`MAX_LIGHTS`] nearest to `eye` (ties by smaller id), written to `out` in id order. Returns
/// how many. `lights` yields each light once with its id. No allocation.
pub fn pick_lights<'a>(
    lights: impl IntoIterator<Item = (u32, &'a PointLight)>,
    lo: Vec3,
    hi: Vec3,
    eye: Vec3,
    out: &mut [u32; MAX_LIGHTS],
) -> usize {
    let gap = |v: f32, a: f32, b: f32| {
        if v < a {
            a - v
        } else if v > b {
            v - b
        } else {
            0.0
        }
    };
    let mut picked: [(f32, u32); MAX_LIGHTS + 1] = [(0.0, 0); MAX_LIGHTS + 1];
    let mut len = 0;
    // Keep the MAX_LIGHTS nearest (ties by smaller id) without a heap allocation: insertion
    // into a sorted array, dropping the farthest when full. Same set as sorting all of them.
    let key = |a: &(f32, u32), b: &(f32, u32)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
    for (id, l) in lights {
        // sphere against box: squared distance from the centre to the box
        let (dx, dy, dz) = (
            gap(l.pos.x, lo.x, hi.x),
            gap(l.pos.y, lo.y, hi.y),
            gap(l.pos.z, lo.z, hi.z),
        );
        if !(l.radius > 0.0
            && l.strength > 0.0
            && dx * dx + dy * dy + dz * dz < l.radius * l.radius)
        {
            continue;
        }
        let v = l.pos - eye;
        let d = v.dot(v);
        let e = (if d.is_nan() { f32::INFINITY } else { d }, id);
        let mut at = len;
        while at > 0 && key(&e, &picked[at - 1]).is_lt() {
            at -= 1;
        }
        if at >= MAX_LIGHTS {
            continue;
        }
        picked.copy_within(at..len.min(MAX_LIGHTS), at + 1);
        picked[at] = e;
        len = (len + 1).min(MAX_LIGHTS);
    }
    let picked = &mut picked[..len];
    picked.sort_by_key(|p| p.1);
    for (o, p) in out.iter_mut().zip(picked.iter()) {
        *o = p.1;
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falloff_shape() {
        assert_eq!(falloff(0.0, 2.0), 1.0);
        assert_eq!(falloff(2.0, 2.0), 0.0);
        assert_eq!(falloff(3.0, 2.0), 0.0);
        assert!((falloff(1.0, 2.0) - 0.5625).abs() < 1e-6);
        assert_eq!(falloff(0.5, 0.0), 0.0);
    }

    #[test]
    fn noise_is_deterministic_and_bounded() {
        for k in 0..200 {
            let t = k as f64 * 0.037;
            let n = noise(t, 3);
            assert!((0.0..=1.0).contains(&n));
            assert_eq!(n, noise(t, 3));
        }
        // continuous across a step boundary
        assert!((noise(1.0 / 12.0 - 1e-9, 5) - noise(1.0 / 12.0, 5)).abs() < 1e-4);
        assert_ne!(noise(0.0, 1), noise(0.0, 2));
    }

    #[test]
    fn pick_keeps_the_nearest_reaching_lights_in_id_order() {
        let at = |x: f32, radius: f32| PointLight {
            pos: Vec3::new(x, 0.0, 0.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius,
            flicker: 0.0,
            seed: 0,
            shadows: false,
        };
        // Lights 0..20 at x = 1..=20 all reach the box around the origin; light 20 at x = -50 does
        // not. The 16 nearest are 0..16, given back in id order whatever order they come in.
        let mut lights: Vec<PointLight> = (1..=20).map(|x| at(x as f32, 100.0)).collect();
        lights.push(at(-50.0, 5.0));
        let mut out = [0; MAX_LIGHTS];
        let n = pick_lights(
            lights.iter().enumerate().map(|(i, l)| (i as u32, l)).rev(),
            Vec3::new(-1.0, -1.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(0.0, 0.0, 0.0),
            &mut out,
        );
        assert_eq!(n, MAX_LIGHTS);
        assert_eq!(out, std::array::from_fn(|i| i as u32));
    }
}
