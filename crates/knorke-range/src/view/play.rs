//! The picture of the playground's bodies, water, heat and air.

use knorke_figure::body::SLIME;
use knorke_math::{Quat, Srgba8, Vec3, Vec3Ext};
use knorke_physics::{Axis3, BodyHandle, D3, Puddle, Shape3};
use knorke_scene3d::blend::{BLEND_ADD, BLEND_ALPHA};
use knorke_scene3d::particles::{PARTICLE_ADDITIVE, PARTICLE_EMISSIVE, hash01};
use knorke_scene3d::{
    Burst, DrawItem, DrawList, Mesh, MeshDraw, Particle, Scene3d, Skin, Stain, Texture, Vertex,
};
use knorke_types::Handle;

use super::{Surface, UP, across, texture};
use crate::play::{
    BLOWER, DROP, HEAT, Look, POOL, Play, Ring, SLIME_AT, SLIME_POOL, Shown, ZONES, seen,
    slime_ground,
};
use crate::{DT, TICKS_PER_SECOND};

/// Most burnt patches at a time.
const SOOT: usize = 24;

pub(super) type Round = Vec<(Vertex, Vec3)>;

/// What a material looks like: its texture, roughness and how much of a metal it is.
fn material(look: Look) -> (Texture, f32, f32) {
    let grain = |x: usize, y: usize| ((x * 31 + y * 57 + x * y * 3) % 11) as u8;
    let plain = |[r, g, b]: [u8; 3]| {
        texture(64, 64, move |x, y| {
            let k = grain(x, y);
            [r + k, g + k, b + k, 255]
        })
    };
    let framed = |[r, g, b]: [u8; 3], edge: [u8; 3]| {
        texture(64, 64, move |x, y| {
            let k = grain(x, y);
            let out = x.min(y).min(63 - x).min(63 - y) < 3;
            let [r, g, b] = if out { edge } else { [r + k, g + k, b + k] };
            [r, g, b, 255]
        })
    };
    match look {
        Look::Wood => (super::planks(), 0.7, 0.0),
        Look::Brick => (framed([172, 84, 58], [120, 62, 46]), 0.9, 0.0),
        Look::Stone => (framed([176, 172, 160], [138, 134, 124]), 0.8, 0.0),
        Look::Metal => (framed([128, 134, 142], [92, 98, 106]), 0.35, 0.8),
        Look::Iron => (plain([62, 64, 70]), 0.3, 0.9),
        Look::Ice => (framed([176, 216, 236], [214, 238, 244]), 0.08, 0.0),
        Look::Rubber => (plain([44, 46, 52]), 0.95, 0.0),
        Look::Beach => {
            let colors = [
                [232, 228, 216],
                [46, 120, 200],
                [232, 228, 216],
                [226, 170, 40],
            ];
            let t = texture(64, 64, move |x, _| {
                let [r, g, b] = colors[x / 8 % 4];
                [r, g, b, 255]
            });
            (t, 0.4, 0.0)
        }
        Look::Red => (plain([188, 44, 38]), 0.5, 0.0),
        Look::Charge => {
            let t = texture(64, 64, |x, y| {
                let [r, g, b] = if !(20..44).contains(&y) {
                    [190, 38, 30]
                } else if (x + y) / 8 % 2 == 0 {
                    [236, 190, 30]
                } else {
                    [30, 28, 28]
                };
                [r, g, b, 255]
            });
            (t.smoothed(), 0.5, 0.0)
        }
        Look::Rope => (plain([150, 122, 80]), 0.9, 0.0),
        // paint, glass, tyres and lamps, a quarter each
        Look::Car => {
            let t = texture(64, 64, |x, y| match (x < 32, y < 32) {
                (true, true) => [38, 92, 150, 255],
                (false, true) => [26, 32, 38, 255],
                (true, false) => [24, 24, 26, 255],
                (false, false) => [250, 246, 226, 255],
            });
            (t, 0.25, 0.2)
        }
    }
}

/// How something hot glows along u, from not at all to white; below that a laser's light.
fn embers() -> Texture {
    texture(64, 8, |x, y| {
        let t = x as f32 / 63.0;
        let part = |from: f32| ((t - from) * 2.0).clamp(0.0, 1.0);
        let [r, g, b] = [part(0.0), part(0.3), part(0.6)].map(|v| (255.0 * v) as u8);
        if y < 4 {
            [r, g, b, 255]
        } else {
            [255, 40, 30, 255]
        }
    })
}

/// A box around `at` with these half sizes, turned by `turn`; `uv` gives the texture's place
/// for a face so wide and high.
pub(super) fn cuboid(
    out: &mut Round,
    at: Vec3,
    turn: Quat,
    half: Vec3,
    uv: impl Fn(f32, f32) -> [f32; 4],
) {
    let (x, y, z) = (
        Vec3::new(half.x, 0.0, 0.0),
        Vec3::new(0.0, half.y, 0.0),
        Vec3::new(0.0, 0.0, half.z),
    );
    // u × v points out
    for (u, v, n) in [
        (x, y, z),
        (x * -1.0, y, z * -1.0),
        (z * -1.0, y, x),
        (z, y, x * -1.0),
        (x, z * -1.0, y),
        (x, z, y * -1.0),
    ] {
        let normal = turn.rotate(n.normalized());
        let [u0, v0, u1, v1] = uv(2.0 * u.length(), 2.0 * v.length());
        let corner = |a: f32, b: f32| {
            let p = at + turn.rotate(n + u * a + v * b);
            let (u, v) = (if a < 0.0 { u0 } else { u1 }, if b < 0.0 { v0 } else { v1 });
            (vertex(p, u, v), normal)
        };
        let [a, b, c, d] =
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| corner(a, b));
        out.extend([a, c, b, a, d, c]);
    }
}

pub(super) fn vertex(p: Vec3, u: f32, v: f32) -> Vertex {
    Vertex {
        x: p.x,
        y: p.y,
        z: p.z,
        u,
        v,
    }
}

/// A ball, drawn out by `long` up and down: a capsule.
pub(super) fn ball(out: &mut Round, at: Vec3, turn: Quat, radius: f32, long: f32) {
    const ROUND: usize = 20;
    const HIGH: usize = 12;
    let point = |i: usize, j: usize| {
        let (u, v) = (i as f32 / ROUND as f32, j as f32 / HIGH as f32);
        let (s, c) = (u * core::f32::consts::TAU).sin_cos();
        let (h, r) = ((v - 0.5) * core::f32::consts::PI).sin_cos();
        let n = Vec3::new(s * r, h, c * r);
        let off = if 2 * j < HIGH { -long } else { long };
        let p = at + turn.rotate(n * radius + UP * off);
        (vertex(p, u, v), turn.rotate(n))
    };
    for j in 0..HIGH {
        for i in 0..ROUND {
            let [a, b, c, d] =
                [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| point(i, j));
            out.extend([a, c, b, a, d, c]);
        }
    }
}

/// A plain ball.
pub(super) fn globe(at: Vec3, radius: f32) -> Round {
    let mut out = Round::new();
    ball(&mut out, at, Quat::IDENTITY, radius, 0.0);
    out
}

/// A rod from `a` to `b`.
pub(super) fn rod(out: &mut Round, [a, b]: [Vec3; 2], wide: f32, uv: [f32; 4]) {
    let way = b - a;
    let long = way.length();
    if long < 1e-3 {
        return;
    }
    let way = way * (1.0 / long);
    let axis = across(way).0;
    // any two ways across it do
    let turn = Quat::from_axis_angle(
        if way.y.abs() > 0.9999 {
            axis
        } else {
            UP.cross(way).normalized()
        },
        way.y.clamp(-1.0, 1.0).acos(),
    );
    let half = Vec3::new(wide, 0.5 * long, wide);
    cuboid(out, (a + b) * 0.5, turn, half, |_, _| uv);
}

/// A round piece of a jet from `a` to `b`, so wide at each end; `v` runs along it.
fn tube(out: &mut Round, [a, b]: [Vec3; 2], wide: [f32; 2], v: [f32; 2]) {
    const ROUND: usize = 10;
    let way = b - a;
    if way.length() < 1e-4 {
        return;
    }
    let (x, y) = across(way.normalized());
    let point = |i: usize, end: usize| {
        let turn = i as f32 / ROUND as f32;
        let (sin, cos) = (turn * core::f32::consts::TAU).sin_cos();
        let n = x * cos + y * sin;
        (vertex([a, b][end] + n * wide[end], turn, v[end]), n)
    };
    for i in 0..ROUND {
        let [p, q, r, s] = [(i, 0), (i + 1, 0), (i + 1, 1), (i, 1)].map(|(i, end)| point(i, end));
        out.extend([p, r, q, p, s, r]);
    }
}

/// The lance along its points, with a round tip: squeezed in the ring it is in, and thicker right
/// before it. Or the `slime` on it.
fn lance(out: &mut Round, points: &[(Vec3, [f32; 2])], ring: Option<&Ring>, slime: bool) {
    const ROUND: usize = 16;
    const FINE: usize = 8;
    let last = points.len() - 1;
    // a round line through the points (Catmull-Rom)
    let line: Vec<_> = (0..=last * FINE)
        .map(|k| {
            let (i, t) = ((k / FINE).min(last - 1), k as f32 / FINE as f32);
            let t = t - i as f32;
            let [a, b, c, d] =
                [i.saturating_sub(1), i, i + 1, (i + 2).min(last)].map(|i| points[i].0);
            let bend =
                (a * 2.0 - b * 5.0 + c * 4.0 - d) * t + (b * 3.0 - a - c * 3.0 + d) * (t * t);
            let p = b + (c - a + bend) * (0.5 * t);
            let [wide, film] =
                [0, 1].map(|k| points[i].1[k] + (points[i + 1].1[k] - points[i].1[k]) * t);
            let wide = ring.map_or(wide, |r| {
                let far = (p - r.at).dot(r.way);
                let off = (-far).max(far - r.deep).max(0.0) / (1.4 * points[0].1[0]);
                let free = (off.min(1.0) * off.min(1.0)) * (3.0 - 2.0 * off.min(1.0));
                let swells = 0.12 * (-(off - 1.2) * (off - 1.2) * 3.0).exp();
                r.radius + (wide * (1.0 + swells) - r.radius) * free
            });
            (p, wide, film)
        })
        .collect();
    let last = line.len() - 1;
    let point = |i: usize, k: usize| {
        let way = line[(i + 1).min(last)].0 - line[i.saturating_sub(1)].0;
        let (x, y) = across(way.normalized());
        let turn = k as f32 / ROUND as f32;
        let (sin, cos) = (turn * core::f32::consts::TAU).sin_cos();
        let n = x * cos + y * sin;
        let (p, wide, film) = line[i];
        let wide = if slime {
            wide + coat(film, p, turn, n.y)
        } else {
            wide
        };
        (vertex(p + n * wide, turn, 0.1 * i as f32 / FINE as f32), n)
    };
    for i in 0..last {
        // where there is none there is no skin either
        if slime && line[i].2.max(line[i + 1].2) < 1.0e-4 {
            continue;
        }
        for k in 0..ROUND {
            let [p, q, r, s] =
                [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)].map(|(i, k)| point(i, k));
            out.extend([p, r, q, p, s, r]);
        }
    }
    for (p, wide, film) in [line[0], line[last]] {
        if !slime {
            ball(out, p, Quat::IDENTITY, wide, 0.0);
        } else if film > 3.0e-4 {
            ball(out, p, Quat::IDENTITY, wide + coat(film, p, 0.0, 0.0), 0.0);
        }
    }
}

/// How far the skin of a `film` of slime is off what it is on: in lumps, thicker below, where it
/// gathers, and below the surface where there is next to none. Shown twice as thick as it is.
fn coat(film: f32, at: Vec3, turn: f32, up: f32) -> f32 {
    let along = 38.0 * (at.x + at.y + at.z);
    let lumps = (along + 6.3 * turn).sin() + (1.7 * along - 12.6 * turn).sin();
    2.0 * film * (1.0 + 0.3 * lumps - 0.5 * up) - 0.0004
}

/// The slime a ring wears at one of its ends and in its hole, thicker below.
fn slimy_ring(out: &mut Round, ring: &Ring, end: bool) {
    const ROUND: usize = 28;
    let share = (ring.film / 0.0015).min(1.0);
    if share < 0.05 {
        return;
    }
    let (at, way) = if end {
        (ring.at + ring.way * ring.deep, ring.way * -1.0)
    } else {
        (ring.at, ring.way)
    };
    let (wide, big) = (ring.radius, ring.size / 0.06);
    let (x, y) = across(way);
    let line = [
        (1.0, -0.002),
        (0.75, 0.004),
        (0.4, 0.006),
        (0.12, 0.004),
        (-0.05, -0.004),
    ];
    let point = |i: usize, k: usize| {
        let turn = k as f32 / ROUND as f32;
        let (sin, cos) = (turn * core::f32::consts::TAU).sin_cos();
        let side = x * cos + y * sin;
        let uneven = 1.0 + 0.2 * (18.85 * turn).sin() + 0.12 * (31.4 * turn + 1.0).sin();
        // how far it covers the lip, and how high that is there
        let far = 0.036 * big * share * uneven * (1.0 - 0.45 * side.y);
        let place = |i: usize| {
            let (r, up) = line[i];
            let r = wide + r * far;
            let off = (r - wide) / big - 0.024;
            (r, (0.018 - 9.0 * off * off) * big + up)
        };
        let (a, b) = (
            place(i.saturating_sub(1)),
            place((i + 1).min(line.len() - 1)),
        );
        let n = side * (b.1 - a.1) - way * (a.0 - b.0);
        let (r, up) = place(i);
        (
            vertex(at + side * r - way * up, turn, r * 4.0),
            n.normalized(),
        )
    };
    for i in 0..line.len() - 1 {
        for k in 0..ROUND {
            let [p, q, r, s] =
                [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)].map(|(i, k)| point(i, k));
            out.extend([p, q, r, p, r, s]);
        }
    }
}

/// The ring of rubber around the dark mouth of a hole, at one of its ends. The lance in it
/// stretches it and draws it along. The ring is the `red` part, the dark is not.
fn ring(out: &mut Round, ring: &Ring, end: bool, red: bool) {
    const ROUND: usize = 28;
    // from the wall over the lip to the hole: how wide, how far out
    let (at, way) = if end {
        (ring.at + ring.way * ring.deep, ring.way * -1.0)
    } else {
        (ring.at, ring.way)
    };
    let (wide, pull, big) = (ring.radius, ring.pull.unwrap_or(0.0), ring.size / 0.06);
    let lip = 0.012 * if end { -pull } else { pull };
    let line = [
        (0.075, 0.0),
        (0.07, 0.012),
        (0.055, 0.018 - 0.4 * lip),
        (wide / big + 0.016, 0.014 - lip),
        (wide / big, 0.008 - 0.4 * lip),
        (0.0, 0.003),
    ]
    .map(|(r, up)| (r * big, up * big));
    let (x, y) = across(way);
    let point = |i: usize, k: usize| {
        let turn = k as f32 / ROUND as f32;
        let (sin, cos) = (turn * core::f32::consts::TAU).sin_cos();
        let side = x * cos + y * sin;
        let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
        let n = side * (b.1 - a.1) - way * (a.0 - b.0);
        let (r, up) = line[i];
        (
            vertex(at + side * r - way * up, turn, r * 4.0),
            n.normalized(),
        )
    };
    let part = if red {
        0..line.len() - 2
    } else {
        line.len() - 2..line.len() - 1
    };
    for i in part {
        for k in 0..ROUND {
            let [p, q, r, s] =
                [(i, k), (i, k + 1), (i + 1, k + 1), (i + 1, k)].map(|(i, k)| point(i, k));
            out.extend([p, q, r, p, r, s]);
        }
    }
}

/// Slime that lies or sticks: a heap with a round rim, stretched to where it has crept.
fn heap(out: &mut Round, p: &Puddle) {
    const ROUND: u32 = 32;
    /// How far out and how high each ring is.
    const RINGS: [(f32, f32); 5] = [
        (0.0, 1.0),
        (0.6, 0.94),
        (0.85, 0.72),
        (0.96, 0.38),
        (1.0, 0.0),
    ];
    let (at, normal, run) = (seen(p.at), seen(p.normal), seen(p.run));
    let high = (1.4 * p.deep()).clamp(0.002, 0.03);
    let (a, b) = across(normal);
    let point = |k: u32, ring: usize| {
        let angle = core::f32::consts::TAU * (k % ROUND) as f32 / ROUND as f32;
        let (sin, cos) = angle.sin_cos();
        let out = a * cos + b * sin;
        let (far, up) = RINGS[ring];
        // it runs down in tongues, some faster
        let ahead = out.dot(run) / run.length().max(1.0e-4) * far;
        let share = (0.5 + 0.8 * ahead).clamp(0.0, 1.0);
        let tongue = 1.0 - 0.2 * far * (0.5 - 0.5 * (4.0 * angle + 9.0 * at.x).sin());
        let end = run * (share * tongue);
        let uneven = 0.92 + 0.07 * (3.0 * angle).sin() + 0.05 * (5.0 * angle).cos();
        // it is thicker where it creeps to
        let up = up * high * (0.7 + 0.3 * share);
        let place = at + end + out * (p.radius * uneven * far) + normal * (up + 0.002);
        // steep at the rim, flat inside
        let tilt = [0.0, 0.12, 0.45, 1.1, 2.2][ring];
        let (u, v) = (
            2.0 * (place.x + 0.5 * place.y),
            2.0 * (place.z + 0.5 * place.y),
        );
        // its skin is never quite even
        let bumps = a * (9.0 * u).sin() + b * (11.0 * v + 3.0 * u).sin();
        let n = normal + out * tilt + bumps * 0.1;
        (vertex(place, u, v), n.normalized())
    };
    for ring in 0..RINGS.len() - 1 {
        for k in 0..ROUND {
            let [p, q, r, s] = [(k, ring), (k + 1, ring), (k + 1, ring + 1), (k, ring + 1)]
                .map(|(k, i)| point(k, i));
            out.extend([p, r, q, p, s, r]);
        }
    }
}

/// The slime on its slopes and in its pool, of its depths there.
fn slopes(out: &mut Round, depths: &[f32]) {
    let (top, [nx, nz]) = SLIME_AT;
    let size = |i: usize| i as f32 * DROP;
    let point = |i: usize, j: usize| {
        let (mut deep, mut high, mut n) = (0.0, 0.0, 0.0);
        for z in j.saturating_sub(1)..(j + 1).min(nz) {
            for x in i.saturating_sub(1)..(i + 1).min(nx) {
                let d = depths[z * nx + x];
                let ground = slime_ground(size(x) + 0.5 * DROP, size(z) + 0.5 * DROP);
                (deep, high, n) = (deep + d, high + ground + d, n + 1.0);
            }
        }
        // on a slope along its ground, in the pool level over the steps
        let level = (SLIME_POOL[0]..=SLIME_POOL[1]).contains(&size(j));
        let y = if level {
            high / n
        } else {
            slime_ground(0.0, size(j)) + deep / n
        };
        top + Vec3::new(size(i), y, -size(j))
    };
    let round = |i: usize, j: usize| {
        let (a, b) = (point(i.saturating_sub(1), j), point((i + 1).min(nx), j));
        let (c, d) = (point(i, j.saturating_sub(1)), point(i, (j + 1).min(nz)));
        let p = point(i, j);
        (
            vertex(p, 2.0 * p.x, 2.0 * (p.z + p.y)),
            (b - a).cross(d - c).normalized(),
        )
    };
    let all: Vec<_> = (0..=nz)
        .flat_map(|j| (0..=nx).map(move |i| (i, j)))
        .map(|(i, j)| round(i, j))
        .collect();
    for j in 0..nz {
        for i in 0..nx {
            let [a, b, c, d] = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)]
                .map(|(i, j)| all[j * (nx + 1) + i]);
            out.extend([a, c, b, a, d, c]);
        }
    }
}

/// The whole texture on what is small, more of them on what is large.
fn tiles(w: f32, h: f32) -> [f32; 4] {
    [0.0, 0.0, w.round().max(1.0), h.round().max(1.0)]
}

/// A small car around its box: hull, cabin, wheels and lamps. It drives along x.
fn car(out: &mut Round, at: Vec3, turn: Quat, half: Vec3) {
    let quarter = |x: f32, y: f32| move |_, _| [x + 0.1, y + 0.1, x + 0.4, y + 0.4];
    let mut part = |p: Vec3, roll: Quat, size: Vec3, [x, y]: [f32; 2]| {
        cuboid(out, at + turn.rotate(p), turn * roll, size, quarter(x, y));
    };
    let (paint, glass, tyre, lamp) = ([0.0, 0.0], [0.5, 0.0], [0.0, 0.5], [0.5, 0.5]);
    let (v, flat) = (Vec3::new, Quat::IDENTITY);
    let (x, y, z) = (half.x, half.y, half.z);
    part(v(0.0, 0.1, 0.0), flat, v(x, y - 0.1, z), paint);
    part(v(-0.35, y + 0.22, 0.0), flat, v(0.95, 0.22, z - 0.1), glass);
    part(v(-0.4, y + 0.47, 0.0), flat, v(0.85, 0.03, z - 0.08), paint);
    for side in [-1.0, 1.0] {
        part(
            v(x, 0.12, side * (z - 0.2)),
            flat,
            v(0.02, 0.08, 0.13),
            lamp,
        );
        for end in [-1.15, 1.15] {
            let wheel = v(end, 0.3 - y, side * (z - 0.08));
            // boxes turned against each other are round enough
            for k in 0..4 {
                let angle = core::f32::consts::FRAC_PI_8 * k as f32;
                let roll = Quat::from_axis_angle(v(0.0, 0.0, 1.0), angle);
                part(wheel, roll, v(0.24, 0.24, 0.1), tyre);
            }
        }
    }
}

/// The body with its middle at `at`.
fn body(out: &mut Round, b: &Shown<'_>, at: Vec3, turn: Quat) {
    match *b.shape {
        Shape3::Sphere { radius } => ball(out, at, turn, radius, 0.0),
        Shape3::Capsule {
            axis,
            half_height,
            radius,
        } => {
            let quarter = core::f32::consts::FRAC_PI_2;
            let lies = match axis {
                Axis3::X => Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), quarter),
                Axis3::Y => Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), quarter),
                Axis3::Z => Quat::IDENTITY,
            };
            ball(out, at, turn * lies, radius, half_height);
        }
        Shape3::Cuboid { half } => {
            let half = Vec3::new(half.x, half.z, half.y);
            if b.prop.look == Look::Car {
                car(out, at, turn, half);
            } else {
                cuboid(out, at, turn, half, tiles);
            }
        }
        Shape3::Cup(cup) => {
            for (p, half) in cup.parts() {
                let part = at + turn.rotate(Vec3::new(p.x, p.z, -p.y));
                let half = Vec3::new(half.x, half.z, half.y);
                cuboid(out, part, turn, half, |_, _| [0.0, 0.0, 1.0, 1.0]);
            }
        }
    }
}

/// How brightly something of so many kelvin glows, 0 to 1.
fn glows(kelvin: f32) -> f32 {
    ((kelvin - HEAT[0] - 60.0) / 600.0).clamp(0.0, 1.0)
}

/// The bodies of one material that move: a mesh of all where each hangs on a joint of its own,
/// so that a picture only moves the joints.
struct Moving {
    bodies: Vec<BodyHandle<D3>>,
    /// Around the origin, and in place.
    meshes: [Handle<Mesh>; 2],
}

impl Moving {
    fn new(scene: &mut Scene3d) -> Self {
        let body = scene.meshes.insert(Mesh::default());
        let posed = scene.meshes.insert(Mesh::posed(body));
        Self {
            bodies: Vec::new(),
            meshes: [body, posed],
        }
    }

    fn show<'a>(
        &mut self,
        scene: &mut Scene3d,
        out: &mut Round,
        shown: impl Iterator<Item = Shown<'a>> + Clone,
    ) {
        if !shown.clone().map(|b| b.id).eq(self.bodies.iter().copied()) {
            self.bodies.clear();
            let mut joints = Vec::new();
            for (i, b) in shown.clone().enumerate() {
                self.bodies.push(b.id);
                body(out, &b, Vec3::default(), Quat::IDENTITY);
                joints.resize(out.len(), [i as u16, 0, 0, 0]);
            }
            let weights = vec![[1.0, 0.0, 0.0, 0.0]; joints.len()];
            for mesh in self.meshes {
                scene.meshes.remove(mesh);
            }
            let (verts, normals): (Vec<_>, Vec<_>) = out.drain(..).unzip();
            let mesh = Mesh::new(&verts).with_vertex_normals(normals);
            let mesh = scene
                .meshes
                .insert(mesh.with_skin(Skin::new(joints, weights)));
            self.meshes = [mesh, scene.meshes.insert(Mesh::posed(mesh))];
        }
        let posed = scene.meshes.get_mut(self.meshes[1]).expect("moving bodies");
        posed.set_pose(shown.map(|b| {
            let (q, t) = (b.turn, b.at);
            [[q.x, q.y, q.z, q.w], [t.x, t.y, t.z, 0.0]]
        }));
    }
}

/// Meshes and textures for a playground.
pub(super) struct Stations {
    looks: Vec<(Look, i32)>,
    /// Per look what stands, and its ropes.
    meshes: Vec<[Handle<Mesh>; 2]>,
    moving: Vec<Moving>,
    embers: (i32, Handle<Mesh>),
    water: (i32, Handle<Mesh>),
    /// Water in a jet, white with air, and what stands on the ground.
    foam: (i32, Handle<Mesh>),
    puddles: (i32, Handle<Mesh>),
    /// Slime in the air and wherever it lies.
    slime: (i32, Handle<Mesh>),
    signs: Vec<(i32, Handle<Mesh>)>,
    /// Textures of a glow, which is added, and of a drop.
    soft: [i32; 2],
    stands: bool,
    scratch: Round,
    heights: Vec<f32>,
    drops: Vec<(Vec3, f32)>,
    soot: Vec<Stain>,
    /// The tick of the last splash, what still flies of them, and how many there were.
    splashed: u32,
    bursts: Vec<(Burst, bool)>,
    count: u32,
    /// Drops and mist of the jets: where, how large, how opaque.
    spray: Vec<(Vec3, f32, f32)>,
    /// The same of slime.
    blobs: Vec<(Vec3, f32, f32)>,
    blasts: Vec<(Vec3, f32)>,
    beam: Vec3,
    wind: Vec3,
    eye: Vec3,
}

impl Stations {
    /// A sign is where it stands, which way it looks
    /// and what is on it.
    pub(super) fn new(scene: &mut Scene3d, signs: Vec<(Vec3, f32, Texture)>) -> Self {
        // Steps in opacity show (`StepAlpha` in the shaders), so a glow fades in its colour.
        let round = |x: usize, y: usize| {
            let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
            (1.0 - (dx * dx + dy * dy).sqrt() / 31.5).clamp(0.0, 1.0)
        };
        let soft = scene.textures.add(texture(64, 64, |x, y| {
            let v = (255.0 * round(x, y)) as u8;
            [v, v, v, 255]
        }));
        let drop = scene.textures.add(texture(64, 64, |x, y| {
            [255, 255, 255, if round(x, y) > 0.1 { 255 } else { 0 }]
        }));
        let mut add = |(t, roughness, metallic): (Texture, f32, f32)| {
            let id = scene.textures.add(t);
            let surface = Surface {
                roughness,
                metallic,
                ..Surface::default()
            };
            scene.textures.set_surface(id, Some(surface));
            id
        };
        let looks: Vec<_> = (Look::ALL.into_iter())
            .map(|look| (look, add(material(look))))
            .collect();
        let water = texture(4, 4, |_, _| [38, 104, 132, 255]);
        let water = add((water, 0.05, 0.0));
        let streaks = texture(32, 32, |x, y| {
            // streaks along v
            let fine = hash01(5, x as i64, 0) * 46.0;
            let k = (fine + hash01(6, (x / 3 * 40 + y / 7) as i64, 1) * 24.0) as u8;
            [168 + k, 184 + k, 185 + k, 255]
        });
        let foam = add((streaks.smoothed(), 0.12, 0.0));
        let puddle = add((texture(4, 4, |_, _| [52, 60, 66, 255]), 0.04, 0.0));
        let Srgba8 { r, g, b, a } = SLIME;
        let lumps = texture(64, 64, |x, y| {
            let [x, y] = [x, y].map(|v| v as f32 * core::f32::consts::TAU / 64.0);
            let k =
                0.9 + 0.08 * (2.0 * x + 1.6 * (y + 1.0).sin()).sin() * (y + 1.3 * x.sin()).cos();
            let [r, g, b] = [r, g, b].map(|c| (f32::from(c) * k) as u8);
            [r, g, b, a]
        });
        let slime = add((lumps.smoothed(), 0.12, 0.0));
        let embers = add((embers(), 1.0, 0.0));
        let mut boards = Vec::new();
        for (at, yaw, t) in signs {
            let turn = Quat::from_axis_angle(UP, yaw);
            let board = at + UP * 1.35;
            let mut out = Round::new();
            // only its front has the text
            let half = Vec3::new(0.8, 0.32, 0.02);
            cuboid(&mut out, board, turn, half, |_, _| [0.0, 1.0, 1.0, 0.0]);
            for (v, _) in &mut out[6..] {
                (v.u, v.v) = (0.01, 0.01);
            }
            let post = board - UP * 0.68 - turn.rotate(Vec3::new(0.0, 0.0, 0.05));
            let half = Vec3::new(0.04, 0.68, 0.03);
            cuboid(&mut out, post, turn, half, |_, _| [0.01; 4]);
            boards.push((add((t, 0.8, 0.0)), out));
        }
        let moving = looks.iter().map(|_| Moving::new(scene)).collect();
        let mut mesh = |verts: Round| {
            let mut mesh = Mesh::default();
            mesh.set_round(verts);
            scene.meshes.insert(mesh)
        };
        Self {
            meshes: (looks.iter())
                .map(|_| [mesh(Vec::new()), mesh(Vec::new())])
                .collect(),
            looks,
            moving,
            embers: (embers, mesh(Vec::new())),
            water: (water, mesh(Vec::new())),
            foam: (foam, mesh(Vec::new())),
            puddles: (puddle, mesh(Vec::new())),
            slime: (slime, mesh(Vec::new())),
            signs: (boards.into_iter())
                .map(|(t, out)| (t, mesh(out)))
                .collect(),
            soft: [soft, drop],
            stands: false,
            scratch: Vec::new(),
            heights: Vec::new(),
            drops: Vec::new(),
            soot: Vec::new(),
            splashed: 0,
            bursts: Vec::new(),
            count: 0,
            spray: Vec::new(),
            blobs: Vec::new(),
            blasts: Vec::new(),
            beam: Vec3::default(),
            wind: Vec3::default(),
            eye: Vec3::default(),
        }
    }

    /// Takes over what `play` looks like now.
    pub(super) fn show(&mut self, scene: &mut Scene3d, play: &Play, alpha: f32) {
        let out = &mut self.scratch;
        let all: Vec<_> = play.bodies(alpha).collect();
        for (i, (look, _)) in self.looks.iter().enumerate() {
            let own = |still| {
                let of = move |b: &Shown<'_>| b.prop.look == *look && b.still == still;
                all.iter().copied().filter(of)
            };
            let [stands, ropes] = self.meshes[i];
            if !self.stands {
                for b in own(true) {
                    body(out, &b, b.at, b.turn);
                }
                let mesh = scene.meshes.get_mut(stands).expect("what stands");
                mesh.set_round(out.drain(..));
            }
            if *look == Look::Red {
                for i in [0, 1] {
                    let points: Vec<_> = play.lance(i).collect();
                    let ring = play.lance_in(i).and_then(|i| play.holes().nth(i));
                    lance(out, &points, ring.as_ref(), false);
                }
            }
            // red rings, the dark in them of what the tyres are
            if matches!(look, Look::Red | Look::Rubber) {
                for r in play.holes() {
                    for end in [false, true] {
                        ring(out, &r, end, *look == Look::Red);
                    }
                }
            }
            for (ends, _) in play.ropes().filter(|r| r.1 == *look) {
                rod(out, ends, 0.022, [0.0, 0.0, 0.2, 1.0]);
            }
            let mesh = scene.meshes.get_mut(ropes).expect("ropes");
            mesh.set_round(out.drain(..));
            self.moving[i].show(scene, out, own(false));
        }
        self.stands = true;

        for b in &all {
            let glow = b.prop.heat.map_or(0.0, |h| glows(h.kelvin()));
            if glow > 0.0 {
                let from = out.len();
                body(out, b, b.at, b.turn);
                for (v, n) in &mut out[from..] {
                    (v.u, v.v) = (glow, 0.2);
                    (v.x, v.y, v.z) = (v.x + 0.004 * n.x, v.y + 0.004 * n.y, v.z + 0.004 * n.z);
                }
            }
        }
        // where it has been through a lamp glows over the hole
        for Ring { at, way, size, .. } in play.holes().filter(|r| r.done) {
            let from = out.len();
            ball(
                out,
                at + UP * (0.06 + 1.33 * size) - way * 0.02,
                Quat::IDENTITY,
                0.03,
                0.0,
            );
            for (v, _) in &mut out[from..] {
                (v.u, v.v) = (0.9, 0.2);
            }
        }
        let beam = play.beam();
        self.beam = beam[1];
        rod(out, beam, 0.012, [0.5, 0.8, 0.5, 0.8]);
        let mesh = scene.meshes.get_mut(self.embers.1).expect("embers");
        mesh.set_round(out.drain(..));

        play.water(&mut self.heights);
        let (low, [nx, nz, _]) = POOL;
        let heights = &self.heights;
        // between cells the mean of those around that hold water
        let point = |i: usize, j: usize| {
            let (mut sum, mut n) = (0.0, 0.0);
            for z in j.saturating_sub(1)..(j + 1).min(nz) {
                for x in i.saturating_sub(1)..(i + 1).min(nx) {
                    let h = heights[z * nx + x];
                    if h > 0.0 {
                        (sum, n) = (sum + h, n + 1.0);
                    }
                }
            }
            let high = if n > 0.0 { sum / n } else { 0.0 };
            low + Vec3::new(i as f32 * DROP, high, j as f32 * DROP)
        };
        let round = |i: usize, j: usize| {
            let (a, b) = (point(i.saturating_sub(1), j), point((i + 1).min(nx), j));
            let (c, d) = (point(i, j.saturating_sub(1)), point(i, (j + 1).min(nz)));
            let n = (d - c).cross(b - a).normalized();
            (vertex(point(i, j), 0.5, 0.5), n)
        };
        for j in 0..nz {
            for i in 0..nx {
                if heights[j * nx + i] > 0.0 {
                    let [a, b, c, d] =
                        [(i, j + 1), (i + 1, j + 1), (i + 1, j), (i, j)].map(|(i, j)| round(i, j));
                    out.extend([a, c, b, a, d, c]);
                }
            }
        }
        for [a, b, c, d] in play.cups() {
            let [a, b, c, d] = [a, b, c, d].map(|p| (vertex(p, 0.5, 0.5), UP));
            out.extend([a, c, b, a, d, c]);
        }
        let mesh = scene.meshes.get_mut(self.water.1).expect("water");
        mesh.set_round(out.drain(..));
        self.spray.clear();
        self.blobs.clear();
        self.jets(play, alpha, false);
        let mesh = scene.meshes.get_mut(self.foam.1).expect("foam");
        mesh.set_round(self.scratch.drain(..));
        self.lying(play);
        let mesh = scene.meshes.get_mut(self.puddles.1).expect("puddles");
        mesh.set_round(self.scratch.drain(..));
        self.jets(play, alpha, true);
        for p in play.jets()[1].puddles() {
            heap(&mut self.scratch, p);
        }
        let rings: Vec<_> = play.holes().collect();
        for r in &rings {
            for end in [false, true] {
                slimy_ring(&mut self.scratch, r, end);
            }
        }
        for i in [0, 1] {
            let points: Vec<_> = play.lance(i).collect();
            let ring = play.lance_in(i).map(|i| &rings[i]);
            lance(&mut self.scratch, &points, ring, true);
        }
        slopes(&mut self.scratch, play.slime());
        let mesh = scene.meshes.get_mut(self.slime.1).expect("slime");
        mesh.set_round(self.scratch.drain(..));
        self.splashes(play, alpha);

        self.drops.clear();
        self.drops.extend(play.drops());
        self.blasts.clear();
        self.blasts.extend(play.blasts());
        for &(at, _) in self.blasts.iter().filter(|(at, _)| at.y < 1.2) {
            // soot on the ground, thin enough that it leaves the shoes alone
            let at = Vec3::new(at.x, 0.0, at.z);
            if self.soot.iter().all(|s| s.at != at) {
                if self.soot.len() == SOOT {
                    self.soot.remove(0);
                }
                self.soot.push(Stain {
                    at,
                    radius: 1.1,
                    normal: UP,
                    depth: 0.03,
                    color: Srgba8::rgb(48, 44, 42),
                    soft: 0.9,
                    ragged: 0.6,
                    ..Stain::default()
                });
            }
        }
        scene.stains.clear();
        scene.stains.extend(&self.soot);
        // wet ground is darker, a little beyond the water that stands on it
        scene
            .stains
            .extend(play.jets()[0].puddles().iter().map(|p| {
                let wet = (p.deep() / 0.0005).clamp(0.0, 1.0);
                let dark = |v: f32| (255.0 - (255.0 - v) * wet) as u8;
                Stain {
                    at: seen(p.at),
                    radius: 1.15 * p.radius + 0.02,
                    normal: seen(p.normal),
                    depth: 0.03,
                    color: Srgba8::rgb(dark(158.0), dark(162.0), dark(168.0)),
                    soft: 0.25,
                    ragged: 0.35,
                    ..Stain::default()
                }
            }));
        self.wind = play.air(UP * 3.0);
    }

    /// The jets of water or of `slime`: what hangs together goes to the mesh in `scratch`, the
    /// rest to `spray`.
    fn jets(&mut self, play: &Play, alpha: f32, slime: bool) {
        let out = &mut self.scratch;
        let slugs = play.jets()[usize::from(slime)].slugs();
        let nozzle = play.nozzle().filter(|_| play.slimes() == slime);
        let back = DT * (1.0 - alpha);
        let at = |s: &knorke_physics::Slug| seen(s.at - s.speed * back);
        let r = |n: u32, k: u32, c: u32| hash01(n, i64::from(k), c) - 0.5;
        // how wide a jet is drawn there, no thinner than one sees it: air blows it up and tears it
        let wide = |s: &knorke_physics::Slug| {
            let lumps = if slime { 0.7 } else { 0.0 };
            let uneven = 1.0 + (0.5 * s.broken().sqrt() + lumps) * r(s.number, 9, 5);
            let left = (1.0 - s.broken() / 0.95).max(0.0).sqrt();
            let least = if slime { 0.016 } else { 0.005 };
            s.width.max(least) * (0.5 + 1.6 * s.broken()) * uneven * left
        };
        for (i, s) in slugs.iter().enumerate() {
            let (p, broken) = (at(s), s.broken());
            // to the one shot after it
            let next = slugs.get(i + 1).filter(|n| n.number == s.number + 1);
            let from = match (next, nozzle) {
                (Some(n), _) => at(n),
                (None, Some((mouth, _, _))) if i + 1 == slugs.len() => mouth,
                _ => p - seen(s.speed) * DT,
            };
            if broken < 0.95 {
                let start = next.map_or(0.5 * s.width.max(0.005), wide);
                let v = s.number % 64;
                tube(
                    out,
                    [from, p],
                    [start, wide(s)],
                    [v + 1, v].map(|v| v as f32),
                );
            }
            let few = (s.volume * 1.0e6).cbrt();
            for k in 0..(broken * (4.0 + 3.0 * few)) as u32 {
                let off = Vec3::new(r(s.number, k, 0), r(s.number, k, 1), r(s.number, k, 2));
                let along = r(s.number, k, 3) + 0.5;
                let around = 6.0 * s.width * (0.3 + broken) + 0.012 * s.way * broken;
                let size = (0.6 * s.width).clamp(0.006, 0.03) * (0.6 + 0.8 * along);
                let place = p + (from - p) * along + off * around;
                self.spray.push((place, size, 0.8));
            }
            if s.width > 0.015 && broken > 0.2 {
                // a strong jet drags mist along
                self.spray.push((p, 0.25 + 0.5 * broken, 0.16 * broken));
            }
        }
        if let Some((mouth, way, spray)) = nozzle {
            let wide = 0.5 * spray.jet().map_or(0.0, |j| j.width());
            tube(out, [mouth - way * 0.03, mouth], [wide; 2], [0.0, 0.1]);
        }
    }

    /// What sprays off where the jets hit.
    fn splashes(&mut self, play: &Play, alpha: f32) {
        let tick = play.ticks();
        let now = f64::from(tick) * f64::from(DT) - f64::from(DT * (1.0 - alpha));
        self.bursts
            .retain(|(b, _)| !b.over(now) && b.born <= now + 1.0);
        if tick != self.splashed {
            self.splashed = tick;
            let all = [false, true].into_iter();
            let all = all.flat_map(|slime| play.splashes(slime).map(move |s| (s, slime)));
            for ((at, normal, impulse, volume, _), slime) in all {
                self.count = self.count.wrapping_add(1);
                // a jet hits in every tick: each third shows
                if !self.count.is_multiple_of(3) {
                    continue;
                }
                let much = (volume * 1.0e6).cbrt();
                // most of it runs along the surface, some comes back
                let fast = impulse.length() / (1000.0 * volume);
                let slide = (impulse - normal * impulse.dot(normal)) * (1.0 / (1000.0 * volume));
                // slime: a few blobs that do not get far
                let (few, large, lame) = if slime {
                    (0.15, 2.2, 0.45)
                } else {
                    (1.0, 1.0, 1.0)
                };
                let burst = Burst {
                    at: at + normal * 0.02,
                    wide: 0.01 + 0.006 * much,
                    speed: (slide * 0.25 + normal * (0.08 * fast + 0.4) + UP * 0.5) * lame,
                    loose: (0.4 + 0.12 * fast) * lame,
                    drops: (few * (6.0 + 9.0 * much)).ceil() as u32,
                    size: large * (0.005 + 0.0022 * much),
                    born: now,
                    seed: self.count,
                };
                self.bursts.push((burst, slime));
            }
        }
        for (b, slime) in &self.bursts {
            let to = if *slime {
                &mut self.blobs
            } else {
                &mut self.spray
            };
            to.extend(b.drops(now));
        }
    }

    /// The puddles, into the mesh in `scratch`.
    fn lying(&mut self, play: &Play) {
        let out = &mut self.scratch;
        for p in play.jets()[0].puddles() {
            if p.deep() < 0.0006 {
                continue;
            }
            // uneven like the stain under it, and always the same
            let (middle, normal) = (seen(p.at) + UP * 0.004, seen(p.normal));
            let (a, b) = across(normal);
            const ROUND: u32 = 28;
            let rim = |k: u32| {
                let angle = core::f32::consts::TAU * (k % ROUND) as f32 / ROUND as f32;
                let far =
                    p.radius * (0.92 + 0.07 * (3.0 * angle).sin() + 0.05 * (5.0 * angle).cos());
                let (sin, cos) = angle.sin_cos();
                (vertex(middle + (a * cos + b * sin) * far, 0.5, 0.5), normal)
            };
            for k in 0..ROUND {
                out.extend([(vertex(middle, 0.5, 0.5), normal), rim(k), rim(k + 1)]);
            }
        }
    }

    /// The newest blast: where, and how far it has got.
    pub(super) fn blast(&self) -> Option<(Vec3, f32)> {
        self.blasts.last().copied()
    }

    pub(super) fn draw(&mut self, list: &mut DrawList, eye: Vec3, now: f32) {
        self.eye = eye;
        for (i, (_, texture)) in self.looks.iter().enumerate() {
            let [stands, ropes] = self.meshes[i];
            for mesh in [stands, ropes, self.moving[i].meshes[1]] {
                list.push(DrawItem::Mesh(mesh, MeshDraw::new(*texture, 1.0, true)));
            }
        }
        for (texture, mesh) in &self.signs {
            list.push(DrawItem::Mesh(*mesh, MeshDraw::new(*texture, 1.0, true)));
        }
        let sheer = |texture, light, alpha, blend| MeshDraw {
            cast: false,
            alpha,
            blend,
            ..MeshDraw::new(texture, light, true)
        };
        let water = sheer(self.water.0, 1.0, 0.72, BLEND_ALPHA);
        list.push(DrawItem::Mesh(self.water.1, water));
        let foam = sheer(self.foam.0, 1.0, 0.62, BLEND_ALPHA);
        list.push(DrawItem::Mesh(self.foam.1, foam));
        let puddles = sheer(self.puddles.0, 1.0, 0.3, BLEND_ALPHA);
        list.push(DrawItem::Mesh(self.puddles.1, puddles));
        let slime = MeshDraw::new(self.slime.0, 1.0, false);
        list.push(DrawItem::Mesh(self.slime.1, slime));
        let embers = sheer(self.embers.0, 2.5, 1.0, BLEND_ADD);
        list.push(DrawItem::Mesh(self.embers.1, embers));
        self.air(list, now / TICKS_PER_SECOND as f32);
    }

    /// Fire, mist, sparks, drops and dust in the wind, `t` seconds in.
    fn air(&self, list: &mut DrawList, t: f32) {
        let [soft, drop] = self.soft;
        // light, `bright` from 0 to 1
        let mut put = |position, size, color: u32, bright: f32| {
            let c = Srgba8::from_rgb_u32(color);
            let [r, g, b] = [c.r, c.g, c.b].map(|v| (f32::from(v) * bright.sqrt()) as u8);
            list.push(DrawItem::Particle(Particle {
                position,
                size,
                color: Srgba8::new(r, g, b, 255),
                texture: soft,
                flags: PARTICLE_EMISSIVE | PARTICLE_ADDITIVE,
                alpha: 1.0,
            }));
        };
        // The `k`-th of particles that come again and again: its age, 0 to 1, and a number
        // that changes each time.
        let again = |k: u32, life: f32| {
            let at = t / life + hash01(7, i64::from(k), 0);
            (at.fract(), at as u32)
        };
        let r = |round: u32, k: u32, c: u32| hash01(round, i64::from(k), c) - 0.5;
        let [fire, cold] = ZONES;
        for k in 0..110 {
            let (age, n) = again(k, 0.9);
            let narrow = 1.0 - 0.6 * age;
            let off = Vec3::new(1.5 * r(n, k, 1) * narrow, 0.0, 1.5 * r(n, k, 2) * narrow);
            let at = fire.0 + off + UP * (1.7 * age - 0.25);
            let color = [0xff_d0_60, 0xff_90_28, 0xd8_40_10][(age * 2.99) as usize];
            put(at, 0.75 * (1.0 - 0.6 * age), color, 0.5 * (1.0 - age));
        }
        for k in 0..36 {
            let (age, n) = again(k, 4.0);
            let off = Vec3::new(2.6 * r(n, k, 1), 0.5 * age - 0.2, 2.6 * r(n, k, 2));
            let see = 0.07 * (4.0 * age * (1.0 - age));
            put(cold.0 + off, 1.6, 0xc8_e4_ff, see);
        }
        let (mouth, speed, reach, wide) = BLOWER;
        for k in 0..40 {
            let (age, n) = again(k, 2.0 * reach / speed);
            let off = Vec3::new(1.6 * wide * r(n, k, 1), 0.0, 1.6 * wide * r(n, k, 2));
            let at = mouth + off + UP * (reach * age * (1.5 - 0.5 * age));
            put(at, 0.12, 0xe8_f0_ff, 0.5 * (1.0 - age));
        }
        if self.wind.length() > 0.5 {
            // specks that drift through a box around the eye
            for k in 0..90 {
                let far = 14.0;
                let put_in = |v: f32, eye: f32| eye + far * ((v - eye) / far + 0.5).fract_up();
                let own = |c| far * (r(3, k, c) + 0.5);
                let at = self.wind * t;
                let p = Vec3::new(
                    put_in(own(1) + at.x, self.eye.x),
                    0.3 + 3.5 * (r(3, k, 3) + 0.5) + 0.2 * (t + own(2)).sin(),
                    put_in(own(2) + at.z, self.eye.z),
                );
                put(p, 0.09, 0xff_f4_d8, 0.6);
            }
        }
        put(self.beam, 0.35, 0xff_50_30, 0.9);
        for (seed, (at, far)) in self.blasts.iter().enumerate() {
            let left = 1.0 - far;
            put(*at, 1.5 + 6.0 * far, 0xff_c0_60, 0.9 * left);
            put(*at, 1.0 + 2.0 * far, 0xff_f4_d0, left);
            let seed = seed as u32 + (at.x * 64.0) as i32 as u32;
            for k in 0..60 {
                let way = Vec3::new(r(seed, k, 1), r(seed, k, 2) + 0.3, r(seed, k, 3));
                let p = *at + way * (9.0 * far * (1.5 - 0.5 * far));
                put(p, 0.22 * left + 0.03, 0xff_a0_30, left);
            }
        }
        for &(position, size, alpha) in &self.spray {
            // mist is soft and is added, drops have an edge
            let mist = size > 0.2;
            let v = if mist { alpha } else { 1.0 };
            let [r, g, b] = [214.0, 230.0, 240.0].map(|c| (c * v) as u8);
            list.push(DrawItem::Particle(Particle {
                position,
                size,
                color: Srgba8::new(r, g, b, 255),
                texture: if mist { soft } else { drop },
                flags: PARTICLE_EMISSIVE | if mist { PARTICLE_ADDITIVE } else { 0 },
                alpha: if mist { 1.0 } else { alpha },
            }));
        }
        for &(position, size, alpha) in &self.blobs {
            list.push(DrawItem::Particle(Particle {
                position,
                size,
                color: SLIME,
                texture: drop,
                flags: 0,
                alpha: if alpha > 0.5 { 1.0 } else { alpha },
            }));
        }
        for (at, volume) in &self.drops {
            list.push(DrawItem::Particle(Particle {
                position: *at,
                size: volume.cbrt().clamp(0.02, 0.1),
                color: Srgba8::from_rgb_u32(0xb8_dc_ee),
                texture: drop,
                flags: PARTICLE_EMISSIVE,
                alpha: 0.7,
            }));
        }
    }
}

trait Wrap {
    /// 0 to 1, also below 0, off its middle by half.
    fn fract_up(self) -> f32;
}

impl Wrap for f32 {
    fn fract_up(self) -> f32 {
        self - self.floor() - 0.5
    }
}
