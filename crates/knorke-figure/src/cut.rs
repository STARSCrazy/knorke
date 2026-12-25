//! Clothes as tight as a second skin, cut out of the body itself: leggings, swimsuits. They fit
//! every figure of this build. The cloth spans what is finer than [`SPANS`]: muscles, hips and
//! knees show. At the chest and between the legs it is lined and spans more.

use std::collections::BTreeMap;

use knorke_assets::{MeshPart, Surface};
use knorke_math::{Vec3, det};

use crate::hang::{Joints, between, normals_of, smooth, welded};

/// Metres below which the cloth does not follow the body, and where it is lined.
const SPANS: [f32; 2] = [0.008, 0.022];
/// How thick it is.
const THICK: f32 = 0.0025;
/// The body goes on so far below its edges.
const UNDER: f32 = 0.015;

/// One piece.
pub(crate) struct Pattern {
    /// Its name among the pieces of an outfit.
    pub name: &'static str,
    pub slot: &'static str,
    /// Linear.
    color: [f32; 3],
    pub stretch: f32,
    pub roughness: f32,
    /// How far inside its edges a place of the rest pose is, in metres.
    inside: fn(Vec3) -> f32,
}

pub(crate) const PATTERNS: [Pattern; 3] = [
    Pattern {
        name: "schnitt/leggings",
        slot: "unten",
        color: [0.012, 0.016, 0.03],
        stretch: 1.0,
        roughness: 0.6,
        inside: |p| det::min(1.05 - p.y, p.y - 0.1),
    },
    Pattern {
        name: "schnitt/yogahose",
        slot: "unten",
        color: [0.10, 0.045, 0.085],
        stretch: 0.9,
        roughness: 0.75,
        inside: |p| det::min(1.09 - p.y, p.y - 0.09),
    },
    Pattern {
        name: "schnitt/badeanzug",
        slot: "ganz",
        color: [0.01, 0.05, 0.14],
        stretch: 1.0,
        roughness: 0.4,
        inside: swimsuit,
    },
];

fn swimsuit(p: Vec3) -> f32 {
    let side = p.x.abs();
    // the leg holes: lower behind; between the legs a strip goes through
    let rise = 0.4 + 0.35 * smooth((p.z + 0.08) / 0.2);
    let leg = p.y - 0.862 - rise * det::max(side - 0.03, 0.0);
    let leg = det::max(leg, 0.03 - side);
    let strap = 0.022 - (side - 0.095).abs();
    // a round neckline
    let top = 1.35 + 9.0 * side * side * (1.0 - smooth((side - 0.1) / 0.05));
    det::min(leg, det::max(top - p.y, strap))
}

impl Pattern {
    /// The piece for `body`, and which triangles of that it hides.
    pub(crate) fn cut(&self, body: &MeshPart, joints: &Joints) -> (MeshPart, Vec<bool>) {
        let arms = joints.arms(body);
        let inside: Vec<f32> = (body.positions.iter().zip(&arms))
            .map(|(&p, arm)| det::min((self.inside)(p.into()), (0.5 - arm) * 0.1))
            .collect();
        let hides = |t: &[u32; 3]| t.iter().all(|&i| inside[i as usize] > UNDER);
        let triangles = body.indices.as_chunks::<3>().0;
        let hidden = triangles.iter().map(hides).collect();

        let skin = body.skin.as_ref();
        let mut out = MeshPart {
            name: self.name.into(),
            positions: Vec::new(),
            normals: None,
            strands: None,
            indices: Vec::new(),
            surface: Surface::Plain,
            base_color: [self.color[0], self.color[1], self.color[2], 1.0],
            anim: None,
            relief: None,
            skin: skin.map(|_| knorke_assets::Skin {
                joints: Vec::new(),
                weights: Vec::new(),
            }),
            shapes: Vec::new(),
        };
        let mut depth = Vec::new();
        // a point of the body, or where an edge of it crosses that of the cloth
        let mut known = BTreeMap::<(u32, u32), u32>::new();
        let mut point = |out: &mut MeshPart, a: u32, b: u32| {
            let key = (a.min(b), a.max(b));
            *known.entry(key).or_insert_with(|| {
                let [i, j] = [key.0 as usize, key.1 as usize];
                let t = if i == j {
                    0.0
                } else {
                    inside[i] / (inside[i] - inside[j])
                };
                let [p, q] = [i, j].map(|i| Vec3::from(body.positions[i]));
                let p = p + (q - p) * t;
                out.positions.push([p.x, p.y, p.z]);
                depth.push(inside[i] + (inside[j] - inside[i]) * t);
                if let (Some(own), Some(skin)) = (&mut out.skin, skin) {
                    let part =
                        |k: usize, by: f32| (skin.joints[k], skin.weights[k].map(|w| w * by));
                    let (joints, weights) = between(part(i, 1.0 - t), part(j, t));
                    own.joints.push(joints);
                    own.weights.push(weights);
                }
                out.positions.len() as u32 - 1
            })
        };
        for t in triangles {
            let mut ring = [0; 4];
            let mut n = 0;
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let [here, next] = [a, b].map(|i| inside[i as usize] > 0.0);
                if here {
                    ring[n] = point(&mut out, a, a);
                    n += 1;
                }
                if here != next {
                    ring[n] = point(&mut out, a, b);
                    n += 1;
                }
            }
            for k in 2..n {
                out.indices.extend([ring[0], ring[k - 1], ring[k]]);
            }
        }
        span(&mut out, &depth);
        (out, hidden)
    }
}

/// What the cloth spans at a place of the rest pose.
// Change the crotch and nipple lining only after asking the user and receiving approval.
fn lining(p: Vec3) -> f32 {
    let near = |far: f32, wide: f32| 1.0 - smooth((far - wide) / 0.04);
    let legs = near(p.x.abs(), 0.06) * near((p.y - 0.89).abs(), 0.08);
    let chest = near((p.y - 1.29).abs(), 0.07) * smooth((p.z - 0.08) / 0.03);
    det::max(legs, chest)
}

/// Smooths away what is finer than [`SPANS`] and lifts the cloth off the skin.
fn span(part: &mut MeshPart, depth: &[f32]) {
    let mut points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
    let same = welded(&points);
    let mut edges: Vec<[u32; 2]> = (part.indices.as_chunks::<3>().0.iter())
        .flat_map(|&[a, b, c]| [[a, b], [b, c], [c, a]])
        .map(|[a, b]| [same[a as usize], same[b as usize]])
        .map(|[a, b]| [a.min(b), a.max(b)])
        .filter(|[a, b]| a != b)
        .collect();
    edges.sort_unstable();
    edges.dedup();
    // A triangle remains visible if any corner is within UNDER of the edge.
    let mut exposed: Vec<bool> = depth.iter().map(|&d| d <= UNDER).collect();
    let mut around = vec![(0.0_f32, 0.0_f32); points.len()];
    for [a, b] in &edges {
        if depth[*a as usize] <= UNDER || depth[*b as usize] <= UNDER {
            exposed[*a as usize] = true;
            exposed[*b as usize] = true;
        }
        let long = (points[*a as usize] - points[*b as usize]).length();
        for i in [a, b] {
            let (sum, n) = &mut around[*i as usize];
            (*sum, *n) = (*sum + long, *n + 1.0);
        }
    }
    // to smooth over the same length takes the more rounds the finer the triangles are
    let rounds: Vec<f32> = (around.iter().zip(&points))
        .map(|((sum, n), p)| {
            let span = SPANS[0] + (SPANS[1] - SPANS[0]) * lining(*p);
            let steps = span * n / det::max(*sum, 1e-6);
            (steps * steps).clamp(0.0, 500.0)
        })
        .collect();
    let most = rounds.iter().copied().fold(0.0, det::max) as usize;
    let mut sums = vec![Vec3::ZERO; points.len()];
    for round in 0..most {
        let works = |i: u32| rounds[i as usize] > round as f32;
        edges.retain(|[a, b]| works(*a) || works(*b));
        for [a, b] in &edges {
            sums[*a as usize] += points[*b as usize];
            sums[*b as usize] += points[*a as usize];
        }
        for [a, b] in &edges {
            for i in [*a, *b] {
                let k = i as usize;
                let sum = std::mem::take(&mut sums[k]);
                if works(i) && sum != Vec3::ZERO {
                    let still = smooth(depth[k] / 0.03);
                    let to = sum * (1.0 / around[k].1);
                    let way = to - points[k];
                    points[k] += way * (0.5 * still);
                }
            }
        }
    }
    let points: Vec<Vec3> = same.iter().map(|&i| points[i as usize]).collect();
    let skin: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
    let normals = normals_of(&points, &part.indices, &same);
    part.positions = (points.iter().zip(&skin).zip(&normals).zip(depth).zip(&same))
        .map(|((((p, skin), n), depth), &i)| {
            // where there is skin below, none of it may come through
            // Fade the correction sooner under the lining, only above hidden skin.
            let bare = if exposed[i as usize] {
                1.0
            } else {
                let start = (2.0 - lining(*skin)) * UNDER;
                1.0 - smooth((depth - start) / UNDER)
            };
            let p = *p + *n * (det::max((*skin - *p).dot(*n), 0.0) * bare);
            // the edge lies on the skin
            let p = p + *n * (THICK * (0.3 + 0.7 * smooth(depth / 0.012)));
            [p.x, p.y, p.z]
        })
        .collect();
    part.normals = Some(normals.iter().map(|n| [n.x, n.y, n.z]).collect());
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_assets::{Rig, Skin};

    /// A tube of the size of a leg with a fine rim around it at y = 0.5.
    fn leg() -> MeshPart {
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for row in 0..=300_u32 {
            for k in 0..48_u32 {
                let y = row as f32 * 0.004;
                let turn = k as f32 / 48.0 * core::f32::consts::TAU;
                let r = if row == 125 { 0.09 } else { 0.08 };
                positions.push([r * det::sin(turn), y, r * det::cos(turn)]);
                let next = (k + 1) % 48;
                if row < 300 {
                    let [a, b] = [k, next].map(|k| 48 * row + k);
                    indices.extend([a, b, a + 48, b, b + 48, a + 48]);
                }
            }
        }
        let n = positions.len();
        MeshPart {
            name: "Koerper".into(),
            positions,
            normals: None,
            strands: None,
            indices,
            surface: Surface::Plain,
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

    #[test]
    fn lining_smooths_fine_ridges_above_hidden_skin() {
        for y in [0.89, 1.29] {
            let mut cloth = leg();
            for p in &mut cloth.positions {
                p[1] += y - 0.5;
                p[2] += 0.08;
            }
            // The centre of the swimsuit strip is 30 mm from its edges.
            let depth = vec![0.03; cloth.positions.len()];
            span(&mut cloth, &depth);
            let front = cloth.positions[125 * 48][2];
            assert!(front < 0.166, "ridge at y={y} reaches z={front}");
        }
    }

    #[test]
    fn leggings_cover_the_leg_and_show_nothing_fine() {
        let body = leg();
        let joint = knorke_assets::RigJoint {
            name: "calf_l".into(),
            parent: None,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
        };
        let rig = Rig {
            joints: vec![joint],
            clips: Vec::new(),
        };
        let (cloth, hidden) = PATTERNS[0].cut(&body, &Joints::of(&rig));
        let skin = cloth.skin.as_ref().unwrap();
        assert_eq!(skin.joints.len(), cloth.positions.len());
        let ys = || cloth.positions.iter().map(|p| p[1]);
        let ends = [ys().reduce(det::min), ys().reduce(det::max)].map(Option::unwrap);
        assert!((ends[0] - 0.1).abs() < 1e-3 && (ends[1] - 1.05).abs() < 1e-3);
        for p in &cloth.positions {
            let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
            // the rim stands out by 10 mm, the cloth by less
            assert!((0.079..0.0925).contains(&r), "{r} at {}", p[1]);
        }
        // the body goes on a little below the edge, else there is a gap
        let hidden = |y: f32| {
            let there = body.indices.as_chunks::<3>().0.iter().zip(&hidden);
            let mut there = there.filter(|(t, _)| {
                let at = body.positions[t[0] as usize][1];
                (at - y).abs() < 0.003
            });
            there.all(|(_, h)| *h)
        };
        assert!(hidden(0.5) && !hidden(0.108) && !hidden(1.044));
    }
}
