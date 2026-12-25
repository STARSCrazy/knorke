//! Hair, skirts and cloaks that swing after a figure: chains of joints no clip moves.
//!
//! A [`Swing`] hangs on the pose of one figure. Each chain is a row of points, its first joint
//! fixed to the body, the others free: they fall, lag behind, are pulled back towards the
//! modelled shape and slide off [`Capsule`]s around the limbs. Neighbouring chains of a skirt
//! hold each other through links. The points are moved by position-based dynamics (Müller et
//! al., "Position Based Dynamics", 2007) and turn the joints of the pose.
//!
//! For the picture: the steps follow the time between two frames, so the motion depends on
//! the frame rate and must not feed the simulation. Cloth with folds is something else, this
//! moves strips.

use knorke_math::{Quat, Vec3, Vec3Ext, det};
use knorke_types::Diagnostic;

use crate::cloth::{WATER, shortened};
use crate::{Cloth, Skeleton, Xform, code};

/// Longest step in seconds; a frame takes as many as it needs.
const STEP: f32 = 1.0 / 120.0;
/// A frame that took longer moves the chains only this far.
pub(crate) const LONGEST: f32 = 0.1;
/// Rounds of links, capsules and lengths in a step.
const ROUNDS: usize = 3;
/// A chain whose root jumps further than this in one frame starts anew.
pub(crate) const JUMP: f32 = 1.0;
/// How far under a piece of cloth a strip still comes out again.
const SUNK: f32 = 0.15;
/// How fast cloth pushes a strip out of itself, or it would leap up as a fold moves below it.
const OUT: f32 = 0.15;
/// Pull of a strip back to its modelled bend, per second.
const CURL: f32 = 20.0;
/// How much farther than modelled two linked chains may part, and how close they may come.
const LINK: (f32, f32) = (0.5, 1.15);

/// A round obstacle that moves with a joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    /// The joint it moves with.
    pub joint: u16,
    /// One end, relative to the joint.
    pub a: Vec3,
    /// The other end; the same as `a` for a ball.
    pub b: Vec3,
    /// Its radius.
    pub radius: f32,
}

/// A solid box, or the upright pillar in it: a crate hair and clothes lie on, a wall a figure
/// falls against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    /// Its lowest corner before it is turned.
    pub low: Vec3,
    /// Its highest corner before it is turned.
    pub high: Vec3,
    /// How it is turned about its middle; a pillar stands upright all the same.
    pub turn: Quat,
    /// A pillar as wide as the box.
    pub round: bool,
}

impl Block {
    /// A box with sides along the axes.
    pub const fn new(low: Vec3, high: Vec3) -> Self {
        Self {
            low,
            high,
            turn: Quat::IDENTITY,
            round: false,
        }
    }

    /// Its middle and half of its size.
    fn sizes(&self) -> (Vec3, Vec3) {
        ((self.low + self.high) * 0.5, (self.high - self.low) * 0.5)
    }

    /// The way out of the box and its length for a point closer than `gap` or inside. Never
    /// down: what is over the floor next to a crate should not be put under it.
    pub(crate) fn out(&self, p: Vec3, gap: f32) -> Option<(Vec3, f32)> {
        let (middle, half) = self.sizes();
        let off = p - middle;
        let around = half.length() + gap;
        if off.length_squared() > around * around {
            return None;
        }
        if self.round {
            let (off, up) = (Vec3::new(off.x, 0.0, off.z), off.y);
            let far = off.length();
            let (side, top) = (half.x + gap - far, half.y + gap - up);
            let (n, deep) = if top < side {
                (Vec3::new(0.0, 1.0, 0.0), top)
            } else {
                (off * (1.0 / det::max(far, 1e-6)), side)
            };
            return (deep > 0.0 && up > -half.y - gap).then_some((n, deep));
        }
        let own = self.turn.inv_rotate(off);
        let mut best = (Vec3::default(), f32::INFINITY);
        for (axis, at, half) in [
            (Vec3::new(0.0, 1.0, 0.0), own.y, half.y),
            (Vec3::new(1.0, 0.0, 0.0), own.x, half.x),
            (Vec3::new(0.0, 0.0, 1.0), own.z, half.z),
        ] {
            if at.abs() >= half + gap {
                return None;
            }
            let axis = self.turn.rotate(axis);
            for (n, deep) in [(axis, half + gap - at), (axis * -1.0, half + gap + at)] {
                // from under a side that leans over: along the floor, not into it
                let flat = Vec3::new(n.x, 0.0, n.z);
                let (n, deep) = if n.y < 0.0 {
                    (flat.normalized(), deep / det::max(flat.length(), 1e-6))
                } else {
                    (n, deep)
                };
                if deep < best.1 {
                    best = (n, deep);
                }
            }
        }
        Some(best)
    }

    /// How high its top is over or under `at`, if it is there at all.
    pub(crate) fn top(&self, at: Vec3) -> Option<f32> {
        let (middle, half) = self.sizes();
        let from = self.turn.inv_rotate(at - middle).to_array();
        let up = self.turn.inv_rotate(Vec3::new(0.0, 1.0, 0.0)).to_array();
        let (mut enters, mut leaves) = (f32::NEG_INFINITY, f32::INFINITY);
        for ((from, up), half) in from.into_iter().zip(up).zip(half.to_array()) {
            if up.abs() > 1e-6 {
                let [a, b] = [-half, half].map(|side| (side - from) / up);
                enters = det::max(enters, det::min(a, b));
                leaves = det::min(leaves, det::max(a, b));
            } else if from.abs() > half {
                return None;
            }
        }
        (enters < leaves).then_some(at.y + leaves)
    }
}

/// A ball that moves and presses into clothes; hair does not feel it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ball {
    /// Its middle before this step and after it.
    pub at: [Vec3; 2],
    /// Its radius; clothes with threads longer than that slip around it.
    pub radius: f32,
}

/// Water the figure stands or swims in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flood {
    /// Height of its surface.
    pub level: f32,
    /// Its speed.
    pub flow: Vec3,
}

impl Flood {
    /// The share of its weight that hair, cloth and bodies keep under water.
    pub(crate) const WEIGHS: f32 = 0.05;
    /// How fast water takes along what hangs in it, per second.
    const TAKES: f32 = 5.0;

    /// The speed of a point at `at` after `h` seconds, if it is in the water.
    fn slows(&self, at: Vec3, speed: Vec3, gravity: Vec3, h: f32) -> Option<Vec3> {
        let by = Self::TAKES * h;
        (at.y < self.level)
            .then(|| (speed + gravity * (Self::WEIGHS * h) + self.flow * by) * (1.0 / (1.0 + by)))
    }

    /// The push on a thread at `at`, `time` seconds in; water is never quite still.
    pub(crate) fn push(&self, at: Vec3, speed: Vec3, gravity: Vec3, time: f32) -> Option<Vec3> {
        let eddy = || {
            let turn = |a: f32, b: f32, fast: f32| 0.12 * det::sin(3.0 * a + 2.0 * b + fast * time);
            Vec3::new(
                turn(at.y, at.z, 1.3),
                turn(at.x, at.z, 0.9),
                turn(at.x, at.y, 1.1),
            )
        };
        (at.y < self.level)
            .then(|| gravity * Self::WEIGHS + (self.flow + eddy() - speed) * Self::TAKES)
    }
}

/// What pulls and pushes on hair and clothes, in the space the figure stands in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around<'a> {
    /// Acceleration of a falling point.
    pub gravity: Vec3,
    /// Speed of the air.
    pub wind: Vec3,
    /// Height of the flat floor nothing falls through.
    pub floor: f32,
    /// What stands on it.
    pub blocks: &'a [Block],
    /// What moves about.
    pub balls: &'a [Ball],
    /// Water, in which all of it floats.
    pub water: Option<Flood>,
}

impl Default for Around<'_> {
    /// Metres, y up, still air, the floor at 0.
    fn default() -> Self {
        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            wind: Vec3::default(),
            floor: 0.0,
            blocks: &[],
            balls: &[],
            water: None,
        }
    }
}

/// One strip that swings.
#[derive(Clone, Debug, PartialEq)]
pub struct Chain {
    /// At least two joints, each the parent of the next.
    pub joints: Vec<u16>,
    /// Another chain beside it that it holds on to, by index.
    pub link: Option<u16>,
    /// Pull back to the modelled shape per second: 0 hangs limp, 20 is stiff.
    pub stiffness: f32,
    /// How fast it comes to rest on the body: speed lost per second.
    pub damping: f32,
    /// How much the air pushes it: 0 none, 1 loose hair.
    pub air: f32,
}

#[derive(Clone, Copy, Debug)]
struct Point {
    pos: Vec3,
    speed: Vec3,
    /// Where the clips alone would put it, in the frame before and in this one.
    target: [Vec3; 2],
    /// To the point before it.
    length: f32,
    /// To the point beside it on the linked chain.
    link: Option<(u32, f32)>,
    /// The nearest place on the cloth it lies on, and outward there.
    cloth: Option<(Vec3, Vec3)>,
    /// The same for the middle between it and the point before: what is round comes through there.
    middle: Option<(Vec3, Vec3)>,
    /// How fast it could go in this step by itself, as seen from the body.
    most: f32,
}

/// The moving state of the chains of one figure.
#[derive(Clone, Debug)]
pub struct Swing {
    chains: Vec<Chain>,
    capsules: Vec<Capsule>,
    /// Per chain one point for each joint and one for the end of the last.
    points: Vec<Point>,
    /// First point of each chain.
    first: Vec<u32>,
    /// Per point and capsule: how near it may come. What is modelled inside may stay there.
    gaps: Vec<f32>,
    /// Ends of the capsules, in the frame before and in this one.
    ends: Vec<[[Vec3; 2]; 2]>,
    radius: f32,
    frames: Vec<Xform>,
    started: bool,
    wet: f32,
}

/// The shortest turn from direction `a` to direction `b`.
pub(crate) fn arc(a: Vec3, b: Vec3) -> Quat {
    let (a, b) = (a.normalized(), b.normalized());
    let axis = a.cross(b);
    let w = 1.0 + a.dot(b);
    if w < 1e-4 {
        // opposite: half a turn about any axis across
        let side = if a.x.abs() < 0.7 {
            Vec3::new(1.0, 0.0, 0.0)
        } else {
            Vec3::new(0.0, 1.0, 0.0)
        };
        let axis = a.cross(side).normalized();
        return Quat::from_xyzw(axis.x, axis.y, axis.z, 0.0);
    }
    Quat::from_xyzw(axis.x, axis.y, axis.z, w).normalize()
}

pub(crate) fn nearest(p: Vec3, [a, b]: [Vec3; 2]) -> Vec3 {
    let along = b - a;
    let len = along.length_squared();
    if len <= 0.0 {
        return a;
    }
    a + along * ((p - a).dot(along) / len).clamp(0.0, 1.0)
}

pub(crate) fn mix([a, b]: [Vec3; 2], t: f32) -> Vec3 {
    a + (b - a) * t
}

impl Swing {
    /// Chains of `skeleton` among `capsules`. `radius` is the thickness of the strips: how far
    /// their middle stays off a capsule.
    ///
    /// Fails with `knorke.animation.chain` if a chain is shorter than two joints, its joints do
    /// not follow each other, or it, its link or a capsule names something that is not there.
    pub fn new(
        skeleton: &Skeleton,
        chains: Vec<Chain>,
        capsules: Vec<Capsule>,
        radius: f32,
    ) -> Result<Self, Diagnostic> {
        let joints = skeleton.joints();
        let known = |j: u16| usize::from(j) < joints.len();
        let bad = |what: String| Diagnostic::error(code("knorke.animation.chain"), what);
        for (i, c) in chains.iter().enumerate() {
            let follows = |w: &[u16]| joints[usize::from(w[1])].parent == Some(w[0]);
            if c.joints.len() < 2
                || !c.joints.iter().all(|&j| known(j))
                || !c.joints.windows(2).all(follows)
            {
                return Err(bad(format!("chain {i} is no row of joints")));
            }
            if c.link.is_some_and(|l| usize::from(l) >= chains.len()) {
                return Err(bad(format!("chain {i} links to a chain that is not there")));
            }
        }
        if let Some(i) = capsules.iter().position(|c| !known(c.joint)) {
            return Err(bad(format!(
                "capsule {i} hangs on a joint that is not there"
            )));
        }
        let mut swing = Self {
            points: Vec::new(),
            first: Vec::new(),
            gaps: Vec::new(),
            ends: vec![[[Vec3::default(); 2]; 2]; capsules.len()],
            radius,
            frames: Vec::new(),
            started: false,
            wet: 0.0,
            chains,
            capsules,
        };
        for c in &swing.chains {
            swing.first.push(swing.points.len() as u32);
            let point = Point {
                pos: Vec3::default(),
                speed: Vec3::default(),
                target: [Vec3::default(); 2],
                length: 0.0,
                link: None,
                cloth: None,
                middle: None,
                most: 0.0,
            };
            swing
                .points
                .resize(swing.points.len() + c.joints.len() + 1, point);
        }
        // the modelled shape gives the lengths and the gaps
        let mut rest = Vec::new();
        skeleton.rest_pose(&mut rest);
        swing.aim(skeleton, &rest, Xform::IDENTITY);
        for i in 0..swing.chains.len() {
            let (first, count) = swing.row(i);
            for k in 1..count {
                let p = swing.points[first + k].target[1];
                swing.points[first + k].length =
                    (p - swing.points[first + k - 1].target[1]).length();
            }
            let Some(link) = swing.chains[i].link else {
                continue;
            };
            let (other, others) = swing.row(usize::from(link));
            for k in 1..count.min(others) {
                let gap = swing.points[first + k].target[1] - swing.points[other + k].target[1];
                swing.points[first + k].link = Some(((other + k) as u32, gap.length()));
            }
        }
        for p in &swing.points {
            for (c, ends) in swing.capsules.iter().zip(&swing.ends) {
                let modelled = (p.target[1] - nearest(p.target[1], ends[1])).length();
                swing.gaps.push(det::min(c.radius + radius, modelled));
            }
        }
        Ok(swing)
    }

    /// First point and number of points of a chain.
    fn row(&self, chain: usize) -> (usize, usize) {
        (
            self.first[chain] as usize,
            self.chains[chain].joints.len() + 1,
        )
    }

    /// Takes where the clips put joints, points and capsules now.
    fn aim(&mut self, skeleton: &Skeleton, pose: &[Xform], place: Xform) {
        self.frames.clear();
        for (joint, x) in skeleton.joints().iter().zip(pose) {
            let parent = joint.parent.map_or(place, |p| self.frames[usize::from(p)]);
            self.frames.push(parent.then(*x));
        }
        for (c, &first) in self.chains.iter().zip(&self.first) {
            let row = &mut self.points[first as usize..];
            for (p, &j) in row.iter_mut().zip(&c.joints) {
                p.target = [p.target[1], self.frames[usize::from(j)].translation];
            }
            // the last joint goes on as the one before it
            let n = c.joints.len();
            let (last, before) = (row[n - 1].target[1], row[n - 2].target[1]);
            row[n].target = [row[n].target[1], last + (last - before)];
        }
        for (c, ends) in self.capsules.iter().zip(&mut self.ends) {
            let frame = self.frames[usize::from(c.joint)];
            *ends = [ends[1], [frame.apply(c.a), frame.apply(c.b)]];
        }
    }

    /// Lets the chains hang as modelled at the next step, for a figure put somewhere else.
    pub fn restart(&mut self) {
        self.started = false;
    }

    /// How wet they are, 0 to 1: water makes them heavy and draws out the curls.
    pub fn soak(&mut self, wet: f32) {
        self.wet = wet;
    }

    /// Its dry weight as a share of what it weighs now.
    fn light(&self) -> f32 {
        1.0 / (1.0 + WATER * self.wet)
    }

    /// Moves the chains on by `dt` seconds and turns their joints in `pose` (relative to the
    /// parents, as `Animator::pose` leaves it, before [`Skeleton::palette`]). `place` is where
    /// the figure stands.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint of the skeleton the chains were made for.
    pub fn step(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        dt: f32,
        around: &Around<'_>,
    ) {
        self.step_over(skeleton, pose, place, dt, around, core::iter::empty());
    }

    /// [`Swing::step`] over `cloths`, the outermost first, which have to be stepped before it, and
    /// over something tight ([`Cloth::lie`]): hair falls over a cloak and does not hang in it.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint of the skeleton the chains were made for.
    pub fn step_over<'c>(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        dt: f32,
        around: &Around<'_>,
        cloths: impl Iterator<Item = &'c Cloth> + Clone,
    ) {
        assert_eq!(pose.len(), skeleton.joints().len(), "one entry per joint");
        self.aim(skeleton, pose, place);
        let jumped = |&f: &u32| {
            let [a, b] = self.points[f as usize].target;
            (b - a).length_squared() > JUMP * JUMP
        };
        if !self.started || self.first.iter().any(jumped) {
            self.started = true;
            for p in &mut self.points {
                p.target[0] = p.target[1];
                (p.pos, p.speed) = (p.target[1], Vec3::default());
            }
            for e in &mut self.ends {
                e[0] = e[1];
            }
        }
        let mut before = Vec3::default();
        for p in &mut self.points {
            // the cloth has moved on with the body, the strip not yet
            let pos = p.pos + p.target[1] - p.target[0];
            let on = |pos| cloths.clone().find_map(|c| c.under(pos, SUNK));
            p.cloth = on(pos);
            // the first of a chain has none before it
            p.middle = (p.length > 0.0).then(|| on((pos + before) * 0.5)).flatten();
            before = pos;
        }
        let dt = dt.clamp(0.0, LONGEST);
        let steps = (dt / STEP).ceil();
        for k in 0..steps as u32 {
            self.substep(dt / steps, 1.0 / steps, (k + 1) as f32 / steps, around);
        }
        self.turn(skeleton, pose, place);
    }

    /// One step of `h` seconds, `share` of the frame; the body is `t` of the way through it.
    fn substep(&mut self, h: f32, share: f32, t: f32, around: &Around<'_>) {
        let Around {
            gravity,
            wind,
            floor,
            blocks,
            balls: _,
            water,
        } = *around;
        // the same force moves what is heavier less
        let light = self.light();
        for i in 0..self.chains.len() {
            let (first, count) = self.row(i);
            let c = &self.chains[i];
            let (keep, pull) = (
                1.0 / (1.0 + c.damping * h),
                1.0 - 1.0 / (1.0 + c.stiffness * light * h),
            );
            let air = c.air * light;
            let row = &mut self.points[first..first + count];
            row[0].pos = mix(row[0].target, t);
            for p in &mut row[1..] {
                // `speed` holds the old place until the end of the step
                let body = (p.target[1] - p.target[0]) * (share / h);
                let swims = water.and_then(|w| w.slows(p.pos, p.speed, gravity, h));
                let speed = swims.unwrap_or_else(|| {
                    let push = gravity + (wind - p.speed) * air;
                    body + (p.speed + push * h - body) * keep
                });
                p.most = (speed - body).length();
                p.speed = p.pos;
                p.pos += speed * h;
                p.pos += (mix(p.target, t) - p.pos) * pull;
            }
        }
        self.curl(h, t);
        for _ in 0..ROUNDS {
            for i in 0..self.points.len() {
                let Some((other, rest)) = self.points[i].link else {
                    continue;
                };
                let apart = self.points[other as usize].pos - self.points[i].pos;
                let len = apart.length();
                let want = len.clamp(rest * LINK.0, rest * LINK.1);
                if len > 1e-6 && want != len {
                    let half = apart * (0.5 * (len - want) / len);
                    self.points[i].pos += half;
                    self.points[other as usize].pos -= half;
                }
            }
            for i in 0..self.chains.len() {
                let (first, count) = self.row(i);
                for k in first + 1..first + count {
                    let mut pos = self.points[k].pos;
                    let gaps = &self.gaps[k * self.capsules.len()..];
                    for (ends, &gap) in self.ends.iter().zip(gaps) {
                        let on = nearest(pos, [0, 1].map(|e| mix([ends[0][e], ends[1][e]], t)));
                        let off = pos - on;
                        let len = off.length();
                        if len < gap && len > 1e-6 {
                            pos = on + off * (gap / len);
                        }
                    }
                    let p = &self.points[k];
                    let before = self.points[k - 1].pos;
                    for (on, share) in [(p.cloth, 1.0), (p.middle, 0.5)] {
                        let Some((at, n)) = on else { continue };
                        let at = at + (p.target[0] - p.target[1]) * (1.0 - t);
                        let here = before + (pos - before) * share;
                        let deep = (self.radius - (here - at).dot(n)) / share;
                        pos += n * deep.clamp(0.0, OUT * h);
                    }
                    for block in blocks {
                        if let Some((n, deep)) = block.out(pos, self.radius) {
                            pos += n * deep;
                        }
                    }
                    pos.y = det::max(pos.y, floor + self.radius);
                    // the length last: a strip may graze a limb but never stretches
                    let along = pos - before;
                    let len = along.length();
                    let p = &mut self.points[k];
                    p.pos = if len > 1e-6 {
                        before + along * (p.length / len)
                    } else {
                        pos
                    };
                }
            }
        }
        for i in 0..self.chains.len() {
            let (first, count) = self.row(i);
            for p in &mut self.points[first + 1..first + count] {
                // as for cloth: contacts give it no speed
                let body = (p.target[1] - p.target[0]) * (share / h);
                p.speed = body + shortened((p.pos - p.speed) * (1.0 / h) - body, p.most);
            }
        }
    }

    /// Bends each strip towards its modelled form, seen from the piece before: curls stay curls
    /// wherever they swing, and a strip does not hang as straight as a string.
    fn curl(&mut self, h: f32, t: f32) {
        let share = 1.0 - 1.0 / (1.0 + CURL * self.light() * h);
        for i in 0..self.chains.len() {
            let (first, count) = self.row(i);
            for row in 0..count - 2 {
                let [a, b, c] = [0, 1, 2].map(|k| self.points[first + row + k]);
                let [ta, tb, tc] = [a, b, c].map(|p| mix(p.target, t));
                let to = b.pos + arc(tb - ta, b.pos - a.pos).rotate(tc - tb);
                self.points[first + row + 2].pos += (to - c.pos) * share;
            }
        }
    }

    /// Turns the joints of each chain towards its points.
    fn turn(&self, skeleton: &Skeleton, pose: &mut [Xform], place: Xform) {
        for (c, &first) in self.chains.iter().zip(&self.first) {
            let row = &self.points[first as usize..];
            let root = skeleton.joints()[usize::from(c.joints[0])].parent;
            let mut parent = root.map_or(place, |p| self.frames[usize::from(p)]);
            for (k, &j) in c.joints.iter().enumerate() {
                let x = &mut pose[usize::from(j)];
                let frame = parent.then(*x);
                // where this joint points by itself: as in the clips, seen from its new parent
                let own = self.frames[usize::from(j)].rotation;
                let ahead = frame
                    .rotation
                    .rotate(own.inv_rotate(row[k + 1].target[1] - row[k].target[1]));
                let turned = arc(ahead, row[k + 1].pos - row[k].pos) * frame.rotation;
                x.rotation = (parent.rotation.conjugate() * turned).normalize();
                parent = Xform::new(frame.translation, turned);
            }
        }
    }
}
