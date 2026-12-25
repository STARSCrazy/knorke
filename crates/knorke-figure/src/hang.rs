//! Tight tops as cloth wears: a file gives them as a second skin. Here they get finer, span the
//! hollows of the body, fall from the widest place, and lie in a few soft folds.

use std::collections::BTreeMap;

use knorke_assets::{MeshPart, Rig, RigJoint, Surface};
use knorke_math::{Vec3, Vec3Ext, det};

/// Rows of the grid around the body, and their height in metres.
const ROW: f32 = 0.01;
const TURNS: usize = 72;
/// Cloth stands off the body by no more than this, in metres.
const MOST: f32 = 0.2;
/// How fast it comes back to the body below a wide place, in metres per metre: cloth without
/// stretch, and cloth that clings.
const FALL: [f32; 2] = [0.1, 1.2];
/// Deepest fold, in metres.
const FOLD: f32 = 0.007;

/// What the joints of a top say about a point of it.
pub(crate) struct Joints {
    /// Hangs on the trunk; else on an arm.
    pub trunk: Vec<bool>,
}

impl Joints {
    pub(crate) fn of(rig: &Rig) -> Self {
        const TRUNK: [&str; 5] = ["pelvis", "spine", "breast", "neck", "clavicle"];
        let on = |j: &RigJoint| TRUNK.iter().any(|t| j.name.starts_with(t));
        Self {
            trunk: rig.joints.iter().map(on).collect(),
        }
    }
}

/// Lets a tight top hang. Below `belt` it is tucked in and stays as it is.
/// `stretch` 0 falls straight, 1 lies on the body again below each wide place.
pub(crate) fn hang(part: &mut MeshPart, joints: &Joints, stretch: f32, belt: Option<f32>) {
    let stretch = stretch.clamp(0.0, 1.0);
    for _ in 0..2 {
        finer(part);
    }
    let Some(skin) = &part.skin else { return };
    let trunk: Vec<f32> = (skin.joints.iter().zip(&skin.weights))
        .map(|(j, w)| {
            let on = j
                .iter()
                .zip(w)
                .filter(|(j, _)| joints.trunk[usize::from(**j)]);
            on.map(|(_, w)| w).sum::<f32>().clamp(0.0, 1.0)
        })
        .collect();
    let loose = |y: f32| belt.map_or(1.0, |b| smooth((y - b - 0.04) / 0.12));
    let mut points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
    let same = welded(&points);
    let normals = normals_of(&points, &part.indices, &same);
    let high = points.iter().map(|p| p.y).fold(f32::MIN, det::max);
    if let Some(around) = Around::new(&points, &trunk, stretch) {
        for (p, &on) in points.iter_mut().zip(&trunk) {
            let (out, far) = around.off(*p);
            // at the sides hang the arms
            let room = 0.35 + 0.65 * out.z.abs();
            // the collar lies on the neck
            let free = smooth((high - 0.07 - p.y) / 0.1) * loose(p.y);
            *p += out * (far * room * smooth(on * 1.5 - 0.5) * free);
        }
    }
    let low = points.iter().map(|p| p.y).fold(f32::MAX, det::min);
    for ((p, n), &on) in points.iter_mut().zip(&normals).zip(&trunk) {
        *p += *n * (folds(*p, low) * (1.0 - stretch) * on * loose(p.y));
    }
    let normals = normals_of(&points, &part.indices, &same);
    part.positions = points.iter().map(|p| [p.x, p.y, p.z]).collect();
    part.normals = Some(normals.iter().map(|n| [n.x, n.y, n.z]).collect());
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// For each point the first at the same place: a seam of the picture is none of the cloth.
fn welded(points: &[Vec3]) -> Vec<u32> {
    let key = |i: u32| {
        let p = points[i as usize];
        [p.x, p.y, p.z].map(|x| (x * 2e4).round() as i32)
    };
    let mut order: Vec<_> = (0..points.len() as u32).map(|i| (key(i), i)).collect();
    order.sort_unstable();
    let mut first = vec![0; points.len()];
    let mut last = 0;
    for (k, &(key, i)) in order.iter().enumerate() {
        if k == 0 || order[k - 1].0 != key {
            last = i;
        }
        first[i as usize] = last;
    }
    first
}

fn normals_of(points: &[Vec3], indices: &[u32], welded: &[u32]) -> Vec<Vec3> {
    let mut sums = vec![Vec3::default(); points.len()];
    for t in indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let n = (b - a).cross(c - a);
        for i in t {
            let sum = &mut sums[welded[*i as usize] as usize];
            *sum += n;
        }
    }
    let of = |&i: &u32| sums[i as usize].normalized();
    welded.iter().map(of).collect()
}

/// Splits each triangle in four, round as its normals say (Boubekeur and Alexa, "Phong
/// Tessellation", 2008).
fn finer(part: &mut MeshPart) {
    const ROUND: f32 = 0.6;
    let points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
    let same = welded(&points);
    let normals = normals_of(&points, &part.indices, &same);
    let mut middles = BTreeMap::<(u32, u32), u32>::new();
    let mut indices = Vec::with_capacity(4 * part.indices.len());
    let triangles = std::mem::take(&mut part.indices);
    for &[a, b, c] in triangles.as_chunks::<3>().0 {
        let [ab, bc, ca] = [(a, b), (b, c), (c, a)].map(|(a, b)| {
            *middles.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let (i, j) = (a.min(b) as usize, a.max(b) as usize);
                let m = (points[i] + points[j]) * 0.5;
                let onto = |k: usize| m - normals[k] * (m - points[k]).dot(normals[k]);
                let m = m * (1.0 - ROUND) + (onto(i) + onto(j)) * (0.5 * ROUND);
                part.positions.push([m.x, m.y, m.z]);
                if let Surface::Texture { uv, .. } = &mut part.surface {
                    uv.push([0, 1].map(|k| 0.5 * (uv[i][k] + uv[j][k])));
                }
                if let Some(skin) = &mut part.skin {
                    let (joints, weights) = between(
                        (skin.joints[i], skin.weights[i]),
                        (skin.joints[j], skin.weights[j]),
                    );
                    skin.joints.push(joints);
                    skin.weights.push(weights);
                }
                part.positions.len() as u32 - 1
            })
        });
        indices.extend([a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca]);
    }
    part.indices = indices;
}

type Bound = ([u16; 4], [f32; 4]);

/// The four strongest joints of both.
fn between(a: Bound, b: Bound) -> Bound {
    let mut all: Vec<(u16, f32)> = Vec::with_capacity(8);
    for (joint, weight) in [a, b].iter().flat_map(|(j, w)| j.iter().zip(w)) {
        match all.iter_mut().find(|(j, _)| j == joint) {
            Some(known) => known.1 += weight,
            None => all.push((*joint, *weight)),
        }
    }
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.resize(4, (0, 0.0));
    let sum = det::max(all.iter().map(|a| a.1).sum(), 1e-6);
    (
        std::array::from_fn(|k| all[k].0),
        std::array::from_fn(|k| all[k].1 / sum),
    )
}

/// Where cloth hangs around a trunk, by height and direction.
struct Around {
    low: f32,
    /// Middle of the trunk in z.
    middle: f32,
    /// Distance of the cloth from the middle.
    cloth: Vec<[f32; TURNS]>,
}

impl Around {
    fn new(points: &[Vec3], trunk: &[f32], stretch: f32) -> Option<Self> {
        let fall = FALL[0] + (FALL[1] - FALL[0]) * stretch * stretch;
        let on = || {
            points
                .iter()
                .zip(trunk)
                .filter(|(_, w)| **w > 0.6)
                .map(|(p, _)| *p)
        };
        let low = on().map(|p| p.y).reduce(det::min)?;
        let high = on().map(|p| p.y).reduce(det::max)?;
        let near = on().map(|p| p.z).reduce(det::min)?;
        let far = on().map(|p| p.z).reduce(det::max)?;
        let mut around = Self {
            low,
            middle: 0.5 * (near + far),
            cloth: Vec::new(),
        };
        let rows = ((high - low) / ROW) as usize + 1;
        let mut skin = vec![[0.0_f32; TURNS]; rows];
        for p in on() {
            let (row, turn) = around.spot(p);
            let r = &mut skin[(row as usize).min(rows - 1)][turn as usize % TURNS];
            *r = det::max(*r, (p - around.axis(p.y)).length());
        }
        // directions no point fell into lie between their neighbours
        skin.retain_mut(|row| {
            let known = *row;
            for k in 0..TURNS {
                let next = |step: usize| {
                    let mut at = (1..TURNS).map(|i| (i, known[(k + i * step) % TURNS]));
                    at.find(|(_, r)| *r > 0.0)
                };
                if known[k] == 0.0 {
                    let (Some((i, a)), Some((j, b))) = (next(1), next(TURNS - 1)) else {
                        return false;
                    };
                    row[k] = (a * j as f32 + b * i as f32) / (i + j) as f32;
                }
            }
            true
        });
        if skin.len() != rows {
            return None;
        }
        // stretch pulls it into the hollows too
        let pull = 0.5 * stretch;
        let spanned = skin.iter().map(|row| {
            let hull = hull(row);
            std::array::from_fn(|t| hull[t] * (1.0 - pull) + row[t] * pull)
        });
        let mut cloth: Vec<[f32; TURNS]> = spanned.collect();
        for k in (0..rows - 1).rev() {
            let above = cloth[k + 1];
            for (r, a) in cloth[k].iter_mut().zip(above) {
                *r = det::max(*r, a - fall * ROW);
            }
        }
        // no edges where one place hands over to the next
        for _ in 0..16 {
            let old = cloth.clone();
            for (k, row) in cloth.iter_mut().enumerate() {
                let (up, down) = (&old[(k + 1).min(rows - 1)], &old[k.saturating_sub(1)]);
                for (t, r) in row.iter_mut().enumerate() {
                    let sides = old[k][(t + 1) % TURNS] + old[k][(t + TURNS - 1) % TURNS];
                    *r = 0.2 * (old[k][t] + sides + up[t] + down[t]);
                }
            }
        }
        around.cloth = cloth;
        Some(around)
    }

    fn axis(&self, y: f32) -> Vec3 {
        Vec3::new(0.0, y, self.middle)
    }

    /// Row and direction, with their fractions.
    fn spot(&self, p: Vec3) -> (f32, f32) {
        let turn = det::atan2(p.x, p.z - self.middle) / std::f32::consts::TAU;
        let turn = (turn + 1.0) * TURNS as f32;
        (det::max(p.y - self.low, 0.0) / ROW, turn % TURNS as f32)
    }

    /// Away from the middle of the trunk, and how far it is from `p` to the cloth.
    fn off(&self, p: Vec3) -> (Vec3, f32) {
        let (row, turn) = self.spot(p);
        // a value stands for the middle of its field; a parabola through three has no edges, which
        // light would show as stripes
        let bend = |t: f32| {
            [
                0.5 * (1.0 - t) * (1.0 - t),
                0.5 + t * (1.0 - t),
                0.5 * t * t,
            ]
        };
        let (r, t) = (row as usize, turn as usize);
        let (rows, turns) = (bend(row - r as f32), bend(turn - t as f32));
        let last = self.cloth.len() - 1;
        let mut cloth = 0.0;
        for (i, y) in rows.iter().enumerate() {
            let there = &self.cloth[(r + i).saturating_sub(1).min(last)];
            for (k, x) in turns.iter().enumerate() {
                cloth += y * x * there[(t + TURNS + k - 1) % TURNS];
            }
        }
        let from = p - self.axis(p.y);
        let far = det::max(cloth - from.length(), 0.0);
        // comes softly to its most
        (from.normalized(), MOST * (1.0 - det::exp(-far / MOST)))
    }
}

/// The same outline without its hollows.
fn hull(row: &[f32; TURNS]) -> [f32; TURNS] {
    let ways: [(f32, f32); TURNS] = std::array::from_fn(|k| {
        let turn = (k as f32 + 0.5) / TURNS as f32 * std::f32::consts::TAU;
        (det::sin(turn), det::cos(turn))
    });
    let at: [(f32, f32); TURNS] = std::array::from_fn(|k| (ways[k].0 * row[k], ways[k].1 * row[k]));
    std::array::from_fn(|k| {
        let (x, z) = ways[k];
        let mut most = row[k];
        // the farthest string between two others across this direction, less than half around
        for i in 1..TURNS / 3 {
            let a = at[(k + i) % TURNS];
            for j in 1..TURNS / 3 {
                let b = at[(k + TURNS - j) % TURNS];
                let (dx, dz) = (b.0 - a.0, b.1 - a.1);
                let across = x * dz - z * dx;
                if across.abs() > 1e-6 {
                    most = det::max(most, (a.0 * dz - a.1 * dx) / across);
                }
            }
        }
        most
    })
}

/// How far a fold lifts the cloth at `p`: a few soft ones that fall towards the hem.
fn folds(p: Vec3, low: f32) -> f32 {
    let there = smooth(1.0 - (p.y - low) / 0.3);
    let some = smooth(noise(p * 5.0) + 0.6);
    let wander = noise(p * 4.0 + Vec3::new(3.1, 0.0, 0.0));
    let up = 0.5 + 0.5 * det::sin(det::atan2(p.x, p.z) * 7.0 + 2.5 * wander);
    FOLD * up * there * some
}

/// Smooth noise, -1 to 1, one bump a unit.
fn noise(p: Vec3) -> f32 {
    let cell = [p.x, p.y, p.z].map(f32::floor);
    let f = [p.x - cell[0], p.y - cell[1], p.z - cell[2]].map(smooth);
    let mut sum = 0.0;
    for k in 0..8_usize {
        let on = |i: usize| k >> i & 1;
        let corner: [u64; 3] = std::array::from_fn(|i| (cell[i] as i64 + on(i) as i64) as u64);
        let seed = corner
            .iter()
            .fold(7, |h, &c| knorke_types::splitmix64(h ^ c));
        let part = |i: usize| if on(i) == 1 { f[i] } else { 1.0 - f[i] };
        sum += knorke_types::unit_f32(seed) * part(0) * part(1) * part(2);
    }
    2.0 * sum - 1.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_assets::{Image, Skin};

    /// A tube around the y axis, 0.15 wide, with a bulge in front at y = 0.35.
    fn tube() -> MeshPart {
        const AROUND: u32 = 48;
        const UP: u32 = 30;
        let (mut positions, mut uv, mut indices) = (Vec::new(), Vec::new(), Vec::new());
        for row in 0..=UP {
            for k in 0..=AROUND {
                let turn = (k % AROUND) as f32 / AROUND as f32 * std::f32::consts::TAU;
                let y = row as f32 / UP as f32 * 0.6;
                let bulge =
                    det::exp(-(y - 0.35) * (y - 0.35) * 400.0) * det::max(det::cos(turn), 0.0);
                let r = 0.15 + 0.06 * bulge;
                positions.push([r * det::sin(turn), y, r * det::cos(turn)]);
                uv.push([k as f32 / AROUND as f32, row as f32 / UP as f32]);
            }
        }
        for row in 0..UP {
            for k in 0..AROUND {
                let a = row * (AROUND + 1) + k;
                let (b, c) = (a + 1, a + AROUND + 1);
                indices.extend([a, b, c, b, c + 1, c]);
            }
        }
        let n = positions.len();
        MeshPart {
            name: "Hemd".into(),
            positions,
            normals: None,
            strands: None,
            indices,
            surface: Surface::Texture {
                uv,
                image: Image {
                    width: 1,
                    height: 1,
                    rgba: vec![255; 4],
                },
            },
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            skin: Some(Skin {
                joints: vec![[0; 4]; n],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
            }),
            shapes: Vec::new(),
        }
    }

    /// How far in front the cloth hangs at height `y`.
    fn front(part: &MeshPart, y: f32) -> f32 {
        let there = part.positions.iter().filter(|p| (p[1] - y).abs() < 0.006);
        there.map(|p| p[2]).fold(0.0, det::max)
    }

    #[test]
    fn cloth_falls_from_the_widest_place() {
        let joints = Joints { trunk: vec![true] };
        let body = tube();
        let mut shirt = body.clone();
        hang(&mut shirt, &joints, 0.0, None);
        assert_eq!(shirt.indices.len(), 16 * body.indices.len());
        let Surface::Texture { uv, .. } = &shirt.surface else {
            unreachable!()
        };
        let n = shirt.positions.len();
        let skin = shirt.skin.as_ref().unwrap();
        assert_eq!((uv.len(), skin.joints.len(), skin.weights.len()), (n, n, n));
        // 15 cm below the bulge the body is back at 0.15
        let (body, cloth) = (front(&body, 0.2), front(&shirt, 0.2));
        assert!(body < 0.152 && cloth > 0.18, "{body} {cloth}");
        for p in &shirt.positions {
            let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
            assert!((0.147..0.225).contains(&r), "in the body or far off: {p:?}");
        }

        // with stretch it lies on again there, yet spans the hollow right below the bulge
        let mut snug = tube();
        hang(&mut snug, &joints, 1.0, None);
        assert!(front(&snug, 0.2) < 0.153, "{}", front(&snug, 0.2));
        assert!(front(&snug, 0.3) > front(&tube(), 0.3) + 0.003);

        // tucked in, it stays on the body
        let mut tucked = tube();
        hang(&mut tucked, &joints, 0.0, Some(0.25));
        assert!(front(&tucked, 0.2) < 0.153, "{}", front(&tucked, 0.2));
    }
}
