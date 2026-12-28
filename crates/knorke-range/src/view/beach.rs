//! The picture of the beach (`crate::beach`): sand, sea and sky, and what stands on the sand.

use knorke_figure::trace::Floor;
use knorke_math::{Quat, Srgba8, Vec2, Vec3, Vec3Ext};
use knorke_render3d::{Air, AmbientOcclusion, Clouds, Environment, Exposure, Options3d, Sky};
use knorke_scene3d::particles::hash01;
use knorke_scene3d::sea::{Moment, Swell};
use knorke_scene3d::{DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Sun, Texture};
use knorke_types::Handle;

use super::play::{Round, ball, cuboid, rod, vertex};
use super::{Surface, UP, across, texture};
use crate::beach::{PALMS, PARASOLS, SEA, SLOPE, height};

/// Air in water: a bright rim, for there it mirrors, and the light from above on it.
fn bubble() -> Texture {
    texture(32, 32, |x, y| {
        let [dx, dy] = [x, y].map(|c| (c as f32 + 0.5) / 15.0 - 16.0 / 15.0);
        let far = (dx * dx + dy * dy).sqrt();
        let rim = (1.0 - ((far - 0.82) / 0.2).abs()).max(0.0);
        let spot = 1.0 - ((dx + 0.3).powi(2) + (dy + 0.4).powi(2)).sqrt() / 0.3;
        let inside = if far < 0.9 { 0.14 } else { 0.0 };
        let a = inside + 0.75 * rim + 0.9 * spot.max(0.0);
        [255, 255, 255, (255.0 * a.min(1.0)) as u8]
    })
    .smoothed()
}

/// Many fine drops in a loose heap, denser in the middle.
fn spray() -> Texture {
    const SIDE: i32 = 128;
    let mut thick = [0.0_f32; (SIDE * SIDE) as usize];
    for k in 0..420 {
        let r = |channel| hash01(7, k, channel);
        let (far, turn) = (0.47 * r(0).powf(0.8), std::f32::consts::TAU * r(1));
        let middle = [turn.cos(), turn.sin()].map(|c| (0.5 + far * c) * SIDE as f32);
        // most are mist
        let wide = 0.7 + 3.2 * r(2) * r(2) * r(2) * (1.0 - far);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let [dx, dy] = [x as f32 + 0.5 - middle[0], y as f32 + 0.5 - middle[1]];
                let near = 1.0 - (dx * dx + dy * dy).sqrt() / (wide + 0.8);
                let t = &mut thick[(y * SIDE + x) as usize];
                *t = t.max((2.0 * near).clamp(0.0, 1.0));
            }
        }
    }
    texture(SIDE as usize, SIDE as usize, |x, y| {
        let [dx, dy] = [x, y].map(|c| 2.0 * c as f32 / SIDE as f32 - 1.0);
        let haze = 0.16 * (1.0 - dx * dx - dy * dy).max(0.0);
        let a = (thick[y * SIDE as usize + x] * 0.9 + haze).min(1.0);
        [255, 255, 255, (255.0 * a) as u8]
    })
    .smoothed()
}

/// What a footprint does to the colour of the sand.
const PRESSED: Srgba8 = Srgba8::rgb(176, 166, 154);

/// The haze over the horizon, and straight up.
const HORIZON: u32 = 0xc4_dd_ee;
const ZENITH: u32 = 0x2a_66_b8;
/// Metres a tile of the sand's texture covers, and how often its ripples fit into it.
const GRAIN: f32 = 3.0;
const RIPPLES: u16 = 2;

pub(super) struct Beach {
    swell: Swell,
    /// The texture of fine drops.
    pub(super) spray: i32,
    /// The texture of a bubble.
    pub(super) bubble: i32,
    /// Each mesh with its texture, and whether both of its sides are seen.
    meshes: Vec<(Handle<Mesh>, i32, bool)>,
}

/// A number from 0 to 1 for a cell of a pattern that repeats after `n` cells.
fn cell(x: i32, y: i32, n: i32, seed: u32) -> f32 {
    let (x, y) = (x.rem_euclid(n) as u32, y.rem_euclid(n) as u32);
    let mut h = x.wrapping_mul(1_597_334_677) ^ y.wrapping_mul(3_812_015_801) ^ seed;
    h = (h ^ (h >> 15)).wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(3_266_489_917);
    ((h ^ (h >> 16)) & 0xff_ffff) as f32 / 16_777_216.0
}

/// Smooth noise over a square of `u`, `v` from 0 to 1 that repeats, `n` cells wide.
fn soft(u: f32, v: f32, n: i32, seed: u32) -> f32 {
    let (x, y) = (u * n as f32, v * n as f32);
    let (i, j) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fx, fy) = (ease(x - i), ease(y - j));
    let at = |a, b| cell(i as i32 + a, j as i32 + b, n, seed);
    let row = |b| at(0, b) + (at(1, b) - at(0, b)) * fx;
    row(0) + (row(1) - row(0)) * fy
}

const SIDE: usize = 512;

fn sand() -> Texture {
    texture(SIDE, SIDE, |x, y| {
        let (u, v) = (x as f32 / SIDE as f32, y as f32 / SIDE as f32);
        let patch = 0.6 * soft(u, v, 5, 1) + 0.4 * soft(u, v, 17, 2) - 0.5;
        let grain = cell(x as i32, y as i32, SIDE as i32, 3);
        // here and there a dark or a bright grain, or a crumb of shell
        let speck = match cell(x as i32, y as i32, SIDE as i32, 4) {
            s if s > 0.997 => 26.0,
            s if s < 0.02 => -26.0,
            _ => 0.0,
        };
        let light = 14.0 * patch + 18.0 * (grain - 0.5) + speck;
        let [r, g, b] = [226.0, 201.0, 158.0].map(|c: f32| (c + light).clamp(0.0, 255.0) as u8);
        [r, g, b, 255]
    })
    .smoothed()
}

/// The slopes of ripples the wind blew, dents and grains, as a normal map.
fn sand_relief() -> Texture {
    let high = |x: i32, y: i32| {
        let (u, v) = (x as f32 / SIDE as f32, y as f32 / SIDE as f32);
        let bend = 0.10 * soft(u, v, 4, 5) + 0.03 * soft(u, v, 11, 6);
        let turns = (9.0 * v + 2.0 * u + 9.0 * bend) * std::f32::consts::TAU;
        let ripple = 0.5 + 0.5 * (turns + 0.6 * turns.sin()).sin();
        let much = 0.3 + 0.7 * soft(u, v, 3, 7);
        3.6 * ripple * much
            + 6.0 * soft(u, v, 9, 8)
            + 2.2 * soft(u, v, 41, 9)
            + 0.7 * cell(x, y, SIDE as i32, 10)
    };
    texture(SIDE, SIDE, |x, y| {
        let (x, y) = (x as i32, y as i32);
        let dx = high(x + 1, y) - high(x - 1, y);
        let dy = high(x, y + 1) - high(x, y - 1);
        let n = Vec3::new(-0.42 * dx, 0.42 * dy, 1.0).normalized();
        let [r, g, b] = n
            .to_array()
            .map(|c| ((c * 0.5 + 0.5) * 255.0).round() as u8);
        [r, g, b, 255]
    })
    .smoothed()
}

/// The ground from the dunes down to where the water is too deep to see it: finest where one walks.
fn ground() -> Round {
    // metres from the middle for line `i` of `n`, further apart outwards
    let spread = |i: i32, near: f32, grows: f32| {
        let t = i as f32;
        near * t * (1.0 + (t.abs() * grows).powi(3))
    };
    let xs: Vec<f32> = (-110..=110).map(|i| spread(i, 0.7, 0.0165)).collect();
    let zs: Vec<f32> = (-95..=95).map(|i| 4.0 + spread(i, 0.55, 0.0135)).collect();
    let point = |x: f32, z: f32| {
        let at = Vec2::new(x, z);
        let e = 0.4;
        let (dx, dz) = (Vec2::new(e, 0.0), Vec2::new(0.0, e));
        let n = Vec3::new(
            height(at - dx) - height(at + dx),
            2.0 * e,
            height(at - dz) - height(at + dz),
        );
        let p = Vec3::new(x, height(at), z);
        (vertex(p, x / GRAIN, z / GRAIN), n.normalized())
    };
    let mut out = Round::new();
    for z in zs.windows(2) {
        for x in xs.windows(2) {
            let [a, b, c, d] = [
                point(x[0], z[1]),
                point(x[1], z[1]),
                point(x[1], z[0]),
                point(x[0], z[0]),
            ];
            out.extend([a, c, b, a, d, c]);
        }
    }
    out
}

/// A leaf blade as a triangle on both sides: from `root` to `tip`, `wide` across at its middle.
fn blade(out: &mut Round, root: Vec3, tip: Vec3, wide: Vec3, u: f32) {
    let middle = root + (tip - root) * 0.35;
    let n = (tip - root).cross(wide).normalized();
    let n = if n.y < 0.0 { n * -1.0 } else { n };
    // light comes through from the other side too
    let n = (n + UP).normalized();
    let at = |p: Vec3, v: f32| (vertex(p, u, v), n);
    let (a, b) = (at(root, 0.02), at(middle + wide, 0.4));
    let (c, d) = (at(tip, 0.98), at(middle - wide, 0.4));
    out.extend([a, b, c, a, c, d]);
}

/// Palm `i`: trunk and leaves.
fn palm(i: usize, foot: Vec2, trunk: &mut Round, leaves: &mut Round) {
    let r = |k: i32| cell(i as i32, k, 1 << 20, 77);
    let foot = Vec3::new(foot.x, height(foot) - 0.3, foot.y);
    let tall = 6.2 + 2.2 * r(0);
    let lean = r(1) * std::f32::consts::TAU;
    let lean = Vec3::new(lean.cos(), 0.0, 0.7 * lean.sin() - 0.5) * (1.2 + 1.3 * r(2));
    let along = |t: f32| foot + UP * (tall * t) + lean * (t * t);
    const RINGS: usize = 26;
    for k in 0..RINGS {
        let (a, b) = (k as f32 / RINGS as f32, (k + 1) as f32 / RINGS as f32);
        // each ring a little wider at its top, as the stubs of old leaves leave it
        let wide = 0.19 - 0.08 * a + 0.12 * (-9.0 * a).exp();
        rod(
            trunk,
            [along(a), along(b + 0.01)],
            wide,
            [0.0, 0.0, 1.0, 1.0],
        );
    }
    let top = along(1.0);
    for k in 0..3 {
        let a = 2.1 * k as f32 + r(3);
        ball(
            trunk,
            top + Vec3::new(0.2 * a.cos(), -0.22, 0.2 * a.sin()),
            Quat::IDENTITY,
            0.13,
            0.0,
        );
    }
    const FRONDS: i32 = 17;
    for k in 0..FRONDS {
        let turn = (k as f32 + 0.6 * r(10 + k)) * 2.399_963;
        let way = Vec3::new(turn.cos(), 0.0, turn.sin());
        // the young ones stand up, the old ones hang
        let age = k as f32 / FRONDS as f32;
        let (long, rise) = (2.6 + 0.8 * r(40 + k), 1.5 - 1.9 * age);
        let falls = 1.5 + 0.9 * age;
        let rib =
            |t: f32| top + way * (long * t * (1.0 - 0.18 * t)) + UP * (rise * t - falls * t * t);
        let side = way.cross(UP);
        const LEAFLETS: usize = 34;
        for j in 0..LEAFLETS {
            let t = 0.10 + 0.90 * j as f32 / LEAFLETS as f32;
            let root = rib(t);
            let ahead = (rib(t + 0.02) - root).normalized();
            let size = 0.72 * (std::f32::consts::PI * (0.12 + 0.84 * t)).sin().powf(0.7);
            for s in [-1.0, 1.0] {
                let droop = 0.28 + 0.3 * age + 0.1 * r(100 + 40 * k + j as i32);
                let tip = root + (side * s + ahead * 0.75 - UP * droop) * size;
                blade(leaves, root, tip, ahead * 0.028, 0.2 + 0.6 * age);
            }
        }
        for j in 0..8 {
            let t = |j: i32| j as f32 / 8.0;
            let wide = 0.022 * (1.0 - 0.8 * t(j));
            rod(
                leaves,
                [rib(t(j)), rib(t(j + 1))],
                wide,
                [0.9, 0.1, 0.95, 0.2],
            );
        }
    }
}

/// Tufts of grass on the dunes.
fn grass(leaves: &mut Round) {
    for i in 0..1500 {
        let r = |k: i32| cell(i, k, 1 << 20, 91);
        let at = Vec2::new(120.0 * (r(0) - 0.5), 18.0 + 32.0 * r(1));
        // thicker the higher, in patches
        let grows = 0.35 * (height(at) - 1.6) + 1.6 * (soft(at.x / 60.0, at.y / 60.0, 8, 92) - 0.5);
        if grows < 0.6 * r(2) {
            continue;
        }
        let foot = Vec3::new(at.x, height(at) - 0.03, at.y);
        for k in 0..16 {
            let turn = std::f32::consts::TAU * r(10 + k);
            let way = Vec3::new(turn.cos(), 0.0, turn.sin());
            let long = 0.35 + 0.45 * r(30 + k);
            // bent by the wind from the sea
            let bend = way * 0.45 + Vec3::new(0.12, 0.0, 0.35);
            let root = foot + way * (0.10 * r(50 + k));
            let side = way.cross(UP) * 0.007;
            blade(
                leaves,
                root,
                root + (UP + bend) * long,
                side,
                0.62 + 0.35 * r(70 + k),
            );
        }
    }
}

/// A parasol over a towel.
fn parasol(foot: Vec2, pole: &mut Round, cloth: &mut Round, towel: &mut Round) {
    let foot = Vec3::new(foot.x, height(foot), foot.y);
    let up = Vec3::new(0.16, 1.0, 0.05).normalized();
    let top = foot + up * 2.25;
    rod(
        pole,
        [foot - up * 0.3, top + up * 0.08],
        0.018,
        [0.0, 0.0, 1.0, 1.0],
    );
    let (a, b) = across(up);
    const SIDES: usize = 40;
    const DOWN: usize = 5;
    let point = |i: usize, j: usize| {
        let turn = i as f32 / SIDES as f32 * std::f32::consts::TAU;
        let t = j as f32 / DOWN as f32;
        // the cloth hangs in between eight ribs
        let sag = 0.05 * t * (4.0 * turn).sin().abs();
        let out = (a * turn.cos() + b * turn.sin()) * (1.15 * t);
        let p = top + out - up * (0.42 * t * t + 0.06 * t + sag);
        let n = (up + out * 0.55).normalized();
        (vertex(p, i as f32 / SIDES as f32, t), n)
    };
    for i in 0..SIDES {
        for j in 0..DOWN {
            let [a, b, c, d] =
                [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| point(i, j));
            cloth.extend([a, c, b, a, d, c]);
        }
    }
    // lies on the slope, a little askew
    let turn = Quat::from_axis_angle(UP, 0.25)
        * Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), SLOPE.atan());
    let at = Vec2::new(foot.x - 0.9, foot.z - 0.3);
    let at = Vec3::new(at.x, height(at) + 0.012, at.y);
    cuboid(towel, at, turn, Vec3::new(0.45, 0.012, 0.95), |_, _| {
        [0.0, 0.0, 1.0, 1.0]
    });
}

/// Stripes of these colours along u.
fn stripes(n: usize, colors: [[u8; 3]; 2]) -> Texture {
    texture(256, 32, |x, y| {
        let [r, g, b] = colors[x * n / 256 % 2];
        let weave = ((x + y) % 2 * 6) as u8;
        [r - weave, g - weave, b - weave, 255]
    })
    .smoothed()
}

impl Beach {
    pub(super) fn new(scene: &mut Scene3d) -> Self {
        let mut meshes = Vec::new();
        let relief = scene.textures.add(sand_relief());
        let sand = scene.textures.add(sand());
        scene.textures.set_relief(sand, Some((relief, RIPPLES)));
        let mut add = |scene: &mut Scene3d, shape: Round, texture: i32, both: bool| {
            let mesh = scene.meshes.insert(Mesh::default());
            if let Some(m) = scene.meshes.get_mut(mesh) {
                m.set_round(shape);
            }
            meshes.push((mesh, texture, both));
        };
        add(scene, ground(), sand, false);
        let (mut trunk, mut leaves) = (Round::new(), Round::new());
        for (i, &at) in PALMS.iter().enumerate() {
            palm(i, at, &mut trunk, &mut leaves);
        }
        grass(&mut leaves);
        let bark = texture(32, 64, |x, y| {
            let k = (24.0 * cell(x as i32, y as i32 / 5, 64, 20)) as u8 + (y / 4) as u8;
            [116 + k, 98 + k, 76 + k, 255]
        });
        let leaf = texture(64, 32, |x, y| {
            // old ones are yellower
            let old = x as f32 / 63.0;
            let k = 1.0 - 0.25 * y as f32 / 31.0;
            [(66.0 + 74.0 * old) * k, (112.0 + 8.0 * old) * k, 34.0 * k]
                .map(|c| c as u8)
                .into_iter()
                .chain([255])
                .collect::<Vec<_>>()
                .try_into()
                .unwrap_or([255; 4])
        });
        let bark = scene.textures.add(bark.smoothed());
        let leaf = scene.textures.add(leaf.smoothed());
        let sheen = Surface {
            roughness: 0.55,
            ..Surface::default()
        };
        scene.textures.set_surface(leaf, Some(sheen));
        add(scene, trunk, bark, false);
        add(scene, leaves, leaf, true);
        let (mut pole, mut cloth, mut towel) = (Round::new(), Round::new(), Round::new());
        for at in PARASOLS {
            parasol(at, &mut pole, &mut cloth, &mut towel);
        }
        let white = scene
            .textures
            .add(texture(4, 4, |_, _| [232, 230, 224, 255]));
        let red = scene
            .textures
            .add(stripes(8, [[206, 54, 44], [240, 236, 226]]));
        let blue = scene
            .textures
            .add(stripes(11, [[38, 112, 170], [236, 232, 220]]));
        add(scene, pole, white, false);
        add(scene, cloth, red, true);
        add(scene, towel, blue, false);
        let mut toy = Round::new();
        let at = Vec2::new(2.6, 6.4);
        let up = Vec3::new(at.x, height(at) + 0.17, at.y);
        ball(
            &mut toy,
            up,
            Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.3).normalized(), 0.8),
            0.18,
            0.0,
        );
        add(scene, toy, red, false);
        Self {
            meshes,
            swell: Swell::new(SEA.wind, SEA.to),
            spray: scene.textures.add(spray()),
            bubble: scene.textures.add(bubble()),
        }
    }

    /// The sea at `time` seconds.
    pub(super) fn sea(&self, time: f64) -> Moment {
        Moment::new(&SEA, &self.swell, time)
    }

    /// What is where the figure steps.
    pub(super) fn floor(sea: &Moment) -> impl Fn(Vec2) -> Floor {
        move |at| {
            let (ground, water) = (height(at), sea.at(at));
            Floor {
                ground,
                water: water.level.max(ground + water.sheet),
                soft: Some(PRESSED),
            }
        }
    }

    pub(super) fn draw(&self, list: &mut DrawList) {
        for &(mesh, texture, both) in &self.meshes {
            let mut how = MeshDraw::new(texture, 1.0, false);
            how.cull = !both;
            list.push(DrawItem::Mesh(mesh, how));
        }
    }

    /// Noon over open water in place of the yard's light: high sun, a wide sky, clear air.
    pub(super) fn light(options: &mut Options3d, scene: &mut Scene3d) {
        options.background = Srgba8::from_rgb_u32(HORIZON);
        options
            .look
            .set_sky_gradient(Srgba8::from_rgb_u32(ZENITH), 50.0);
        options.environment = Some(Environment {
            zenith: Srgba8::from_rgb_u32(0x78_a6_e0),
            horizon: Srgba8::from_rgb_u32(HORIZON),
            // the bright sand throws much of it back
            ground: Srgba8::from_rgb_u32(0xc8_ac_80),
            strength: 0.62,
        });
        options.probe = None;
        options.mist = None;
        // the sand is one wide plane; shade only close to what stands on it
        options.ambient_occlusion = options
            .ambient_occlusion
            .map(|a| AmbientOcclusion { radius: 0.6, ..a });
        options.exposure = options.exposure.map(|_| Exposure {
            factor: (1.0, 1.0),
            ..super::View::EXPOSURE
        });
        options.sea = Some(SEA);
        options.sky = Some(Sky {
            air: Some(Air::default()),
            thick: Some(Clouds {
                cover: 0.35,
                ..Clouds::default()
            }),
            ..Sky::default()
        });
        scene.lights.sun = Some(Sun {
            // over the sea to the right: its glitter lies on the water
            dir: Vec3::new(-0.52, -0.62, 0.58),
            color: Srgba8::from_rgb_u32(0xff_f0_d6),
            strength: 1.2,
            shadows: true,
            ..Default::default()
        });
        scene.lights.ambient = (Srgba8::WHITE, 0.4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beach::SHORE;
    use crate::beach::off;

    #[test]
    fn the_sea_meets_the_sand_where_the_figure_walks() {
        for i in 0..200 {
            let at = Vec2::new(i as f32 * 1.7 - 170.0, 14.0 - i as f32 * 0.4);
            assert!((SHORE.off(at) - off(at)).abs() < 1e-3, "{at:?}");
            // as far up as the water runs, and all the way out
            if off(at) > -9.0 {
                assert!((SHORE.ground(at) - height(at)).abs() < 1e-3, "{at:?}");
            }
        }
    }
}
