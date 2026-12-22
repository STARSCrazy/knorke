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
//! For the picture only, like [`Swing`](crate::Swing). Cloth does not collide with cloth.

use std::collections::BTreeMap;

use knorke_math::{Vec3, Vec3Ext, det};
use knorke_types::Diagnostic;

use crate::swing::{Capsule, JUMP, LONGEST, mix, nearest};
use crate::{Binding, Skeleton, Xform, code, skin};

/// Longest step in seconds; a frame takes as many as it needs.
const STEP: f32 = 1.0 / 300.0;
/// Points that may leave the body no further than this stay on its outside.
const SNUG: f32 = 0.15;
/// How far the nearer end of a thread gives way against the farther one.
const NEARER: f32 = 0.9;
/// How far a limb may come within one frame and still be seen in time.
const REACH: f32 = 0.06;

/// What a garment is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fabric {
    /// How easily it folds: 0 is a board, 1 silk.
    pub soft: f32,
    /// Speed lost per second.
    pub damping: f32,
    /// How much the air pushes it: 0 none, 1 a light skirt.
    pub air: f32,
    /// Grip on the body, 0 to 1.
    pub friction: f32,
    /// How far it stays off the body, in units.
    pub thickness: f32,
}

impl Default for Fabric {
    fn default() -> Self {
        Self {
            soft: 0.7,
            damping: 0.6,
            air: 0.5,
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
    fabric: Fabric,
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
        let mut garment = Self {
            points: Vec::new(),
            bindings: Vec::new(),
            freedom: Vec::new(),
            corners: Vec::with_capacity(corners.len()),
            edges: Vec::new(),
            capsules,
            gaps: Vec::new(),
            fabric,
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
            for c in &garment.capsules {
                let frame = skeleton.rest(c.joint);
                let off = p - nearest(p, [frame.apply(c.a), frame.apply(c.b)]);
                let gap = det::min(c.radius + garment.fabric.thickness, off.length());
                garment.gaps.push(gap);
            }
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
        self.edges.sort_by_key(|e| {
            let [a, b] = e.ends.map(|i| far[i as usize]);
            (a.min(b), a.max(b), e.ends)
        });
    }

    /// Points that move on their own; the rest follow the body.
    pub fn point_count(&self) -> usize {
        self.points.len()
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
    ends: Vec<[[Vec3; 2]; 2]>,
    /// Point and capsule that may meet in this frame.
    near: Vec<(u32, u32)>,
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

impl Cloth {
    /// Lets the piece hang as modelled at the next step, for a figure put somewhere else or
    /// one that was not stepped for a while.
    pub fn restart(&mut self) {
        self.points.clear();
    }

    /// Moves the piece on by `dt` seconds on a body in `palette` (of [`Skeleton::palette`],
    /// placed in the world). `gravity` and `wind` (the speed of the air) are in the world.
    ///
    /// # Panics
    /// If `palette` is not of the skeleton the garment was made for.
    pub fn step(
        &mut self,
        garment: &Garment,
        skeleton: &Skeleton,
        palette: &[Xform],
        dt: f32,
        gravity: Vec3,
        wind: Vec3,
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
        let lost = self.points.iter().any(|p| !p.length_squared().is_finite());
        let jumped = |(a, b): (&Vec3, &Vec3)| (*b - *a).length_squared() > JUMP * JUMP;
        let [before, now] = &self.targets;
        if lost || self.points.len() != now.len() || before.iter().zip(now).any(jumped) {
            let now = now.clone();
            self.points.clone_from(&now);
            self.targets[0] = now;
            self.speeds.clear();
            self.speeds.resize(self.points.len(), Vec3::default());
            self.ends.iter_mut().for_each(|e| e[0] = e[1]);
        }
        let dt = dt.clamp(0.0, LONGEST);
        let steps = (dt / STEP).ceil();
        if steps > 0.0 {
            self.blow(g, gravity, wind);
            self.look(g);
            for k in 0..steps as u32 {
                self.substep(g, dt / steps, 1.0 / steps, (k + 1) as f32 / steps);
            }
        }
        normals(&self.points, &g.corners, &mut self.normals);
    }

    /// The push on each point for this frame: gravity, and the air against each triangle.
    fn blow(&mut self, g: &Garment, gravity: Vec3, wind: Vec3) {
        self.push.clear();
        self.push.resize(self.points.len(), Vec3::default());
        for t in g.corners.as_chunks::<3>().0 {
            let t = t.map(|i| i as usize);
            let [a, b, c] = t.map(|i| self.points[i]);
            let speed = (self.speeds[t[0]] + self.speeds[t[1]] + self.speeds[t[2]]) * (1.0 / 3.0);
            let n = (c - a).cross(b - a).normalized();
            let force = n * (n.dot(wind - speed) * g.fabric.air);
            for i in t {
                self.push[i] += force;
            }
        }
        for p in &mut self.push {
            *p += gravity;
        }
    }

    /// Collects which points a capsule may touch before the next frame.
    fn look(&mut self, g: &Garment) {
        self.near.clear();
        let count = g.capsules.len();
        for (i, p) in self.points.iter().enumerate() {
            if g.freedom[i] <= 0.0 {
                continue;
            }
            for (c, ends) in self.ends.iter().enumerate() {
                let gap = g.gaps[i * count + c] + REACH;
                if (*p - nearest(*p, ends[1])).length_squared() < gap * gap {
                    self.near.push((i as u32, c as u32));
                }
            }
        }
    }

    /// One step of `h` seconds, `share` of the frame; the body is `t` of the way through it.
    fn substep(&mut self, g: &Garment, h: f32, share: f32, t: f32) {
        let keep = 1.0 / (1.0 + g.fabric.damping * h);
        let target = |i: usize| mix([self.targets[0][i], self.targets[1][i]], t);
        self.old.clone_from(&self.points);
        for (i, p) in self.points.iter_mut().enumerate() {
            *p = if g.freedom[i] <= 0.0 {
                target(i)
            } else {
                *p + (self.speeds[i] + self.push[i] * h) * (keep * h)
            };
        }
        // there and back: one way only leaves a pull to one side, and the cloth trembles
        for e in g.edges.iter().chain(g.edges.iter().rev()) {
            let [a, b] = e.ends.map(|i| i as usize);
            let [wa, wb] = e.share;
            let along = self.points[b] - self.points[a];
            let len = along.length();
            if len > 1e-9 {
                let by = along * ((len - e.length) / (len * (wa + wb + e.give / (h * h))));
                self.points[a] += by * wa;
                self.points[b] -= by * wb;
            }
        }
        for (i, p) in self.points.iter_mut().enumerate() {
            let freedom = g.freedom[i];
            if freedom <= 0.0 || freedom == f32::INFINITY {
                continue;
            }
            let at = target(i);
            let mut off = *p - at;
            if freedom < SNUG {
                let depth = off.dot(self.outward[i]) + g.fabric.thickness;
                if depth < 0.0 {
                    off -= self.outward[i] * depth;
                }
            }
            let len = off.length();
            *p = if len > freedom {
                at + off * (freedom / len)
            } else {
                at + off
            };
        }
        let count = g.capsules.len();
        for &(i, c) in &self.near {
            let (i, c) = (i as usize, c as usize);
            let [from, to] = self.ends[c];
            let p = self.points[i];
            let on = nearest(p, [mix([from[0], to[0]], t), mix([from[1], to[1]], t)]);
            let (off, gap) = (p - on, g.gaps[i * count + c]);
            let len = off.length();
            if len >= gap || len < 1e-6 {
                continue;
            }
            let n = off * (1.0 / len);
            let out = n * (gap - len);
            // grip: the limb takes the point along as far as it presses
            let limb = (mix(to, 0.5) - mix(from, 0.5)) * share;
            let slide = p + out - self.old[i] - limb;
            let slide = slide - n * slide.dot(n);
            let far = slide.length();
            let held = if far > 1e-9 {
                slide * det::min(g.fabric.friction * (gap - len) / far, 1.0)
            } else {
                slide
            };
            self.points[i] = p + out - held;
        }
        for ((s, p), old) in self.speeds.iter_mut().zip(&self.points).zip(&self.old) {
            *s = (*p - *old) * (1.0 / h);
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
