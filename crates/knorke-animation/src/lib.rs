//! Skeletal animation: a [`Skeleton`] of joints, [`Clip`]s of key frames, an [`Animator`] that
//! cross-fades between clips, and [`skin`], which moves points with the joints.
//!
//! The crate knows no renderer and no file format. A host samples a pose, asks the skeleton
//! for the [`Skeleton::palette`] and hands it to a renderer that bends the body itself
//! (`knorke_scene3d::Mesh::set_pose`), or moves its own points on the CPU with [`skin`].
//!
//! [`retarget`] takes a clip made for another skeleton over. [`Tread`] puts its feet on stones and
//! slopes.
//!
//! [`Swing`] lets hair and strips lag behind the clips, [`Cloth`] dresses the figure.
//!
//! [`Gaze`] turns head and eyes to what is interesting, [`Face`] gives moods, blinks and lips,
//! and [`Morph`] bends the skin of the face with them.
//!
//! All positions are in one space, the model space of the figure (ADR 0032). The maths uses
//! `knorke_math::det`, so a pose is the same on every platform and may feed the simulation.
//!
//! Poses are plain `[Xform]` slices in buffers of the caller; nothing here allocates once
//! those buffers have their size.

use knorke_math::{Quat, Vec3};
use knorke_types::{Diagnostic, DiagnosticCode, by_fields};

mod cloth;
mod expression;
pub use expression::Expression;
mod face;
mod flinch;
mod gaze;
mod morph;
mod polish;
mod retarget;
mod soft;
mod swing;
mod toes;
mod tread;
mod tumble;

pub use cloth::{Cloth, Fabric, Garment, Tight};
pub use face::{FACE, Face, Mood};
pub use flinch::{Blow, Flinch, HEAD_HIGH};
pub use gaze::{Gaze, Interest, Look};
pub use morph::{Form, Morph};
pub use polish::{Legs, Report, follow, judge, plant, smooth};
pub use retarget::{Aim, Pair, pace, retarget};
pub use soft::{Soft, Wobble};
pub use swing::{Around, Ball, Block, Capsule, Chain, Flood, Swing};
pub use toes::give_toes;
pub use tread::{Footing, Tread};
pub use tumble::{Goal, Limbs, Limp, Poser, Stance, Touch, Tumble};

/// A rigid motion: rotate, then move.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Xform {
    /// Applied after the rotation.
    pub translation: Vec3,
    /// A unit quaternion.
    pub rotation: Quat,
}

impl Xform {
    /// Changes nothing.
    pub const IDENTITY: Self = Self::new(Vec3::new(0.0, 0.0, 0.0), Quat::IDENTITY);

    /// From its two parts.
    pub const fn new(translation: Vec3, rotation: Quat) -> Self {
        Self {
            translation,
            rotation,
        }
    }

    /// From plain numbers, as files hold them: a translation and a quaternion `[x, y, z, w]`.
    pub const fn from_parts(translation: [f32; 3], [x, y, z, w]: [f32; 4]) -> Self {
        let [tx, ty, tz] = translation;
        Self::new(Vec3::new(tx, ty, tz), Quat::from_xyzw(x, y, z, w))
    }

    /// Only a move.
    pub const fn at(translation: Vec3) -> Self {
        Self::new(translation, Quat::IDENTITY)
    }

    /// Where `p` ends up.
    #[inline]
    pub fn apply(self, p: Vec3) -> Vec3 {
        self.rotation.rotate(p) + self.translation
    }

    /// `child` first, then `self`: the world motion of a joint from its parent's and its own.
    #[inline]
    pub fn then(self, child: Self) -> Self {
        Self::new(
            self.apply(child.translation),
            self.rotation * child.rotation,
        )
    }

    /// Undoes `self`.
    #[inline]
    pub fn inverse(self) -> Self {
        let rotation = self.rotation.conjugate();
        Self::new(rotation.rotate(self.translation) * -1.0, rotation)
    }

    /// Between `self` (`t` = 0) and `to` (`t` = 1), the rotation along the shorter way.
    #[inline]
    pub fn mix(self, to: Self, t: f32) -> Self {
        let (a, mut b) = (self.rotation, to.rotation);
        // q and -q are the same rotation; pick the one on this side.
        if a.dot(b) < 0.0 {
            b = Quat::from_xyzw(-b.x, -b.y, -b.z, -b.w);
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self::new(
            self.translation + (to.translation - self.translation) * t,
            Quat::from_xyzw(mix(a.x, b.x), mix(a.y, b.y), mix(a.z, b.z), mix(a.w, b.w)).normalize(),
        )
    }
}

/// One joint of a [`Skeleton`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// Index of the parent, which comes earlier in the list; `None` for a root.
    pub parent: Option<u16>,
    /// The joint relative to its parent in the rest pose, the pose the points were modelled in.
    pub rest: Xform,
}

/// The joints of a figure, parents before children.
#[derive(Clone, Debug, Default)]
pub struct Skeleton {
    joints: Vec<Joint>,
    /// Model space to joint space in the rest pose.
    inverse_rest: Vec<Xform>,
}

fn code(name: &'static str) -> DiagnosticCode {
    DiagnosticCode::parse(name).expect("a valid code")
}

impl Skeleton {
    /// Fails with `knorke.animation.joint_order` if a parent does not come before its child,
    /// and with `knorke.animation.too_many_joints` past `u16::MAX` joints.
    pub fn new(joints: Vec<Joint>) -> Result<Self, Diagnostic> {
        if joints.len() > usize::from(u16::MAX) {
            return Err(Diagnostic::error(
                code("knorke.animation.too_many_joints"),
                format!("{} joints, at most {}", joints.len(), u16::MAX),
            ));
        }
        if let Some(i) =
            (0..joints.len()).find(|&i| joints[i].parent.is_some_and(|p| usize::from(p) >= i))
        {
            return Err(Diagnostic::error(
                code("knorke.animation.joint_order"),
                format!("joint {i} comes before its parent"),
            ));
        }
        let mut skeleton = Self {
            joints,
            inverse_rest: Vec::new(),
        };
        let mut world = Vec::new();
        skeleton.rest_pose(&mut world);
        skeleton.to_model(&mut world);
        skeleton.inverse_rest = world.iter().map(|w| w.inverse()).collect();
        Ok(skeleton)
    }

    /// The joints.
    pub fn joints(&self) -> &[Joint] {
        &self.joints
    }

    /// Where joint `joint` is in model space in the rest pose.
    ///
    /// # Panics
    /// If there is no such joint.
    pub fn rest(&self, joint: u16) -> Xform {
        self.inverse_rest[usize::from(joint)].inverse()
    }

    /// Fills `pose` with the rest pose: one entry per joint, relative to its parent.
    pub fn rest_pose(&self, pose: &mut Vec<Xform>) {
        pose.clear();
        pose.extend(self.joints.iter().map(|j| j.rest));
    }

    /// Turns a pose relative to the parents into one in model space, in place.
    fn to_model(&self, pose: &mut [Xform]) {
        for (i, joint) in self.joints.iter().enumerate() {
            if let Some(parent) = joint.parent {
                pose[i] = pose[usize::from(parent)].then(pose[i]);
            }
        }
    }

    /// Fills `joints` with those of `pose` (relative to the parents) of a figure at `place`.
    fn placed(&self, pose: &[Xform], place: Xform, joints: &mut Vec<Xform>) {
        joints.clear();
        for (x, joint) in pose.iter().zip(&self.joints) {
            let parent = joint.parent.map_or(place, |p| joints[usize::from(p)]);
            joints.push(parent.then(*x));
        }
    }

    /// Turns `pose` (relative to the parents, one entry per joint) into what [`skin`] needs:
    /// per joint the motion from the rest pose to this pose in model space. Overwrites `pose`.
    ///
    /// # Panics
    /// If `pose` has not one entry per joint.
    pub fn palette(&self, pose: &mut [Xform]) {
        assert_eq!(pose.len(), self.joints.len(), "one entry per joint");
        self.to_model(pose);
        for (p, inverse) in pose.iter_mut().zip(&self.inverse_rest) {
            *p = p.then(*inverse);
        }
    }
}

/// One key frame of a [`Track`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Seconds from the start of the clip.
    pub time: f32,
    /// The joint relative to its parent at that time.
    pub xform: Xform,
}

/// The key frames of one joint, in order of time.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Which joint.
    pub joint: u16,
    /// At least one key. Before the first and after the last key the joint holds that key.
    pub keys: Vec<Key>,
}

/// A motion: tracks for some of the joints. Joints without a track keep what the pose holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    /// Length in seconds.
    pub duration: f32,
    /// Starts over at the end. The last key of a track should then equal its first.
    pub looped: bool,
    /// One track per moving joint.
    pub tracks: Vec<Track>,
}

impl Clip {
    /// Writes the joints this clip moves into `pose` at `time` seconds. Tracks of joints the
    /// pose does not have are skipped.
    pub fn sample(&self, time: f32, pose: &mut [Xform]) {
        let time = if self.looped && self.duration > 0.0 {
            time - (time / self.duration).floor() * self.duration
        } else {
            time
        };
        for track in &self.tracks {
            let (Some(slot), Some(first)) =
                (pose.get_mut(usize::from(track.joint)), track.keys.first())
            else {
                continue;
            };
            let next = track.keys.partition_point(|k| k.time <= time);
            *slot = match (next.checked_sub(1), track.keys.get(next)) {
                (Some(a), Some(b)) => {
                    let (a, b) = (track.keys[a], *b);
                    a.xform.mix(b.xform, (time - a.time) / (b.time - a.time))
                }
                (Some(last), None) => track.keys[last].xform,
                (None, _) => first.xform,
            };
        }
    }
}

/// Moves every entry of `pose` towards `other` by `weight` (0 keeps `pose`, 1 gives `other`).
pub fn blend(pose: &mut [Xform], other: &[Xform], weight: f32) {
    for (p, o) in pose.iter_mut().zip(other) {
        *p = p.mix(*o, weight);
    }
}

/// Which clip a figure plays and which one it is fading out of. Small and `Copy`, so a host
/// keeps one per figure; it is a [`knorke_types::SnapshotValue`] for hosts whose rules
/// depend on it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Animator {
    /// Index of the clip that plays.
    pub clip: u32,
    /// Seconds into that clip.
    pub time: f32,
    /// Index of the clip before it.
    pub from: u32,
    /// Seconds into the clip before it, still running.
    pub from_time: f32,
    /// Seconds the cross-fade takes; 0 for none.
    pub fade: f32,
    /// Seconds of the cross-fade that are over.
    pub faded: f32,
}

by_fields! { Animator { clip, time, from, from_time, fade, faded } }

impl Animator {
    /// Starts `clip` at its beginning and fades over from the current one in `fade` seconds.
    /// Nothing happens if `clip` plays already.
    pub fn play(&mut self, clip: u32, fade: f32) {
        if clip != self.clip {
            *self = Self {
                clip,
                time: 0.0,
                from: self.clip,
                from_time: self.time,
                fade,
                faded: 0.0,
            };
        }
    }

    /// Moves on by `dt` seconds, the clips `rate` times as fast. The fade keeps to the seconds:
    /// a clip that stands still is faded into as well.
    pub fn advance(&mut self, dt: f32, rate: f32) {
        self.time += dt * rate;
        self.from_time += dt * rate;
        self.faded += dt;
    }

    /// Whether the cross-fade is still running.
    pub fn fading(&self) -> bool {
        self.faded < self.fade
    }

    /// The pose now, relative to the parents: the rest pose, the clip on top and, during a
    /// cross-fade, the clip before it mixed in. `scratch` is a second buffer of the caller.
    /// A clip index outside `clips` leaves the rest pose.
    pub fn pose(
        &self,
        skeleton: &Skeleton,
        clips: &[Clip],
        pose: &mut Vec<Xform>,
        scratch: &mut Vec<Xform>,
    ) {
        skeleton.rest_pose(pose);
        if let Some(clip) = clips.get(self.clip as usize) {
            clip.sample(self.time, pose);
        }
        if self.fading() {
            skeleton.rest_pose(scratch);
            if let Some(clip) = clips.get(self.from as usize) {
                clip.sample(self.from_time, scratch);
            }
            // Smoothstep: no jerk at either end of the fade.
            let t = self.faded / self.fade;
            blend(pose, scratch, 1.0 - t * t * (3.0 - 2.0 * t));
        }
    }
}

/// Keeps the pose of an [`Animator`] from jumping when a cross-fade is cut short by the next
/// one: that only knows two clips, so what was left of the first fade would vanish at once.
/// Only for what is shown; one per figure.
#[derive(Clone, Debug, Default)]
pub struct Seam {
    /// The pose shown last.
    shown: Vec<Xform>,
    /// Per joint how far the pose shown was off the new fade as that began.
    off: Vec<Xform>,
    /// Clip and whether it was still being faded in.
    last: (u32, bool),
}

impl Seam {
    /// Mends `pose`, just made by `animator`: what is left of the fade before goes away in the
    /// time of the one now.
    pub fn mend(&mut self, animator: &Animator, pose: &mut [Xform]) {
        let (clip, cut) = self.last;
        self.last = (animator.clip, animator.fading());
        if self.shown.len() != pose.len() || !animator.fading() {
            self.off.clear();
        } else if cut && clip != animator.clip {
            self.off.clear();
            let pairs = self.shown.iter().zip(&*pose);
            self.off.extend(pairs.map(|(was, now)| {
                let turn = was.rotation * now.rotation.conjugate();
                Xform::new(was.translation - now.translation, turn)
            }));
        }
        let t = animator.faded / animator.fade;
        for (p, off) in pose.iter_mut().zip(&self.off) {
            let off = off.mix(Xform::IDENTITY, t * t * (3.0 - 2.0 * t));
            *p = Xform::new(p.translation + off.translation, off.rotation * p.rotation);
        }
        self.shown.clear();
        self.shown.extend_from_slice(pose);
    }
}

/// The joints one point hangs on. Weights should add up to 1; a weight of 0 uses no joint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Binding {
    /// Up to four joints.
    pub joints: [u16; 4],
    /// How much each one pulls.
    pub weights: [f32; 4],
}

impl Binding {
    /// Fixed to one joint.
    pub const fn rigid(joint: u16) -> Self {
        Self {
            joints: [joint, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
        }
    }

    /// Between two joints: `weight` of `b`, the rest of `a`.
    pub const fn between(a: u16, b: u16, weight: f32) -> Self {
        Self {
            joints: [a, b, 0, 0],
            weights: [1.0 - weight, weight, 0.0, 0.0],
        }
    }

    /// The joint it hangs on most.
    pub fn most(&self) -> u16 {
        let most = (0..4).max_by(|&i, &j| self.weights[i].total_cmp(&self.weights[j]));
        self.joints[most.unwrap_or(0)]
    }
}

/// Moves `points` of the rest pose with their joints into `out`, which is cleared first.
/// `palette` comes from [`Skeleton::palette`]. Joints blend as dual quaternions (Kavan et al.
/// 2007), as the GPU renderer bends a body, so clothes made here fit it.
///
/// # Panics
/// If `points` and `bindings` differ in length or a binding names a joint outside `palette`.
pub fn skin(points: &[Vec3], bindings: &[Binding], palette: &[Xform], out: &mut Vec<Vec3>) {
    assert_eq!(points.len(), bindings.len(), "one binding per point");
    out.clear();
    let moved = |(&p, b): (&Vec3, &Binding)| blended(b, palette).apply(p);
    out.extend(points.iter().zip(bindings).map(moved));
}

/// The movement of a point on several joints: their dual quaternions mixed, as the renderer
/// does it.
pub fn blended(b: &Binding, palette: &[Xform]) -> Xform {
    let first = palette[usize::from(b.joints[0])].rotation;
    let (mut turn, mut dual) = ([0.0; 4], [0.0; 4]);
    for (&joint, &weight) in b.joints.iter().zip(&b.weights) {
        if weight == 0.0 {
            continue;
        }
        let Xform {
            translation: t,
            rotation: q,
        } = palette[usize::from(joint)];
        // q and -q are the same turn: all on the side of the first
        let w = if q.dot(first) < 0.0 { -weight } else { weight };
        let d = Quat::from_xyzw(t.x, t.y, t.z, 0.0) * q;
        for (sum, v) in turn.iter_mut().zip([q.x, q.y, q.z, q.w]) {
            *sum += v * w;
        }
        for (sum, v) in dual.iter_mut().zip([d.x, d.y, d.z, d.w]) {
            *sum += v * w;
        }
    }
    let [x, y, z, w] = turn;
    let turn = Quat::from_xyzw(x, y, z, w);
    let square = turn.dot(turn);
    let [x, y, z, w] = dual;
    let moved = Quat::from_xyzw(x, y, z, w) * turn.conjugate();
    Xform::new(moved.xyz() * (1.0 / square), turn.normalize())
}
