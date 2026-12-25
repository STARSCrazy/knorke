//! One piece of clothing for every body of the same mesh: `<piece>.sitz`, version 1, of the figure
//! editor (`docs/3d/figurenformat.md`), and how it is put on. The calculation follows
//! `src/core/wear-fit.js` of the project Figure, so that both show the same.
//!
//! The cloth goes along with the skin it hangs on, spans hollows, keeps its threads about as long
//! as they were, and gives way to the skin and to what is worn below.

use std::collections::BTreeMap;

use knorke_math::{Vec3, Vec3Ext, det};

use crate::hang::{carry, normals_of, trim_of};
use crate::near::Grid;

/// Points of the skin each point of the cloth hangs on.
const HOLD: usize = 4;
/// Least distance to the piece below, in metres; that to the skin is in the file.
const LAYER: f32 = 0.0045;
/// Large triangles are tried at places so far apart, as close as [`MANY`] places allow.
const STEPS: [f32; 4] = [0.006, 0.008, 0.012, 0.02];
const MANY: usize = 16_000;
/// So many points of what is below count for each place, and no farther ones.
const CLOSE: usize = 5;
const REACH: f32 = 0.045;

/// FNV-1a over the triangles, each index as four bytes: tells one mesh from another.
pub(crate) fn sum_of(indices: &[u32]) -> u32 {
    let bytes = indices.iter().flat_map(|i| i.to_le_bytes());
    bytes.fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// How a piece follows the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum How {
    /// All steps; what is worn above gives way to it.
    Cloth,
    /// Goes along with the skin and no more: shoes with heels, the roots of hair.
    Along,
    /// Moves and grows as a whole: a hat.
    Stiff,
}

/// Points hanging on others: which, how much on each, and how far off their mean.
struct Held {
    on: Vec<([u32; HOLD], [f32; HOLD])>,
    offset: Vec<Vec3>,
}

impl Held {
    fn anchors<'a>(&'a self, on: &'a [Vec3]) -> impl Iterator<Item = Vec3> + 'a {
        self.on.iter().map(|(hold, share)| {
            let parts = hold.iter().zip(share);
            parts.fold(Vec3::ZERO, |sum, (&i, &w)| sum + on[i as usize] * w)
        })
    }
}

/// How a piece sits on the body it was made on.
pub(crate) struct Seat {
    pub how: How,
    /// Per point of the mesh its point of the cloth: a seam of the picture is none of the cloth.
    pub group: Vec<u32>,
    /// The checksum of the body's triangles.
    pub skin: u32,
    /// The triangles by points of the cloth.
    pub tris: Vec<u32>,
    size: f32,
    stretch: f32,
    held: Held,
    gap: Vec<f32>,
    soft: Vec<f32>,
    /// Joints of its own, which hang on the cloth.
    joints: Held,
    /// The cloth where it was made.
    rest: Vec<Vec3>,
}

/// The body a piece is put on.
pub(crate) struct Skin<'a> {
    pub points: &'a [Vec3],
    /// How large it is beside others.
    pub size: f32,
}

/// What is left of a file, by words.
struct Words<'a>(std::slice::Iter<'a, [u8; 4]>);

impl Words<'_> {
    fn whole(&mut self, n: usize) -> Vec<u32> {
        let words = self.0.by_ref().take(n);
        words.map(|w| u32::from_le_bytes(*w)).collect()
    }

    fn floats(&mut self, n: usize) -> Vec<f32> {
        self.whole(n).into_iter().map(f32::from_bits).collect()
    }

    /// `n` that hang on some of `among`.
    fn held(&mut self, n: usize, among: usize) -> Result<Held, String> {
        let (on, share) = (self.whole(HOLD * n), self.floats(HOLD * n));
        let offset = self.floats(3 * n);
        if on.iter().any(|&i| i as usize >= among) {
            return Err(format!("something hangs on more than the {among} points"));
        }
        let (on, share) = (on.as_chunks().0, share.as_chunks().0);
        Ok(Held {
            on: on.iter().copied().zip(share.iter().copied()).collect(),
            offset: (offset.as_chunks::<3>().0.iter())
                .map(|&o| o.into())
                .collect(),
        })
    }
}

impl Seat {
    /// The seat in `bytes` for the part with `points` and `indices` as its file gives them.
    pub(crate) fn read(bytes: &[u8], points: &[Vec3], indices: &[u32]) -> Result<Self, String> {
        const HEAD: usize = 16;
        let mut words = Words(bytes.as_chunks::<4>().0.iter());
        let head = words.whole(HEAD);
        let &[
            magic,
            1,
            v,
            k,
            j,
            triangles,
            sum,
            body,
            _,
            skin,
            how,
            size,
            stretch,
            ..,
        ] = &head[..]
        else {
            return Err("no .sitz file of version 1".into());
        };
        if magic != u32::from_le_bytes(*b"KSIT") {
            return Err("no .sitz file".into());
        }
        let long = HEAD as u64 + u64::from(v) + 13 * u64::from(k) + 11 * u64::from(j);
        if 4 * long != bytes.len() as u64 {
            return Err(format!("{} bytes instead of {}", bytes.len(), 4 * long));
        }
        let (v, k, j) = (v as usize, k as usize, j as usize);
        if v != points.len() || triangles as usize != indices.len() / 3 || sum != sum_of(indices) {
            return Err("the seat belongs to another mesh".into());
        }
        let group = words.whole(v);
        if group.iter().any(|&g| g as usize >= k) {
            return Err(format!("points past the {k} of the cloth"));
        }
        let mut rest = vec![Vec3::ZERO; k];
        for (&g, &p) in group.iter().zip(points) {
            rest[g as usize] = p;
        }
        Ok(Self {
            how: match how {
                0 => How::Cloth,
                1 => How::Along,
                2 => How::Stiff,
                other => return Err(format!("sits in the unknown way {other}")),
            },
            skin,
            tris: indices.iter().map(|&i| group[i as usize]).collect(),
            group,
            size: f32::from_bits(size),
            stretch: f32::from_bits(stretch),
            held: words.held(k, body as usize)?,
            gap: words.floats(k),
            soft: words.floats(k),
            joints: words.held(j, k)?,
            rest,
        })
    }

    /// The point of the skin next to each point of the cloth.
    pub(crate) fn near(&self) -> Vec<u32> {
        self.held.on.iter().map(|(on, _)| on[0]).collect()
    }

    /// Where its own joints are when the cloth lies at `points`.
    pub(crate) fn joints(&self, points: &[Vec3], skin: &Skin) -> Vec<Vec3> {
        let grown = skin.size / self.size;
        let at = self.joints.anchors(points).zip(&self.joints.offset);
        at.map(|(at, &off)| at + off * grown).collect()
    }

    /// Where the points of the cloth are on `skin`, over what is `under` it: first the skin, then
    /// each piece already worn.
    pub(crate) fn fit(&self, skin: &Skin, under: &[Surface]) -> Vec<Vec3> {
        let grown = skin.size / self.size;
        let anchors: Vec<Vec3> = self.held.anchors(skin.points).collect();
        let rest = &self.rest;
        if self.how == How::Stiff {
            let was: Vec<Vec3> = (rest.iter().zip(&self.held.offset))
                .map(|(&r, &o)| r - o)
                .collect();
            let middle = |v: &[Vec3]| {
                let sum = v.iter().fold(Vec3::ZERO, |sum, &p| sum + p);
                sum * (1.0 / v.len().max(1) as f32)
            };
            let (to, from) = (middle(&anchors), middle(&was));
            let wide = |v: &[Vec3], m: Vec3| {
                let sum: f32 = v.iter().map(|&p| (p - m).length_squared()).sum();
                sum.sqrt()
            };
            let grown = wide(&anchors, to) / det::max(wide(&was, from), 1e-6);
            return rest.iter().map(|&p| to + (p - from) * grown).collect();
        }
        let net = Net::new(rest, &self.tris);
        // How far each point goes beyond growing as a whole. Loose and firm cloth takes on only
        // the coarse of it: a leather jacket does not wrap around every curve.
        let mut moved: Vec<Vec3> = (anchors.iter().zip(&self.held.offset).zip(rest))
            .map(|((&at, &off), &r)| at + (off - r) * grown)
            .collect();
        let firm = (1.0 - self.stretch / 0.5).clamp(0.0, 1.0);
        for _ in 0..(16.0 + 48.0 * firm).ceil() as u32 {
            for (k, links) in net.links.iter().enumerate() {
                let share = 0.6 * det::max(self.soft[k], firm);
                if share >= 0.02 && !links.is_empty() {
                    let mean = sum_at(&moved, links) * (1.0 / links.len() as f32);
                    let was = moved[k];
                    moved[k] = was + (mean - was) * share;
                }
            }
        }
        net.even_hem(&mut moved, 12);
        let mut points: Vec<Vec3> = moved
            .iter()
            .zip(rest)
            .map(|(&d, &r)| d + r * grown)
            .collect();
        if self.how == How::Along {
            return points;
        }

        self.span_hollows(&mut points, &net, grown);
        let was = points.clone();
        // Each thread wants to be as long as where it was made, times how much the cloth around
        // it is stretched here.
        let mut stretched = vec![(0.0_f32, 0.0_f32); points.len()];
        for &(a, b, long) in &net.threads {
            let now = (points[a as usize] - points[b as usize]).length();
            for i in [a, b] {
                let (sum, of) = &mut stretched[i as usize];
                (*sum, *of) = (*sum + now, *of + long);
            }
        }
        let scale = stretched.iter();
        let scale = scale.map(|&(sum, of)| if of > 0.0 { sum / of } else { grown });
        let mut scale: Vec<f32> = scale.collect();
        for _ in 0..6 {
            scale = (net.links.iter().zip(&scale))
                .map(|(links, own)| {
                    let sum: f32 = links.iter().map(|&o| scale[o as usize]).sum();
                    (own + sum) / (links.len() + 1) as f32
                })
                .collect();
        }
        let threads: Vec<(u32, u32, f32)> = (net.threads.iter())
            .map(|&(a, b, long)| (a, b, long * 0.5 * (scale[a as usize] + scale[b as usize])))
            .collect();

        let mut way = Way::new(&net, &self.gap, &self.tris, under);
        for round in 0..6 {
            for _ in 0..4 {
                for &(a, b, want) in &threads {
                    let (a, b) = (a as usize, b as usize);
                    let along = points[b] - points[a];
                    let long = along.length();
                    if (long - want).abs() < 1e-5 {
                        continue;
                    }
                    let pull = if long > want { 0.8 } else { 0.3 };
                    let step = along * (0.5 * pull * (long - want) / det::max(long, 1e-9));
                    points[a] += step;
                    points[b] -= step;
                }
            }
            way.give(&mut points, 3, round % 3 == 0);
        }
        // Giving way leaves noise: what it changed gets smooth, not the cloth itself.
        let mut by: Vec<Vec3> = points.iter().zip(&was).map(|(&p, &w)| p - w).collect();
        for _ in 0..4 {
            by = (net.links.iter().zip(&by))
                .map(|(links, &own)| (own + sum_at(&by, links)) * (1.0 / (links.len() + 1) as f32))
                .collect();
        }
        net.even_hem(&mut by, 6);
        points = was.iter().zip(&by).map(|(&w, &by)| w + by).collect();
        for round in 0..4 {
            if way.give(&mut points, 8, round % 2 == 0) < 3e-4 {
                break;
            }
        }
        carry(&trim_of(rest, &self.tris), rest, &mut points, grown);
        points
    }

    /// Cloth spans the hollows it did not have where it was made, the firmer the more.
    fn span_hollows(&self, points: &mut [Vec3], net: &Net, grown: f32) {
        let limit = 0.004 + 0.03 * (1.0 - self.stretch);
        let sunk = |p: &[Vec3], n: Vec3, k: usize| {
            let links = &net.links[k];
            let mean = sum_at(p, links) * (1.0 / links.len().max(1) as f32);
            if links.is_empty() {
                0.0
            } else {
                (mean - p[k]).dot(n)
            }
        };
        let whole: Vec<u32> = (0..points.len() as u32).collect();
        let normals = normals_of(&self.rest, &self.tris, &whole);
        let own: Vec<f32> = (normals.iter().enumerate())
            .map(|(k, &n)| det::max(grown * sunk(&self.rest, n, k), 0.0))
            .collect();
        let normals = normals_of(points, &self.tris, &whole);
        let mut risen = vec![0.0; points.len()];
        for _ in 0..40 {
            for k in 0..points.len() {
                if !net.rim[k].is_empty() || risen[k] >= limit {
                    continue;
                }
                let rise = 0.5 * (sunk(points, normals[k], k) - own[k] - 0.0003);
                let rise = det::min(limit - risen[k], rise);
                if rise > 0.0 {
                    risen[k] += rise;
                    points[k] += normals[k] * rise;
                }
            }
        }
    }
}

fn sum_at(v: &[Vec3], at: &[u32]) -> Vec3 {
    at.iter().fold(Vec3::ZERO, |sum, &i| sum + v[i as usize])
}

/// How the points of a piece hang together.
struct Net {
    links: Vec<Vec<u32>>,
    /// Per point its neighbours along the hem; empty away from it.
    rim: Vec<Vec<u32>>,
    /// Each edge with its length.
    threads: Vec<(u32, u32, f32)>,
    places: Places,
}

impl Net {
    fn new(points: &[Vec3], tris: &[u32]) -> Self {
        let mut links = vec![Vec::new(); points.len()];
        let mut sides = BTreeMap::<(u32, u32), u32>::new();
        for &[a, b, c] in tris.as_chunks::<3>().0 {
            for (a, b) in [(a, b), (b, c), (c, a)] {
                *sides.entry((a.min(b), a.max(b))).or_default() += 1;
                for (from, to) in [(a, b), (b, a)] {
                    let known: &mut Vec<u32> = &mut links[from as usize];
                    if from != to && !known.contains(&to) {
                        known.push(to);
                    }
                }
            }
        }
        let mut rim = vec![Vec::new(); points.len()];
        for ((a, b), _) in sides.into_iter().filter(|&((a, b), n)| n == 1 && a != b) {
            rim[a as usize].push(b);
            rim[b as usize].push(a);
        }
        let long = |a: u32, b: u32| (points[a as usize] - points[b as usize]).length();
        let threads = links.iter().zip(0..).flat_map(|(links, a)| {
            let ahead = links.iter().filter(move |&&b| b > a);
            ahead.map(move |&b| (a, b, long(a, b)))
        });
        Self {
            threads: threads.collect(),
            places: Places::new(points, tris),
            links,
            rim,
        }
    }

    /// A hem stays one line instead of following each hollow.
    fn even_hem(&self, v: &mut [Vec3], rounds: u32) {
        for _ in 0..rounds {
            let old = v.to_vec();
            for (k, rim) in self.rim.iter().enumerate().filter(|(_, r)| !r.is_empty()) {
                v[k] = (old[k] + sum_at(&old, rim) * (1.0 / rim.len() as f32)) * 0.5;
            }
        }
    }
}

/// Where a mesh is tried against what is below: at its points and in between on large triangles.
struct Places(Vec<([u32; 3], [f32; 3])>);

impl Places {
    fn new(points: &[Vec3], tris: &[u32]) -> Self {
        let tris = tris.as_chunks::<3>().0;
        let far = |a: u32, b: u32| (points[a as usize] - points[b as usize]).length();
        let long: Vec<f32> = (tris.iter())
            .map(|&[a, b, c]| det::max(far(a, b), det::max(far(b, c), far(c, a))))
            .collect();
        let pieces = |long: f32, step: f32| ((long / step).ceil() as u32).min(8);
        let inner = |m: u32| if m < 2 { 0 } else { (m + 1) * (m + 2) / 2 - 3 };
        let many = |step: f32| {
            let on: u32 = long.iter().map(|&l| inner(pieces(l, step))).sum();
            points.len() + on as usize
        };
        let step = STEPS.into_iter().find(|&s| many(s) < MANY);
        let step = step.unwrap_or(STEPS[3]);
        let corners = (0..points.len() as u32).map(|k| ([k; 3], [1.0, 0.0, 0.0]));
        let mut all: Vec<_> = corners.collect();
        for (t, &long) in tris.iter().zip(&long) {
            let m = pieces(long, step);
            for i in 0..=m {
                for j in 0..=m - i {
                    if m > 1 && i != m && j != m && i + j != 0 {
                        let [u, v] = [i, j].map(|x| x as f32 / m as f32);
                        all.push((*t, [1.0 - (i + j) as f32 / m as f32, u, v]));
                    }
                }
            }
        }
        Self(all)
    }

    fn of(&self, v: &[Vec3]) -> Vec<Vec3> {
        let at = |(t, w): &([u32; 3], [f32; 3])| {
            v[t[0] as usize] * w[0] + v[t[1] as usize] * w[1] + v[t[2] as usize] * w[2]
        };
        self.0.iter().map(at).collect()
    }
}

/// What cloth gives way to: points and where outside is.
pub(crate) struct Surface {
    normals: Vec<Vec3>,
    grid: Grid,
}

impl Surface {
    pub(crate) fn new(points: &[Vec3], normals: Vec<Vec3>) -> Self {
        Self {
            normals,
            grid: Grid::new(points),
        }
    }

    /// A piece already worn.
    pub(crate) fn worn(points: &[Vec3], tris: &[u32]) -> Self {
        let whole: Vec<u32> = (0..points.len() as u32).collect();
        let places = Places::new(points, tris);
        let normals = places.of(&normals_of(points, tris, &whole));
        Self::new(&places.of(points), normals)
    }

    /// How much `p`, whose outside is `n`, lacks to be `keep` above it, and which way that is.
    /// Counted are only points right below, no deeper than `deep`, that face alike by `facing`:
    /// not the arm beside the trunk, nor the narrow sides of straps, which would push sideways.
    fn lack(&self, near: &[u32], [p, n]: [Vec3; 2], [keep, deep, facing]: [f32; 3]) -> (f32, Vec3) {
        let mut most = (0.0, Vec3::ZERO);
        for &i in near.iter().take_while(|&&i| i != NONE) {
            let (off, out) = (p - self.grid.at(i), self.normals[i as usize]);
            let high = off.dot(out);
            if keep - high > most.0
                && high >= -deep
                && off.length_squared() - high * high <= 0.014 * 0.014
                && n.dot(out) >= facing
            {
                most = (keep - high, out);
            }
        }
        most
    }
}

const NONE: u32 = u32::MAX;

/// Cloth giving way to what is below.
struct Way<'a> {
    net: &'a Net,
    gap: &'a [f32],
    tris: &'a [u32],
    under: &'a [Surface],
    whole: Vec<u32>,
    /// Per surface and place the points nearby.
    near: Vec<Vec<[u32; CLOSE]>>,
}

impl<'a> Way<'a> {
    fn new(net: &'a Net, gap: &'a [f32], tris: &'a [u32], under: &'a [Surface]) -> Self {
        Self {
            net,
            gap,
            tris,
            under,
            whole: (0..gap.len() as u32).collect(),
            near: Vec::new(),
        }
    }

    /// Lifts `cloth` where it lacks distance, running out softly over `soften` rounds. Returns the
    /// most that was lacking. The points nearby hardly change: `look` for them only now and then.
    fn give(&mut self, cloth: &mut [Vec3], soften: u32, look: bool) -> f32 {
        let normals = normals_of(cloth, self.tris, &self.whole);
        let places = &self.net.places;
        let (points, outs) = (places.of(cloth), places.of(&normals));
        if look {
            let nearby = |s: &Surface| {
                let of = |&p: &Vec3| {
                    let mut best = [(f32::MAX, NONE); CLOSE];
                    s.grid.nearest(p, 2, &mut best);
                    best.map(|(far, i)| if far < REACH * REACH { i } else { NONE })
                };
                points.iter().map(of).collect()
            };
            self.near = self.under.iter().map(nearby).collect();
        }
        let mut need = vec![0.0_f32; cloth.len()];
        let mut ways = vec![Vec3::ZERO; cloth.len()];
        let mut most = 0.0;
        for (j, (t, share)) in places.0.iter().enumerate() {
            let all: f32 = share.iter().map(|w| w * w).sum();
            for (f, (surface, near)) in self.under.iter().zip(&self.near).enumerate() {
                let how = if f == 0 {
                    let gaps = t.map(|i| self.gap[i as usize]);
                    [gaps.into_iter().fold(f32::MAX, det::min), 0.04, 0.1]
                } else {
                    [LAYER, 0.03, 0.5]
                };
                let (lack, out) = surface.lack(&near[j], [points[j], outs[j]], how);
                if lack < 1e-5 {
                    continue;
                }
                most = det::max(most, lack);
                for (&i, &w) in t.iter().zip(share) {
                    let (i, x) = (i as usize, lack * w / all);
                    need[i] = det::max(need[i], x);
                    ways[i] += out * x;
                }
            }
        }
        if most == 0.0 {
            return 0.0;
        }
        let mut lift = need.clone();
        for _ in 0..soften {
            lift = (self.net.links.iter().zip(&lift).zip(&need))
                .map(|((links, &own), &need)| {
                    let sum: f32 = links.iter().map(|&o| lift[o as usize]).sum();
                    let mean = if links.is_empty() {
                        own
                    } else {
                        sum / links.len() as f32
                    };
                    det::max(need, 0.5 * (own + mean))
                })
                .collect();
        }
        for (k, p) in cloth.iter_mut().enumerate().filter(|(k, _)| lift[*k] > 0.0) {
            let way = if ways[k].length() > 1e-9 {
                ways[k].normalized()
            } else {
                normals[k]
            };
            *p += way * lift[k];
        }
        most
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROWS: u32 = 40;
    const AROUND: u32 = 48;

    /// A tube around the y axis, `wide(y)` in radius.
    fn tube(wide: impl Fn(f32) -> f32) -> Vec<Vec3> {
        let at = |k: u32| {
            let turn = (k % AROUND) as f32 / AROUND as f32 * std::f32::consts::TAU;
            let y = (k / AROUND) as f32 * 0.01;
            Vec3::new(wide(y) * det::sin(turn), y, wide(y) * det::cos(turn))
        };
        (0..ROWS * AROUND).map(at).collect()
    }

    fn net() -> Vec<u32> {
        let cells = (0..(ROWS - 1) * AROUND).map(|k| {
            let next = k / AROUND * AROUND + (k + 1) % AROUND;
            [k, next, k + AROUND, next, next + AROUND, k + AROUND]
        });
        cells.flatten().collect()
    }

    /// The file of a tube `off` a body 0.12 in radius, each point on the one of the skin below
    /// it, with a joint 0.1 above its first point.
    fn file(off: f32, how: u32) -> (Vec<u8>, Vec<Vec3>) {
        let (skin, cloth, net) = (tube(|_| 0.12), tube(|_| 0.12 + off), net());
        let n = cloth.len() as u32;
        let triangles = net.len() as u32 / 3;
        let mut words = vec![u32::from_le_bytes(*b"KSIT"), 1, n, n, 1, triangles];
        words.extend([sum_of(&net), n, triangles, sum_of(&net), how]);
        words.extend([1.0, 0.7, 0.0, 0.0, 0.0].map(f32::to_bits));
        words.extend(0..n);
        words.extend((0..n).flat_map(|k| [k; HOLD]));
        let whole = [1.0, 0.0, 0.0, 0.0].map(f32::to_bits);
        words.extend((0..n).flat_map(|_| whole));
        let offsets = cloth.iter().zip(&skin).map(|(&c, &s)| c - s);
        words.extend(offsets.flat_map(|o| [o.x, o.y, o.z].map(f32::to_bits)));
        words.extend((0..n).map(|_| 0.003_f32.to_bits()));
        words.extend((0..n).map(|_| 0.0_f32.to_bits()));
        words.extend([0; HOLD]);
        words.extend(whole);
        words.extend([0.0, 0.1, 0.0].map(f32::to_bits));
        (words.iter().flat_map(|w| w.to_le_bytes()).collect(), cloth)
    }

    fn radii(points: &[Vec3]) -> impl Iterator<Item = f32> {
        points.iter().map(|p| (p.x * p.x + p.z * p.z).sqrt())
    }

    #[test]
    fn a_piece_fits_a_wider_body_and_lies_over_what_is_worn() {
        let belly = |y: f32| 0.14 + 0.05 * det::exp(-(y - 0.2) * (y - 0.2) * 200.0);
        let body = tube(belly);
        let net = net();
        let whole: Vec<u32> = (0..body.len() as u32).collect();
        let mut under = vec![Surface::new(&body, normals_of(&body, &net, &whole))];
        let skin = Skin {
            points: &body,
            size: 1.0,
        };
        let mut below: Vec<f32> = radii(&body).collect();
        // the second was made for the bare body too
        for (off, least) in [(0.006, 0.0025), (0.004, 0.0035)] {
            let (bytes, points) = file(off, 0);
            let seat = Seat::read(&bytes, &points, &net).unwrap();
            let cloth = seat.fit(&skin, &under);
            for (r, below) in radii(&cloth).zip(&below) {
                let off = r - below;
                assert!((least..0.013).contains(&off), "{off} at {below}");
            }
            let joint = seat.joints(&cloth, &skin)[0];
            assert!((joint - cloth[0] - Vec3::new(0.0, 0.1, 0.0)).length() < 1e-6);
            under.push(Surface::worn(&cloth, &seat.tris));
            below = radii(&cloth).collect();
        }
    }

    #[test]
    fn a_stiff_piece_grows_as_a_whole() {
        let (bytes, points) = file(0.02, 2);
        let seat = Seat::read(&bytes, &points, &net()).unwrap();
        let body: Vec<Vec3> = (tube(|_| 0.12).iter())
            .map(|&p| p * 1.1 + Vec3::new(0.0, 0.3, 0.0))
            .collect();
        let skin = Skin {
            points: &body,
            size: 1.1,
        };
        for (at, was) in seat.fit(&skin, &[]).iter().zip(&points) {
            let want = *was * 1.1 + Vec3::new(0.0, 0.3, 0.0);
            assert!((*at - want).length() < 1e-4, "{at:?} {want:?}");
        }
    }

    #[test]
    fn a_file_that_does_not_fit_says_so() {
        let (bytes, points) = file(0.01, 0);
        let net = net();
        let why = |bytes: &[u8], net: &[u32]| Seat::read(bytes, &points, net).err().unwrap();
        assert!(why(&bytes[..40], &net).contains("version 1"));
        assert!(why(&bytes[4..], &net).contains(".sitz"));
        assert!(why(&bytes[..bytes.len() - 4], &net).contains("bytes instead of"));
        let mut turned = net.clone();
        turned.swap(0, 1);
        assert!(why(&bytes, &turned).contains("another mesh"));
        // the first word after the head tells which point of the cloth the first is
        let mut past = bytes.clone();
        past[64..68].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(why(&past, &net).contains("past the"));
        let unknown = [&bytes[..40], &[9, 0, 0, 0], &bytes[44..]].concat();
        assert!(why(&unknown, &net).contains("unknown way 9"));
    }
}
