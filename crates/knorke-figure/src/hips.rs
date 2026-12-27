//! The soft parts about the hips. Joints alone fold them sharply when a thigh goes far up or out,
//! so what they do was worked out once as elastic tissue around the bones, for many ways a thigh
//! can stand (`tools/hips.py`), and is mixed from that here.

use std::sync::LazyLock;

use knorke_animation::{Binding, Morph, Skeleton, Xform, blended};
use knorke_math::{Quat, Vec3, Vec3Ext, det};
use knorke_types::{Diagnostic, Parallel};

use crate::hang::most;
use crate::model::Model;
use crate::near::Grid;

/// Of so many moves of the tissue all others are mixed, per thigh.
const MOVES: usize = 24;
/// The joints that hold it: pelvis, two of the spine, left and right thigh.
const HOLD: usize = 5;
/// Where it ends below the hip joints and above, and over which length.
const DOWN: [f32; 2] = [0.29, 0.05];
const UP: [f32; 2] = [0.17, 0.05];
/// A point goes with those of the tissue that are about so near.
const NEAR: f32 = 0.012;
/// So many points a thread takes at once.
const CHUNK: usize = 1024;
/// How far a thigh turns before the tissue does more than hang on the joints, and over which
/// range, in radians.
const TURNS: [f32; 2] = [0.25, 0.3];

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How much of what is at the height `y` above the hip joints belongs to the tissue.
fn within(y: f32) -> f32 {
    smooth((y + DOWN[0]) / DOWN[1]) * smooth((UP[0] - y) / UP[1])
}

/// The tissue as `tools/hips.py` writes it, from the middle between the hip joints on.
struct Tissue {
    /// How long the thighs are.
    size: f32,
    /// The ways the left thigh was turned: up ahead, out to the side, about itself.
    turns: [Vec<f32>; 3],
    /// Per way how much of each move there is.
    shares: Vec<[f32; MOVES]>,
    /// Per point its normal and what holds it.
    skin: Vec<(Vec3, [f32; HOLD])>,
    /// Per point how far it goes in each move of the left thigh.
    moves: Vec<[Vec3; MOVES]>,
    grid: Grid,
}

static TISSUE: LazyLock<Tissue> = LazyLock::new(|| {
    let file = include_bytes!("../assets/hips.bin");
    let mut words = file.as_chunks::<4>().0.iter().copied();
    let mut count = || words.next().map_or(0, |w| u32::from_le_bytes(w) as usize);
    let [points, moves, up, out, about] = std::array::from_fn(|_| count());
    assert_eq!(moves, MOVES);
    let mut next = || words.next().map_or(0.0, f32::from_le_bytes);
    let size = next();
    let turns = [up, out, about].map(|n| (0..n).map(|_| next()).collect());
    let shares = (0..up * out * about).map(|_| std::array::from_fn(|_| next()));
    let shares = shares.collect();
    let mut places = Vec::with_capacity(points);
    let skin = (0..points).map(|_| {
        let [at, normal] = [0, 1].map(|_| Vec3::new(next(), next(), next()));
        places.push(at);
        (normal, std::array::from_fn(|_| next()))
    });
    let skin = skin.collect();
    let steps = &file[file.len() - points * MOVES * 6..];
    let step = |b: &[u8; 6]| {
        let [x, y, z] = [0, 2, 4].map(|k| f32::from(i16::from_le_bytes([b[k], b[k + 1]])));
        Vec3::new(x, y, z)
    };
    let steps = steps.as_chunks::<6>().0.as_chunks::<MOVES>().0;
    Tissue {
        size,
        turns,
        shares,
        skin,
        moves: steps.iter().map(|m| m.each_ref().map(step)).collect(),
        grid: Grid::new(&places),
    }
});

impl Tissue {
    /// The points a point `at` with this `normal` goes with, and their shares.
    fn near(&self, at: Vec3, normal: Vec3) -> impl Iterator<Item = (usize, f32)> {
        let mut best = [(f32::MAX, u32::MAX); 24];
        self.grid.nearest(at, 4, &mut best);
        // not from one leg to the other
        let faces = |i: u32| {
            let own = self.skin.get(i as usize);
            own.map_or(0.0, |s| (s.0.dot(normal) + 0.3).clamp(0.0, 1.0))
        };
        let first = best.iter().find(|b| faces(b.1) > 0.0).map_or(0.0, |b| b.0);
        let share = |(far, i): (f32, u32)| {
            let far = det::max(far - first, 0.0) / (NEAR * NEAR);
            (i as usize, faces(i) * det::exp(-0.5 * det::min(far, 50.0)))
        };
        let near = best.map(share);
        let sum: f32 = near.iter().map(|n| n.1).sum();
        (near.into_iter())
            .filter(|n| n.1 > 0.0)
            .map(move |(i, share)| (i, share / sum))
    }

    /// How much of each move there is with a thigh turned like this.
    fn shares(&self, turns: [f32; 3]) -> [f32; MOVES] {
        let cells: [_; 3] = std::array::from_fn(|k| {
            let all = &self.turns[k];
            let turn = turns[k].clamp(all[0], all[all.len() - 1]);
            let i = all.partition_point(|&t| t <= turn).clamp(1, all.len() - 1) - 1;
            (i, (turn - all[i]) / (all[i + 1] - all[i]))
        });
        let mut mixed = [0.0; MOVES];
        for corner in 0..8 {
            let (mut way, mut much) = (0, 1.0);
            for (k, (i, share)) in cells.into_iter().enumerate() {
                let next = corner >> k & 1;
                way = way * self.turns[k].len() + i + next;
                much *= if next == 1 { share } else { 1.0 - share };
            }
            for (sum, share) in mixed.iter_mut().zip(&self.shares[way]) {
                *sum += much * share;
            }
        }
        mixed
    }
}

/// How much of each move of the [`Tissue`] there is in a pose, for the left and the right thigh.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Folds([[f32; MOVES]; 2]);

impl Folds {
    pub(crate) fn any(&self) -> bool {
        self.0.as_flattened().iter().any(|&m| m != 0.0)
    }
}

/// The corners about the hips of all layers, skin and clothes.
#[derive(Default)]
pub(crate) struct Layers {
    pub(crate) corners: Vec<Vec3>,
    pub(crate) normals: Vec<Vec3>,
    pub(crate) bindings: Vec<Binding>,
    /// Where the corners of each layer end.
    pub(crate) ends: Vec<usize>,
}

/// A point of a [`Fold`] at rest.
struct Point {
    at: Vec3,
    normal: Vec3,
    on: Binding,
    /// How much of it is tissue.
    much: f32,
}

/// Skin about the hips and the clothes on it, which go along with the tissue.
pub(crate) struct Fold {
    points: Vec<Point>,
    /// Per point how far it goes in each move, for the left and the right thigh.
    moves: Vec<[[Vec3; MOVES]; 2]>,
    /// The point of each corner.
    corners: Vec<u32>,
    /// The points of each triangle, so that `cross` shows outwards.
    triangles: Vec<[u32; 3]>,
}

impl Fold {
    /// Of `layers` on so many `joints`, about these `hips`. Fails like [`Morph::new`].
    pub(crate) fn new(layers: &Layers, joints: usize, hips: &Hips) -> Result<Self, Diagnostic> {
        let skin = Morph::new(&layers.corners, &layers.normals, &layers.bindings, &[], &[])?;
        let mut rest = Vec::new();
        skin.bend(&[], &vec![Xform::default(); joints], &mut rest);
        let corners = skin.corners().to_vec();
        let mut on = vec![Binding::rigid(0); rest.len()];
        for (&p, &binding) in corners.iter().zip(&layers.bindings) {
            on[p as usize] = binding;
        }
        let mut triangles = corners.as_chunks::<3>().0.to_vec();
        let mut from = 0;
        for &end in &layers.ends {
            // files wind either way
            let own = &mut triangles[from / 3..end / 3];
            let out = own.iter().map(|on| {
                let [a, b, c] = on.map(|p| rest[p as usize]);
                (b.0 - a.0).cross(c.0 - a.0).dot(a.1)
            });
            if out.sum::<f32>() < 0.0 {
                own.iter_mut().for_each(|t| t.swap(1, 2));
            }
            from = end;
        }
        let points = rest.into_iter().zip(on);
        let points = points.map(|((at, normal), on)| Point {
            at,
            normal,
            much: hips.much(at, &on),
            on,
        });
        let points: Vec<_> = points.collect();
        let moves = |p: &Point| {
            [1.0, -1.0].map(|side| {
                let mut sum = [Vec3::default(); MOVES];
                if p.much > 0.0 {
                    let (at, normal) = (hips.in_tissue(p.at), p.normal);
                    let there = |v: Vec3| Vec3::new(v.x * side, v.y, v.z);
                    for (i, share) in TISSUE.near(there(at), there(normal)) {
                        for (sum, &by) in sum.iter_mut().zip(&TISSUE.moves[i]) {
                            *sum += there(by) * (share * hips.size);
                        }
                    }
                }
                sum
            })
        };
        Ok(Self {
            moves: points.iter().map(moves).collect(),
            points,
            corners,
            triangles,
        })
    }

    /// The point of each corner in what [`Fold::bend`] wrote.
    pub(crate) fn corners(&self) -> &[u32] {
        &self.corners
    }

    /// The skin in the pose of `palette` with these `folds`, into `out`: place and normal per
    /// point, on the threads of `pool`. `pressed` moves a point with its normal by what presses
    /// on it, `normals` is worked with.
    pub(crate) fn bend(
        &self,
        pool: &impl Parallel,
        palette: &[Xform],
        folds: Folds,
        out: &mut Vec<(Vec3, Vec3)>,
        normals: &mut Vec<Vec3>,
        pressed: impl Fn(Vec3, Vec3, &Binding) -> Vec3,
    ) {
        out.resize(self.points.len(), Default::default());
        pool.for_each_chunk_mut(out, CHUNK, |chunk, out| {
            let first = chunk * CHUNK;
            let own = self.points[first..].iter().zip(&self.moves[first..]);
            for (out, (p, moves)) in out.iter_mut().zip(own) {
                let mut at = p.at;
                if p.much > 0.0 {
                    for (moves, shares) in moves.iter().zip(&folds.0) {
                        for (&by, &share) in moves.iter().zip(shares) {
                            at += by * share;
                        }
                    }
                }
                let joint = blended(&p.on, palette);
                *out = (joint.apply(at), joint.rotation.rotate(p.normal));
            }
        });
        normals.clear();
        normals.resize(out.len(), Vec3::default());
        for on in &self.triangles {
            let [a, b, c] = on.map(|p| out[p as usize].0);
            let across = (b - a).cross(c - a);
            for p in on {
                normals[*p as usize] += across;
            }
        }
        for (((at, normal), &new), p) in out.iter_mut().zip(&*normals).zip(&self.points) {
            let new = new.normalized();
            *normal = (*normal + (new - *normal) * det::min(4.0 * p.much, 1.0)).normalized();
            *at = pressed(*at, *normal, &p.on);
        }
    }
}

/// See the module.
#[derive(Clone, Debug)]
pub(crate) struct Hips {
    /// What holds the tissue, see [`HOLD`].
    joints: [u16; HOLD],
    /// Skin on others than these is not about the hips, but a hand beside them.
    own: Vec<u16>,
    /// The middle between the hip joints at rest.
    middle: Vec3,
    /// The way down each thigh at rest.
    down: [Vec3; 2],
    /// Against [`Tissue::size`].
    size: f32,
}

impl Hips {
    /// Hangs the skin of `model` about its hips, and the clothes there, on the joints as the
    /// tissue does.
    pub(crate) fn new(model: &mut Model, skeleton: &Skeleton) -> Option<Self> {
        let limbs = model.limbs?;
        let parent = |j: &u16| model.joints[usize::from(*j)].parent;
        let spine = std::iter::successors(Some(limbs.chest), parent);
        let mut spine: Vec<_> = spine.take_while(|&j| j != limbs.pelvis).collect();
        spine.reverse();
        let [first, second] = [0, 1].map(|i| spine.get(i).or(spine.last()).copied());
        let thighs = limbs.legs.map(|leg| leg[0]);
        let at = |j: u16| skeleton.rest(j).translation;
        let bones = limbs.legs.map(|[thigh, knee, _]| at(knee) - at(thigh));
        let knees = limbs.legs.map(|leg| leg[1]);
        let own = spine.iter().copied().chain(thighs).chain(knees);
        let hips = Self {
            own: own.chain([limbs.pelvis]).collect(),
            joints: [limbs.pelvis, first?, second?, thighs[0], thighs[1]],
            middle: (at(thighs[0]) + at(thighs[1])) * 0.5,
            down: bones.map(|b| b.normalized()),
            size: bones[0].length() / TISSUE.size,
        };
        for part in &mut model.parts {
            let skin = part.vertices.iter().zip(&mut part.bindings);
            for ((v, on), &normal) in skin.zip(&part.normals) {
                let at = Vec3::new(v.x, v.y, v.z);
                let much = hips.much(at, on);
                if much <= 0.0 {
                    continue;
                }
                let mut held = [0.0; HOLD];
                for (i, share) in TISSUE.near(hips.in_tissue(at), normal) {
                    for (sum, w) in held.iter_mut().zip(TISSUE.skin[i].1) {
                        *sum += share * w;
                    }
                }
                if held == [0.0; HOLD] {
                    continue;
                }
                let own = on.joints.into_iter().zip(on.weights);
                let own = own.map(|(j, w)| (j, w * (1.0 - much)));
                let held = hips.joints.into_iter().zip(held.map(|w| w * much));
                (on.joints, on.weights) = most(own.chain(held));
            }
        }
        Some(hips)
    }
    /// Where `at` is in the [`Tissue`].
    fn in_tissue(&self, at: Vec3) -> Vec3 {
        (at - self.middle) * (1.0 / self.size)
    }

    /// How much of the skin at `at` and `on` these joints is of the tissue.
    pub(crate) fn much(&self, at: Vec3, on: &Binding) -> f32 {
        let mut held = on.joints.iter().zip(&on.weights);
        if held.any(|(j, &w)| w > 0.0 && !self.own.contains(j)) {
            return 0.0;
        }
        within(self.in_tissue(at).y)
    }

    /// What the tissue does in the pose of `palette`.
    pub(crate) fn folds(&self, palette: &[Xform]) -> Folds {
        let [pelvis, _, _, thighs @ ..] = self.joints;
        let hips = palette[usize::from(pelvis)].rotation;
        Folds([0, 1].map(|i| {
            let turn = hips.conjugate() * palette[usize::from(thighs[i])].rotation;
            let axis = Vec3::new(turn.x, turn.y, turn.z);
            let by = 2.0 * det::atan2(axis.length(), turn.w.abs());
            let much = smooth((by - TURNS[0]) / TURNS[1]);
            if much == 0.0 {
                return [0.0; MOVES];
            }
            let side = 1.0 - 2.0 * i as f32;
            TISSUE
                .shares(turns(turn, self.down[i], side))
                .map(|s| s * much)
        }))
    }
}

/// How far a thigh on this `side` (1 left, -1 right) that goes `down` at rest is up ahead, out to
/// its side and about itself after `turn`, in radians.
fn turns(turn: Quat, down: Vec3, side: f32) -> [f32; 3] {
    let way = |d: Vec3| {
        let out = d.x * side;
        let long = det::max(1.0 - out * out, 0.0).sqrt();
        [det::atan2(d.z, -d.y), det::atan2(out, long)]
    };
    let ([rest_up, rest_out], [up, out]) = (way(down), way(turn.rotate(down)));
    let ahead = |by: f32| Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), by);
    let aside = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), side * (out - rest_out));
    let left = (ahead(-up) * aside * ahead(rest_up)).conjugate() * turn;
    let about = Vec3::new(left.x, left.y, left.z).dot(down) * 1.0_f32.copysign(left.w);
    let about = 2.0 * det::atan2(about, left.w.abs());
    // a leg over the head has come up ahead, not from behind
    let up = if up < -2.0 {
        up + core::f32::consts::TAU
    } else {
        up
    };
    [up, out, about * side]
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_types::Serial;

    /// The pelvis is joint 0, the thighs are 1 and 2.
    fn hips() -> Hips {
        let down = |side: f32| Vec3::new(0.12 * side, -1.0, 0.0).normalized();
        Hips {
            joints: [0, 0, 0, 1, 2],
            own: vec![0, 1, 2],
            middle: Vec3::new(0.0, 0.9, 0.0),
            down: [down(1.0), down(-1.0)],
            size: 1.0,
        }
    }

    /// With the left and the right thigh up ahead by so much.
    fn pose(up: [f32; 2]) -> [Xform; 3] {
        let thigh = |side: f32, up: f32| {
            let hip = Vec3::new(0.08 * side, 0.9, 0.0);
            let turn = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -up);
            Xform::new(hip - turn.rotate(hip), turn)
        };
        [Xform::default(), thigh(1.0, up[0]), thigh(-1.0, up[1])]
    }

    #[test]
    fn a_thigh_is_as_far_up_and_out_and_about_itself_as_it_was_turned() {
        let axis = |x, y, z| Vec3::new(x, y, z);
        for side in [1.0, -1.0] {
            let down = axis(0.0, -1.0, 0.0);
            for (up, out, about) in [(0.0, 0.3, 0.2), (1.5, 0.6, -0.4), (2.8, 0.1, 0.0)] {
                let turn = Quat::from_axis_angle(axis(1.0, 0.0, 0.0), -up)
                    * Quat::from_axis_angle(axis(0.0, 0.0, 1.0), out * side)
                    * Quat::from_axis_angle(down, about * side);
                let is = turns(turn, down, side);
                let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
                assert!(
                    near(is[0], up) && near(is[1], out) && near(is[2], about),
                    "{is:?}"
                );
            }
        }
    }

    #[test]
    fn hanging_thighs_leave_the_skin_to_the_joints() {
        let hips = hips();
        assert!(!hips.folds(&pose([0.0; 2])).any());
        assert!(!hips.folds(&pose([0.2, -0.2])).any());
        assert!(hips.folds(&pose([1.0, 0.0])).any());
        assert!(hips.folds(&pose([0.0, -0.8])).any());
    }

    #[test]
    fn the_tissue_moves_alike_on_both_sides_and_without_jumps() {
        // skin across the back of both hips, held half by the pelvis and half by the thigh
        let at = |i: i32, j: i32| Vec3::new(0.02 * i as f32, 0.8 + 0.02 * j as f32, -0.1);
        let mut layers = Layers::default();
        for (i, j) in (-7..7).flat_map(|i| (0..8).map(move |j| (i, j))) {
            let square = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            layers.corners.extend([0, 2, 1, 0, 3, 2].map(|k| square[k]));
        }
        layers.normals = vec![Vec3::new(0.0, 0.0, -1.0); layers.corners.len()];
        let on = |p: &Vec3| Binding::between(0, if p.x < 0.0 { 2 } else { 1 }, 0.5);
        layers.bindings = layers.corners.iter().map(on).collect();
        layers.ends.push(layers.corners.len());
        let hips = hips();
        let fold = Fold::new(&layers, 3, &hips).unwrap();
        let bent = |up: [f32; 2]| {
            let (mut out, pose) = (Vec::new(), pose(up));
            let folds = hips.folds(&pose);
            fold.bend(
                &Serial,
                &pose,
                folds,
                &mut out,
                &mut Vec::new(),
                |p, _, _| p,
            );
            out
        };
        let find = |p: Vec3| {
            let near = |q: &Point| (q.at - p).length() < 1e-5;
            fold.points.iter().position(near).unwrap()
        };
        let (left, right) = (bent([1.8, 0.0]), bent([0.0, 1.8]));
        for (i, j) in (1..8).flat_map(|i| (0..9).map(move |j| (i, j))) {
            let (a, b) = (left[find(at(i, j))].0, right[find(at(-i, j))].0);
            assert!((a - Vec3::new(-b.x, b.y, b.z)).length() < 1e-4, "{i} {j}");
        }
        let mut was = bent([0.0; 2]);
        for step in 1..=140 {
            let is = bent([0.02 * step as f32, 0.0]);
            let far = is.iter().zip(&was).map(|(a, b)| (a.0 - b.0).length());
            let far = far.fold(0.0, det::max);
            assert!(far < 0.012, "{step}: {far}");
            was = is;
        }
    }
}
