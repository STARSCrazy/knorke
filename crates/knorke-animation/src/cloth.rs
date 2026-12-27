//! Clothes on a figure: a [`Garment`] is the cut, shared by all who wear it, a [`Cloth`] is how
//! one of them hangs right now.
//!
//! Every point knows where the body alone would carry it ([`skin`]) and how far it may leave
//! that place. 0 is tight as a second skin and costs no simulation, a few centimetres follow
//! the body and crease, [`f32::INFINITY`] falls free as a skirt or a cloak. Game engines paint
//! the same number ("max distance"). In between the points keep their distances (extended
//! position-based dynamics, Macklin et al. 2016, with many small steps of a round there and back,
//! Macklin et al. 2019), are pushed by wind and slide off [`Capsule`]s.
//!
//! For the picture only, like [`Swing`](crate::Swing). A piece feels the ones it is worn over
//! ([`Cloth::step_over`]) down to single points of the skin, but not itself, and the ones below do not feel it.

use std::collections::BTreeMap;
use std::ops::Range;

use knorke_math::{Quat, Vec3, Vec3Ext, det};
use knorke_types::{Diagnostic, Parallel, Serial};

use crate::swing::{Around, Capsule, JUMP, LONGEST, arc, mix, nearest};
use crate::{Binding, Skeleton, Xform, blended, code, skin};

/// Longest step in seconds, for a loose piece and for a snug one; a frame takes as many as it
/// needs.
const STEP: [f32; 2] = [1.0 / 300.0, 1.0 / 100.0];
/// A piece no point of which may leave the body further than this is snug: it cannot stretch
/// far, and the body's outside keeps it off the limbs, so it needs fewer steps and no capsules.
const SNUG: f32 = 0.08;
/// How far the nearer end of a thread gives way against the farther one.
const NEARER: f32 = 0.9;
/// Grip on the floor and on blocks, as [`Fabric::friction`].
const FLOOR_GRIP: f32 = 1.0;
/// How far a limb may come within one frame and still be seen in time.
const REACH: f32 = 0.06;
/// Points looked at in one go: some 50 µs of work.
const CHUNK: usize = 256;
/// How near a piece below is looked for, and how far a point sunk into it still comes out again.
const NEAR: f32 = 0.045;
const SUNK: f32 = 0.04;
/// How far skin may have come through the middle of a triangle.
const THROUGH: f32 = 0.025;
/// Nearer beside a point than this the skin is flat.
const FLAT: f32 = 0.025;
/// Farther than this from where two were seen to meet they do not meet any more.
const LOST: f32 = 0.06;
/// How far a point is put back at once from a piece below. More, and it is seen to jump where
/// two press on it from both sides.
const MOST: f32 = 0.001;
/// How fast a limb pushes a point out of itself, beyond its own speed; one that swings through
/// a skirt would throw it about otherwise. And an arm, which only leans on the piece.
const OUT: f32 = 0.7;
const LEAN: f32 = 0.5;
/// How much speed a point gets per second from what holds it or presses on it.
const KICK: f32 = 10.0;
/// How often the pieces are parted once more at the end of a frame.
const PARTED: usize = 4;
/// Soaked cloth carries so many times its own weight in water, and bends so much more easily.
pub(crate) const WATER: f32 = 2.0;
const LIMP: f32 = 4.0;
/// Soaked cloth that comes so near to what is below is drawn there with this force per weight:
/// less than its own weight, or it could not slide down where it has been pushed up.
const STICKS: f32 = 0.03;
const DRAWN: f32 = 4.0;
/// How far beside a point something above a piece is no longer over it.
const BESIDE: f32 = 0.05;

/// What a garment is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fabric {
    /// How easily it folds: 0 is a board, 1 silk.
    pub soft: f32,
    /// How fast it comes to rest on the body: speed lost per second.
    pub damping: f32,
    /// How much the air pushes it, per unit of way through it: half the air's density over the
    /// weight of the cloth. 0 none, 1 wool, 3 silk.
    pub air: f32,
    /// How much of the figure's own way and turning it goes along with at once, 0 to 1: the
    /// rest it is pulled along by its threads and lags behind.
    pub carried: f32,
    /// How near two places of it that do not hang together may come; 0: it passes through
    /// itself.
    pub apart: f32,
    /// Grip on the body: 0 slides off, 0.3 is silk, with 1 it stays on a slope of 45 degrees.
    pub friction: f32,
    /// How far it stays off the body, in units.
    pub thickness: f32,
}

impl Default for Fabric {
    fn default() -> Self {
        Self {
            soft: 0.7,
            damping: 3.0,
            air: 0.5,
            carried: 0.0,
            apart: 0.0,
            friction: 0.3,
            thickness: 0.012,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Edge {
    /// The one nearer to where the piece is held first.
    ends: [u32; 2],
    /// How far each end gives way: held points not, and the nearer one less, so a long piece
    /// does not stretch under its own weight.
    share: [f32; 2],
    length: f32,
    /// How much it gives; 0 for the threads.
    give: f32,
}

/// The cut of one piece of clothing.
#[derive(Clone, Debug)]
pub struct Garment {
    /// Corners at one place in the rest pose are one point.
    points: Vec<Vec3>,
    bindings: Vec<Binding>,
    freedom: Vec<f32>,
    /// Per corner of the triangles its point.
    corners: Vec<u32>,
    /// From the held points outwards, so one round carries a pull through the whole piece.
    edges: Vec<Edge>,
    capsules: Vec<Capsule>,
    /// Per point and capsule: how near it may come. What is modelled inside may stay there.
    gaps: Vec<f32>,
    /// Per point: how far it may go towards the body, which is as far as it was modelled off it.
    inward: Vec<f32>,
    /// Joints whose capsules lie on the piece.
    outer: Vec<bool>,
    fabric: Fabric,
    /// Seconds.
    step: f32,
}

impl Garment {
    /// From triangles in the rest pose, three corners each, clockwise seen from outside; with
    /// the joints of each corner and how far it may leave the body.
    ///
    /// Fails with `knorke.animation.garment` if the lists differ in length, nothing holds the
    /// piece (no freedom of 0), or a binding or a capsule names a joint that is not there.
    pub fn new(
        skeleton: &Skeleton,
        corners: &[Vec3],
        bindings: &[Binding],
        freedom: &[f32],
        capsules: Vec<Capsule>,
        fabric: Fabric,
    ) -> Result<Self, Diagnostic> {
        let bad = |what: &str| Diagnostic::error(code("knorke.animation.garment"), what);
        if !corners.len().is_multiple_of(3)
            || corners.len() != bindings.len()
            || corners.len() != freedom.len()
        {
            return Err(bad(
                "whole triangles need joints and freedom for each corner",
            ));
        }
        let known = |j: u16| usize::from(j) < skeleton.joints().len();
        if !bindings.iter().all(|b| b.joints.iter().all(|&j| known(j)))
            || !capsules.iter().all(|c| known(c.joint))
        {
            return Err(bad(
                "a corner or a capsule hangs on a joint that is not there",
            ));
        }
        let snug = freedom.iter().all(|&f| f <= SNUG);
        let mut garment = Self {
            points: Vec::new(),
            bindings: Vec::new(),
            freedom: Vec::new(),
            corners: Vec::with_capacity(corners.len()),
            edges: Vec::new(),
            capsules: if snug { Vec::new() } else { capsules },
            gaps: Vec::new(),
            inward: Vec::new(),
            outer: Vec::new(),
            fabric,
            step: STEP[usize::from(snug)],
        };
        let mut places = BTreeMap::new();
        for ((p, b), &f) in corners.iter().zip(bindings).zip(freedom) {
            // a tenth of a millimetre
            let key = [p.x, p.y, p.z].map(|v| (v * 1e4).round() as i32);
            let i = *places.entry(key).or_insert_with(|| {
                garment.points.push(*p);
                garment.bindings.push(*b);
                garment.freedom.push(f);
                garment.points.len() as u32 - 1
            });
            garment.corners.push(i);
        }
        if !garment.freedom.contains(&0.0) {
            return Err(bad("nothing holds the piece: some corners need freedom 0"));
        }
        garment.sew();
        for &p in &garment.points {
            let mut inward = f32::INFINITY;
            for c in &garment.capsules {
                let frame = skeleton.rest(c.joint);
                let off = p - nearest(p, [frame.apply(c.a), frame.apply(c.b)]);
                let gap = det::min(c.radius + garment.fabric.thickness, off.length());
                garment.gaps.push(gap);
                inward = det::min(inward, off.length() - c.radius);
            }
            // without capsules nothing is known: as far as the cloth is thick
            if inward == f32::INFINITY {
                inward = 0.0;
            }
            garment.inward.push(det::max(inward, fabric.thickness));
        }
        Ok(garment)
    }

    /// Threads along the triangles' sides, and across each side one that holds against folds.
    fn sew(&mut self) {
        let mut sides: BTreeMap<[u32; 2], u32> = BTreeMap::new();
        let mut across = Vec::new();
        for t in self.corners.as_chunks::<3>().0 {
            for k in 0..3 {
                let (a, b, tip) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                match sides.insert([a.min(b), a.max(b)], tip) {
                    Some(other) if other != tip => across.push([other, tip]),
                    _ => {}
                }
            }
        }
        let soft = self.fabric.soft.clamp(0.0, 1.0);
        // per kilogram and metre; silk gives a thousand times more than felt
        let give = if soft > 0.0 {
            1e-6 * det::pow(1e4, soft)
        } else {
            0.0
        };
        let threads = sides.keys().map(|&s| (s, 0.0));
        let edges: Vec<_> = threads.chain(across.iter().map(|&a| (a, give))).collect();
        // steps from the nearest held point
        let mut far: Vec<u32> = self
            .freedom
            .iter()
            .map(|&f| if f <= 0.0 { 0 } else { u32::MAX })
            .collect();
        let mut row: Vec<u32> = (0..far.len() as u32)
            .filter(|&i| far[i as usize] == 0)
            .collect();
        let mut next = vec![Vec::new(); far.len()];
        for [a, b] in sides.keys().map(|s| s.map(|i| i as usize)) {
            next[a].push(b as u32);
            next[b].push(a as u32);
        }
        let mut done = 0;
        while let Some(&i) = row.get(done) {
            done += 1;
            for &j in &next[i as usize] {
                if far[j as usize] == u32::MAX {
                    far[j as usize] = far[i as usize] + 1;
                    row.push(j);
                }
            }
        }
        self.edges = edges
            .into_iter()
            // held at both ends: the body moves it
            .filter(|(e, _)| e.iter().any(|&i| self.freedom[i as usize] > 0.0))
            .map(|([a, b], give)| {
                let level = |i: u32| far[i as usize];
                let ends = if level(b) < level(a) { [b, a] } else { [a, b] };
                let mut share = ends.map(|i| f32::from(u8::from(self.freedom[i as usize] > 0.0)));
                if level(a) != level(b) {
                    share[0] *= NEARER;
                }
                (ends, share, give)
            })
            .map(|(ends, share, give)| Edge {
                ends,
                share,
                length: (self.points[ends[0] as usize] - self.points[ends[1] as usize]).length(),
                give,
            })
            .collect();
        let level = |e: &Edge| {
            let [a, b] = e.ends.map(|i| far[i as usize]);
            (a.min(b), a.max(b))
        };
        self.edges.sort_by_key(|e| (level(e), e.ends));
        // Within a level, rounds in which no two edges share a point: the processor then works
        // on several at once instead of waiting for the one before.
        let mut round = vec![0; self.edges.len()];
        let mut taken: BTreeMap<u32, u64> = BTreeMap::new();
        for (i, e) in self.edges.iter().enumerate() {
            if i > 0 && level(e) != level(&self.edges[i - 1]) {
                taken.clear();
            }
            let used = e.ends.map(|p| taken.get(&p).copied().unwrap_or(0));
            round[i] = (used[0] | used[1]).trailing_ones().min(63);
            for p in e.ends {
                *taken.entry(p).or_default() |= 1 << round[i];
            }
        }
        let mut order: Vec<_> = self.edges.drain(..).zip(round).collect();
        order.sort_by_key(|(e, round)| (level(e), *round));
        self.edges = order.into_iter().map(|(e, _)| e).collect();
    }

    /// Cuts the piece from `corners` instead of its modelled shape, one for each corner given to
    /// [`Garment::new`]: cut wider than it is modelled it lies in folds and has cloth to spare
    /// for a squat.
    ///
    /// # Panics
    /// If there is not one for each corner.
    pub fn with_cut(mut self, corners: &[Vec3]) -> Self {
        assert_eq!(corners.len(), self.corners.len(), "one per corner");
        let mut cut = self.points.clone();
        for (&i, &p) in self.corners.iter().zip(corners) {
            cut[i as usize] = p;
        }
        for e in &mut self.edges {
            let [a, b] = e.ends.map(|i| cut[i as usize]);
            e.length = (a - b).length();
        }
        self
    }

    /// What hangs on `joints` lies on the piece, not in it, as arms on a skirt: it presses it
    /// towards the body and never comes out from under it. For pieces without endless freedom.
    pub fn with_outer(mut self, joints: &[u16]) -> Self {
        let most = joints.iter().max().map_or(0, |&j| usize::from(j) + 1);
        self.outer = (0..most).map(|j| joints.contains(&(j as u16))).collect();
        let count = self.capsules.len();
        for (i, gap) in self.gaps.iter_mut().enumerate() {
            let c = self.capsules[i % count];
            if joints.contains(&c.joint) {
                *gap = c.radius + self.fabric.thickness;
            }
        }
        self
    }

    /// Lets each corner given to [`Garment::new`] sink that much further towards the body than
    /// it is modelled off it: a skirt sags between the legs, where nothing holds it up.
    ///
    /// # Panics
    /// If there is not one for each corner.
    pub fn with_sag(mut self, sag: &[f32]) -> Self {
        assert_eq!(sag.len(), self.corners.len(), "one per corner");
        let mut deepest = vec![0.0; self.points.len()];
        for (&i, &s) in self.corners.iter().zip(sag) {
            deepest[i as usize] = det::max(deepest[i as usize], s);
        }
        for (inward, s) in self.inward.iter_mut().zip(deepest) {
            *inward += s;
        }
        self
    }

    fn is_outer(&self, joint: u16) -> bool {
        self.outer.get(usize::from(joint)) == Some(&true)
    }

    /// Points that move on their own; the rest follow the body.
    pub fn point_count(&self) -> usize {
        self.points.len()
    }
}

/// What is tight, skin or clothes, as looser pieces feel it: some of its points.
#[derive(Clone, Debug)]
pub struct Tight {
    points: Vec<Vec3>,
    /// Outward at each point.
    outward: Vec<Vec3>,
    bindings: Vec<Binding>,
}

impl Tight {
    /// So far apart in metres are its points for loose clothes.
    pub const FINE: f32 = 0.0125;

    /// From triangles as [`Garment::new`] takes them, about one point every `apart` metres.
    ///
    /// # Panics
    /// If there is not one binding for each corner.
    pub fn new(corners: &[Vec3], bindings: &[Binding], apart: f32) -> Self {
        assert_eq!(corners.len(), bindings.len(), "one per corner");
        let mut cells: BTreeMap<[i32; 3], (Vec3, Vec3, Binding)> = BTreeMap::new();
        let triangles = corners.as_chunks::<3>().0.iter();
        for (t, on) in triangles.zip(bindings.as_chunks::<3>().0) {
            let n = (t[2] - t[0]).cross(t[1] - t[0]);
            for (&p, &b) in t.iter().zip(on) {
                let cell = (p * (1.0 / apart)).to_array().map(|x| x.floor() as i32);
                cells.entry(cell).or_insert((p, Vec3::default(), b)).1 += n;
            }
        }
        let mut tight = Self {
            points: Vec::new(),
            outward: Vec::new(),
            bindings: Vec::new(),
        };
        for (p, n, b) in cells.into_values() {
            // two sides in one cell have no outside
            if n.length_squared() > 0.0 {
                tight.points.push(p);
                tight.outward.push(n.normalized());
                tight.bindings.push(b);
            }
        }
        tight
    }
}

/// How one figure's [`Garment`] hangs.
#[derive(Clone, Debug, Default)]
pub struct Cloth {
    points: Vec<Vec3>,
    /// Before the step.
    old: Vec<Vec3>,
    speeds: Vec<Vec3>,
    /// Where the body carries the points, in the frame before and in this one.
    targets: [Vec<Vec3>; 2],
    /// Outward there, of this frame.
    outward: Vec<Vec3>,
    /// Outward of the cloth as it hangs.
    normals: Vec<Vec3>,
    push: Vec<Vec3>,
    /// The area around each point.
    areas: Vec<f32>,
    /// Pairs of its own points that may meet in this frame.
    folds: Vec<[u32; 2]>,
    ends: Vec<[[Vec3; 2]; 2]>,
    /// Point and capsule that may meet in this frame.
    near: Vec<[u32; 2]>,
    /// Where it may meet other pieces in this frame.
    over: Vec<Meeting>,
    /// How many points each piece below had then.
    known: Vec<u32>,
    /// Points of a piece below near this one.
    inside: Vec<u32>,
    /// What the threads found, per chunk.
    finds: Finds,
    /// Of something tight per point the joint it hangs on most.
    joints: Vec<u16>,
    /// `normals` in the frame before.
    before: Vec<Vec3>,
    /// The points of the piece below, and its own triangles.
    grid: Grid,
    cloth_grid: Grid,
    /// Per triangle a corner, the ways to the others and across them.
    planes: Vec<[Vec3; 4]>,
    /// From its middle to where it is held.
    up: Vec3,
    /// Seconds it has been in the wind.
    time: f32,
    /// Per point how wet it is; empty: dry.
    wet: Vec<f32>,
}

/// A place on a cloth, mixed from three of its points, that stays `gap` beyond the plane
/// through `at`.
#[derive(Clone, Copy, Debug)]
struct Meeting {
    points: [u32; 3],
    weights: [f32; 3],
    /// The piece below and its point there.
    with: [u32; 2],
    /// At the start of the frame and at its end.
    at: [Vec3; 2],
    n: [Vec3; 2],
    gap: f32,
}

#[derive(Clone, Debug, Default)]
struct Finds {
    over: Vec<Vec<Meeting>>,
    pairs: Vec<Vec<[u32; 2]>>,
}

/// Adds to `out` what `each` finds for `0..count`, in this order on any number of threads.
fn gather<T: Send>(
    pool: &impl Parallel,
    count: usize,
    finds: &mut Vec<Vec<T>>,
    out: &mut Vec<T>,
    each: impl Fn(usize, &mut Vec<T>) + Sync,
) {
    let chunks = count.div_ceil(CHUNK);
    if finds.len() < chunks {
        finds.resize_with(chunks, Vec::new);
    }
    pool.for_each_range_with(count, CHUNK, finds, |_, range, found| {
        range.for_each(|i| each(i, found));
    });
    finds.iter_mut().for_each(|found| out.append(found));
}

/// Lowest and highest corner of the box around `points`.
fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    let ends = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
    let each =
        |a: Vec3, b: Vec3, f: fn(f32, f32) -> f32| Vec3::new(f(a.x, b.x), f(a.y, b.y), f(a.z, b.z));
    points.fold((ends, ends * -1.0), |(low, high), p| {
        (each(low, p, det::min), each(high, p, det::max))
    })
}

/// Which boxes are near a place.
#[derive(Clone, Debug, Default)]
struct Grid {
    low: Vec3,
    /// Cells per unit.
    per: f32,
    size: [usize; 3],
    /// Per cell where its items begin; one more at the end.
    starts: Vec<u32>,
    items: Vec<u32>,
    /// Per item its first and its last cell.
    spans: Vec<[[u8; 3]; 2]>,
}

/// The cells from the first to the last in a grid of this size, those along x together.
fn rows([w, h, _]: [usize; 3], span: [[u8; 3]; 2], mut each: impl FnMut(Range<usize>)) {
    let [[x, y, z], [u, v, t]] = span.map(|cell| cell.map(usize::from));
    for z in z..=t {
        for y in y..=v {
            let row = (z * h + y) * w;
            each(row + x..row + u + 1);
        }
    }
}

impl Grid {
    /// A cell is this wide, or more in a large room.
    const CELL: f32 = 0.04;
    const MOST: f32 = 64.0;

    /// Sorts in the `count` boxes `of` gives.
    fn fill(
        &mut self,
        (low, high): (Vec3, Vec3),
        count: usize,
        of: impl Fn(usize) -> (Vec3, Vec3),
    ) {
        let wide = high - low;
        let widest = det::max(det::max(wide.x, wide.y), wide.z);
        self.low = low;
        self.per = 1.0 / det::max(Self::CELL, widest / Self::MOST);
        self.size = wide.to_array().map(|w| (w * self.per) as usize + 1);
        let [w, h, d] = self.size;
        self.starts.clear();
        self.starts.resize(w * h * d + 1, 0);
        let mut spans = core::mem::take(&mut self.spans);
        spans.clear();
        spans.extend((0..count).map(|i| self.ends(of(i))));
        for span in &spans {
            rows(self.size, *span, |row| {
                self.starts[row].iter_mut().for_each(|s| *s += 1);
            });
        }
        let mut sum = 0;
        for s in &mut self.starts {
            sum += *s;
            *s = sum;
        }
        self.items.clear();
        self.items.resize(sum as usize, 0);
        for (i, span) in spans.iter().enumerate().rev() {
            rows(self.size, *span, |row| {
                for start in &mut self.starts[row] {
                    *start -= 1;
                    self.items[*start as usize] = i as u32;
                }
            });
        }
        self.spans = spans;
    }

    /// The first and the last cell a box touches, or those at the edge beside it.
    fn ends(&self, (low, high): (Vec3, Vec3)) -> [[u8; 3]; 2] {
        let last = self.size.map(|n| n - 1);
        [low, high].map(|p| {
            // below 0 it is 0; at most `MOST` cells along each side
            let [x, y, z] = ((p - self.low) * self.per).to_array().map(|v| v as usize);
            [x.min(last[0]), y.min(last[1]), z.min(last[2])].map(|c| c as u8)
        })
    }

    /// What may touch the box; some of it more than once.
    fn visit(&self, near: (Vec3, Vec3), mut each: impl FnMut(usize)) {
        rows(self.size, self.ends(near), |row| {
            // cells side by side have their items one after the other
            let items = self.starts[row.start] as usize..self.starts[row.end] as usize;
            self.items[items].iter().for_each(|&i| each(i as usize));
        });
    }
}

/// One outward normal per point, longer where the triangles around it are larger.
fn normals(points: &[Vec3], corners: &[u32], out: &mut Vec<Vec3>) {
    out.clear();
    out.resize(points.len(), Vec3::default());
    for t in corners.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| points[i as usize]);
        let n = (c - a).cross(b - a);
        for &i in t {
            out[i as usize] += n;
        }
    }
    for n in out {
        *n = n.normalized();
    }
}

/// `v`, at most `most` long.
pub(crate) fn shortened(v: Vec3, most: f32) -> Vec3 {
    let long = v.length();
    if long > most { v * (most / long) } else { v }
}

/// The part of a move along a surface with normal `n` that grip takes back, at most `grip`.
pub(crate) fn held(moved: Vec3, n: Vec3, grip: f32) -> Vec3 {
    shortened(moved - n * moved.dot(n), grip)
}

/// `off` its place on the body as far as the `leash` lets it. The way `up` to where the piece is
/// held and past it is free, for loose cloth turns over there: a skirt in a wind from below.
fn leashed(off: Vec3, leash: f32, up: Vec3) -> Vec3 {
    let along = if leash > SNUG {
        up * det::max(off.dot(up), 0.0)
    } else {
        Vec3::default()
    };
    let rest = off - along;
    let far = rest.length();
    if far > leash {
        along + rest * (leash / far)
    } else {
        off
    }
}

impl Cloth {
    /// Lets the piece hang as modelled at the next step, for a figure put somewhere else or
    /// one that was not stepped for a while.
    pub fn restart(&mut self) {
        self.points.clear();
    }

    /// Says how wet it is, 0 to 1, by the place in the rest pose. Water makes it heavy and limp:
    /// it flutters less and sticks to what it is worn over.
    pub fn soak(&mut self, garment: &Garment, wet: impl Fn(Vec3) -> f32) {
        self.wet.clear();
        self.wet.extend(garment.points.iter().map(|&p| wet(p)));
        if self.wet.iter().all(|&w| w <= 0.0) {
            self.wet.clear();
        }
    }

    /// Takes the place of something tight on a body in `palette`, for [`Cloth::step_over`].
    ///
    /// # Panics
    /// If `palette` is not of the skeleton it was made for.
    pub fn lie(&mut self, tight: &Tight, palette: &[Xform]) {
        core::mem::swap(&mut self.normals, &mut self.before);
        self.points.clear();
        self.normals.clear();
        for ((&p, &n), b) in tight.points.iter().zip(&tight.outward).zip(&tight.bindings) {
            let moved = blended(b, palette);
            self.points.push(moved.apply(p));
            self.normals.push(moved.rotation.rotate(n));
        }
        if self.joints.len() != tight.bindings.len() {
            self.joints = tight.bindings.iter().map(Binding::most).collect();
        }
    }

    /// Moves the points of something tight ([`Cloth::lie`]) on: `by` tells from where one is, the
    /// way out of the body there and what it hangs on where it goes.
    pub fn give(&mut self, tight: &Tight, by: impl Fn(Vec3, Vec3, &Binding) -> Vec3) {
        let points = self.points.iter_mut().zip(&self.normals);
        for ((p, &n), b) in points.zip(&tight.bindings) {
            *p = by(*p, n, b);
        }
    }

    /// Where a ball on its way from `from` to `to` touches the points of this piece, which may be
    /// something tight ([`Cloth::lie`]); `None`: it passes.
    pub fn stops(&self, [from, to]: [Vec3; 2], radius: f32) -> Option<Vec3> {
        let way = to - from;
        let square = way.length_squared();
        let hit = |p: &Vec3| {
            let off = *p - from;
            let along = off.dot(way);
            let beside = off.length_squared() - along * along / square;
            let back = radius * radius - beside;
            // what is behind it does not stop it
            (back > 0.0 && along > 0.0).then(|| det::max(along - (back * square).sqrt(), 0.0))
        };
        let first = self.points.iter().filter_map(hit).reduce(det::min)?;
        (first < square).then(|| from + way * (first / square))
    }

    /// The nearest place to `at` where a ball does not touch it, as good as one that is stuck
    /// between two limbs finds it.
    pub fn free(&self, mut at: Vec3, radius: f32) -> Vec3 {
        for _ in 0..8 {
            let far = |p: &Vec3| (*p - at).length_squared();
            let near = self.points.iter().zip(&self.normals);
            let Some((p, n)) = near.min_by(|a, b| far(a.0).total_cmp(&far(b.0))) else {
                break;
            };
            let off = at - *p;
            let len = off.length();
            if len >= radius {
                break;
            }
            // from inside the way out is along the skin's own direction
            let out = if off.dot(*n) > 0.0 && len > 1e-6 {
                off * (1.0 / len)
            } else {
                *n
            };
            at = *p + out * (radius * 1.001);
        }
        at
    }

    /// Moves the piece on by `dt` seconds on a body in `palette` (of [`Skeleton::palette`],
    /// placed in the world).
    ///
    /// # Panics
    /// If `palette` is not of the skeleton the garment was made for.
    pub fn step(
        &mut self,
        garment: &Garment,
        skeleton: &Skeleton,
        palette: &[Xform],
        dt: f32,
        around: &Around<'_>,
    ) {
        self.step_over(&Serial, garment, skeleton, palette, dt, around, &[]);
    }

    /// [`Cloth::step`] over other pieces, which have to be stepped before it: a cloak lies on
    /// the skirt as it hangs now, and on what is tight ([`Cloth::lie`]). It looks for what is
    /// near on the threads of `pool`, with the same result on any number of them.
    ///
    /// # Panics
    /// If `palette` is not of the skeleton the garment was made for.
    #[allow(clippy::too_many_arguments)] // the frame's facts
    pub fn step_over(
        &mut self,
        pool: &impl Parallel,
        garment: &Garment,
        skeleton: &Skeleton,
        palette: &[Xform],
        dt: f32,
        around: &Around<'_>,
        below: &[Self],
    ) {
        let g = garment;
        self.targets.swap(0, 1);
        skin(&g.points, &g.bindings, palette, &mut self.targets[1]);
        normals(&self.targets[1], &g.corners, &mut self.outward);
        self.ends
            .resize(g.capsules.len(), [[Vec3::default(); 2]; 2]);
        for (e, c) in self.ends.iter_mut().zip(&g.capsules) {
            let frame = palette[usize::from(c.joint)].then(skeleton.rest(c.joint));
            *e = [e[1], [frame.apply(c.a), frame.apply(c.b)]];
        }
        self.before.clone_from(&self.normals);
        let lost = self.points.iter().any(|p| !p.length_squared().is_finite());
        let jumped = |(a, b): (&Vec3, &Vec3)| (*b - *a).length_squared() > JUMP * JUMP;
        let [before, now] = &self.targets;
        let anew = lost || self.points.len() != now.len() || before.iter().zip(now).any(jumped);
        if anew {
            let now = now.clone();
            self.points.clone_from(&now);
            self.targets[0] = now;
            self.speeds.clear();
            self.speeds.resize(self.points.len(), Vec3::default());
            self.ends.iter_mut().for_each(|e| e[0] = e[1]);
        }
        let now = self.targets[1].iter().zip(&g.freedom);
        let [(pins, held), (rest, loose)] = [true, false].map(|is_held| {
            let some = now.clone().filter(|(_, f)| (**f <= 0.0) == is_held);
            some.fold((Vec3::default(), 0.0), |(sum, n), (p, _)| {
                (sum + *p, n + 1.0)
            })
        });
        self.up = (pins * (1.0 / held) - rest * (1.0 / det::max(loose, 1.0))).normalized();
        let dt = dt.clamp(0.0, LONGEST);
        let steps = (dt / g.step).ceil();
        if steps > 0.0 {
            let same = |(n, o): (&u32, &Self)| *n as usize == o.points.len();
            let known = self.known.len() == below.len() && self.known.iter().zip(below).all(same);
            if anew || !known {
                self.look_below(pool, g, below);
            } else {
                // as the last frame left them, apart: the side something is on then is the one
                // it stays on, however far a limb goes until this picture
                for m in &mut self.over {
                    let [piece, k] = m.with.map(|i| i as usize);
                    let other = &below[piece];
                    let turn = arc(other.before[k], other.normals[k]);
                    m.at = [m.at[1], other.points[k]];
                    m.n = [m.n[1], turn.rotate(m.n[1])];
                }
            }
            let along = self.carry(g) * (1.0 / dt);
            self.time = (self.time + dt) % 64.0;
            self.blow(g, around, along, dt);
            self.look(pool, g);
            self.look_within(pool, g);
            for k in 0..steps as u32 {
                self.substep(g, dt / steps, 1.0 / steps, (k + 1) as f32 / steps, around);
            }
            // by now it meets them elsewhere
            self.look_below(pool, g, below);
            for _ in 0..PARTED {
                self.part(g, 1.0, 0.0, 0.0);
            }
        }
        normals(&self.points, &g.corners, &mut self.normals);
    }

    /// Moves everything the share [`Fabric::carried`] of the way and of the turn about the
    /// upright that what holds the piece takes in this frame; what is left is for the threads.
    /// Returns how far it went in the middle. After Enqvist, "The Secrets of Cloth Simulation
    /// in Alan Wake", 2010.
    fn carry(&mut self, g: &Garment) -> Vec3 {
        let share = g.fabric.carried;
        let pins = || (0..g.freedom.len()).filter(|&i| g.freedom[i] <= 0.0);
        let count = pins().count() as f32;
        let middle =
            |at: &[Vec3]| pins().fold(Vec3::default(), |sum, i| sum + at[i]) * (1.0 / count);
        let [from, to] = [middle(&self.targets[0]), middle(&self.targets[1])];
        let (mut sin, mut cos) = (0.0, 1e-9);
        for i in pins() {
            let (a, b) = (self.targets[0][i] - from, self.targets[1][i] - to);
            sin += a.z * b.x - a.x * b.z;
            cos += a.x * b.x + a.z * b.z;
        }
        let up = Vec3::new(0.0, 1.0, 0.0);
        let turn = Quat::from_axis_angle(up, det::atan2(sin, cos) * share);
        let way = (to - from) * share;
        let go = |p: &mut Vec3| *p = from + way + turn.rotate(*p - from);
        self.points.iter_mut().for_each(go);
        self.targets[0].iter_mut().for_each(go);
        self.ends
            .iter_mut()
            .for_each(|e| e[0].iter_mut().for_each(go));
        self.speeds.iter_mut().for_each(|s| *s = turn.rotate(*s));
        for m in &mut self.over {
            go(&mut m.at[0]);
            m.n[0] = turn.rotate(m.n[0]);
        }
        way
    }

    /// The push on each point for the `dt` seconds of this frame: gravity, and the air against
    /// each triangle, which drags and lifts by the square of its speed (Wilson et al.,
    /// "Simulating Wind Effects on Cloth and Hair in Disney's Frozen", 2014).
    /// Wind is rough: eddies drift along with it. In a smooth one a cloth along it would hang
    /// as in still air, for nothing gets behind it.
    ///
    /// The cloth is already carried along at `along`. Under water it floats.
    fn blow(&mut self, g: &Garment, around: &Around<'_>, along: Vec3, dt: f32) {
        /// The share of the push along the wind and the one straight off the cloth.
        const DRAG: f32 = 0.6;
        const LIFT: f32 = 0.6;
        /// How fast the eddies turn as a share of the wind, and how many fit into 2π units.
        const ROUGH: f32 = 0.3;
        const EDDIES: f32 = 9.0;
        let wind = around.wind - along;
        let rough = around.wind.length() * ROUGH;
        let drift = around.wind * self.time;
        self.push.clear();
        self.push.resize(self.points.len(), Vec3::default());
        self.areas.clear();
        self.areas.resize(self.points.len(), 1e-9);
        for t in g.corners.as_chunks::<3>().0 {
            let t = t.map(|i| i as usize);
            let [a, b, c] = t.map(|i| self.points[i]);
            let speed = (self.speeds[t[0]] + self.speeds[t[1]] + self.speeds[t[2]]) * (1.0 / 3.0);
            let across = (c - a).cross(b - a);
            let area = across.length();
            let mut air = wind - speed;
            if rough > 0.0 {
                let p = (a - drift) * EDDIES;
                let eddy = Vec3::new(
                    det::sin(p.y + 0.7 * p.z),
                    det::sin(p.z + 0.7 * p.x),
                    det::sin(p.x + 0.7 * p.y),
                );
                air += eddy * rough;
            }
            let n = across.normalized();
            let (fast, against) = (air.length(), n.dot(air));
            let push = air * (against.abs() * DRAG) + n * (against * fast * LIFT);
            // never faster than the air itself
            let much = g.fabric.air / (1.0 + g.fabric.air * fast * dt);
            for i in t {
                self.push[i] += push * (area * much);
                self.areas[i] += area;
            }
        }
        for (p, area) in self.push.iter_mut().zip(&self.areas) {
            *p = around.gravity + *p * (1.0 / area);
        }
        for (p, wet) in self.push.iter_mut().zip(&self.wet) {
            *p = around.gravity + (*p - around.gravity) * (1.0 / (1.0 + WATER * wet));
        }
        if let Some(water) = around.water {
            let at = self.points.iter().zip(&self.speeds);
            for (p, (&at, &speed)) in self.push.iter_mut().zip(at) {
                let push = water.push(at, speed + along, around.gravity, self.time);
                *p = push.unwrap_or(*p);
            }
        }
    }

    /// Collects which of its own points may meet before the next frame.
    fn look_within(&mut self, pool: &impl Parallel, g: &Garment) {
        self.folds.clear();
        if g.fabric.apart <= 0.0 {
            return;
        }
        let near = 2.0 * g.fabric.apart;
        let room = bounds(self.points.iter().copied());
        let count = self.points.len();
        (self.grid).fill(room, count, |i| (self.points[i], self.points[i]));
        let around = Vec3::new(near, near, near);
        let (points, grid) = (&self.points, &self.grid);
        let finds = &mut self.finds.pairs;
        gather(pool, count, finds, &mut self.folds, |i, found| {
            let p = points[i];
            grid.visit((p - around, p + around), |j| {
                let far = |at: &[Vec3]| (at[i] - at[j]).length_squared();
                // neighbours are held by their threads
                if j > i && far(points) < near * near && far(&g.points) > near * near {
                    found.push([i as u32, j as u32]);
                }
            });
        });
    }

    /// Collects which points a capsule may touch before the next frame.
    fn look(&mut self, pool: &impl Parallel, g: &Garment) {
        self.near.clear();
        let count = g.capsules.len();
        let (points, limbs) = (&self.points, &self.ends);
        let finds = &mut self.finds.pairs;
        gather(pool, points.len(), finds, &mut self.near, |i, found| {
            if g.freedom[i] <= 0.0 {
                return;
            }
            let p = points[i];
            for (c, ends) in limbs.iter().enumerate() {
                let gap = g.gaps[i * count + c] + REACH;
                let touches = |e: [Vec3; 2]| (p - nearest(p, e)).length_squared() < gap * gap;
                if touches(ends[1]) || touches(ends[0]) {
                    found.push([i as u32, c as u32]);
                }
            }
        });
        // the outer ones first: where an arm and a leg meet, the leg has the last word
        if !g.outer.is_empty() {
            let inner = |c: u32| !g.is_outer(g.capsules[c as usize].joint);
            self.near.sort_unstable_by_key(|&[i, c]| (inner(c), i, c));
        }
    }

    /// The surface around the place nearest to `p`, a place on it and outward there, for a `p`
    /// less than `deep` inside or outside. The mean of what is near, or it would jump from one
    /// point to the next where something slides along.
    pub(crate) fn under(&self, p: Vec3, deep: f32) -> Option<(Vec3, Vec3)> {
        let places = || self.points.iter().zip(&self.normals);
        let far = |at: Vec3| (at - p).length_squared();
        let near = places().map(|(at, _)| far(*at)).reduce(det::min)?;
        let reach = deep + BESIDE;
        if near > reach * reach {
            return None;
        }
        // as wide around `p` as reaches a hand's breadth beside the nearest
        let wide = near + BESIDE * BESIDE;
        let (mut at, mut n, mut sum) = (Vec3::default(), Vec3::default(), 0.0);
        for (&q, &out) in places() {
            let share = det::max(1.0 - far(q) / wide, 0.0);
            let share = share * share;
            at += q * share;
            n += out * share;
            sum += share;
        }
        let (at, n) = (at * (1.0 / sum), n.normalized());
        let up = (p - at).dot(n);
        let beside = (p - at - n * up).length_squared();
        (up.abs() < deep && beside < BESIDE * BESIDE).then_some((at, n))
    }

    /// Collects where the piece may meet others it is worn over: its points with their surface,
    /// and their points with its triangles, for skin is finer than cloth and comes through in
    /// the middle of a triangle first. Each pair is parted by a plane, after Chen et al.,
    /// "Divide and Truncate", 2026; there both sides stop before it, here the body goes its
    /// way and the cloth has to give.
    fn look_below(&mut self, pool: &impl Parallel, g: &Garment, below: &[Self]) {
        self.over.clear();
        self.known.clear();
        self.known
            .extend(below.iter().map(|o| o.points.len() as u32));
        if below.is_empty() {
            return;
        }
        normals(&self.points, &g.corners, &mut self.normals);
        let far = Vec3::new(NEAR, NEAR, NEAR);
        let (low, high) = bounds(self.points.iter().copied());
        let room = (low - far, high + far);
        let triangles = g.corners.as_chunks::<3>().0;
        let corners = |t: usize| triangles[t].map(|i| self.points[i as usize]);
        (self.cloth_grid).fill(room, triangles.len(), |t| bounds(corners(t).into_iter()));
        self.planes.clear();
        self.planes.extend((0..triangles.len()).map(|t| {
            let [a, b, c] = corners(t);
            [a, b - a, c - a, (c - a).cross(b - a)]
        }));
        for (piece, other) in below.iter().enumerate() {
            if other.points.is_empty() {
                continue;
            }
            let (points, normals) = (&other.points, &other.normals);
            // arms lean on it as capsules: their skin would tug at every point by itself
            let outer = |k: usize| other.joints.get(k).is_some_and(|&j| g.is_outer(j));
            let inside = |p: Vec3| {
                let (a, b) = (p - room.0, room.1 - p);
                [a, b].iter().all(|v| v.x > 0.0 && v.y > 0.0 && v.z > 0.0)
            };
            self.inside.clear();
            let ks = (0..)
                .zip(points)
                .filter(|(k, p)| inside(**p) && !outer(*k as usize));
            self.inside.extend(ks.map(|(k, _)| k));
            let near = &self.inside;
            self.grid.fill(room, near.len(), |j| {
                let p = points[near[j] as usize];
                (p, p)
            });
            let (own, grid) = (&self.points, &self.grid);
            let (finds, over) = (&mut self.finds.over, &mut self.over);
            gather(pool, own.len(), finds, over, |i, found| {
                if g.freedom[i] <= 0.0 {
                    return;
                }
                let p = own[i];
                let mut best = (f32::INFINITY, 0);
                // most lie close to it: farther away only where nothing is
                for reach in [0.4 * NEAR, NEAR] {
                    let far = Vec3::new(reach, reach, reach);
                    grid.visit((p - far, p + far), |j| {
                        let k = near[j] as usize;
                        let far = (points[k] - p).length_squared();
                        if far < best.0 {
                            best = (far, k);
                        }
                    });
                    if best.0 < reach * reach {
                        break;
                    }
                }
                let (far, k) = best;
                if far == f32::INFINITY {
                    return;
                }
                let (at, n) = (points[k], normals[k]);
                let up = (p - at).dot(n);
                let off = far.sqrt();
                // over it by the skin itself, from beside straight towards it
                let flat = far - up * up < FLAT * FLAT;
                let way = if flat || up <= 0.0 {
                    n
                } else {
                    (p - at) * (1.0 / off)
                };
                if off < NEAR && (up > 0.0 || (flat && -up < SUNK)) {
                    found.push(Meeting {
                        points: [i as u32; 3],
                        weights: [1.0, 0.0, 0.0],
                        with: [piece as u32, k as u32],
                        at: [at; 2],
                        n: [way; 2],
                        gap: g.fabric.thickness,
                    });
                }
            });
            let (grid, planes) = (&self.cloth_grid, &self.planes);
            gather(pool, near.len(), finds, over, |j, found| {
                let k = near[j] as usize;
                let (q, n) = (points[k], normals[k]);
                let gap = g.fabric.thickness * 0.5;
                let (from, to) = (q - n * THROUGH, q + n * SUNK);
                let mut best = (f32::INFINITY, [0.0; 3], 0);
                grid.visit(bounds([from, to].into_iter()), |t| {
                    let [a, ab, ac, across] = planes[t];
                    let (off, slope) = (q - a, across.dot(n));
                    if slope <= 0.0 {
                        return;
                    }
                    let per = 1.0 / slope;
                    let up = -off.dot(across) * per;
                    if up <= -THROUGH || up >= SUNK || up.abs() >= best.0 {
                        return;
                    }
                    // Möller and Trumbore 1997, along the normal
                    let (u, v) = (off.dot(n.cross(ac)) * per, n.dot(off.cross(ab)) * per);
                    if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                        best = (up.abs(), [1.0 - u - v, u, v], t);
                    }
                });
                if best.0 < f32::INFINITY {
                    found.push(Meeting {
                        points: triangles[best.2],
                        weights: best.1,
                        with: [piece as u32, k as u32],
                        at: [q; 2],
                        n: [n; 2],
                        gap,
                    });
                }
            });
        }
    }

    /// Brings the piece back over what it is worn over, as that lies `t` of the way through the
    /// frame; it came `share` of its way in the `h` seconds since the last time.
    fn part(&mut self, g: &Garment, t: f32, share: f32, h: f32) {
        for m in &self.over {
            let points = m.points.map(|i| i as usize);
            let (mut at, mut give) = (Vec3::default(), 0.0);
            for (i, w) in points.into_iter().zip(m.weights) {
                at += self.points[i] * w;
                if g.freedom[i] > 0.0 {
                    give += w * w;
                }
            }
            let n = mix(m.n, t);
            let off = at - mix(m.at, t);
            let deep = m.gap - off.dot(n);
            // a point of its own; the others are of what is below
            if let Some(wet) = self.wet.get(points[0]).filter(|_| m.weights[0] == 1.0)
                && deep < 0.0
                && deep > -STICKS
                && g.freedom[points[0]] > 0.0
            {
                self.points[points[0]] -= n * det::min(-deep, DRAWN * wet * h * h);
            }
            if deep <= 0.0 || give <= 0.0 || off.length_squared() > LOST * LOST {
                continue;
            }
            let comes = det::max((m.at[1] - m.at[0]).dot(n) * share, 0.0);
            for (i, w) in points.into_iter().zip(m.weights) {
                if g.freedom[i] > 0.0 {
                    self.points[i] += n * det::min(deep * w / give, comes + MOST);
                }
            }
        }
    }

    /// One step of `h` seconds, `share` of the frame; the body is `t` of the way through it.
    fn substep(&mut self, g: &Garment, h: f32, share: f32, t: f32, around: &Around<'_>) {
        let keep = 1.0 / (1.0 + g.fabric.damping * h);
        let target = |i: usize| mix([self.targets[0][i], self.targets[1][i]], t);
        // How the places it hangs on move. A loose point is calmed towards that and not towards
        // its own place on the body, which flies up behind a figure that bends down.
        let pins = (0..self.points.len()).filter(|&i| g.freedom[i] <= 0.0);
        let (sum, count) = pins.fold((Vec3::default(), 0.0), |(sum, n), i| {
            (sum + self.targets[1][i] - self.targets[0][i], n + 1.0)
        });
        let hung = sum * (share / (h * det::max(count, 1.0)));
        self.old.clone_from(&self.points);
        for (i, p) in self.points.iter_mut().enumerate() {
            *p = if g.freedom[i] <= 0.0 {
                target(i)
            } else {
                // calmed towards the body's own motion, so it does not drag when walking
                let body = if g.freedom[i] > SNUG {
                    hung
                } else {
                    (self.targets[1][i] - self.targets[0][i]) * (share / h)
                };
                *p + (body + (self.speeds[i] + self.push[i] * h - body) * keep) * h
            };
        }
        // there and back: one way only leaves a pull to one side, and the cloth trembles
        for e in g.edges.iter().chain(g.edges.iter().rev()) {
            let [a, b] = e.ends.map(|i| i as usize);
            let ([mut wa, mut wb], mut give) = (e.share, e.give);
            if let (Some(a), Some(b)) = (self.wet.get(a), self.wet.get(b)) {
                wa /= 1.0 + WATER * a;
                wb /= 1.0 + WATER * b;
                give *= 1.0 + LIMP * (a + b);
            }
            let along = self.points[b] - self.points[a];
            let len = along.length();
            if len > 1e-9 {
                let by = along * ((len - e.length) / (len * (wa + wb + give / (h * h))));
                self.points[a] += by * wa;
                self.points[b] -= by * wb;
            }
        }
        for f in &self.folds {
            let [a, b] = f.map(|i| i as usize);
            let along = self.points[b] - self.points[a];
            let len = along.length();
            if len < g.fabric.apart && len > 1e-6 {
                let by = along * (0.5 * (g.fabric.apart - len) / len);
                self.points[a] -= by;
                self.points[b] += by;
            }
        }
        for (i, p) in self.points.iter_mut().enumerate() {
            let freedom = g.freedom[i];
            if freedom <= 0.0 || freedom == f32::INFINITY {
                continue;
            }
            let at = target(i);
            let mut off = *p - at;
            let depth = off.dot(self.outward[i]) + g.inward[i];
            if depth < 0.0 {
                off -= self.outward[i] * depth;
                // it lies on the body there: grip, or it slides off a raised thigh
                let carried = (self.targets[1][i] - self.targets[0][i]) * share;
                let moved = at + off - self.old[i] - carried;
                off -= held(moved, self.outward[i], g.fabric.friction * -depth);
            }
            *p = at + leashed(off, freedom, self.up);
        }
        let count = g.capsules.len();
        for &[i, c] in &self.near {
            let (i, c) = (i as usize, c as usize);
            let [from, to] = self.ends[c];
            let p = self.points[i];
            let limb = [mix([from[0], to[0]], t), mix([from[1], to[1]], t)];
            let on = nearest(p, limb);
            let (off, gap) = (p - on, g.gaps[i * count + c]);
            let len = off.length();
            let finite = g.freedom[i] < f32::INFINITY;
            let leans = finite && g.is_outer(g.capsules[c].joint);
            let out = if leans {
                // from outside: to the side of the limb that faces the body
                let along = (limb[1] - limb[0]).normalized();
                let inward = self.outward[i] * -1.0;
                let n = (inward - along * inward.dot(along)).normalized();
                let deep = off.dot(n);
                let beside = (off - n * deep).length_squared();
                let need = det::max(gap * gap - beside, 0.0).sqrt();
                if need == 0.0 || deep >= need {
                    continue;
                }
                n * (need - deep)
            } else if len >= gap || len < 1e-6 {
                continue;
            } else {
                // a limb that shot past pushes the point back to the side it belongs on
                let side = target(i) - nearest(target(i), limb);
                let n = if finite && off.dot(side) < 0.0 {
                    side.normalized()
                } else {
                    off * (1.0 / len)
                };
                on + n * gap - p
            };
            let n = out.normalized();
            let carried = (mix(to, 0.5) - mix(from, 0.5)) * share;
            let (fast, grip) = if leans {
                // no grip: the piece would hang on the hands
                (LEAN * h, 0.0)
            } else {
                let comes = det::max((carried - (p - self.old[i])).dot(n), 0.0);
                (comes + OUT * h, g.fabric.friction)
            };
            let deep = det::min(out.length(), fast);
            // grip: the limb takes the point along as far as it presses
            let moved = p + n * deep - self.old[i];
            let held = held(moved - carried, n, grip * deep);
            // a limb never tears a point off its place: rather a little skin shows
            let at = target(i);
            self.points[i] = at + leashed(p + n * deep - held - at, g.freedom[i], self.up);
        }
        for ball in around.balls {
            let (at, gap) = (mix(ball.at, t), ball.radius + 0.5 * g.fabric.thickness);
            let way = (ball.at[1] - ball.at[0]) * share;
            for ((p, old), free) in self.points.iter_mut().zip(&self.old).zip(&g.freedom) {
                let off = *p - at;
                let far = off.length();
                if *free > 0.0 && far < gap && far > 1e-6 {
                    let (n, deep) = (off * (1.0 / far), gap - far);
                    let out = *p + n * deep;
                    *p = out - held(out - *old - way, n, g.fabric.friction * deep);
                }
            }
        }
        self.part(g, t, share, h);
        let gap = g.fabric.thickness * 0.5;
        let floor = around.floor + gap;
        for ((((s, p), old), free), push) in self
            .speeds
            .iter_mut()
            .zip(&mut self.points)
            .zip(&self.old)
            .zip(&g.freedom)
            .zip(&self.push)
        {
            if *free > 0.0 {
                // it lies where it fell, until something pulls harder than its weight holds
                let lie = |p: Vec3, (n, deep): (Vec3, f32)| {
                    let out = p + n * deep;
                    out - held(out - *old, n, FLOOR_GRIP * deep)
                };
                for block in around.blocks {
                    if let Some(out) = block.out(*p, gap) {
                        *p = lie(*p, out);
                    }
                }
                if p.y < floor {
                    *p = lie(*p, (Vec3::new(0.0, 1.0, 0.0), floor - p.y));
                }
            }
            // what it was held by or pushed out of gives it little speed, or it bounces between them
            let most = ((*s + *push * h - hung) * keep).length() + KICK * h;
            *s = hung + shortened((*p - *old) * (1.0 / h) - hung, most);
        }
    }

    /// Per corner of the garment's triangles where it is and its outward normal.
    pub fn corners<'a>(&'a self, garment: &'a Garment) -> impl Iterator<Item = (Vec3, Vec3)> + 'a {
        garment
            .corners
            .iter()
            .map(|&i| (self.points[i as usize], self.normals[i as usize]))
    }
}
