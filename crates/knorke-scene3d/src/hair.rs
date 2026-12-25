//! Single hairs over the cards of a hairstyle.
//!
//! A hairstyle is a mesh of cards, flat strips that carry the picture of many hairs. Close to the
//! eye [`Hairs`] lie on top: each point of a hair sticks to a triangle of the cards, so they go
//! wherever the cards go and need no motion of their own. They stand in random order: any first
//! part of them covers the whole head, only thinner. The renderer draws as many as it takes when
//! none is thinner than a pixel.

use std::collections::BTreeMap;

use knorke_math::{Vec3, det};
use knorke_types::{Handle, Seed, splitmix64, unit_f32};

use crate::mesh::Mesh;
use crate::texture::Texture;

/// Where a point of a hair sticks to the cards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HairPoint {
    /// Triangle of the cards.
    pub triangle: u32,
    /// How far along the edges from its first corner to the second and to the third, -4 to 4: a
    /// hair may leave its card.
    pub shares: [f32; 2],
    /// Metres off the triangle along its normal, at most [`HairPoint::REACH`].
    pub out: f32,
    /// Times the colour, 0 to 4.
    pub light: f32,
}

impl HairPoint {
    /// How far a point may stand off its place on the triangle.
    pub const REACH: f32 = 0.125;
}

/// The hairs of a hairstyle, all with as many points, from root to tip.
#[derive(Clone, Debug, Default)]
pub struct Hairs {
    per: usize,
    points: Vec<HairPoint>,
    widths: Vec<f32>,
}

/// Hairs on a posed mesh ([`MeshDraw::hairs`](crate::MeshDraw::hairs)); the GPU renderer's alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HairShow {
    /// In [`Scene3d::hairs`](crate::Scene3d::hairs), laid for the triangles of the mesh.
    pub hairs: Handle<Hairs>,
    /// Texture id of their colour, from the root at the top to the tip.
    pub texture: i32,
    /// How much of them, 0 to 1.
    pub share: f32,
    /// They cast shadows of their own, on each other too, where the sun's finer map reaches and
    /// from lamps close by; else only the cards do.
    pub cast: bool,
}

/// How [`Hairs::combed`] lays hairs over cards.
#[derive(Clone, Copy, Debug)]
pub struct Comb {
    /// Hairs to lay.
    pub count: usize,
    /// Points of each, at least 2.
    pub per: usize,
    /// How far the hairs stand off the cards, in metres.
    pub loose: f32,
    /// Of a hair, in metres.
    pub width: f32,
}

impl Default for Comb {
    fn default() -> Self {
        Self {
            count: 20_000,
            per: 12,
            loose: 0.004,
            width: 0.000_12,
        }
    }
}

/// A way across one triangle.
struct Leg {
    triangle: usize,
    from: [f32; 2],
    to: [f32; 2],
    length: f32,
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = splitmix64(self.0);
        unit_f32(self.0)
    }
}

struct Cards<'a> {
    mesh: &'a Mesh,
    texture: &'a Texture,
    /// Per edge of each triangle, from corner k to the next: the triangle behind it.
    next: Vec<[Option<u32>; 3]>,
    /// Twice the area of each triangle and of all before it.
    areas: Vec<f32>,
}

impl<'a> Cards<'a> {
    fn new(mesh: &'a Mesh, texture: &'a Texture) -> Self {
        // corners of neighbours are copies of each other
        let key = |i: usize| {
            let v = &mesh.vertices()[i];
            [v.x, v.y, v.z].map(|x| (x * 1e5).round() as i32)
        };
        let count = mesh.triangle_count();
        let edge = |t: usize, k: usize| {
            let (a, b) = (key(3 * t + k), key(3 * t + (k + 1) % 3));
            if a < b { (a, b) } else { (b, a) }
        };
        let mut edges = BTreeMap::<_, Vec<usize>>::new();
        for t in 0..count {
            for k in 0..3 {
                edges.entry(edge(t, k)).or_default().push(t);
            }
        }
        let next = (0..count).map(|t| {
            std::array::from_fn(|k| {
                // where cards touch, the one that goes on straight
                let bend = |o: &usize| mesh.normals()[t].dot(mesh.normals()[*o]);
                let others = edges[&edge(t, k)].iter().filter(|&&o| o != t);
                let best = others.max_by(|a, b| bend(a).total_cmp(&bend(b)))?;
                (bend(best) > 0.0).then_some(*best as u32)
            })
        });
        let mut map = Self {
            mesh,
            texture,
            next: next.collect(),
            areas: Vec::new(),
        };
        let mut whole = 0.0;
        let areas = (0..count).map(|t| {
            let [a, b, c] = map.corners(t);
            whole += (b - a).cross(c - a).length();
            whole
        });
        map.areas = areas.collect();
        map
    }

    /// Anywhere on the cards: a triangle and shares.
    fn spot(&self, dice: &mut Dice) -> (usize, [f32; 2]) {
        let spot = dice.roll() * self.areas[self.areas.len() - 1];
        let t = self.areas.partition_point(|&a| a <= spot);
        let (u, v) = (dice.roll(), dice.roll());
        let inside = if u + v > 1.0 {
            [1.0 - u, 1.0 - v]
        } else {
            [u, v]
        };
        (t.min(self.areas.len() - 1), inside)
    }

    fn place(&self, p: &HairPoint) -> Vec3 {
        let [a, b, c] = self.corners(p.triangle as usize);
        a + (b - a) * p.shares[0] + (c - a) * p.shares[1]
    }

    /// Adds the length of a hair to the triangles it lies on.
    fn cover(&self, hair: &[HairPoint], covered: &mut [f32]) {
        for pair in hair.windows(2) {
            let half = (self.place(&pair[1]) - self.place(&pair[0])).length() * 0.5;
            for p in pair {
                covered[p.triangle as usize] += half;
            }
        }
    }

    fn corners(&self, t: usize) -> [Vec3; 3] {
        std::array::from_fn(|k| {
            let v = &self.mesh.vertices()[3 * t + k];
            Vec3::new(v.x, v.y, v.z)
        })
    }

    /// Shares of the point `p` of triangle `t`.
    fn shares(&self, t: usize, p: Vec3) -> [f32; 2] {
        let [a, b, c] = self.corners(t);
        along(b - a, c - a, p - a)
    }

    /// Whether the picture on the cards shows hair there.
    fn hairy(&self, t: usize, [u, v]: [f32; 2]) -> bool {
        let [a, b, c] = [0, 1, 2].map(|k| &self.mesh.vertices()[3 * t + k]);
        let at = |a: f32, b: f32, c: f32| a + (b - a) * u + (c - a) * v;
        self.texture.sample(at(a.u, b.u, c.u), at(a.v, b.v, c.v))[3] >= 128
    }

    /// Follows the strands from `shares` on triangle `t` to where the hair on the card ends,
    /// against them if `sign` is -1.
    fn follow(&self, mut t: usize, mut shares: [f32; 2], mut sign: f32) -> Vec<Leg> {
        // more triangles than any strand crosses; the way could go round in a circle
        const LEGS: usize = 300;
        // a gap between two locks of the picture no longer than this is not the end
        const GAP: f32 = 0.008;
        const STEP: f32 = 0.004;
        let (mut sure, mut bare) = (0, 0.0);
        let mut legs = Vec::new();
        let mut before = usize::MAX;
        let mut ahead = Vec3::default();
        while legs.len() < LEGS {
            let [a, b, c] = self.corners(t);
            let [u, v] = shares;
            let s = &self.mesh.strands()[3 * t..3 * t + 3];
            let mut way = (s[0] * (1.0 - u - v) + s[1] * u + s[2] * v) * sign;
            // the next triangle may give its strands the other way round
            if way.dot(ahead) < 0.0 {
                (way, sign) = (way * -1.0, -sign);
            }
            ahead = way;
            let [du, dv] = along(b - a, c - a, way);
            // which edge comes first: that from corner 0 to 1 has v = 0, and so on
            let sides = [(v, dv), (1.0 - u - v, -du - dv), (u, du)];
            let mut first: Option<(f32, usize)> = None;
            for (k, (at, speed)) in sides.into_iter().enumerate() {
                if speed < -1e-6 {
                    let far = det::max(at, 0.0) / -speed;
                    if first.is_none_or(|(f, _)| far < f) {
                        first = Some((far, k));
                    }
                }
            }
            let Some((far, k)) = first else { break };
            let to = [u + du * far, v + dv * far];
            // in pieces short enough to see where the hair ends
            let length = (way * far).length();
            let pieces = (length / STEP).ceil().clamp(1.0, 64.0);
            let at = |k: f32| [0, 1].map(|i| shares[i] + (to[i] - shares[i]) * k / pieces);
            for k in 0..pieces as usize {
                let (from, to) = (at(k as f32), at(k as f32 + 1.0));
                legs.push(Leg {
                    triangle: t,
                    from,
                    to,
                    length: length / pieces,
                });
                if self.hairy(t, to) {
                    (sure, bare) = (legs.len(), 0.0);
                } else {
                    bare += length / pieces;
                }
            }
            if bare > GAP {
                break;
            }
            let Some(next) = self.next[t][k].map(|n| n as usize) else {
                break;
            };
            if next == before {
                break; // two strands that run against each other
            }
            let p = a + (b - a) * to[0] + (c - a) * to[1];
            (before, t) = (t, next);
            shares = self.shares(t, p);
        }
        legs.truncate(sure);
        legs
    }
}

/// `d` as shares of the edges `e` and `f`, without what sticks out of their plane.
fn along(e: Vec3, f: Vec3, d: Vec3) -> [f32; 2] {
    let (ee, ef, ff) = (e.dot(e), e.dot(f), f.dot(f));
    let (de, df) = (d.dot(e), d.dot(f));
    let det = ee * ff - ef * ef;
    if det <= 0.0 {
        return [0.0; 2];
    }
    [(de * ff - df * ef) / det, (df * ee - de * ef) / det]
}

impl Hairs {
    /// No hair is wider, in metres.
    pub const WIDEST: f32 = 0.0005;

    /// Hairs of `per` points each, `widths` metres wide.
    ///
    /// # Panics
    /// If `per` is below 2 or there are not `per` points for each width.
    pub fn new(per: usize, points: Vec<HairPoint>, widths: Vec<f32>) -> Self {
        assert!(per >= 2, "a hair has two ends");
        assert_eq!(points.len(), per * widths.len(), "points for each hair");
        Self {
            per,
            points,
            widths,
        }
    }

    /// Lays hairs over `cards` along their [strands](Mesh::with_strands), as many on each
    /// piece as it is large, where `texture` is not see-through. Without strands, or on cards
    /// shorter than hair, there are none.
    pub fn combed(cards: &Mesh, texture: &Texture, comb: Comb, seed: Seed) -> Self {
        let mut hairs = Self::new(comb.per.max(2), Vec::new(), Vec::new());
        if cards.strands().is_empty() || cards.triangle_count() == 0 {
            return hairs;
        }
        let map = Cards::new(cards, texture);
        for i in 0..comb.count {
            let mut dice = Dice(seed.derive(i as u64).0);
            let mut spots = (0..20).map(|_| map.spot(&mut dice));
            let hairy = spots.find(|&(t, at)| map.hairy(t, at));
            if let Some(spot) = hairy {
                hairs.lay(&map, spot, comb, &mut dice);
            }
        }
        hairs
    }

    /// Lays more hairs, at most `comb.count`, where these leave the `cards` barer than they
    /// mostly are, as dark and as wide as those; `comb.per` and `comb.width` do not count.
    #[must_use]
    pub fn filled(mut self, cards: &Mesh, texture: &Texture, comb: Comb, seed: Seed) -> Self {
        let (per, old) = (self.per, self.widths.len());
        if cards.strands().is_empty() || old == 0 {
            return self;
        }
        let map = Cards::new(cards, texture);
        // metres of hair on each triangle
        let mut covered = vec![0.0; cards.triangle_count()];
        for hair in self.points.chunks(per) {
            map.cover(hair, &mut covered);
        }
        let area = |t: usize| map.areas[t] - if t > 0 { map.areas[t - 1] } else { 0.0 };
        let dense = |covered: &[f32], t: usize| covered[t] / det::max(area(t), 1e-9);
        // as dense as half of what has hair
        let mut some: Vec<usize> = (0..covered.len()).filter(|&t| covered[t] > 0.0).collect();
        some.sort_by(|&a, &b| dense(&covered, a).total_cmp(&dense(&covered, b)));
        let half = 0.5 * some.iter().map(|&t| area(t)).sum::<f32>();
        let mut sum = 0.0;
        let middle = some.iter().find(|&&t| {
            sum += area(t);
            sum >= half
        });
        let Some(goal) = middle.map(|&t| dense(&covered, t)) else {
            return self;
        };
        let comb = Comb {
            per,
            width: self.widths.iter().sum::<f32>() / old as f32,
            ..comb
        };
        let lights: Vec<f32> = (0..per)
            .map(|k| {
                let there = self.points.iter().skip(k).step_by(per);
                there.map(|p| p.light).sum::<f32>() / old as f32
            })
            .collect();
        for i in 0..comb.count {
            let mut dice = Dice(seed.derive(i as u64).0);
            let (t, at) = map.spot(&mut dice);
            let bare = 1.0 - dense(&covered, t) / goal;
            if dice.roll() >= bare || !map.hairy(t, at) {
                continue;
            }
            let first = self.points.len();
            self.lay(&map, (t, at), comb, &mut dice);
            let hair = &mut self.points[first..];
            for (p, light) in hair.iter_mut().zip(&lights) {
                p.light = det::min(p.light * light, 4.0);
            }
            map.cover(hair, &mut covered);
        }
        // any first part of them is to cover the whole head
        let mut order: Vec<usize> = (0..self.widths.len()).collect();
        order.sort_by_key(|&i| seed.derive(!(i as u64)).0);
        let points = order.iter().flat_map(|&i| &self.points[i * per..][..per]);
        Self {
            per,
            points: points.copied().collect(),
            widths: order.iter().map(|&i| self.widths[i]).collect(),
        }
    }

    /// Lays one hair through the `spot`, unless it would be stubble at the rim of a card.
    fn lay(&mut self, map: &Cards<'_>, (t, start): (usize, [f32; 2]), comb: Comb, dice: &mut Dice) {
        const SHORTEST: f32 = 0.015;
        let per = self.per;
        let mut legs = map.follow(t, start, -1.0);
        legs.reverse();
        for l in &mut legs {
            (l.from, l.to) = (l.to, l.from);
        }
        legs.extend(map.follow(t, start, 1.0));
        let length: f32 = legs.iter().map(|l| l.length).sum();
        if length < SHORTEST {
            return;
        }
        // no two run quite alike, and all the less the further from the head
        let (off, wave, phase) = (dice.roll(), dice.roll(), dice.roll() * 6.3);
        // what lies deeper gets less light
        let light = 0.6 + 0.4 * off + 0.2 * dice.roll();
        let (mut leg, mut passed) = (0, 0.0);
        let first = self.points.len();
        for k in 0..per {
            let share = k as f32 / (per - 1) as f32;
            while leg + 1 < legs.len() && passed + legs[leg].length < share * length {
                passed += legs[leg].length;
                leg += 1;
            }
            let l = &legs[leg];
            let on = (share * length - passed) / det::max(l.length, 1e-9);
            let on = on.clamp(0.0, 1.0);
            let sway = det::sin(phase + share * (3.0 + 5.0 * wave)) * share;
            let t = l.triangle;
            let [a, b, c] = map.corners(t);
            let across = (map.mesh.strands()[3 * t]).cross(map.mesh.normals()[t]);
            let aside = along(b - a, c - a, across * (0.5 * comb.loose * sway));
            self.points.push(HairPoint {
                triangle: t as u32,
                shares: std::array::from_fn(|i| l.from[i] + (l.to[i] - l.from[i]) * on + aside[i]),
                out: comb.loose * off * (0.4 + 0.6 * share),
                light,
            });
        }
        let width = comb.width * (0.75 + 0.5 * dice.roll());
        self.widths.push(det::min(width, Self::WIDEST));
        // nothing says at which end a strand grows: hair hangs
        let hair = &mut self.points[first..];
        if map.place(&hair[per - 1]).y > map.place(&hair[0]).y {
            hair.reverse();
        }
    }

    /// Points of each hair.
    pub fn per(&self) -> usize {
        self.per
    }

    /// Hair by hair.
    pub fn points(&self) -> &[HairPoint] {
        &self.points
    }

    /// In metres, one for each hair.
    pub fn widths(&self) -> &[f32] {
        &self.widths
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprite::Vertex;

    /// A card of `rows` squares one after the other down from y = 1, 0.1 wide.
    fn card(rows: usize, strand: Vec3) -> Mesh {
        let step = 1.0 / rows as f32;
        let at = |x: f32, row: usize| Vertex {
            x,
            y: 1.0 - row as f32 * step,
            ..Vertex::default()
        };
        let square = |r| {
            let (a, b, c, d) = (at(0.0, r), at(0.1, r), at(0.1, r + 1), at(0.0, r + 1));
            [a, b, c, a, c, d]
        };
        let vertices: Vec<_> = (0..rows).flat_map(square).collect();
        let n = vertices.len();
        let mesh = Mesh::new(&vertices);
        let normal = mesh.normals()[0];
        mesh.with_vertex_normals(vec![normal; n])
            .with_strands(vec![strand; n])
    }

    #[test]
    fn hairs_run_from_root_to_tip_whichever_way_the_strands_point() {
        let comb = Comb {
            count: 200,
            per: 6,
            ..Comb::default()
        };
        let full = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        for way in [-1.0, 1.0] {
            let mesh = card(7, Vec3::new(0.0, way, 0.0));
            let hairs = Hairs::combed(&mesh, &full, comb, Seed(3));
            assert_eq!(hairs.widths().len(), 200);
            for hair in hairs.points().chunks(6) {
                for (k, p) in hair.iter().enumerate() {
                    let t = 3 * p.triangle as usize;
                    let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices()[t + i].y);
                    let y = a + (b - a) * p.shares[0] + (c - a) * p.shares[1];
                    assert!((y - (1.0 - k as f32 / 5.0)).abs() < 1e-3, "{k}: {y}");
                    assert!(p.shares.iter().all(|s| (-0.05..1.05).contains(s)));
                }
            }
        }
        // its triangles do not agree which way
        let mut mixed = vec![Vec3::new(0.0, 1.0, 0.0); 42];
        mixed
            .chunks_mut(6)
            .for_each(|s| s[3..].fill(Vec3::new(0.0, -1.0, 0.0)));
        let mesh = card(7, Vec3::default()).with_strands(mixed);
        let hairs = Hairs::combed(&mesh, &full, comb, Seed(3));
        for hair in hairs.points().chunks(6) {
            let ends = [hair[0], hair[5]].map(|p| p.triangle / 2);
            assert_eq!(ends, [0, 6], "from the first square to the last");
        }
        let bald = Mesh::new(card(2, Vec3::default()).vertices());
        let hairs = Hairs::combed(&bald, &full, comb, Seed(3));
        assert!(hairs.widths().is_empty(), "no strands");
    }

    #[test]
    fn a_bare_half_is_filled_as_dense_as_the_other() {
        // two cards side by side; the hairs of the file lie on the first
        let one = card(7, Vec3::default());
        let mut vertices = one.vertices().to_vec();
        vertices.extend(one.vertices().iter().map(|v| Vertex { x: v.x + 0.2, ..*v }));
        let mesh = Mesh::new(&vertices);
        let (n, normal) = (vertices.len(), mesh.normals()[0]);
        let mesh =
            mesh.with_vertex_normals(vec![normal; n])
                .with_strands(vec![Vec3::new(0.0, -1.0, 0.0); n]);
        let full = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        let comb = Comb {
            count: 2000,
            ..Comb::default()
        };
        let strands = one.with_strands(vec![Vec3::new(0.0, -1.0, 0.0); n / 2]);
        let hairs = Hairs::combed(&strands, &full, comb, Seed(3));
        let more = Comb {
            count: 20_000,
            ..comb
        };
        let hairs = hairs.filled(&mesh, &full, more, Seed(4));
        let second = |hairs: &[HairPoint]| {
            let there = hairs.chunks(12).filter(|h| h[0].triangle >= 14);
            there.count()
        };
        let all = hairs.widths().len();
        let bare = second(hairs.points());
        assert!((1500..2700).contains(&bare), "{bare} of {all}");
        // mixed among the others
        let start = second(&hairs.points()[..12 * all / 4]);
        assert!((bare / 5..bare / 3).contains(&start), "{start} of {bare}");
    }

    #[test]
    fn hairs_end_where_the_picture_of_the_card_does() {
        // its lower half is see-through
        let picture = Texture::from_rgba(1, 2, &[255, 255, 255, 255, 0, 0, 0, 0]).unwrap();
        let strand = Vec3::new(0.0, -1.0, 0.0);
        let mut vertices = card(7, strand).vertices().to_vec();
        vertices.iter_mut().for_each(|v| v.v = 0.999 * (1.0 - v.y));
        let mesh = Mesh::new(&vertices);
        let (n, normal) = (vertices.len(), mesh.normals()[0]);
        let mesh = mesh
            .with_vertex_normals(vec![normal; n])
            .with_strands(vec![strand; n]);
        let comb = Comb {
            count: 100,
            ..Comb::default()
        };
        let hairs = Hairs::combed(&mesh, &picture, comb, Seed(3));
        assert_eq!(hairs.widths().len(), 100);
        for p in hairs.points() {
            let t = 3 * p.triangle as usize;
            let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices()[t + i].y);
            let y = a + (b - a) * p.shares[0] + (c - a) * p.shares[1];
            assert!(y > 0.49, "{y}");
        }
    }
}
