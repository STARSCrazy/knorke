//! Tight clothes as cloth wears: a file gives them as a second skin. Here they get finer, span the
//! hollows of the body, fall from the widest place, and lie in a few soft folds.

use std::collections::BTreeMap;

use knorke_assets::{MeshPart, Rig, RigJoint, Surface};
use knorke_math::{Vec3, Vec3Ext, det};

use crate::near::Grid;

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

/// A mesh gets finer until it has about so many triangles.
const FINE: usize = 15_000;
/// Trousers and suits reach at least so far down a leg, in metres; else it is only an edge.
const LEG: f32 = 0.3;
/// The outline is measured on the triangles at places so far apart: coarse ones do not have a
/// point in each row.
const APART: f32 = 0.007;
/// What comes after so wide a gap is no part of the outline: a wide sleeve beside the trunk.
const GAP: f32 = 0.05;
/// Trousers that stretch so much lie on the legs anyway, and each millimetre off them would be a
/// fold in a bent knee.
const CLINGS: f32 = 0.85;

/// What cloth hangs around.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Limb {
    Trunk,
    Leg,
    /// Arms are thin, and cloth lies on them as it is.
    Other,
}

/// What the joints of a piece say about its points.
pub(crate) struct Joints {
    /// Per joint its limb, and for a leg whether it is the right one.
    limbs: Vec<(Limb, bool)>,
}

impl Joints {
    pub(crate) fn of(rig: &Rig) -> Self {
        const TRUNK: [&str; 5] = ["pelvis", "spine", "breast", "neck", "clavicle"];
        const LEGS: [&str; 5] = ["thigh", "calf", "patella", "foot", "ball"];
        let of = |j: &RigJoint| {
            let any = |names: [&str; 5]| names.iter().any(|t| j.name.starts_with(t));
            let limb = if any(TRUNK) {
                Limb::Trunk
            } else if any(LEGS) {
                Limb::Leg
            } else {
                Limb::Other
            };
            (limb, j.name.ends_with("_r"))
        };
        Self {
            limbs: rig.joints.iter().map(of).collect(),
        }
    }

    /// How much each point hangs on an arm or the head.
    pub(crate) fn arms(&self, part: &MeshPart) -> Vec<f32> {
        self.share(part, |l| l.0 == Limb::Other)
    }

    /// How much each point hangs on the joints `which` picks.
    fn share(&self, part: &MeshPart, which: impl Fn((Limb, bool)) -> bool) -> Vec<f32> {
        let skin = part.skin.iter();
        skin.flat_map(|s| s.joints.iter().zip(&s.weights))
            .map(|(j, w)| {
                let on = j.iter().zip(w);
                let on = on.filter(|(j, _)| which(self.limbs[usize::from(**j)]));
                on.map(|(_, w)| w).sum::<f32>().clamp(0.0, 1.0)
            })
            .collect()
    }
}

/// Where a piece ends and how it fits.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fit {
    /// 0 falls straight, 1 lies on the body again below each wide place.
    pub stretch: f32,
    /// 0 is a board that bends in wide arcs, 1 silk in deeper folds.
    pub soft: f32,
    /// So many metres of it below its upper edge lie on the body: a collar or a waistband.
    pub edge: f32,
    /// Below this height it is tucked in and stays as it is.
    pub belt: Option<f32>,
    /// Hangs around both legs as one: a robe.
    pub tube: bool,
}

/// How much each point of `part` hangs on the trunk and on either leg; a robe has no legs.
fn shares(part: &MeshPart, joints: &Joints, tube: bool) -> (Vec<f32>, [Vec<f32>; 2]) {
    let trunk = joints.share(part, |l| l.0 == Limb::Trunk || tube && l.0 == Limb::Leg);
    let leg = |right| joints.share(part, |l| !tube && l == (Limb::Leg, right));
    (trunk, [false, true].map(leg))
}

/// Whether `points` reach down the legs.
fn legged(points: &[Vec3], legs: &[Vec<f32>; 2]) -> bool {
    let on = points.iter().zip(legs[0].iter().zip(&legs[1]));
    let on = on.filter(|(_, (l, r))| *l + *r > 0.6);
    let (low, high) = on.fold((f32::MAX, f32::MIN), |(low, high), (p, _)| {
        (det::min(low, p.y), det::max(high, p.y))
    });
    high - low > LEG
}

fn points_of(part: &MeshPart) -> Vec<Vec3> {
    part.positions.iter().map(|&p| p.into()).collect()
}

/// How much of a piece at height `y` is not tucked in.
fn untucked(fit: &Fit, y: f32) -> f32 {
    fit.belt.map_or(1.0, |b| smooth((y - b - 0.04) / 0.12))
}

/// Where the points of a tight piece are when it hangs around the trunk and the legs.
pub(crate) fn drape(part: &MeshPart, joints: &Joints, fit: &Fit) -> Vec<Vec3> {
    let rest = points_of(part);
    let (trunk, legs) = shares(part, joints, fit.tube);
    let stretch = fit.stretch.clamp(0.0, 1.0);
    let legged = legged(&rest, &legs);
    let mut points = rest.clone();
    let high = points.iter().map(|p| p.y).fold(f32::MIN, det::max);
    // where the legs part, no trunk is left to go around
    let both = |&i: &usize| legged && trunk[i] > 0.3 && legs.iter().any(|l| l[i] > 0.3);
    let parts = (0..rest.len()).filter(both).map(|i| rest[i].y);
    let parts = parts.reduce(det::min);
    // at the sides hang the arms, but firm cloth stands off there all the same
    let side = 0.35 + 0.5 * (1.0 - stretch) * (1.0 - stretch);
    let mut around = |on: &[f32], leg: bool| {
        let cloth = [stretch, fit.soft.clamp(0.0, 1.0)];
        let Some(around) = Around::new(&rest, &part.indices, on, cloth, leg) else {
            return;
        };
        for ((p, &rest), &on) in points.iter_mut().zip(&rest).zip(on) {
            let on = smooth(on * 1.5 - 0.5);
            if on == 0.0 {
                continue;
            }
            let (out, far) = around.off(rest);
            let room = if leg {
                // between the legs there is none
                let outside = out.x * around.axis(rest.y).x.signum();
                0.15 + 0.85 * smooth(0.5 + outside)
            } else {
                side + (1.0 - side) * out.z.abs()
            };
            let free = smooth((high - fit.edge - rest.y) / 0.1) * untucked(fit, rest.y);
            let ends = match parts {
                Some(y) if !leg => smooth((rest.y - y - 0.06) / 0.12),
                _ => 1.0,
            };
            *p += out * (far * room * on * free * ends);
        }
    };
    around(&trunk, false);
    if legged && stretch < CLINGS {
        legs.iter().for_each(|leg| around(leg, true));
    }
    let same = welded(&rest);
    let tris: Vec<u32> = part.indices.iter().map(|&i| same[i as usize]).collect();
    carry(&trim_of(&rest, &tris), &rest, &mut points, 1.0);
    same.iter().map(|&i| points[i as usize]).collect()
}

/// Lets a tight piece hang, finer than its file gives it and with folds.
pub(crate) fn hang(part: &mut MeshPart, joints: &Joints, fit: Fit) {
    if !legged(&points_of(part), &shares(part, joints, false).1) {
        // the few triangles of a top have normals that show them
        part.normals = None;
    }
    while !part.indices.is_empty() && part.indices.len() / 3 < FINE {
        finer(part);
    }
    let rest = points_of(part);
    let mut points = drape(part, joints, &fit);
    let same = welded(&rest);
    let normals = normals_of(&rest, &part.indices, &same);
    let (trunk, _) = shares(part, joints, fit.tube);
    let deep = (1.0 - fit.stretch.clamp(0.0, 1.0)) * 2.0 * fit.soft.clamp(0.0, 1.0);
    let low = points.iter().map(|p| p.y).fold(f32::MAX, det::min);
    for ((p, n), &on) in points.iter_mut().zip(&normals).zip(&trunk) {
        *p += *n * (folds(*p, low) * deep * on * untucked(&fit, p.y));
    }
    moved(part, &points);
}

/// Moves the points of `part`. The file's normals are smoother than its triangles: only what
/// changes of these goes on top.
pub(crate) fn moved(part: &mut MeshPart, points: &[Vec3]) {
    let rest = points_of(part);
    let same = welded(&rest);
    let bent = normals_of(points, &part.indices, &same);
    let own = part.normals.take().filter(|own| own.len() == bent.len());
    let normals: Vec<Vec3> = match own {
        Some(own) => (own.iter().zip(&bent))
            .zip(normals_of(&rest, &part.indices, &same))
            .map(|((&own, &bent), was)| (Vec3::from(own) + bent - was).normalized())
            .collect(),
        None => bent,
    };
    part.positions = points.iter().map(|p| [p.x, p.y, p.z]).collect();
    part.normals = Some(normals.iter().map(|n| [n.x, n.y, n.z]).collect());
}

/// A point that goes with others, and how much with each.
pub(crate) type Sewn = (u32, [(u32, f32); 3]);

/// What is sewn onto the cloth, buttons and fringes: pieces of the mesh with less than a tenth of
/// the points of its largest. Each point goes with the three nearest of the cloth; what is below
/// six centimetres goes as a whole, or the cloth would pull a button long. `tris` without seams.
pub(crate) fn trim_of(points: &[Vec3], tris: &[u32]) -> Vec<Sewn> {
    const WHOLE: f32 = 0.06;
    fn top(root: &mut [u32], mut i: u32) -> u32 {
        while root[i as usize] != i {
            root[i as usize] = root[root[i as usize] as usize];
            i = root[i as usize];
        }
        i
    }
    let mut root: Vec<u32> = (0..points.len() as u32).collect();
    let mut used = vec![false; points.len()];
    for &[a, b, c] in tris.as_chunks::<3>().0 {
        for (a, b) in [(a, b), (b, c)] {
            let (a, b) = (top(&mut root, a), top(&mut root, b));
            root[a as usize] = b;
        }
        [a, b, c].iter().for_each(|&i| used[i as usize] = true);
    }
    let mut parts = BTreeMap::<u32, Vec<u32>>::new();
    for i in (0..points.len() as u32).filter(|&i| used[i as usize]) {
        parts.entry(top(&mut root, i)).or_default().push(i);
    }
    let most = parts.values().map(Vec::len).max().unwrap_or(0);
    let (small, main): (Vec<_>, Vec<_>) = parts.into_values().partition(|p| 10 * p.len() < most);
    if small.is_empty() {
        return Vec::new();
    }
    let main = main.concat();
    let cloth: Vec<Vec3> = main.iter().map(|&i| points[i as usize]).collect();
    let grid = Grid::new(&cloth);
    let hosts = |p: Vec3, reach: f32| {
        let mut near = [(f32::MAX, 0); 3];
        grid.nearest(p, 3, &mut near);
        let weight = near.map(|(far, _)| 1.0 / (far + 1e-7));
        let sum: f32 = weight.iter().sum();
        let on = std::array::from_fn(|k| (main[near[k].1 as usize], weight[k] / sum));
        (near[0].0 < reach * reach).then_some(on)
    };
    let mut out = Vec::new();
    for part in small {
        let at = || part.iter().map(|&i| points[i as usize]);
        let low = at().reduce(Vec3::min).unwrap_or_default();
        let high = at().reduce(Vec3::max).unwrap_or_default();
        let wide = high - low;
        let small = det::max(wide.x, det::max(wide.y, wide.z)) < WHOLE;
        let whole = small.then(|| hosts((low + high) * 0.5, 0.04)).flatten();
        let own = part
            .iter()
            .map(|&i| Some((i, whole.or_else(|| hosts(points[i as usize], 0.025))?)));
        out.extend(own.flatten());
    }
    out
}

/// Puts `trim` onto the cloth that went `from` one place `to` another and grew.
pub(crate) fn carry(trim: &[Sewn], from: &[Vec3], to: &mut [Vec3], grown: f32) {
    for (i, on) in trim {
        let by = on.iter().fold(Vec3::ZERO, |sum, &(h, w)| {
            sum + (to[h as usize] - from[h as usize] * grown) * w
        });
        to[*i as usize] = from[*i as usize] * grown + by;
    }
}

pub(crate) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// For each point the first at the same place: a seam of the picture is none of the cloth.
pub(crate) fn welded(points: &[Vec3]) -> Vec<u32> {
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

pub(crate) fn normals_of(points: &[Vec3], indices: &[u32], welded: &[u32]) -> Vec<Vec3> {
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
    let mut normals = normals_of(&points, &part.indices, &same);
    let own = part.normals.take().filter(|n| n.len() == points.len());
    if let Some(own) = &own {
        // both sides of a seam alike, or it opens
        let mut sums = vec![Vec3::ZERO; points.len()];
        for (&n, &i) in own.iter().zip(&same) {
            sums[i as usize] += Vec3::from(n);
        }
        normals = same
            .iter()
            .map(|&i| sums[i as usize].normalized())
            .collect();
    }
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
                normals.push((normals[i] + normals[j]).normalized());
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
    part.normals = own.map(|_| normals.iter().map(|n| [n.x, n.y, n.z]).collect());
}

/// Leaves out the triangles of `part` that were `gone` before it hung: the pieces [`finer`] made
/// of each lie in its place.
pub(crate) fn leave_out(part: &mut MeshPart, gone: &[bool]) {
    let triangles = part.indices.as_chunks::<3>().0;
    let pieces = triangles.len() / gone.len().max(1);
    let shown = triangles.iter().enumerate();
    let shown = shown.filter(|(i, _)| !gone[i / pieces]);
    part.indices = shown.flat_map(|(_, t)| *t).collect();
}

pub(crate) type Bound = ([u16; 4], [f32; 4]);

/// The four strongest joints of both.
pub(crate) fn between(a: Bound, b: Bound) -> Bound {
    most([a, b].into_iter().flat_map(|(j, w)| j.into_iter().zip(w)))
}

/// The four joints that pull most of those in `all`, which may name one more than once.
pub(crate) fn most(from: impl Iterator<Item = (u16, f32)>) -> Bound {
    let mut all: Vec<(u16, f32)> = Vec::with_capacity(9);
    for (joint, weight) in from {
        match all.iter_mut().find(|(j, _)| *j == joint) {
            Some(known) => known.1 += weight,
            None => all.push((joint, weight)),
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

/// Where cloth hangs around a trunk or a leg, by height and direction.
struct Around {
    low: f32,
    /// Its middle at `low`, and how that moves with the height.
    middle: [Vec3; 2],
    /// Distance of the cloth from the middle.
    cloth: Vec<[f32; TURNS]>,
}

impl Around {
    fn new(
        points: &[Vec3],
        tris: &[u32],
        share: &[f32],
        [stretch, soft]: [f32; 2],
        leg: bool,
    ) -> Option<Self> {
        let fall = FALL[0] + (FALL[1] - FALL[0]) * stretch * stretch;
        let mut on = Vec::new();
        for t in tris.as_chunks::<3>().0 {
            let t = t.map(|i| i as usize);
            if t.iter().any(|&i| share[i] <= 0.6) {
                continue;
            }
            let [a, b, c] = t.map(|i| points[i]);
            let long = det::max(
                (b - a).length(),
                det::max((c - b).length(), (a - c).length()),
            );
            let m = (long / APART).ceil().clamp(1.0, 12.0) as u32;
            for i in 0..=m {
                for j in 0..=m - i {
                    let [u, v] = [i, j].map(|x| x as f32 / m as f32);
                    on.push(a + (b - a) * u + (c - a) * v);
                }
            }
        }
        let on = || on.iter().copied();
        let low = on().map(|p| p.y).reduce(det::min)?;
        let high = on().map(|p| p.y).reduce(det::max)?;
        if high - low < if leg { LEG } else { 3.0 * ROW } {
            return None;
        }
        // the middle of what is within ten centimetres of `y`
        let middle = |y: f32| {
            let there = || on().filter(|p| (p.y - y).abs() < 0.1);
            let half = |of: fn(Vec3) -> f32| {
                let least = there().map(of).reduce(det::min)?;
                Some(0.5 * (least + there().map(of).reduce(det::max)?))
            };
            Some(Vec3::new(half(|p| p.x)?, y, half(|p| p.z)?))
        };
        let middle = if leg {
            let [a, b] = [middle(low)?, middle(high - 0.1)?];
            [a, (b - a) * (1.0 / (b.y - a.y))]
        } else {
            let near = on().map(|p| p.z).reduce(det::min)?;
            let far = on().map(|p| p.z).reduce(det::max)?;
            [
                Vec3::new(0.0, low, 0.5 * (near + far)),
                Vec3::new(0.0, 1.0, 0.0),
            ]
        };
        let mut around = Self {
            low,
            middle,
            cloth: Vec::new(),
        };
        let rows = ((high - low) / ROW) as usize + 1;
        let mut found = vec![Vec::new(); rows * TURNS];
        for p in on() {
            let (row, turn) = around.spot(p);
            let field = (row as usize).min(rows - 1) * TURNS + turn as usize % TURNS;
            found[field].push((p - around.axis(p.y)).length());
        }
        let mut skin: Vec<[f32; TURNS]> = Vec::with_capacity(rows);
        for row in found.as_chunks_mut::<TURNS>().0 {
            let mut known: [f32; TURNS] = std::array::from_fn(|k| {
                row[k].sort_by(f32::total_cmp);
                let first = row[k].first().copied().unwrap_or(0.0);
                let near = row[k].iter().scan(first, |last, &r| {
                    let next = r - *last <= GAP;
                    *last = r;
                    next.then_some(r)
                });
                near.last().unwrap_or(0.0)
            });
            // much farther out than the rest of the row is a sleeve too
            let mut usual: Vec<f32> = known.into_iter().filter(|r| *r > 0.0).collect();
            usual.sort_by(f32::total_cmp);
            let usual = usual.get(usual.len() / 2).copied().unwrap_or(0.0);
            known = known.map(|r| if r < 1.8 * usual { r } else { 0.0 });
            // directions without cloth lie between their neighbours
            let filled = std::array::from_fn(|k| {
                let next = |step: usize| {
                    let mut at = (1..=TURNS).map(|i| (i, known[(k + i * step) % TURNS]));
                    at.find(|(_, r)| *r > 0.0)
                };
                match (known[k], next(1), next(TURNS - 1)) {
                    (0.0, Some((i, a)), Some((j, b))) => {
                        (a * j as f32 + b * i as f32) / (i + j) as f32
                    }
                    (own, ..) => own,
                }
            });
            // a row without any is as the one below
            let below = skin.last().copied().filter(|_| usual == 0.0);
            skin.push(below.unwrap_or(filled));
        }
        // stretch pulls it into the hollows too
        let pull = if leg { stretch } else { 0.5 * stretch };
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
        for _ in 0..8 + (16.0 * (1.0 - soft)) as u32 {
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
        self.middle[0] + self.middle[1] * (y - self.low)
    }

    /// Row and direction, with their fractions.
    fn spot(&self, p: Vec3) -> (f32, f32) {
        let turn = {
            let from = p - self.axis(p.y);
            det::atan2(from.x, from.z)
        } / std::f32::consts::TAU;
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
        // what is far inside stays: the crotch of shorts, a lining
        let outer = smooth((from.length() / det::max(cloth, 1e-6) - 0.4) / 0.35);
        // comes softly to its most
        (
            from.normalized(),
            MOST * (1.0 - det::exp(-far / MOST)) * outer,
        )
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
            maps: knorke_assets::Maps::default(),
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

    fn fit(stretch: f32, belt: Option<f32>) -> Fit {
        Fit {
            stretch,
            soft: 0.5,
            edge: 0.07,
            belt,
            tube: false,
        }
    }

    #[test]
    fn cloth_falls_from_the_widest_place() {
        let joints = Joints {
            limbs: vec![(Limb::Trunk, false)],
        };
        let body = tube();
        let mut shirt = body.clone();
        hang(&mut shirt, &joints, fit(0.0, None));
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
        hang(&mut snug, &joints, fit(1.0, None));
        assert!(front(&snug, 0.2) < 0.153, "{}", front(&snug, 0.2));
        assert!(front(&snug, 0.3) > front(&tube(), 0.3) + 0.003);

        // tucked in, it stays on the body
        let mut tucked = tube();
        hang(&mut tucked, &joints, fit(0.0, Some(0.25)));
        assert!(front(&tucked, 0.2) < 0.153, "{}", front(&tucked, 0.2));
    }

    #[test]
    fn what_was_gone_before_it_hung_is_left_out_piece_by_piece() {
        let joints = Joints {
            limbs: vec![(Limb::Trunk, false)],
        };
        let mut shirt = tube();
        let high = |part: &MeshPart| -> Vec<bool> {
            let of =
                |t: &[u32; 3]| t.map(|i| part.positions[i as usize][1]).iter().sum::<f32>() > 1.2;
            part.indices.as_chunks::<3>().0.iter().map(of).collect()
        };
        let gone = high(&shirt);
        hang(&mut shirt, &joints, fit(0.7, None));
        let left = high(&shirt).iter().filter(|high| !**high).count();
        leave_out(&mut shirt, &gone);
        assert!(!high(&shirt).contains(&true));
        assert_eq!(shirt.indices.len(), 3 * left);
    }

    #[test]
    fn each_leg_of_trousers_hangs_by_itself() {
        let joints = Joints {
            limbs: vec![(Limb::Leg, false), (Limb::Leg, true)],
        };
        let mut both = tube();
        let count = both.positions.len();
        let mut right = tube();
        // the bulge of each outside
        (both.positions.iter_mut()).for_each(|p| *p = [p[2] + 0.25, p[1], -p[0]]);
        (right.positions.iter_mut()).for_each(|p| *p = [-p[2] - 0.25, p[1], p[0]]);
        both.positions.append(&mut right.positions);
        (both.indices).extend(right.indices.iter().map(|i| i + count as u32));
        if let (Surface::Texture { uv, .. }, Surface::Texture { uv: more, .. }) =
            (&mut both.surface, &right.surface)
        {
            uv.extend(more);
        }
        let (skin, more) = (both.skin.as_mut().unwrap(), right.skin.unwrap());
        skin.joints.extend(more.joints.iter().map(|_| [1, 0, 0, 0]));
        skin.weights.extend(more.weights);

        // how far from the middle of its leg the cloth is at most, outside and inside
        let wide = |part: &MeshPart, side: f32| {
            let near = |p: &&[f32; 3]| (p[1] - 0.2).abs() < 0.012 && p[0] * side > 0.0;
            let off = |p: &[f32; 3]| p[0].abs() - 0.25;
            let all = || part.positions.iter().filter(near).map(off);
            [
                all().reduce(det::max).unwrap(),
                -all().reduce(det::min).unwrap(),
            ]
        };
        let mut loose = both.clone();
        hang(&mut loose, &joints, fit(0.0, None));
        for side in [1.0, -1.0] {
            let [out, inside] = wide(&loose, side);
            assert!(out > 0.175, "falls from the widest place: {out}");
            assert!(inside < 0.165, "leaves the other leg its room: {inside}");
        }
        hang(&mut both, &joints, fit(1.0, None));
        let [out, inside] = wide(&both, 1.0);
        assert!(out < 0.153 && inside < 0.153, "{out} {inside}");
    }
}
