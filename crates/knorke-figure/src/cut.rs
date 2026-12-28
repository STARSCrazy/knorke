//! Clothes as tight as a second skin, cut out of the body itself: leggings, swimsuits. They fit
//! every figure of this build and follow its shape directly.

use std::collections::BTreeMap;

use knorke_assets::{MeshPart, Surface};
use knorke_math::{Vec3, det};

use crate::hang::{Joints, between, normals_of, smooth, welded};

/// How thick it is.
const THICK: f32 = 0.0025;
/// The body goes on so far below its edges.
const UNDER: f32 = 0.006;
/// How high the hip joints are in the body the patterns are drawn for.
const HIPS: f32 = 0.865;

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
    // the leg holes: lower behind. The bodies have dark briefs painted on, which must not look out
    let rise = 0.55 + 0.45 * smooth((p.z + 0.08) / 0.2);
    let leg = p.y - (HIPS - 0.1) - rise * det::max(side - 0.03, 0.0);
    let strap = 0.022 - (side - 0.095).abs();
    // a round neckline
    let top = 1.35 + 9.0 * side * side * (1.0 - smooth((side - 0.1) / 0.05));
    // round arm holes, from the armpit up to the strap
    let arm = 0.218 - 0.1 * smooth((p.y - 1.17) / 0.14) - side;
    det::min(det::min(leg, arm), det::max(top - p.y, strap))
}

impl Pattern {
    /// The piece for `body` with its hip joints at the height `hips`, and which triangles of that
    /// it hides.
    pub(crate) fn cut(
        &self,
        body: &MeshPart,
        joints: &Joints,
        hips: Option<f32>,
    ) -> (MeshPart, Vec<bool>) {
        let size = HIPS / hips.unwrap_or(HIPS);
        let arms = joints.arms(body);
        let inside: Vec<f32> = (body.positions.iter().zip(&arms))
            .map(|(&p, arm)| {
                let inside = (self.inside)(Vec3::from(p) * size) / size;
                det::min(inside, (0.5 - arm) * 0.1)
            })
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
            maps: knorke_assets::Maps::default(),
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
        lift(&mut out, &depth);
        (out, hidden)
    }
}

/// Lifts the cloth off the skin while following its shape directly.
fn lift(part: &mut MeshPart, depth: &[f32]) {
    let points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
    let same = welded(&points);
    let normals = normals_of(&points, &part.indices, &same);
    part.positions = (points.iter().zip(&normals).zip(depth))
        .map(|((p, n), depth)| {
            // the edge lies on the skin
            let p = *p + *n * (THICK * (0.3 + 0.7 * smooth(depth / 0.012)));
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
            maps: knorke_assets::Maps::default(),
            skin: Some(Skin {
                joints: vec![[0; 4]; n],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; n],
            }),
            shapes: Vec::new(),
        }
    }

    #[test]
    fn leggings_cover_the_leg_and_follow_its_shape() {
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
        let (cloth, hidden) = PATTERNS[0].cut(&body, &Joints::of(&rig), None);
        let skin = cloth.skin.as_ref().unwrap();
        assert_eq!(skin.joints.len(), cloth.positions.len());
        let ys = || cloth.positions.iter().map(|p| p[1]);
        let ends = [ys().reduce(det::min), ys().reduce(det::max)].map(Option::unwrap);
        assert!((ends[0] - 0.1).abs() < 1e-3 && (ends[1] - 1.05).abs() < 1e-3);
        let mut peak = 0.0_f32;
        for p in &cloth.positions {
            let r = (p[0] * p[0] + p[2] * p[2]).sqrt();
            peak = det::max(peak, r);
            // lifted off the skin by at most THICK, following the 10 mm rim directly
            assert!((0.080..0.093).contains(&r), "{r} at {}", p[1]);
        }
        assert!(peak > 0.092, "rim should not be smoothed away: {peak}");
        // the body goes on a little below the edge, else there is a gap
        let hidden = |y: f32| {
            let there = body.indices.as_chunks::<3>().0.iter().zip(&hidden);
            let mut there = there.filter(|(t, _)| {
                let at = body.positions[t[0] as usize][1];
                (at - y).abs() < 0.003
            });
            there.all(|(_, h)| *h)
        };
        assert!(hidden(0.5) && !hidden(0.104) && !hidden(1.044));
    }
}
