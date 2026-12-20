//! The yard as numbers: walls with a relief, a ring of pillars and a flat floor. The picture
//! builds its meshes from the same functions the shots are cast against, so a bullet mark
//! sits on the surface that is drawn.
//!
//! World space of `knorke-scene3d`: x east, y up, z south; the yard is centred on the origin.

use knorke_math::{Vec2, Vec3, Vec3Ext, det};

/// Distance of the wall planes from the centre.
pub const HALF: f32 = 28.0;
/// Edge length of one square wall panel.
pub const PANEL: f32 = 4.0;
/// Height of the walls; a shot above them leaves the yard.
pub const WALL_HEIGHT: f32 = 12.0;
/// Height of the pillars.
pub const PILLAR_HEIGHT: f32 = 6.0;
/// The widest a pillar gets (at its foot and head).
pub const PILLAR_REACH: f32 = 0.74;
/// The farthest the relief stands out of a wall plane.
pub const RELIEF_MAX: f32 = 0.24;
const PILLARS_PER_ROW: usize = 14;

/// The four walls by the direction they face (into the yard): north, south, west, east wall.
pub const SIDES: [Vec3; 4] = [
    Vec3::new(0.0, 0.0, 1.0),
    Vec3::new(0.0, 0.0, -1.0),
    Vec3::new(1.0, 0.0, 0.0),
    Vec3::new(-1.0, 0.0, 0.0),
];

/// The horizontal direction along a face that looks along `normal`: `tangent × up = normal`,
/// which is the winding the renderer lights from the front.
pub const fn tangent(normal: Vec3) -> Vec3 {
    Vec3::new(normal.z, 0.0, -normal.x)
}

/// How far the relief of a wall panel stands out at `(u, v)` in `0..=1`: rings around a boss in
/// the middle, flat at the rim so panels join.
pub fn relief(u: f32, v: f32) -> f32 {
    let rim = det::min(det::min(u, 1.0 - u), det::min(v, 1.0 - v));
    let r2 = (u - 0.5) * (u - 0.5) + (v - 0.5) * (v - 0.5);
    0.06 * det::min(rim * 30.0, 1.0) * (1.0 + det::cos(r2.sqrt() * 50.0))
        + 0.12 * det::exp(-r2 * 16.0)
}

/// Radius of a pillar at `angle` around it and `v` in `0..=1` up its height: flutes, rings and
/// a flare at foot and head.
pub fn pillar_radius(angle: f32, v: f32) -> f32 {
    let flare = 2.0 * v - 1.0;
    let flare = flare * flare;
    let flare = flare * flare;
    let flare = flare * flare;
    0.36 + 0.035 * det::cos(angle * 16.0)
        + 0.28 * flare * flare
        + 0.06 * det::cos(v * core::f32::consts::TAU * 8.0)
}

/// Where the pillars stand, as (x, z).
pub fn pillars() -> impl Iterator<Item = Vec2> {
    (0..PILLARS_PER_ROW).flat_map(|i| {
        let t = 3.0 * i as f32 - 19.5;
        [-23.0, 23.0]
            .into_iter()
            .flat_map(move |s| [Vec2::new(t, s), Vec2::new(s, t)])
    })
}

/// How far `p` is from the nearest solid, roughly; negative inside one. Exact enough near a
/// surface to find it by bisection.
pub fn clearance(p: Vec3) -> f32 {
    let mut c = p.y;
    for n in SIDES {
        let d = p.dot(n) + HALF;
        if d >= c {
            continue;
        }
        let out = if d < RELIEF_MAX {
            let along = (p.dot(tangent(n)) + HALF) / PANEL;
            let up = p.y / PANEL;
            relief(along - along.floor(), up - up.floor())
        } else {
            0.0
        };
        c = d - out;
    }
    if p.y < PILLAR_HEIGHT {
        for at in pillars() {
            let (x, z) = (p.x - at.x, p.z - at.y);
            let r = (x * x + z * z).sqrt();
            let surface = if r < PILLAR_REACH {
                pillar_radius(det::atan2(x, z), p.y / PILLAR_HEIGHT)
            } else {
                PILLAR_REACH
            };
            c = det::min(c, r - surface);
        }
    }
    c
}

/// The first solid on the ray `from + dir * t` (unit `dir`) with `t` in `0..=max`.
pub fn cast(from: Vec3, dir: Vec3, max: f32) -> Option<f32> {
    // Finer than the thinnest relief, so the march steps over nothing that shows.
    const STEP: f32 = 0.04;
    let mut free = 0.0;
    while free < max {
        let t = det::min(free + STEP, max);
        if clearance(from + dir * t) < 0.0 {
            let (mut lo, mut hi) = (free, t);
            for _ in 0..10 {
                let mid = 0.5 * (lo + hi);
                if clearance(from + dir * mid) < 0.0 {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            return Some(lo);
        }
        free = t;
    }
    None
}

/// The direction out of the solid at a point on its surface.
pub fn normal(p: Vec3) -> Vec3 {
    const E: f32 = 0.004;
    let d = |axis: Vec3| clearance(p + axis * E) - clearance(p - axis * E);
    Vec3::new(
        d(Vec3::new(1.0, 0.0, 0.0)),
        d(Vec3::new(0.0, 1.0, 0.0)),
        d(Vec3::new(0.0, 0.0, 1.0)),
    )
    .normalized()
}
