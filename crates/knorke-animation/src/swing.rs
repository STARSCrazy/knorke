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

/// A solid box with sides along the axes, or the upright pillar in it: a crate hair and clothes
/// lie on, a wall a figure falls against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    /// Its lowest corner.
    pub low: Vec3,
    /// Its highest corner.
    pub high: Vec3,
    /// A pillar as wide as the box.
    pub round: bool,
}

impl Block {
    /// The way out of the box and its length for a point closer than `gap` or inside. Never
    /// down: a box stands on something.
    pub(crate) fn out(&self, p: Vec3, gap: f32) -> Option<(Vec3, f32)> {
        let (a, b) = (p - self.low, self.high - p);
        if self.round {
            let off = Vec3::new(a.x - b.x, 0.0, a.z - b.z) * 0.5;
            let far = off.length();
            let side = (self.high.x - self.low.x) * 0.5 + gap - far;
            let top = b.y + gap;
            let up = Vec3::new(0.0, 1.0, 0.0);
            let (n, deep) = if top < side {
                (up, top)
            } else {
                (off * (1.0 / det::max(far, 1e-6)), side)
            };
            return (deep > 0.0 && a.y > -gap).then_some((n, deep));
        }
        [
            (Vec3::new(0.0, 1.0, 0.0), b.y),
            (Vec3::new(-1.0, 0.0, 0.0), a.x),
            (Vec3::new(1.0, 0.0, 0.0), b.x),
            (Vec3::new(0.0, 0.0, -1.0), a.z),
            (Vec3::new(0.0, 0.0, 1.0), b.z),
        ]
        .map(|(n, deep)| (n, deep + gap))
        .into_iter()
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .filter(|&(_, deep)| deep > 0.0 && a.y > -gap)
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
        self.step_over(skeleton, pose, place, dt, around, &[]);
    }

    /// [`Swing::step`] over `cloths`, which have to be stepped before it: hair falls over a
    /// cloak and does not hang in it.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint of the skeleton the chains were made for.
    pub fn step_over(
        &mut self,
        skeleton: &Skeleton,
        pose: &mut [Xform],
        place: Xform,
        dt: f32,
        around: &Around<'_>,
        cloths: &[Cloth],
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
        for p in &mut self.points {
            // the cloth has moved on with the body, the strip not yet
            let pos = p.pos + p.target[1] - p.target[0];
            p.cloth = cloths.iter().rev().find_map(|c| c.under(pos, SUNK));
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
        } = *around;
        for i in 0..self.chains.len() {
            let (first, count) = self.row(i);
            let c = &self.chains[i];
            let (keep, pull) = (
                1.0 / (1.0 + c.damping * h),
                1.0 - 1.0 / (1.0 + c.stiffness * h),
            );
            let row = &mut self.points[first..first + count];
            row[0].pos = mix(row[0].target, t);
            for p in &mut row[1..] {
                // `speed` holds the old place until the end of the step
                let body = (p.target[1] - p.target[0]) * (share / h);
                let push = gravity + (wind - p.speed) * c.air;
                let speed = body + (p.speed + push * h - body) * keep;
                p.speed = p.pos;
                p.pos += speed * h;
                p.pos += (mix(p.target, t) - p.pos) * pull;
            }
        }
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
                    if let Some((at, n)) = p.cloth {
                        let at = at + (p.target[0] - p.target[1]) * (1.0 - t);
                        pos += n * det::max(self.radius - (pos - at).dot(n), 0.0);
                    }
                    for block in blocks {
                        if let Some((n, deep)) = block.out(pos, self.radius) {
                            pos += n * deep;
                        }
                    }
                    pos.y = det::max(pos.y, floor + self.radius);
                    // the length last: a strip may graze a limb but never stretches
                    let before = self.points[k - 1].pos;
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
                p.speed = (p.pos - p.speed) * (1.0 / h);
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
