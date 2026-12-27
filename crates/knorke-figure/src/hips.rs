//! The skin around the hips when both legs go far up and out to the side. A thigh alone does not
//! get that far: the pelvis rolls after it, and the skin between the legs stays with the pelvis.

use std::collections::BTreeMap;

use knorke_animation::{Binding, Joint, Limbs, Morph, Skeleton, Xform};
use knorke_math::{Quat, Vec3, Vec3Ext, det};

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
const EVENED_DOWN: [f32; 2] = [0.12, 0.22];
const EVENED_UP: [f32; 2] = [0.09, 0.17];
/// How often each point goes how far towards the middle of its neighbours. That takes the thighs
/// their volume: how often what is given back for it is evened out in turn, and all once more.
/// More rounds draw the skin between the legs to a point.
const ROUNDS: usize = 25;
const ROUNDS_BACK: usize = 15;
const ROUNDS_LAST: usize = 3;
const PULL: f32 = 0.6;
/// How near another piece of the same skin is where one is sewn on.
const SEWN: f32 = 0.015;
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

/// Skin about the hips that is evened out once it is bent, or its folds are sharp: joints alone
/// cannot round them.
pub(crate) struct Fold {
    skin: Morph,
    /// Per point what it hangs on.
    on: Vec<Binding>,
    /// Per point how much of it is evened out.
    much: Vec<f32>,
    /// 1 if the triangles run about their normals as `cross` does, or -1.
    winds: f32,
    /// Per point where its neighbours in `near` end, and those with their shares.
    ends: Vec<u32>,
    near: Vec<(u32, f32)>,
}

/// What [`Fold::bend`] works with, one per point.
#[derive(Debug, Default)]
pub(crate) struct Evened {
    was: Vec<Vec3>,
    at: Vec<Vec3>,
    way: Vec<Vec3>,
    back: Vec<Vec3>,
}

impl Fold {
    /// Whether skin at the height `y` above the hip joints is evened out.
    pub(crate) fn has(y: f32) -> bool {
        within(y, EVENED_DOWN, EVENED_UP) > 0.0
    }

    /// Of `skin` with these `corners` on so many `joints`, with the hip joints at the height `hips`.
    pub(crate) fn new(
        skin: Morph,
        corners: &[Vec3],
        bindings: &[Binding],
        joints: usize,
        hips: f32,
    ) -> Self {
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
        let with = triangles.iter().map(|on| {
            let [a, b, c] = on.map(|p| rest[p as usize]);
            (b.0 - a.0).cross(c.0 - a.0).dot(a.1)
        });
        let winds = 1.0_f32.copysign(with.sum());
        let count = skin.corners().iter().max().map_or(0, |&m| m as usize + 1);
        let mut much = vec![0.0; count];
        for (&p, at) in skin.corners().iter().zip(corners) {
            much[p as usize] = within(at.y - hips, EVENED_DOWN, EVENED_UP);
        }
        let mut on = vec![Binding::rigid(0); count];
        for (&p, &binding) in skin.corners().iter().zip(bindings) {
            on[p as usize] = binding;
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
        let sewn = |p: usize| (0..count).any(|q| piece[q] != piece[p] && far(p, q) < SEWN);
        let ends_at: Vec<_> = (0..count).filter(|&p| hem[p] && !sewn(p)).collect();
        for (p, much) in much.iter_mut().enumerate().filter(|(_, much)| **much > 0.0) {
            // other skin or cloth goes on there, and must not come apart from this
            let to = ends_at.iter().map(|&q| far(p, q));
            *much *= smooth(to.fold(HEMS, det::min) / HEMS);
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
        let mut ends = Vec::with_capacity(count);
        let mut all = Vec::new();
        for near in near {
            let sum: f32 = near.iter().map(|n| n.1).sum();
            all.extend(near.into_iter().map(|(p, share)| (p, share / sum)));
            ends.push(all.len() as u32);
        }
        Self {
            skin,
            on,
            much,
            winds,
            ends,
            near: all,
        }
    }

    /// Moves each of `values` towards the mean of its neighbours, `rounds` times.
    fn even(&self, values: &mut Vec<Vec3>, next: &mut Vec<Vec3>, share: f32, rounds: usize) {
        for _ in 0..rounds {
            next.clear();
            let mut from = 0;
            let points = values.iter().zip(&self.much).zip(&self.ends);
            next.extend(points.map(|((&v, much), &end)| {
                let near = &self.near[from..end as usize];
                from = end as usize;
                if near.is_empty() {
                    return v;
                }
                let sum = |sum: Vec3, &(p, share): &(u32, f32)| sum + values[p as usize] * share;
                let mean = near.iter().fold(Vec3::default(), sum);
                v + (mean - v) * (PULL * much * share)
            }));
            core::mem::swap(values, next);
        }
    }

    /// The unit normal of the skin with its points `at`.
    fn normals(&self, at: &[Vec3], out: &mut Vec<Vec3>) {
        out.clear();
        out.resize(at.len(), Vec3::default());
        for on in self.skin.corners().as_chunks::<3>().0 {
            let [a, b, c] = on.map(|p| at[p as usize]);
            let across = (b - a).cross(c - a);
            for p in on {
                out[*p as usize] += across;
            }
        }
        for n in out {
            // files wind either way
            *n = n.normalized() * self.winds;
        }
    }

    /// The point of each corner in what [`Fold::bend`] wrote.
    pub(crate) fn corners(&self) -> &[u32] {
        self.skin.corners()
    }

    /// The skin in the pose of `palette`, evened out by `share` (0 to 1), into `out`: place and
    /// normal per point. `pressed` moves a point with its normal by what presses on it.
    pub(crate) fn bend(
        &self,
        palette: &[Xform],
        share: f32,
        out: &mut Vec<(Vec3, Vec3)>,
        evened: &mut Evened,
        pressed: impl Fn(Vec3, Vec3, &Binding) -> Vec3,
    ) {
        self.skin.bend(&[], palette, out);
        let Evened { was, at, way, back } = evened;
        was.clear();
        was.extend(out.iter().map(|point| point.0));
        at.clone_from(was);
        self.even(at, way, share, ROUNDS);
        self.normals(at, way);
        back.clear();
        let lost = was.iter().zip(&*at).zip(&*way);
        // only what is along its normal, or the folds come back with it
        back.extend(lost.map(|((&was, &at), &n)| Vec3::new((was - at).dot(n), 0.0, 0.0)));
        self.even(back, was, share, ROUNDS_BACK);
        for ((at, &n), back) in at.iter_mut().zip(&*way).zip(&*back) {
            *at += n * back.x;
        }
        self.even(at, was, share, ROUNDS_LAST);
        self.normals(at, way);
        for (point, &at) in out.iter_mut().zip(&*at) {
            point.0 = at;
        }
        for (((_, normal), &way), much) in out.iter_mut().zip(&*way).zip(&self.much) {
            *normal = (*normal + (way - *normal) * det::min(4.0 * much * share, 1.0)).normalized();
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

    /// The joints it added.
    pub(crate) fn added(&self) -> [u16; 3] {
        [self.inner[0], self.inner[1], self.middle]
    }

    /// Moves the skin in `palette`, that of the pose to be drawn. Returns how much a [`Fold`] has to
    /// even out, 0 to 1.
    pub(crate) fn step(&self, skeleton: &Skeleton, palette: &mut [Xform]) -> f32 {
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
        smooth((det::max(legs[0].1, legs[1].1) - 0.05) / 0.3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let skin = Morph::new(&corners, &out, &on, &[], &[]).unwrap();
            let fold = Fold::new(skin, &corners, &on, 1, 0.95);
            let bend = |share: f32| {
                let (mut skin, mut next) = (Vec::new(), Evened::default());
                let still = [Xform::default()];
                fold.bend(&still, share, &mut skin, &mut next, |p, _, _| p);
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
