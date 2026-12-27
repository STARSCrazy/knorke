//! The skin around the hips when both legs go far up and out to the side. A thigh alone does not
//! get that far: the pelvis rolls after it, and the skin between the legs stays with the pelvis.

use core::ops::{Add, Mul, Sub};
use std::collections::BTreeMap;

use knorke_animation::{Binding, Joint, Limbs, Morph, Skeleton, Xform};
use knorke_math::{Quat, Vec3, Vec3Ext, det};
use knorke_types::{Diagnostic, Parallel};

use crate::hang::{Bound, between};
use crate::model::Model;

/// How far a thigh turns against the pelvis before that rolls along, how much of the rest it
/// takes and how far it goes at most, in radians.
const ROLLS: [f32; 3] = [1.9, 0.75, 0.6];
/// How far the skin between the legs turns with a thigh that is out to the side, in radians.
const FOLLOWS: f32 = 0.2;
/// How far that skin goes from the middle to the side, and from the hip down the thigh: where it
/// begins to end, and over which length.
const WIDE: f32 = 0.13;
const DEEP: [f32; 2] = [0.075, 0.145];
/// How far the skin of the pelvis goes down and ahead there, or a hollow would stay. The higher
/// the legs, the more of it: all of it below a leg that hangs would stand out as a wedge.
const FILLS: Vec3 = Vec3::new(0.0, -0.058, 0.03);
/// How much farther its middle goes, and how far that reaches to the side, up from the hips and to
/// the back: where it begins to end, and over which length.
const MIDDLE: Vec3 = Vec3::new(0.0, -0.016, 0.036);
const MIDDLE_WIDE: [f32; 2] = [0.02, 0.12];
const MIDDLE_UP: [f32; 2] = [-0.04, 0.14];
const MIDDLE_BACK: f32 = 0.06;
/// How far the joints about the hips share the skin with each other, or it lies in sharp folds
/// beside a leg that is up. Much more tears it open between the legs.
const SHARES: f32 = 0.02;
/// Where that is, from the hip joints down and up: up to where all of it, and where it ends.
const SHARED_DOWN: [f32; 2] = [0.18, 0.3];
const SHARED_UP: [f32; 2] = [0.08, 0.18];
/// The grid on which the skin is taken together for it.
const CELL: f32 = 0.008;

/// The skin that is evened out once it is bent ([`Fold`]), from the hip joints down and up: up to
/// where all of it, and where it ends.
const EVENED_DOWN: [f32; 2] = [0.18, 0.28];
const EVENED_UP: [f32; 2] = [0.09, 0.17];
/// How often each point goes how far towards the middle of its neighbours, how often what that
/// takes from the volume is evened out and given back, and all once more at the end.
const ROUNDS: usize = 20;
const ROUNDS_BACK: usize = 10;
const BACKS: usize = 2;
const ROUNDS_LAST: usize = 8;
const PULL: f32 = 0.6;
/// So many points a thread takes at once.
const CHUNK: usize = 1024;
/// A thigh stays round up into the fold: every `RING` down the thigh from the hip the middle of
/// that form (out to the side and ahead) and its radius, from `RINGS_FROM` on. Measured on a thigh
/// as long as `LONG`; above the hip, where it lies over the buttock, set by eye.
const RINGS: [[f32; 3]; 9] = [
    [0.006, -0.044, 0.105],
    [-0.002, -0.050, 0.117],
    [0.005, -0.041, 0.113],
    [0.011, -0.021, 0.107],
    [0.018, 0.005, 0.097],
    [0.017, 0.021, 0.093],
    [0.015, 0.029, 0.090],
    [0.012, 0.031, 0.087],
    [0.008, 0.032, 0.085],
];
const RING: f32 = 0.03;
const RINGS_FROM: f32 = -0.03;
const LONG: f32 = 0.42;
/// Where the form ends above the hip, as half a ball.
const TOP: f32 = -0.05;
/// Skin that sinks into the form is pushed out onto it: from which share of the thigh in the skin
/// on, over which range, and where that ends down the thigh.
const PUSHED: [f32; 2] = [-0.04, 0.1];
const PUSHED_TO: [f32; 2] = [0.06, 0.15];
/// The buttock is stretched flat behind a raised thigh: by how much, and from where to where down
/// the thigh, each with its fade.
const FLAT: f32 = 0.02;
const FLAT_FROM: [f32; 2] = [-0.08, 0.06];
const FLAT_TO: [f32; 2] = [0.05, 0.17];
/// How far it is from the form is evened out so often, or grooves stay along the thigh; for which
/// skin, as above.
const ROUNDS_LEVEL: usize = 60;
const LEVEL: [f32; 2] = [0.5, 0.5];
const LEVEL_TO: [f32; 2] = [0.16, 0.26];
/// How much of that goes inwards: all of it would take the hip its breadth.
const INWARDS: f32 = 0.2;
/// The most either of them moves the skin.
const MOST: f32 = 0.05;
/// How near another piece of the same skin is where one is sewn on.
const SEWN: f32 = 0.015;
/// How far above or below a hem another layer is that it lies on, and how far beside.
const LIES: f32 = 0.05;
const BESIDE: f32 = 0.004;
/// How far from a hem skin is evened out in full.
const HEMS: f32 = 0.04;

/// How much of the skin at the height `y` above the hip joints is meant, by where it ends below
/// and above.
fn within(y: f32, down: [f32; 2], up: [f32; 2]) -> f32 {
    let part = |d: f32, [all, none]: [f32; 2]| 1.0 - smooth((d - all) / (none - all));
    part(-y, down) * part(y, up)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Skin of all layers in one cell of the grid.
#[derive(Default)]
struct Patch {
    at: Vec3,
    normal: Vec3,
    count: f32,
    /// By place in `own`.
    weights: Vec<f32>,
}

/// Spreads what the joints `own` hold about the height `hips` over the skin, that of the body and
/// of its clothes alike, so that none comes through the other.
fn share(model: &mut Model, own: &[u16], hips: f32) {
    let place = |j: u16| own.iter().position(|&o| o == j);
    let much = |y: f32| within(y - hips, SHARED_DOWN, SHARED_UP);
    let held = |joints: &[u16; 4], weights: &[f32; 4]| {
        (joints.iter().zip(weights)).all(|(&j, &w)| w <= 0.0 || place(j).is_some())
    };
    let mut cells: BTreeMap<[i32; 3], Patch> = BTreeMap::new();
    let reach = 2.5 * SHARES;
    for part in &model.parts {
        for ((v, on), &normal) in part.vertices.iter().zip(&part.bindings).zip(&part.normals) {
            let near = (hips - SHARED_DOWN[1] - reach..hips + SHARED_UP[1] + reach).contains(&v.y);
            if !near || !held(&on.joints, &on.weights) {
                continue;
            }
            let cell = [v.y, v.x, v.z].map(|c| (c / CELL).floor() as i32);
            let patch = cells.entry(cell).or_default();
            patch.at += Vec3::new(v.x, v.y, v.z);
            patch.normal += normal;
            patch.count += 1.0;
            patch.weights.resize(own.len(), 0.0);
            for (&j, w) in on.joints.iter().zip(on.weights) {
                if let Some(k) = place(j) {
                    patch.weights[k] += w;
                }
            }
        }
    }
    // from low to high
    let mut patches: Vec<Patch> = cells.into_values().collect();
    for p in &mut patches {
        p.at *= 1.0 / p.count;
        p.normal = p.normal.normalized();
        p.weights.iter_mut().for_each(|w| *w /= p.count);
    }
    patches.sort_by(|a, b| a.at.y.total_cmp(&b.at.y));
    let mut sums = vec![0.0; own.len()];
    for part in &mut model.parts {
        let skin = part.vertices.iter().zip(&mut part.bindings);
        for ((v, on), &normal) in skin.zip(&part.normals) {
            let much = much(v.y);
            if much <= 0.0 || !held(&on.joints, &on.weights) {
                continue;
            }
            let at = Vec3::new(v.x, v.y, v.z);
            sums.fill(0.0);
            let mut all = 0.0;
            let from = patches.partition_point(|p| p.at.y < at.y - reach);
            for p in patches[from..].iter().take_while(|p| p.at.y < at.y + reach) {
                let far = (p.at - at).dot(p.at - at);
                // not from one leg to the other
                let faces = p.normal.dot(normal);
                if far < reach * reach && faces > 0.0 {
                    let w = faces * det::exp(-0.5 * far / (SHARES * SHARES));
                    all += w;
                    for (sum, x) in sums.iter_mut().zip(&p.weights) {
                        *sum += w * x;
                    }
                }
            }
            if all <= 0.0 {
                continue;
            }
            for (&j, w) in on.joints.iter().zip(on.weights) {
                if let Some(k) = place(j) {
                    sums[k] += w * (1.0 - much) * all / much;
                }
            }
            let mut most: Vec<(u16, f32)> = own.iter().copied().zip(sums.iter().copied()).collect();
            most.sort_by(|a, b| b.1.total_cmp(&a.1));
            let sum: f32 = most[..4].iter().map(|m| m.1).sum();
            let bound: Bound = (
                std::array::from_fn(|k| most[k].0),
                std::array::from_fn(|k| most[k].1 / sum),
            );
            (on.joints, on.weights) = bound;
        }
    }
}

/// A thigh at rest, for its round form.
#[derive(Clone, Copy)]
pub(crate) struct Thigh {
    /// The joint, and the one [`Hips`] added for its inner skin.
    joints: [u16; 2],
    pub(crate) hip: Vec3,
    /// Down the thigh, out to the side and ahead.
    axes: [Vec3; 3],
    /// Against [`LONG`].
    size: f32,
}

impl Thigh {
    /// How far down the thigh `at` is (in the figure at rest), the way there from the middle of
    /// the round form, and how far it is outside of that.
    fn form(&self, at: Vec3) -> (f32, Vec3, f32) {
        let [down, out, ahead] = self.axes;
        let at = (at - self.hip) * (1.0 / self.size);
        let along = at.dot(down);
        let ring = ((along - RINGS_FROM) / RING).clamp(0.0, (RINGS.len() - 1) as f32);
        let i = (ring as usize).min(RINGS.len() - 2);
        let mix = |k: usize| RINGS[i][k] + (RINGS[i + 1][k] - RINGS[i][k]) * (ring - i as f32);
        let way = down * det::min(along - TOP, 0.0)
            + out * (at.dot(out) - mix(0))
            + ahead * (at.dot(ahead) - mix(1));
        let far = way.length();
        (along, way.normalized(), (far - mix(2)) * self.size)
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

/// The shares of its corners in the point of the triangle nearest to `p`.
fn nearest(p: Vec3, t: [Vec3; 3]) -> [f32; 3] {
    let across = (t[1] - t[0]).cross(t[2] - t[0]);
    let per = 1.0 / det::max(across.dot(across), 1e-20);
    let share = |i: usize| {
        let (b, c) = (t[(i + 1) % 3], t[(i + 2) % 3]);
        (c - b).cross(p - b).dot(across) * per
    };
    let inside = [0, 1, 2].map(share);
    if inside.iter().all(|&s| s >= 0.0) {
        return inside;
    }
    let edges = [0, 1, 2].map(|i| {
        let j = (i + 1) % 3;
        let way = t[j] - t[i];
        let far = ((p - t[i]).dot(way) / det::max(way.dot(way), 1e-20)).clamp(0.0, 1.0);
        let mut shares = [0.0; 3];
        (shares[i], shares[j]) = (1.0 - far, far);
        ((t[i] + way * far - p).length_squared(), shares)
    });
    let first = edges
        .into_iter()
        .reduce(|a, b| if b.0 < a.0 { b } else { a });
    first.map_or([1.0, 0.0, 0.0], |e| e.1)
}

/// Skin about the hips and the clothes on it, evened out once they are bent, or its folds are
/// sharp: joints alone cannot round them.
pub(crate) struct Fold {
    skin: Morph,
    /// Per point what it hangs on.
    on: Vec<Binding>,
    /// Per point how much of it is evened out.
    much: Vec<f32>,
    thighs: [Thigh; 2],
    /// Per point its thigh, how much it is pushed out onto the round form of that, and how much
    /// its distance from that is evened out.
    round: Vec<(usize, f32, f32)>,
    /// Per point how far its layer is outside of the form at rest: the build of the figure, or
    /// cloth.
    thick: Vec<f32>,
    /// The points of each triangle, so that `cross` shows outwards.
    triangles: Vec<[u32; 3]>,
    /// Per point where its neighbours in `near` end, and those with their shares.
    ends: Vec<u32>,
    near: Vec<(u32, f32)>,
    /// The points of hems that lie on another layer, and how far above it; their neighbours are
    /// of that.
    lies: Vec<(u32, f32)>,
}

/// How much a [`Fold`] has to do in a pose, 0 to 1.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Folds {
    pub(crate) evened: f32,
    /// How round each thigh stays: a hanging one is as it is at rest.
    round: [f32; 2],
}

/// What [`Fold::bend`] works with, one per point.
#[derive(Debug, Default)]
pub(crate) struct Evened {
    was: Vec<Vec3>,
    at: Vec<Vec3>,
    next: Vec<Vec3>,
    way: Vec<Vec3>,
    /// Per point how far it is from the mean of its neighbours when even.
    above: Vec<Vec3>,
    /// Lengths, and where [`Fold::even`] puts the next ones.
    far: Vec<f32>,
    far_next: Vec<f32>,
}

impl Fold {
    /// Whether skin at the height `y` above the hip joints is evened out.
    pub(crate) fn has(y: f32) -> bool {
        within(y, EVENED_DOWN, EVENED_UP) > 0.0
    }

    /// Of `layers` on so many `joints`, over these `thighs`. Fails like [`Morph::new`].
    pub(crate) fn new(
        layers: &Layers,
        joints: usize,
        thighs: [Thigh; 2],
    ) -> Result<Self, Diagnostic> {
        let Layers {
            corners, bindings, ..
        } = layers;
        let skin = Morph::new(corners, &layers.normals, bindings, &[], &[])?;
        let hips = thighs[0].hip.y;
        let mut links: BTreeMap<(u32, u32), (f32, u32)> = BTreeMap::new();
        let triangles = skin.corners().as_chunks::<3>().0;
        for (on, at) in triangles.iter().zip(corners.as_chunks::<3>().0) {
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let key = (on[i].min(on[j]), on[i].max(on[j]));
                if on[i] != on[j] {
                    let long = (at[i] - at[j]).length();
                    links.entry(key).or_insert((long, 0)).1 += 1;
                }
            }
        }
        let mut rest = Vec::new();
        let still = vec![Xform::default(); joints];
        skin.bend(&[], &still, &mut rest);
        let mut triangles = triangles.to_vec();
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
        let count = skin.corners().iter().max().map_or(0, |&m| m as usize + 1);
        let mut much = vec![0.0; count];
        for (&p, at) in skin.corners().iter().zip(corners) {
            much[p as usize] = within(at.y - hips, EVENED_DOWN, EVENED_UP);
        }
        let mut on = vec![Binding::rigid(0); count];
        for (&p, &binding) in skin.corners().iter().zip(bindings) {
            on[p as usize] = binding;
        }
        let mut layer = vec![0; count];
        for (k, &p) in skin.corners().iter().enumerate() {
            layer[p as usize] = layers.ends.partition_point(|&end| end <= k);
        }
        let mut thick = vec![(0.0, 0.0); layers.ends.len()];
        let mut round = Vec::with_capacity(count);
        for (((at, _), on), &layer) in rest.iter().zip(&on).zip(&layer) {
            let side = usize::from(at.x * thighs[0].hip.x < 0.0);
            let thigh = &thighs[side];
            let of = |(j, w): (&u16, &f32)| if thigh.joints.contains(j) { *w } else { 0.0 };
            let own: f32 = on.joints.iter().zip(&on.weights).map(of).sum();
            let (along, _, off) = thigh.form(*at);
            if own > 0.5 && (LEVEL_TO[0]..LEVEL_TO[1]).contains(&along) {
                let (sum, counted) = &mut thick[layer];
                (*sum, *counted) = (*sum + off, *counted + 1.0);
            }
            let part = |[from, over]: [f32; 2]| smooth((own - from) / over);
            round.push((side, part(PUSHED), part(LEVEL)));
        }
        let mut piece: Vec<usize> = (0..count).collect();
        let first = |piece: &[usize], mut p: usize| {
            while piece[p] != p {
                p = piece[p];
            }
            p
        };
        let mut hem = vec![false; count];
        for (&(a, b), (_, sides)) in &links {
            let (a, b) = (a as usize, b as usize);
            let (one, other) = (first(&piece, a), first(&piece, b));
            piece[one] = other;
            if *sides == 1 {
                (hem[a], hem[b]) = (true, true);
            }
        }
        let piece: Vec<_> = (0..count).map(|p| first(&piece, p)).collect();
        let far = |p: usize, q: usize| (rest[q].0 - rest[p].0).length();
        // the triangle of another layer a point lies on, and how far above
        let below = |p: usize| {
            let (at, _) = rest[p];
            let others = triangles
                .iter()
                .filter(|t| layer[t[0] as usize] != layer[p]);
            let near = others.filter_map(|t| {
                let points = t.map(|q| rest[q as usize].0);
                if (points[0] - at).length() > 2.0 * LIES {
                    return None;
                }
                let shares = nearest(at, points);
                let mean =
                    |of: [Vec3; 3]| of[0] * shares[0] + of[1] * shares[1] + of[2] * shares[2];
                let way = at - mean(points);
                let out = mean(t.map(|q| rest[q as usize].1)).normalized();
                let above = way.dot(out);
                let on = above.abs() < LIES && (way - out * above).length() < BESIDE;
                on.then_some((way.length(), above, [0, 1, 2].map(|k| (t[k], shares[k]))))
            });
            near.reduce(|a, b| if b.0 < a.0 { b } else { a })
        };
        let mut on_others = BTreeMap::new();
        for p in (0..count).filter(|&p| hem[p] && much[p] > 0.0) {
            if let Some((_, above, points)) = below(p) {
                on_others.insert(p, (above, points));
            }
        }
        // a layer that ends above the thighs is as far outside as those it lies on, and on top
        let mean = |(sum, counted): (f32, f32)| (counted > 0.0).then_some(sum / counted);
        let most = (thick.iter().copied().filter_map(mean)).reduce(det::max);
        let on_top = |l: usize| {
            let hems = on_others.iter().filter(|(p, _)| layer[**p] == l);
            let above = hems.fold((0.0, 0.0), |(sum, n), (_, on)| (sum + on.0, n + 1.0));
            most.unwrap_or(0.0) + det::max(mean(above).unwrap_or(0.0), 0.0)
        };
        let thick = thick.iter().enumerate();
        let thick: Vec<f32> = thick
            .map(|(l, &t)| mean(t).unwrap_or_else(|| on_top(l)))
            .collect();
        let sewn = |p: usize| {
            let own = |q: usize| layer[q] == layer[p] && piece[q] != piece[p];
            (0..count).any(|q| own(q) && far(p, q) < SEWN)
        };
        let loose = |p: usize| hem[p] && !on_others.contains_key(&p) && !sewn(p);
        let ends_at: Vec<_> = (0..count).filter(|&p| loose(p)).collect();
        for (p, much) in much.iter_mut().enumerate().filter(|(_, much)| **much > 0.0) {
            // other skin or cloth goes on there, and must not come apart from this
            let to = ends_at.iter().map(|&q| far(p, q));
            let free = smooth(to.fold(HEMS, det::min) / HEMS);
            *much *= free;
            let (_, push, level) = &mut round[p];
            *push *= free;
            *level *= free;
        }
        let mut near = vec![Vec::new(); count];
        for ((a, b), (long, sides)) in links {
            // near ones count more, so that a fine net is evened out as far as a coarse one
            let share = 1.0 / det::max(long, 1e-5);
            for (a, b) in [(a, b), (b, a)] {
                // the hem of a piece sewn on only along itself: it would leave a ridge if it
                // stayed, and come off if it followed its own piece
                if !hem[a as usize] || sides == 1 {
                    near[a as usize].push((b, share));
                }
            }
        }
        for (&p, (_, points)) in &on_others {
            near[p] = points.to_vec();
        }
        let mut ends = Vec::with_capacity(count);
        let mut all = Vec::new();
        for near in near {
            let sum: f32 = near.iter().map(|n| n.1).sum();
            all.extend(near.into_iter().map(|(p, share)| (p, share / sum)));
            ends.push(all.len() as u32);
        }
        Ok(Self {
            skin,
            on,
            much,
            thighs,
            round,
            thick: layer.iter().map(|&l| thick[l]).collect(),
            triangles,
            ends,
            near: all,
            lies: (on_others.iter())
                .map(|(&p, (above, _))| (p as u32, *above))
                .collect(),
        })
    }

    /// Moves each of `values` towards the mean of its neighbours, `rounds` times; to stay `above`
    /// that, if any are. On the threads of `pool`, with the same result on any number of them.
    fn even<T>(
        &self,
        pool: &impl Parallel,
        values: &mut Vec<T>,
        next: &mut Vec<T>,
        above: &[T],
        rounds: usize,
    ) where
        T: Copy + Default + Send + Sync,
        T: Add<Output = T> + Sub<Output = T> + Mul<f32, Output = T>,
    {
        next.clear();
        next.resize(values.len(), T::default());
        for _ in 0..rounds {
            pool.for_each_chunk_mut(next, CHUNK, |chunk, next| {
                let first = chunk * CHUNK;
                let mut from = first.checked_sub(1).map_or(0, |p| self.ends[p] as usize);
                for (p, next) in (first..).zip(next) {
                    let near = &self.near[from..self.ends[p] as usize];
                    from = self.ends[p] as usize;
                    let (v, much) = (values[p], self.much[p]);
                    if near.is_empty() || much == 0.0 {
                        *next = v;
                        continue;
                    }
                    let sum = |sum: T, &(q, share): &(u32, f32)| sum + values[q as usize] * share;
                    let own = above.get(p).copied().unwrap_or_default();
                    let mean = near.iter().fold(own, sum);
                    *next = v + (mean - v) * (PULL * much);
                }
            });
            core::mem::swap(values, next);
        }
    }

    /// For each point in `at` how far it is down its thigh, the way out from the round form of
    /// that, and how far it is outside of it.
    fn forms(&self, palette: &[Xform], at: &[Vec3]) -> impl Iterator<Item = (f32, Vec3, f32)> {
        let bent = self.thighs.map(|t| palette[usize::from(t.joints[0])]);
        let back = bent.map(Xform::inverse);
        let points = at.iter().zip(&self.round).zip(&self.thick);
        points.map(move |((&at, &(side, ..)), thick)| {
            let (along, way, off) = self.thighs[side].form(back[side].apply(at));
            (along, bent[side].rotation.rotate(way), off - thick)
        })
    }

    /// The unit normal of the skin with its points `at`.
    fn normals(&self, at: &[Vec3], out: &mut Vec<Vec3>) {
        out.clear();
        out.resize(at.len(), Vec3::default());
        for on in &self.triangles {
            let [a, b, c] = on.map(|p| at[p as usize]);
            let across = (b - a).cross(c - a);
            for p in on {
                out[*p as usize] += across;
            }
        }
        for n in out {
            *n = n.normalized();
        }
    }

    /// Where hems are `above` the layers they lie on, for skin with these `normals`.
    fn above(&self, normals: &[Vec3], above: &mut Vec<Vec3>) {
        above.clear();
        above.resize(normals.len(), Vec3::default());
        for &(p, far) in &self.lies {
            let p = p as usize;
            let near = &self.near[self.ends[p] as usize - 3..self.ends[p] as usize];
            let sum = |sum: Vec3, &(q, share): &(u32, f32)| sum + normals[q as usize] * share;
            above[p] = near.iter().fold(Vec3::default(), sum).normalized() * far;
        }
    }

    /// The point of each corner in what [`Fold::bend`] wrote.
    pub(crate) fn corners(&self) -> &[u32] {
        self.skin.corners()
    }

    /// The skin in the pose of `palette`, evened out by `folds`, into `out`: place and normal per
    /// point, on the threads of `pool`. `pressed` moves a point with its normal by what presses on
    /// it.
    pub(crate) fn bend(
        &self,
        pool: &impl Parallel,
        palette: &[Xform],
        folds: Folds,
        out: &mut Vec<(Vec3, Vec3)>,
        evened: &mut Evened,
        pressed: impl Fn(Vec3, Vec3, &Binding) -> Vec3,
    ) {
        self.skin.bend(&[], palette, out);
        let Evened {
            was,
            at,
            next,
            way,
            above,
            far,
            far_next,
        } = evened;
        at.clear();
        at.extend(out.iter().map(|point| point.0));
        let ends = |along: f32, [from, to]: [f32; 2]| 1.0 - smooth((along - from) / (to - from));
        was.clear();
        was.extend(self.forms(palette, at).zip(&*at).zip(&self.round).map(
            |(((along, way, off), &at), &(side, push, _))| {
                let push = push * folds.round[side] * ends(along, PUSHED_TO);
                at + way * ((-off).clamp(0.0, MOST) * push)
            },
        ));
        at.clone_from(was);
        self.normals(at, way);
        self.above(way, above);
        self.even(pool, at, next, above, ROUNDS);
        for _ in 0..BACKS {
            self.normals(at, way);
            far.clear();
            let lost = was.iter().zip(&*at).zip(&*way);
            // only what is along its normal, or the folds come back with it
            far.extend(lost.map(|((&was, &at), &n)| (was - at).dot(n)));
            self.even(pool, far, far_next, &[], ROUNDS_BACK);
            for ((at, &n), &far) in at.iter_mut().zip(&*way).zip(&*far) {
                *at += n * far;
            }
        }
        let turned = |t: Thigh| palette[usize::from(t.joints[0])].rotation.rotate(t.axes[2]);
        let ahead = self.thighs.map(turned);
        let held = |off: f32| off.clamp(-MOST, MOST);
        far.clear();
        far.extend(self.forms(palette, at).map(|(.., off)| held(off)));
        self.even(pool, far, far_next, &[], ROUNDS_LEVEL);
        next.clear();
        next.extend(
            (self.forms(palette, at).zip(&*at).zip(&*far))
                .zip(&self.round)
                .map(|((((along, way, off), &at), far), &(side, push, level))| {
                    let level = level * folds.round[side] * ends(along, LEVEL_TO);
                    let by = far - held(off);
                    let behind = det::max(-way.dot(ahead[side]), 0.0);
                    let there =
                        smooth((along - FLAT_FROM[0]) / FLAT_FROM[1]) * ends(along, FLAT_TO);
                    let flat = FLAT * behind * behind * there * push * folds.round[side];
                    at + way * (by * level * if by < 0.0 { INWARDS } else { 1.0 } - flat)
                }),
        );
        core::mem::swap(at, next);
        self.normals(at, way);
        self.above(way, above);
        self.even(pool, at, next, above, ROUNDS_LAST);
        for (point, &at) in out.iter_mut().zip(&*at) {
            point.0 += (at - point.0) * folds.evened;
        }
        at.clear();
        at.extend(out.iter().map(|point| point.0));
        self.normals(at, way);
        for (((_, normal), &way), much) in out.iter_mut().zip(&*way).zip(&self.much) {
            *normal =
                (*normal + (way - *normal) * det::min(4.0 * much * folds.evened, 1.0)).normalized();
        }
        for ((at, normal), on) in out.iter_mut().zip(&self.on) {
            *at = pressed(*at, *normal, on);
        }
    }
}

/// See the module.
#[derive(Clone, Debug)]
pub(crate) struct Hips {
    limbs: Limbs,
    /// Joints for the skin between the legs, left before right; as the thighs but for far out.
    inner: [u16; 2],
    /// A joint for the skin of the pelvis between them; as the pelvis but for legs far out.
    middle: u16,
    /// What rolls, from the pelvis up, and its share.
    rolls: Vec<(u16, f32)>,
}

impl Hips {
    /// Gives the inner skin of the thighs of `model` its own joints. `skeleton` is the one without
    /// them.
    pub(crate) fn new(model: &mut Model, skeleton: &Skeleton) -> Option<Self> {
        let limbs = model.limbs?;
        let first = model.joints.len() as u16;
        let sides = limbs.legs.map(|[thigh, knee, _]| {
            let hip = skeleton.rest(thigh).translation;
            let bone = (skeleton.rest(knee).translation - hip).normalized();
            (thigh, hip, bone)
        });
        for (thigh, ..) in sides {
            let joint: Joint = model.joints[usize::from(thigh)];
            model.joints.push(joint);
        }
        let pelvis = limbs.pelvis;
        let joint = model.joints[usize::from(pelvis)];
        model.joints.push(joint);
        let up = sides[0].1.y;
        for part in &mut model.parts {
            for (v, on) in part.vertices.iter().zip(&mut part.bindings) {
                let mut give = |from: u16, to: u16, share: f32| {
                    let Some(k) = on.joints.iter().position(|&j| j == from) else {
                        return;
                    };
                    let goes = on.weights[k] * share;
                    if goes > 0.0 {
                        on.weights[k] -= goes;
                        let goes = ([to; 4], [goes, 0.0, 0.0, 0.0]);
                        (on.joints, on.weights) = between((on.joints, on.weights), goes);
                    }
                };
                for (i, (thigh, hip, bone)) in sides.into_iter().enumerate() {
                    let along = (Vec3::new(v.x, v.y, v.z) - hip).dot(bone);
                    let inner = (1.0 - smooth(v.x.abs() / WIDE))
                        * (1.0 - smooth((along - DEEP[0]) / DEEP[1]));
                    give(thigh, first + i as u16, inner);
                }
                let middle = (1.0 - smooth((v.x.abs() - MIDDLE_WIDE[0]) / MIDDLE_WIDE[1]))
                    * (1.0 - smooth((v.y - up - MIDDLE_UP[0]) / MIDDLE_UP[1]))
                    * smooth((v.z + MIDDLE_BACK) / MIDDLE_BACK);
                give(pelvis, first + 2, middle);
            }
        }
        let parent = |j: &u16| model.joints[usize::from(*j)].parent;
        let spine = std::iter::successors(parent(&limbs.chest), parent);
        let mut rolls: Vec<_> = spine.take_while(|&j| j != limbs.pelvis).collect();
        rolls.push(limbs.pelvis);
        let all = rolls.len() as f32;
        // most of it in the low back: about 0.5 and 0.2 above the pelvis, as the figure editor does
        let part = |(k, j)| {
            let t = (k + 1) as f32 / all;
            (j, 0.5 * (t + t * t))
        };
        let knees = limbs.legs.map(|leg| leg[1]);
        let mut own: Vec<u16> = rolls.iter().copied().chain(knees).collect();
        own.extend(sides.map(|side| side.0));
        own.extend(first..first + 3);
        share(model, &own, up);
        Some(Self {
            limbs,
            inner: [first, first + 1],
            middle: first + 2,
            rolls: rolls.into_iter().enumerate().map(part).collect(),
        })
    }

    /// The thighs, for a [`Fold`].
    pub(crate) fn thighs(&self, skeleton: &Skeleton) -> [Thigh; 2] {
        [0, 1].map(|i| {
            let [thigh, knee, _] = self.limbs.legs[i];
            let hip = skeleton.rest(thigh).translation;
            let bone = skeleton.rest(knee).translation - hip;
            let down = bone.normalized();
            let side = Vec3::new(1.0_f32.copysign(hip.x), 0.0, 0.0);
            let out = (side - down * side.dot(down)).normalized();
            let ahead = down.cross(out);
            Thigh {
                joints: [thigh, self.inner[i]],
                hip,
                axes: [down, out, ahead * 1.0_f32.copysign(ahead.z)],
                size: bone.length() / LONG,
            }
        })
    }

    /// The joints it added.
    pub(crate) fn added(&self) -> [u16; 3] {
        [self.inner[0], self.inner[1], self.middle]
    }

    /// Moves the skin in `palette`, that of the pose to be drawn. Returns what a [`Fold`] has to do.
    pub(crate) fn step(&self, skeleton: &Skeleton, palette: &mut [Xform]) -> Folds {
        let pelvis = usize::from(self.limbs.pelvis);
        let hips = palette[pelvis].rotation;
        let thighs = self.limbs.legs.map(|leg| leg[0]);
        let at = thighs.map(|j| palette[usize::from(j)].apply(skeleton.rest(j).translation));
        // how far each leg is out to the side
        let legs = self.limbs.legs.map(|[thigh, knee, _]| {
            let rest = skeleton.rest(knee).translation - skeleton.rest(thigh).translation;
            let way = palette[usize::from(thigh)]
                .rotation
                .rotate(rest.normalized());
            let way = hips.inv_rotate(way);
            let out = way.x * 1.0_f32.copysign(skeleton.rest(thigh).translation.x);
            // from hanging to straight up
            (smooth((out - 0.25) / 0.55), 0.5 + 0.5 * way.y)
        });
        let apart = legs.map(|leg| leg.0);
        let of_both = |by: fn(f32) -> f32| {
            let [a, b] = legs.map(|(apart, up)| apart * by(up));
            0.5 * (a + b)
        };
        let both = of_both(|_| 1.0);
        let fills = FILLS * of_both(|up| 0.2 + 0.85 * up);
        let middle_fills = MIDDLE * of_both(|up| smooth((up - 0.5) / 0.4));
        let turned = |hips: Quat, thigh: u16| {
            let turn = hips.conjugate() * palette[usize::from(thigh)].rotation;
            // the short way round
            let axis = Vec3::new(turn.x, turn.y, turn.z) * 1.0_f32.copysign(turn.w);
            (
                axis.normalized(),
                2.0 * det::atan2(axis.length(), turn.w.abs()),
            )
        };
        let far = thighs.map(|j| det::max(turned(hips, j).1 - ROLLS[0], 0.0));
        let roll = det::min(ROLLS[1] * 0.5 * (far[0] + far[1]), ROLLS[2]) * both;
        let rolled = |share: f32| {
            let axis = hips.rotate(Vec3::new(1.0, 0.0, 0.0));
            Quat::from_axis_angle(axis, -roll * share)
        };
        let hips = rolled(1.0) * hips;
        let inner = [0, 1].map(|i| {
            let (axis, by) = turned(hips, thighs[i]);
            let by = by + (det::min(by, FOLLOWS) - by) * apart[i];
            let rotation = (hips * Quat::from_axis_angle(axis, by)).normalize();
            let rest = skeleton.rest(thighs[i]).translation;
            Xform {
                translation: at[i] - rotation.rotate(rest),
                rotation,
            }
        });
        let middle = (at[0] + at[1]) * 0.5;
        for &(j, share) in &self.rolls {
            let (by, x) = (rolled(share), &mut palette[usize::from(j)]);
            x.rotation = (by * x.rotation).normalize();
            x.translation = middle + by.rotate(x.translation - middle);
        }
        palette[pelvis].translation += hips.rotate(fills);
        palette[usize::from(self.middle)] = Xform {
            translation: palette[pelvis].translation + hips.rotate(middle_fills),
            ..palette[pelvis]
        };
        for (j, x) in self.inner.into_iter().zip(inner) {
            palette[usize::from(j)] = x;
        }
        Folds {
            evened: smooth((det::max(legs[0].1, legs[1].1) - 0.05) / 0.3),
            round: legs.map(|(_, up)| smooth((up - 0.1) / 0.35)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_types::Serial;

    #[test]
    fn hips_roll_after_legs_far_out_and_up_and_stay_else() {
        let at = |parent, x, y| Joint {
            parent,
            rest: Xform::at(Vec3::new(x, y, 0.0)),
        };
        let joints = vec![
            at(None, 0.0, 0.95),
            at(Some(0), 0.0, 0.1),
            at(Some(1), 0.0, 0.2),
            at(Some(0), 0.1, 0.0),
            at(Some(3), 0.0, -0.4),
            at(Some(0), -0.1, 0.0),
            at(Some(5), 0.0, -0.4),
            at(Some(0), 0.1, 0.0),
            at(Some(0), -0.1, 0.0),
            at(None, 0.0, 0.95),
        ];
        let skeleton = Skeleton::new(joints).unwrap();
        let hips = Hips {
            limbs: Limbs {
                pelvis: 0,
                chest: 2,
                neck: 2,
                head: 2,
                arms: [[2; 3]; 2],
                legs: [[3, 4, 4], [5, 6, 6]],
                fingers: [2; 2],
                toes: [4, 6],
            },
            inner: [7, 8],
            middle: 9,
            rolls: vec![(1, 0.5), (0, 1.0)],
        };
        // how far the legs go up ahead, and then out
        let step = |up: f32, out: f32| {
            let mut pose = Vec::new();
            skeleton.rest_pose(&mut pose);
            for (j, side) in [(3, 1.0), (5, -1.0)] {
                let up = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -up);
                let out = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), out * side);
                pose[j].rotation = out * up;
            }
            skeleton.palette(&mut pose);
            let was = pose.clone();
            hips.step(&skeleton, &mut pose);
            (was, pose)
        };
        let near = |a: Xform, b: Xform| {
            let p = Vec3::new(0.05, 0.9, 0.1);
            (a.apply(p) - b.apply(p)).length()
        };
        for up in [0.0, 1.5, 2.5] {
            let (was, is) = step(up, 0.0);
            for (j, like) in [(0, 0), (1, 1), (3, 3), (5, 5), (7, 3), (8, 5), (9, 0)] {
                assert!(near(is[j], was[like]) < 1e-4, "{up}: {j}");
            }
        }
        // a leg that hangs out to the side leaves less to fill than one that is up as well
        let filled = |up: f32| {
            let (was, is) = step(up, 0.7);
            (is[9].translation - was[0].translation).length()
        };
        assert!(filled(1.2) < filled(1.8));
        let (was, is) = step(2.4, 1.0);
        let rolls = is[0].rotation.rotate(Vec3::new(0.0, 1.0, 0.0));
        let by = det::atan2(-rolls.z, rolls.y);
        // the top of the pelvis towards the belly as seen from the legs: backwards
        assert!((0.2..ROLLS[2] + 0.01).contains(&by), "{by}");
        assert!(near(is[2], was[2]) < 1e-4 && near(is[3], was[3]) < 1e-4);
        assert!(near(is[7], was[3]) > 0.02 && near(is[9], is[0]) > 0.02);
    }

    /// Two thighs on joint 0, their hips `x` to the sides.
    fn thighs(x: f32) -> [Thigh; 2] {
        [x, -x].map(|x| Thigh {
            joints: [0, 0],
            hip: Vec3::new(x, 0.95, 0.0),
            axes: [
                Vec3::new(0.0, -1.0, 0.0),
                Vec3::new(1.0_f32.copysign(x), 0.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
            size: 1.0,
        })
    }

    fn one(corners: &[Vec3], normals: Vec<Vec3>, bindings: Vec<Binding>) -> Layers {
        Layers {
            corners: corners.to_vec(),
            normals,
            bindings,
            ends: vec![corners.len()],
        }
    }

    #[test]
    fn a_hem_goes_along_with_the_layer_below() {
        // cloth 3 mm above skin with a ridge, and its hem right beside that
        let at = |i: i32, j: i32, up: f32| {
            let ridge = if i == 4 { 0.02 } else { 0.0 };
            Vec3::new(0.02 * i as f32, 0.89 + 0.02 * j as f32, ridge + up)
        };
        let mut layers = Layers::default();
        for (wide, up) in [(9, 0.0), (5, 0.003)] {
            for (i, j) in (0..wide).flat_map(|i| (0..6).map(move |j| (i, j))) {
                let square = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(a, b)| at(i + a, j + b, up));
                layers.corners.extend([0, 1, 2, 0, 2, 3].map(|k| square[k]));
            }
            layers.ends.push(layers.corners.len());
        }
        layers.normals = vec![Vec3::new(0.0, 0.0, 1.0); layers.corners.len()];
        layers.bindings = vec![Binding::rigid(0); layers.corners.len()];
        let fold = Fold::new(&layers, 1, thighs(1.0)).unwrap();
        let (mut skin, evened) = (Vec::new(), &mut Evened::default());
        let folds = Folds {
            evened: 1.0,
            round: [1.0; 2],
        };
        fold.bend(
            &Serial,
            &[Xform::default()],
            folds,
            &mut skin,
            evened,
            |p, _, _| p,
        );
        let z = |i: i32, up: f32| {
            let there = |p: &Vec3| (*p - at(i, 3, up)).length() < 1e-5;
            let k = layers.corners.iter().position(there).unwrap();
            skin[fold.corners()[k] as usize].0.z
        };
        assert!(z(4, 0.0) < 0.015);
        for i in [4, 5] {
            let above = z(i, 0.003) - z(i, 0.0);
            assert!((0.001..0.006).contains(&above), "{i}: {above}");
        }
    }

    #[test]
    fn skin_that_sinks_into_a_thigh_comes_out_round() {
        // a flat strip inside of the thigh
        let at = |i: i32, j: i32| Vec3::new(0.02 * i as f32, 0.83 + 0.02 * j as f32, 0.04);
        let mut corners = Vec::new();
        for (i, j) in (0..8).flat_map(|i| (0..9).map(move |j| (i, j))) {
            let square = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            corners.extend([0, 1, 2, 0, 2, 3].map(|k| square[k]));
        }
        let out = vec![Vec3::new(0.0, 0.0, 1.0); corners.len()];
        let on = vec![Binding::rigid(0); corners.len()];
        let mut fold = Fold::new(&one(&corners, out, on), 1, thighs(0.08)).unwrap();
        fold.thick.fill(0.0);
        let mut skin = Vec::new();
        let evened = &mut Evened::default();
        let folds = Folds {
            evened: 1.0,
            round: [1.0; 2],
        };
        fold.bend(
            &Serial,
            &[Xform::default()],
            folds,
            &mut skin,
            evened,
            |p, _, _| p,
        );
        let middle = |p: Vec3| (p.x - 0.08).abs() < 0.01 && (p.y - 0.91).abs() < 0.01;
        let seen: Vec<_> = (fold.corners().iter().zip(&corners))
            .filter(|(_, was)| middle(**was))
            .map(|(&c, was)| (skin[c as usize].0 - *was).z)
            .collect();
        assert!(
            !seen.is_empty() && seen.iter().all(|z| *z > 0.01),
            "{seen:?}"
        );
    }

    #[test]
    fn the_buttock_behind_a_raised_thigh_is_flat() {
        // skin round about the back of the thigh
        let at = |i: i32, j: i32| {
            let turn = 0.2 * (i - 6) as f32;
            let (x, z) = (0.113 * det::sin(turn), 0.113 * det::cos(turn));
            Vec3::new(0.08 + x, 0.79 + 0.02 * j as f32, -0.045 - z)
        };
        let mut corners = Vec::new();
        for (i, j) in (0..12).flat_map(|i| (0..12).map(move |j| (i, j))) {
            let square = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
            corners.extend([0, 2, 1, 0, 3, 2].map(|k| square[k]));
        }
        let out = vec![Vec3::new(0.0, 0.0, -1.0); corners.len()];
        let on = vec![Binding::rigid(0); corners.len()];
        let mut fold = Fold::new(&one(&corners, out, on), 1, thighs(0.08)).unwrap();
        fold.thick.fill(0.0);
        let k = corners.iter().position(|p| *p == at(6, 7)).unwrap();
        let back = |round: f32| {
            let (mut skin, mut evened) = (Vec::new(), Evened::default());
            let folds = Folds {
                evened: 1.0,
                round: [round; 2],
            };
            let still = [Xform::default()];
            fold.bend(&Serial, &still, folds, &mut skin, &mut evened, |p, _, _| p);
            skin[fold.corners()[k] as usize].0.z
        };
        let (hangs, raised) = (back(0.0), back(1.0));
        assert!(raised > hangs + 0.005, "{hangs} {raised}");
    }

    #[test]
    fn a_fold_is_evened_out_and_keeps_its_hem_and_its_side() {
        // a strip with a sharp ridge across, wound either way
        for turned in [false, true] {
            let at = |i: i32, j: i32| {
                let ridge = if i == 4 { 0.02 } else { 0.0 };
                Vec3::new(0.02 * i as f32, 0.89 + 0.02 * j as f32, ridge)
            };
            let mut corners = Vec::new();
            for (i, j) in (0..8).flat_map(|i| (0..6).map(move |j| (i, j))) {
                let square = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
                for mut t in [[0, 1, 2], [0, 2, 3]] {
                    if turned {
                        t.swap(1, 2);
                    }
                    corners.extend(t.map(|k| square[k]));
                }
            }
            let out = vec![Vec3::new(0.0, 0.0, 1.0); corners.len()];
            let on = vec![Binding::rigid(0); corners.len()];
            // the thighs are elsewhere
            let fold = Fold::new(&one(&corners, out, on), 1, thighs(1.0)).unwrap();
            let bend = |share: f32| {
                let (mut skin, mut next) = (Vec::new(), Evened::default());
                let still = [Xform::default()];
                let folds = Folds {
                    evened: share,
                    round: [1.0; 2],
                };
                fold.bend(&Serial, &still, folds, &mut skin, &mut next, |p, _, _| p);
                fold.corners()
                    .iter()
                    .map(|&c| skin[c as usize])
                    .collect::<Vec<_>>()
            };
            assert!(bend(0.0).iter().zip(&corners).all(|(is, was)| is.0 == *was));
            for ((is, normal), was) in bend(1.0).into_iter().zip(&corners) {
                let hem = was.x < 0.01 || was.x > 0.15 || was.y < 0.9 || was.y > 1.0;
                assert!(!hem || (is - *was).length() < 1e-6);
                let inside = was.y > 0.92 && was.y < 0.98;
                assert!(!inside || was.z == 0.0 || is.z < 0.015, "{is:?}");
                assert!(normal.z > 0.3, "{normal:?}");
            }
        }
    }
}
