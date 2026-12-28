//! A [`Model`] in a scene, moved by `knorke-animation`: pose, hair, clothes and face; the
//! renderer bends the skin.

use core::ops::Range;
use std::collections::BTreeSet;

use knorke_animation::{
    Animator, Around, Ball, Block, Blow, Clip, Cloth, FACE, Face, Flinch, Flood, Footing, Form,
    Garment, Gaze, Goal, Interest, Limbs, Limp, Look, Mood, Morph, Poser, Seam, Skeleton, Soft,
    Stance, Swing, Tight, Tread, Tumble, Wobble, Xform, give_toes,
};
use knorke_math::{Quat, Srgba8, Vec3, det};
use knorke_scene3d::textures::Finish;
use knorke_scene3d::{
    Comb, DrawItem, DrawList, HairShow, Hairs, Hard, JointMotion, Mesh, MeshDraw, PRESSES, Press,
    Scene3d, Skin, Texture, Vertex, Wet,
};
use knorke_types::{Diagnostic, Handle, Parallel, Seed};

use crate::hips::{Fold, Folds, Hips, Layers};
use crate::model::{Model, ModelPart};
use crate::moves;
use crate::soak::Soaked;
use crate::stroll::Stroller;
use crate::wrong;

/// Slime as on television, if the game says no other colour.
pub const SLIME: Srgba8 = Srgba8::rgb(104, 196, 40);

/// Standing still, asleep.
pub const IDLE: u32 = 0;
/// Walking.
pub const WALK: u32 = 1;
/// Standing with the gun up.
pub const AIM: u32 = 2;
/// The kick of a shot; ends in [`AIM`].
pub const FIRE: u32 = 3;
/// Falling on its back and lying there.
pub const DEAD: u32 = 4;

/// Walking fast.
pub const RUN: u32 = 5;

fn corner(v: &Vertex) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// What holds the breasts of a figure under its clothes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bra {
    /// Nothing.
    None,
    /// An everyday bra: about 2/5 of the motion is left.
    #[default]
    Everyday,
    /// A sports bra: about 1/4 is left.
    Sports,
}

impl Bra {
    /// The next one, around in a ring.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Everyday,
            Self::Everyday => Self::Sports,
            Self::Sports => Self::None,
        }
    }

    /// How firm it is, for [`Wobble::step`].
    fn support(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Everyday => 0.3,
            Self::Sports => 1.0,
        }
    }
}

struct Part {
    shape: Shape,
    finish: Finish,
    texture: i32,
    when: When,
    /// Single hairs for close by, and the texture of their colour.
    hairs: Option<(Handle<Hairs>, i32)>,
    /// It is hair, and how much of the skin shows through it when it is wet.
    hair: bool,
    sheer: f32,
    /// Of loose clothes: the corners in the rest pose.
    rest: Vec<Vec3>,
}

/// When a part is drawn.
#[derive(Clone, Copy, PartialEq)]
enum When {
    Always,
    /// Only in place of a face that moves (true) or as one (false).
    Stiff(bool),
    /// Only while the skin about the hips folds (true) or while it hangs on the joints alone (false).
    Folded(bool),
}

enum Shape {
    /// In the rest pose, with its skin.
    Body(Handle<Mesh>),
    /// Loose clothes, and the texture coordinates of the corners.
    Cloth(Box<Garment>, Vec<[f32; 2]>),
    /// Skin that changes its form, and the texture coordinates of the corners.
    Face(Box<Morph>, Vec<[f32; 2]>),
    /// Skin about the hips: which corners of [`Figure::fold`], and their texture coordinates.
    Hips(Range<usize>, Vec<[f32; 2]>),
}

/// One of the figures with the body of a [`Figure`]: which motion it is in, how its hair and
/// its clothes hang and what its face does.
pub struct Actor {
    /// Its motion.
    pub animator: Animator,
    seam: Seam,
    /// Its eyes.
    pub gaze: Gaze,
    /// Its face.
    pub face: Face,
    /// Optional expression consumed by the next pose.
    pub expression: knorke_animation::Expression,
    response: knorke_scene3d::FaceLight,
    /// One per part.
    meshes: Vec<Handle<Mesh>>,
    /// One per part: place and normal of each point of a face.
    skins: Vec<Vec<(Vec3, Vec3)>>,
    /// The same of the hips.
    fold: Vec<(Vec3, Vec3)>,
    /// The skin about its hips folds.
    folded: bool,
    swing: Option<Swing>,
    wobble: Wobble,
    tread: Tread,
    tumble: Tumble,
    /// Where it was put in its last picture.
    place: Xform,
    flinch: Flinch,
    /// What is tight, then one per part, unused for a body.
    cloths: Vec<Cloth>,
    /// What the hair lies on besides loose clothes.
    below_hair: Cloth,
    /// The ball of [`Moment::poke`].
    pub poke: Option<Ball>,
    /// How wet it is ([`Traces::wet`](crate::trace::Traces::wet)).
    pub wet: Wet,
    /// Where water hit it.
    pub soaked: Soaked,
    /// The colour of slime on it.
    pub slime: Srgba8,
}

/// The ball of [`Moment::poke`]: its radius, how much room it leaves for
/// clothes between itself and the skin, and its speed at most.
const POKE: (f32, f32, f32) = (0.09, 0.022, 2.0);

/// Tries to lay a hair where those of a file leave the cards bare.
const FILLED: usize = 60_000;

/// Moves the `ball` along the `ray` until it presses the clothes over `tight` to the skin.
fn poke(ball: Option<Ball>, ray: [Vec3; 2], tight: &Cloth, seconds: f32) -> Ball {
    let (radius, room, fastest) = POKE;
    let [from, way] = ray;
    // past the figure it stays as far away as it was
    let far = ball.map_or(2.0, |b| (b.at[1] - from).dot(way));
    let to = tight.stops([from, from + way * 9.0], radius + room);
    let to = to.unwrap_or(from + way * far);
    let was = ball.map_or(to - way * 0.4, |b| b.at[1]);
    let step = to - was;
    let step = step * det::min(1.0, fastest * seconds / det::max(step.length(), 1e-6));
    Ball {
        at: [was, tight.free(was + step, radius + room)],
        radius,
    }
}

impl Actor {
    /// Hair, clothes and all that swings hangs as modelled at the next picture, for a figure
    /// that was away for a while.
    pub fn restart(&mut self) {
        self.cloths.iter_mut().for_each(Cloth::restart);
        self.swing.iter_mut().for_each(Swing::restart);
        self.wobble.restart();
        self.seam = Seam::default();
    }

    /// How it lay in its last picture if `f`, whose body it is, is about to get up: for
    /// [`Steer::lies`](crate::steer::Steer::lies).
    pub fn lies(&self, f: &Stroller) -> Option<Stance> {
        let (_, front) = f.gets_up()?;
        let keys = if front {
            moves::from_front()
        } else {
            moves::from_back()
        };
        self.tumble.stance(self.place, &keys[0].1)
    }
}

/// What an [`Actor`] is in the middle of when its picture is taken.
#[derive(Clone, Copy, Debug)]
pub struct Moment<'a> {
    /// Where it is.
    pub place: Xform,
    /// Since the last picture.
    pub seconds: f32,
    /// Speed of the air.
    pub wind: Vec3,
    /// Height of the ground around it.
    pub floor: f32,
    /// The water it is in.
    pub water: Option<Flood>,
    /// Crates it may brush against.
    pub blocks: &'a [Block],
    /// What flies and rolls about.
    pub balls: &'a [Ball],
    /// Where a ball that presses into its clothes comes from and its way, one unit long.
    pub poke: Option<[Vec3; 2]>,
    /// Too far away for clothes that move.
    pub far: bool,
    /// Too far away for a face that moves.
    pub stiff: bool,
    /// What it wears below.
    pub bra: Bra,
    /// What its face shows.
    pub mood: Mood,
    /// See [`Led::stance`](crate::steer::Led::stance).
    pub stance: Option<(Stance, f32)>,
    /// See [`Led::footing`](crate::steer::Led::footing).
    pub footing: Option<[Footing; 2]>,
    /// See [`Led::reach`](crate::steer::Led::reach).
    pub reach: Option<[(Goal, f32); 2]>,
    /// It falls by itself.
    pub limp: Option<Limp>,
    /// How far it leans back against what it carries, in radians.
    pub leans: f32,
    /// What has just hit it; one that falls does not need it.
    pub blow: Option<Blow>,
    /// What it may look at.
    pub interests: &'a [Interest],
}

/// So many balls at once move the clothes.
const BALLS: usize = 7;

/// Half the thickness of a strand of hair.
const STRAND: f32 = 0.012;

/// A body with its motions in a scene, for any number of [`Actor`]s.
pub struct Figure {
    /// All it has put into the scene.
    textures: Vec<i32>,
    /// The mean colour of its skin.
    skin: Srgba8,
    skeleton: Skeleton,
    clips: Vec<Clip>,
    paces: [f32; 2],
    parts: Vec<Part>,
    /// The hair as modelled.
    swing: Option<Swing>,
    /// The breasts as modelled.
    wobble: Wobble,
    /// What its clothes hold them with.
    support: f32,
    /// Skin and tight clothes, for loose ones to lie on.
    tight: Tight,
    /// The same for hair, coarser and only as far down as it hangs.
    below_hair: Tight,
    look: Option<Look>,
    limbs: Option<Limbs>,
    digits: [[Option<[u16; 3]>; 5]; 2],
    hips: Option<Hips>,
    /// Skin and tight clothes about the hips.
    fold: Option<Fold>,
    /// For [`Fold::bend`].
    normals: Vec<[Vec3; 2]>,
    poser: Poser,
    /// See [`Figure::soles`].
    soles: [[Vec3; 2]; 2],
    /// Its soft parts, and what presses on them in the pose last taken.
    softs: Vec<Soft>,
    presses: Vec<Press>,
    /// By how much that shoves each soft part.
    pushes: Vec<Vec3>,
    /// Per joint how its skin gives way ([`JointMotion`]).
    gives: Vec<f32>,
    /// The muzzle's joint and where that joint is in the rest pose.
    muzzle: Option<(u16, Vec3)>,
    /// The same of its head.
    head: Option<(u16, Vec3)>,
    /// The palette of the pose last asked for, already placed in the yard.
    pose: Vec<Xform>,
    scratch: Vec<Xform>,
}

/// How thick hips and thighs are about their joints, how close something comes before it is asked
/// whether it presses, and the share of how deep it is in that bulges out beside it.
const HIPS: f32 = 0.11;
const NEAR: f32 = 0.1;
const BULGES: f32 = 0.9;

/// Per joint how its skin gives way to what presses on it ([`JointMotion`]): soft parts most,
/// the belly to the thighs, buttocks and thighs only to what is not of the body.
fn gives(skeleton: &Skeleton, limbs: Option<&Limbs>, softs: &[Soft]) -> Vec<f32> {
    let joints = skeleton.joints();
    let mut gives = vec![0.0; joints.len()];
    let Some(l) = limbs else {
        return gives;
    };
    let mut spine = joints[usize::from(l.chest)].parent;
    while let Some(j) = spine.filter(|&j| j != l.pelvis) {
        gives[usize::from(j)] = 1.2;
        spine = joints[usize::from(j)].parent;
    }
    let thighs = l.legs.map(|leg| leg[0]);
    for (j, joint) in joints.iter().enumerate() {
        let helps = joint.parent.is_some_and(|p| thighs.contains(&p));
        let knee = l.legs.iter().any(|leg| usize::from(leg[1]) == j);
        if j == usize::from(l.pelvis) || thighs.contains(&(j as u16)) || helps && !knee {
            gives[j] = 0.5;
        }
    }
    for s in softs {
        // where half as much hangs on it as anywhere it gives way fully
        gives[usize::from(s.joint)] = 2.4 / det::max(s.share, 0.1);
    }
    gives
}

/// The colour of `hairs` from root to tip: that of the opaque texels of the `cards` below them.
fn dye(hairs: &Hairs, cards: &Mesh, texture: &Texture) -> Texture {
    const STEPS: usize = 16;
    let mut sums = [[0.0f32; 4]; STEPS];
    let per = hairs.per();
    for (i, p) in hairs.points().iter().enumerate() {
        let t = 3 * p.triangle as usize;
        let [a, b, c] = [0, 1, 2].map(|k| &cards.vertices()[t + k]);
        let at = |a: f32, b: f32, c: f32| a + (b - a) * p.shares[0] + (c - a) * p.shares[1];
        let [r, g, b, alpha] = texture.sample(at(a.u, b.u, c.u), at(a.v, b.v, c.v));
        if alpha >= 128 {
            let sum = &mut sums[i % per * (STEPS - 1) / (per - 1)];
            for (s, x) in sum
                .iter_mut()
                .zip([f32::from(r), f32::from(g), f32::from(b), 1.0])
            {
                *s += x;
            }
        }
    }
    let mut last = [128.0; 3];
    let texels = sums.iter().flat_map(|&[r, g, b, n]| {
        if n > 0.0 {
            last = [r / n, g / n, b / n];
        }
        let [r, g, b] = last.map(|x| x.round() as u8);
        [r, g, b, 255]
    });
    let texels: Vec<u8> = texels.collect();
    let texture = Texture::from_rgba(1, STEPS, &texels).expect("texture size");
    texture.smoothed()
}

const ALAR: &str = "knorkeAlar";
const SWALLOW: &str = "knorkeSwallow";

impl ModelPart {
    // Locate the nose wings above the two upper-lip anchors. The authored
    // sneer also contracts the brows, so breathing needs its own local form.
    fn alar(&mut self) {
        let anchor = |name: &str| {
            let form = self.forms.iter().find(|f| f.name == name)?;
            let &(i, _) = form
                .moves
                .iter()
                .max_by(|a, b| a.1.length().total_cmp(&b.1.length()))?;
            self.vertices.get(i as usize).map(corner)
        };
        let (Some(a), Some(b)) = (anchor("mouthUpperUpLeft"), anchor("mouthUpperUpRight")) else {
            return;
        };
        let span = (a.x - b.x).abs();
        if !(0.018..=0.045).contains(&span) || (a.y - b.y).abs() > 0.15 * span {
            return;
        }
        let centre = (a + b) * 0.5;
        let moves = self
            .vertices
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let d = (corner(v) - centre) * (1. / span);
                let x = (d.x.abs() - 0.54) / 0.38;
                let y = (d.y - 0.77) / 0.40;
                let z = (d.z - 0.04) / 0.55;
                let falloff = 1. - x * x - y * y - z * z;
                (falloff > 0.).then_some((
                    i as u32,
                    Vec3::new(0.033_f32.copysign(d.x), 0.010, 0.008) * (span * falloff * falloff),
                ))
            })
            .collect::<Vec<_>>();
        if !moves.is_empty() {
            self.forms.push(Form {
                name: ALAR.into(),
                moves,
            });
        }
    }

    // Smooth displacement in rest space. The regular morph path recomputes
    // normal changes and transports the result with the moving neck.
    fn throat(&mut self, neck: Vec3, head: Vec3) {
        let span = head.y - neck.y;
        if !(0.05..=0.25).contains(&span) {
            return;
        }
        let moves = self
            .vertices
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                let d = (corner(v) - neck) * (1. / span);
                let r = (d.x / 0.21) * (d.x / 0.21)
                    + ((d.y - 0.09) / 0.31) * ((d.y - 0.09) / 0.31)
                    + ((d.z - 0.46) / 0.24) * ((d.z - 0.46) / 0.24);
                (r < 1.).then_some((
                    i as u32,
                    Vec3::new(0., 0.055, 0.03) * (span * (1. - r) * (1. - r)),
                ))
            })
            .collect::<Vec<_>>();
        if !moves.is_empty() {
            self.forms.push(Form {
                name: SWALLOW.into(),
                moves,
            });
        }
    }

    /// Splits off the triangles whose points change their form, and one row around them that
    /// both keep, so that no gap shows between the two.
    fn split(&self) -> (Vec<usize>, Vec<usize>) {
        let key = |c: usize| {
            let v = &self.vertices[c];
            [v.x, v.y, v.z].map(f32::to_bits)
        };
        let forms = self
            .forms
            .iter()
            .filter(|f| f.name == SWALLOW || f.name == ALAR || FACE.contains(&&*f.name));
        let moved: BTreeSet<_> = forms
            .flat_map(|f| f.moves.iter().map(|m| key(m.0 as usize)))
            .collect();
        let touch =
            |points: &BTreeSet<_>, t: usize| (3 * t..3 * t + 3).any(|c| points.contains(&key(c)));
        let triangles = 0..self.vertices.len() / 3;
        let (inner, body): (Vec<_>, Vec<_>) = triangles.clone().partition(|&t| touch(&moved, t));
        let edge = |&t: &usize| (3 * t..3 * t + 3).map(key);
        let inner: BTreeSet<_> = inner.iter().flat_map(edge).collect();
        let face = triangles.filter(|&t| touch(&inner, t)).collect();
        (body, face)
    }

    /// Only the triangles in `keep`, stiff.
    fn only(&self, keep: &[usize]) -> Mesh {
        let corners = || keep.iter().flat_map(|&t| 3 * t..3 * t + 3);
        let vertices: Vec<_> = corners().map(|c| self.vertices[c]).collect();
        let bindings = corners().map(|c| (self.bindings[c].joints, self.bindings[c].weights));
        let (joints, weights) = bindings.unzip();
        let mut mesh = Mesh::new(&vertices).with_skin(Skin::new(joints, weights));
        if !self.normals.is_empty() {
            mesh = mesh.with_vertex_normals(corners().map(|c| self.normals[c]).collect());
        }
        if !self.wet.0.is_empty() {
            mesh = mesh.with_clung(corners().map(|c| self.wet.0[c]).collect());
        }
        mesh
    }

    /// Splits those of the triangles in `keep` off that go along with the tissue about the `hips`.
    fn split_hips(&self, keep: Vec<usize>, hips: Option<&Hips>) -> (Vec<usize>, Vec<usize>) {
        let held = |c: usize| {
            let much = |h: &Hips| h.much(corner(&self.vertices[c]), &self.bindings[c]);
            hips.is_some_and(|h| much(h) > 0.0)
        };
        keep.into_iter()
            .partition(|&t| !(3 * t..3 * t + 3).any(held))
    }

    /// The triangles in `keep` as one more of the `layers` of the [`Fold`].
    fn fold(&self, keep: &[usize], layers: &mut Layers) -> Shape {
        let corners = || keep.iter().flat_map(|&t| 3 * t..3 * t + 3);
        let from = layers.corners.len();
        (layers.corners).extend(corners().map(|c| corner(&self.vertices[c])));
        layers.normals.extend(corners().map(|c| self.normals[c]));
        layers.bindings.extend(corners().map(|c| self.bindings[c]));
        let cloth = self.surface.is_some_and(|s| s.finish == Finish::Cloth);
        layers.ends.push((layers.corners.len(), cloth));
        let uv = corners().map(|c| [self.vertices[c].u, self.vertices[c].v]);
        Shape::Hips(from..layers.corners.len(), uv.collect())
    }

    /// The triangles in `keep`, with their forms.
    fn morph(&self, keep: &[usize]) -> Result<Shape, Diagnostic> {
        let corners: Vec<_> = keep.iter().flat_map(|&t| 3 * t..3 * t + 3).collect();
        let mut new = vec![None; self.vertices.len()];
        for (i, &c) in corners.iter().enumerate() {
            new[c] = Some(i as u32);
        }
        let form = |f: &Form| Form {
            name: f.name.clone(),
            moves: (f.moves.iter())
                .filter_map(|&(c, way)| Some((new[c as usize]?, way)))
                .collect(),
        };
        let at = |c: usize| {
            let v = &self.vertices[c];
            Vec3::new(v.x, v.y, v.z)
        };
        let points: Vec<_> = corners.iter().map(|&c| at(c)).collect();
        let normals: Vec<_> = corners.iter().map(|&c| self.normals[c]).collect();
        let bindings: Vec<_> = corners.iter().map(|&c| self.bindings[c]).collect();
        let forms: Vec<_> = self.forms.iter().map(form).collect();
        let mut names = FACE.to_vec();
        names.extend([SWALLOW, ALAR]);
        let morph = Morph::new(&points, &normals, &bindings, &forms, &names)?;
        let uv = corners
            .iter()
            .map(|&c| [self.vertices[c].u, self.vertices[c].v]);
        Ok(Shape::Face(Box::new(morph), uv.collect()))
    }
}

impl Figure {
    /// Puts the model's bodies and textures into `scene`. Fails with
    /// [`FIGURE`](crate::FIGURE) if a part or the muzzle names a joint the model does not have or a part's
    /// vertices and bindings differ in number, and like [`Skeleton::new`], [`Swing::new`] and
    /// [`Garment::new`].
    pub fn new(mut model: Model, scene: &mut Scene3d) -> Result<Self, Diagnostic> {
        let joints = model.joints.len();
        let known = |joint: u16| usize::from(joint) < joints;
        let fits = model.parts.iter().all(|p| {
            p.vertices.len() == p.bindings.len()
                && (p.normals.is_empty() || p.normals.len() == p.vertices.len())
                && (p.forms.iter().flat_map(|f| &f.moves))
                    .all(|m| (m.0 as usize) < p.vertices.len())
                && p.bindings
                    .iter()
                    .all(|b| b.joints.iter().all(|&j| known(j)))
        });
        let sees = model.look.as_ref().is_none_or(|l| {
            let turning = l.turning.iter().map(|t| t.0);
            turning.chain(l.eyes).chain([l.head]).all(known)
        });
        let fingers = model
            .digits
            .iter()
            .flatten()
            .flatten()
            .flatten()
            .copied()
            .all(known);
        if !fits || !sees || !fingers || !model.muzzle.is_none_or(known) {
            return Err(wrong(format!(
                "a part, the look or the muzzle does not fit the model's {joints} joints"
            )));
        }
        let bare = Skeleton::new(model.joints.clone())?;
        let hips = Hips::new(&mut model, &bare);
        let skeleton = Skeleton::new(model.joints)?;
        let mut pose = Vec::new();
        skeleton.rest_pose(&mut pose);
        for (i, joint) in skeleton.joints().iter().enumerate() {
            if let Some(parent) = joint.parent {
                pose[i] = pose[usize::from(parent)].then(pose[i]);
            }
        }
        let still = Clip {
            duration: 0.0,
            looped: false,
            tracks: Vec::new(),
        };
        // what loose clothes and hair lie on; hair moves by itself
        let mut tight = (Vec::new(), Vec::new());
        if !model.chains.is_empty() || model.parts.iter().any(|p| p.loose.is_some()) {
            let swings = |j: &u16| model.chains.iter().any(|c| c.joints.contains(j));
            for p in model.parts.iter().filter(|p| p.loose.is_none()) {
                if !p.bindings.iter().any(|b| b.joints.iter().any(swings)) {
                    tight.0.extend(p.vertices.iter().map(corner));
                    tight.1.extend_from_slice(&p.bindings);
                }
            }
        }
        // hair only meets what it reaches, and lies on it softly
        let low = |c: &knorke_animation::Chain| {
            let ends = c.joints.iter().rev().take(2);
            let mut ends = ends.map(|&j| pose[usize::from(j)].translation.y);
            let (last, before) = (ends.next()?, ends.next()?);
            Some(last + (last - before))
        };
        let low = model.chains.iter().filter_map(low).fold(f32::MAX, det::min) - 0.1;
        let reached = tight
            .0
            .as_chunks::<3>()
            .0
            .iter()
            .zip(tight.1.as_chunks::<3>().0);
        let reached = reached.filter(|(t, _)| !model.chains.is_empty() && t[0].y > low);
        let (at, on): (Vec<[Vec3; 3]>, Vec<[knorke_animation::Binding; 3]>) =
            reached.map(|(&t, &b)| (t, b)).unzip();
        let below_hair = Tight::new(at.as_flattened(), on.as_flattened(), 0.03);
        let tight = if model.parts.iter().any(|p| p.loose.is_some()) {
            Tight::new(&tight.0, &tight.1, Tight::FINE)
        } else {
            Tight::new(&[], &[], Tight::FINE)
        };
        let swing = if model.chains.is_empty() {
            None
        } else {
            let capsules = model.capsules.clone();
            Some(Swing::new(&skeleton, model.chains, capsules, STRAND)?)
        };
        // the mean colour of its skin
        let skin = (model.parts.iter())
            .filter(|p| p.surface.is_some_and(|s| s.finish == Finish::Skin))
            .max_by_key(|p| p.vertices.len());
        let skin = skin.map_or(Srgba8::default(), |p| {
            let mut sum = [0.0_f32; 3];
            let mut n = 0.0;
            for v in p.vertices.iter().step_by(31) {
                let [r, g, b, _] = p.texture.sample(v.u, v.v);
                for (s, c) in sum.iter_mut().zip([r, g, b]) {
                    *s += f32::from(c);
                }
                n += 1.0;
            }
            let [r, g, b] = sum.map(|s| (s / n) as u8);
            Srgba8::rgb(r, g, b)
        });
        let mut parts = Vec::with_capacity(model.parts.len());
        let mut textures = Vec::new();
        let mut layers = Layers::default();
        for mut p in model.parts {
            let finish = p.surface.map_or(Finish::Plain, |s| s.finish);
            if finish == Finish::Skin {
                p.alar();
            }
            if finish == Finish::Skin
                && !p.forms.is_empty()
                && let Some(l) = model.limbs
            {
                p.throat(
                    skeleton.rest(l.neck).translation,
                    skeleton.rest(l.head).translation,
                );
            }
            let (hair, sheer) = (!p.strands.is_empty(), p.wet.1);
            let mut rest = Vec::new();
            let mut shapes = Vec::new();
            let mut hairs = None;
            let folds = p.loose.is_none() && !p.normals.is_empty() && !hair && p.hairs.is_none();
            let hip = hips.as_ref().filter(|_| folds && !p.long);
            let all = (0..p.vertices.len() / 3).collect();
            let has_face = !p.forms.is_empty() && !p.normals.is_empty();
            if p.loose.is_none() && (has_face || !p.split_hips(all, hip).1.is_empty()) {
                let (body, face) = if has_face {
                    p.split()
                } else {
                    ((0..p.vertices.len() / 3).collect(), Vec::new())
                };
                let (body, folded) = p.split_hips(body, hip);
                if !body.is_empty() {
                    let body = scene.meshes.insert(p.only(&body));
                    shapes.push((Shape::Body(body), When::Always));
                }
                if !folded.is_empty() {
                    shapes.push((p.fold(&folded, &mut layers), When::Folded(true)));
                    let plain = scene.meshes.insert(p.only(&folded));
                    shapes.push((Shape::Body(plain), When::Folded(false)));
                }
                if !face.is_empty() {
                    shapes.push((p.morph(&face)?, When::Stiff(false)));
                    let stiff = scene.meshes.insert(p.only(&face));
                    shapes.push((Shape::Body(stiff), When::Stiff(true)));
                }
            } else if let Some(loose) = p.loose {
                let corners: Vec<_> = p.vertices.iter().map(corner).collect();
                let capsules = model.capsules.clone();
                let (freedom, fabric) = (&loose.freedom, loose.fabric);
                let mut garment =
                    Garment::new(&skeleton, &corners, &p.bindings, freedom, capsules, fabric)?;
                if !loose.cut.is_empty() {
                    garment = garment.with_cut(&loose.cut);
                }
                if !loose.sag.is_empty() {
                    garment = garment.with_sag(&loose.sag);
                }
                garment = garment.with_outer(&loose.outer);
                let uv = p.vertices.iter().map(|v| [v.u, v.v]).collect();
                rest = p
                    .vertices
                    .iter()
                    .map(|v| Vec3::new(v.x, v.y, v.z))
                    .collect();
                shapes.push((Shape::Cloth(Box::new(garment), uv), When::Always));
            } else {
                let (joints, weights) = p.bindings.iter().map(|b| (b.joints, b.weights)).unzip();
                let mut body = Mesh::new(&p.vertices).with_skin(Skin::new(joints, weights));
                if !p.normals.is_empty() {
                    body = body.with_vertex_normals(p.normals);
                    if !p.strands.is_empty() {
                        body = body.with_strands(p.strands);
                    }
                    if !p.wet.0.is_empty() {
                        body = body.with_clung(p.wet.0);
                    }
                }
                let single = match p.hairs {
                    Some((hairs, c)) => {
                        let more = Comb {
                            count: FILLED,
                            ..Comb::default()
                        };
                        let hairs = hairs.filled(&body, &p.texture, more, Seed(1));
                        let colour = Texture::from_rgba(1, 1, &[c.r, c.g, c.b, 255]);
                        Some((hairs, colour.expect("one texel")))
                    }
                    None if p.long => {
                        let hairs = Hairs::combed(&body, &p.texture, Comb::default(), Seed(1));
                        let colour = dye(&hairs, &body, &p.texture);
                        Some((hairs, colour))
                    }
                    None => None,
                };
                if let Some((single, colour)) = single.filter(|s| !s.0.widths().is_empty()) {
                    let colour = scene.textures.add(colour);
                    textures.push(colour);
                    scene.textures.set_surface(colour, p.surface);
                    hairs = Some((scene.hairs.insert(single), colour));
                }
                shapes.push((Shape::Body(scene.meshes.insert(body)), When::Always));
            }
            let texture = scene.textures.add(p.texture);
            textures.push(texture);
            scene.textures.set_surface(texture, p.surface);
            if let Some((map, repeat)) = p.relief {
                let map = scene.textures.add(map);
                textures.push(map);
                scene.textures.set_relief(texture, Some((map, repeat)));
            }
            let part = |(shape, when)| Part {
                finish,
                shape,
                texture,
                when,
                hairs,
                hair,
                sheer,
                rest: rest.clone(),
            };
            parts.extend(shapes.into_iter().map(part));
        }
        let count = skeleton.joints().len();
        let fold = hips.as_ref().filter(|_| !layers.ends.is_empty());
        let fold = fold.map(|h| Fold::new(&layers, count, h)).transpose()?;
        Ok(Self {
            textures,
            skin,
            limbs: model.limbs,
            digits: model.digits,
            poser: Poser::new(&model.softs),
            softs: model.softs.clone(),
            soles: Default::default(),
            presses: Vec::with_capacity(PRESSES),
            pushes: Vec::with_capacity(model.softs.len()),
            gives: gives(&skeleton, model.limbs.as_ref(), &model.softs),
            hips,
            fold,
            normals: Vec::new(),
            swing,
            wobble: Wobble::new(model.softs),
            support: model.support,
            tight,
            below_hair,
            look: model.look,
            parts,
            muzzle: model.muzzle.map(|j| (j, pose[usize::from(j)].translation)),
            head: (model.limbs).map(|l| (l.head, pose[usize::from(l.head)].translation)),
            skeleton,
            clips: model
                .clips
                .into_iter()
                .map(|c| c.unwrap_or_else(|| still.clone()))
                .chain(model.more)
                .collect(),
            paces: model.paces,
            pose,
            scratch: Vec::new(),
        })
    }

    /// Takes the body and all its `actors` out of `scene` again.
    pub fn remove(self, actors: impl IntoIterator<Item = Actor>, scene: &mut Scene3d) {
        for mesh in actors.into_iter().flat_map(|a| a.meshes) {
            scene.meshes.remove(mesh);
        }
        for part in &self.parts {
            if let Shape::Body(mesh) = part.shape {
                scene.meshes.remove(mesh);
            }
            if let Some((hairs, _)) = part.hairs {
                scene.hairs.remove(hairs);
            }
        }
        for texture in self.textures {
            scene.textures.remove(texture);
        }
    }

    /// The clip for going `speed` units a second, and how much faster than made it plays.
    pub fn gait(&self, speed: f32) -> (u32, f32) {
        let [walk, run] = self.paces;
        if run > 0.0 && speed > (walk + run) * 0.5 {
            (RUN, speed / run)
        } else if walk > 0.0 {
            (WALK, speed / walk)
        } else {
            (WALK, 1.0)
        }
    }

    /// One more figure with this body; the first of [`MOTIONS`](crate::model::MOTIONS) plays.
    pub fn actor(&self, seed: Seed, scene: &mut Scene3d) -> Actor {
        let mesh = |p: &Part| match p.shape {
            Shape::Body(body) => Mesh::posed(body),
            Shape::Cloth(..) | Shape::Face(..) | Shape::Hips(..) => Mesh::default(),
        };
        let meshes = self.parts.iter().map(mesh);
        Actor {
            animator: Animator::default(),
            seam: Seam::default(),
            meshes: meshes.map(|m| scene.meshes.insert(m)).collect(),
            gaze: Gaze::new(seed.derive(0)),
            face: Face::new(seed.derive(1)),
            expression: Default::default(),
            response: Default::default(),
            skins: vec![Vec::new(); self.parts.len()],
            fold: Vec::new(),
            folded: false,
            swing: self.swing.clone(),
            wobble: self.wobble.clone(),
            tread: Tread::default(),
            tumble: Tumble::default(),
            place: Xform::default(),
            flinch: Flinch::default(),
            cloths: vec![Cloth::default(); self.parts.len() + 1],
            below_hair: Cloth::default(),
            poke: None,
            wet: Wet::default(),
            soaked: Soaked::default(),
            slime: SLIME,
        }
    }

    /// Takes the pose of `actor` for [`Figure::draw`], turns the head to what is interesting
    /// and moves hair, clothes and face on. Returns where the muzzle is, if it has one.
    pub fn pose(
        &mut self,
        pool: &impl Parallel,
        actor: &mut Actor,
        moment: &Moment<'_>,
    ) -> Option<Vec3> {
        let &Moment {
            place,
            seconds,
            wind,
            floor,
            water,
            blocks,
            balls,
            poke: ray,
            far,
            stiff,
            bra,
            mood,
            stance,
            footing,
            reach,
            limp,
            leans,
            blow,
            interests,
        } = moment;
        let around = Around {
            wind,
            floor,
            water,
            blocks,
            ..Around::default()
        };
        actor.animator.pose(
            &self.skeleton,
            &self.clips,
            &mut self.pose,
            &mut self.scratch,
        );
        actor.seam.mend(&actor.animator, &mut self.pose);
        let mut expression = core::mem::take(&mut actor.expression);
        if limp.is_some() || matches!(mood, Mood::Dead | Mood::Asleep) {
            expression = Default::default();
        }
        let posture = stance;
        let stance = stance.or_else(|| {
            if reach.is_none() {
                expression.shelter()
            } else {
                None
            }
        });
        if let (Some(limbs), Some((stance, weight))) = (&self.limbs, &stance) {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            (self.poser).pose(limbs, skeleton, pose, stance, *weight);
        }
        if let Some(limbs) = &self.limbs {
            if stance.is_none() && reach.is_none() {
                self.poser
                    .balance(limbs, &self.skeleton, &mut self.pose, expression);
            }
            expression.apply(limbs, &mut self.pose);
            if stance.is_none() && reach.is_none() {
                self.poser
                    .steady_arms(limbs, &self.skeleton, &mut self.pose, expression);
            }
        }
        if reach.is_none() && stance.is_none() {
            for (digits, curl) in self.digits.iter().zip(expression.curl) {
                if curl < 0.001 {
                    continue;
                }
                for (finger, scale) in digits.iter().zip([0.72, 0.89, 0.98, 1., 0.32]) {
                    if let Some(chain) = finger {
                        for (j, angle) in chain.iter().zip([0.50, 0.81, 0.47]) {
                            let joint = &mut self.pose[usize::from(*j)];
                            let bend = knorke_math::Quat::from_axis_angle(
                                Vec3::new(1., 0., 0.),
                                curl * angle * scale,
                            );
                            joint.rotation = (joint.rotation * bend).normalize();
                        }
                    }
                }
            }
        }
        // on a posture it looks where that goes
        let focus = posture.filter(|s| s.1 >= 1.0 && self.limbs.is_some());
        let focus = focus.map(|(stance, _)| Interest {
            id: u32::MAX,
            at: place.apply(self.poser.focus(&stance)),
            pull: 1.0,
        });
        let interests = focus.as_ref().map_or(interests, core::slice::from_ref);
        if let Some(limbs) = &self.limbs {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            (actor.tread).step(limbs, skeleton, pose, place, seconds, footing);
        }
        // before the hands: one may go to the face
        let mut eyes = [0.0; 2];
        if let Some(look) = &self.look {
            let interests = (mood != Mood::Dead && limp.is_none()).then_some(interests);
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            actor
                .gaze
                .glance_at(expression.side_look, expression.glance);
            eyes = (actor.gaze).step(look, skeleton, pose, place, interests, seconds);
        }
        if let Some(limbs) = self.limbs.as_ref().filter(|_| leans > 0.0) {
            (self.poser).lean(limbs, &self.skeleton, &mut self.pose, leans);
        }
        if let (Some(limbs), Some(hands)) = (&self.limbs, reach) {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            self.poser.reach(limbs, skeleton, pose, hands);
        }
        actor.face.feel(mood);
        actor.face.step(seconds, eyes);
        actor.face.express(expression);
        if let Some(limbs) = &self.limbs {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            let blow = blow.filter(|_| limp.is_none());
            (actor.flinch).step(limbs, skeleton, pose, place, seconds, blow);
            (actor.tumble).step(limbs, skeleton, pose, place, seconds, &around, limp);
            actor.place = place;
            self.soles = give_toes(limbs, skeleton, pose, place, &around, &mut self.scratch);
        }
        let support = det::max(bra.support(), self.support);
        let palette = |skeleton: &Skeleton, pose: &mut Vec<Xform>| {
            skeleton.palette(pose);
            for joint in pose {
                *joint = place.then(*joint);
            }
        };
        self.scratch.clone_from(&self.pose);
        palette(&self.skeleton, &mut self.scratch);
        self.press(&Around { balls, ..around });
        let (skeleton, pull, pushes) = (&self.skeleton, around.gravity, &self.pushes);
        (actor.wobble).step(
            skeleton,
            &mut self.pose,
            place,
            seconds,
            pull,
            support,
            pushes,
        );
        self.scratch.clone_from(&self.pose);
        palette(&self.skeleton, &mut self.pose);
        let hips = self.hips.as_ref();
        let folds = hips.map_or(Folds::default(), |h| h.folds(&self.pose));
        // only the graphics card shows how wet cloth clings
        actor.folded = folds.any() && !stiff && !far && actor.soaked.places().is_empty();
        actor.cloths[0].lie(&self.tight, &self.pose);
        if !self.presses.is_empty() {
            let (presses, gives) = (&self.presses, &self.gives);
            actor.cloths[0].give(&self.tight, |p, n, on| {
                let on = on.joints.iter().zip(&on.weights);
                let soft = on.map(|(&j, w)| gives[usize::from(j)] * w).sum();
                presses.iter().fold(p, |p, press| press.moved(p, n, soft))
            });
        }
        actor.poke = ray.map(|ray| poke(actor.poke, ray, &actor.cloths[0], seconds));
        let mut all = [Ball::default(); BALLS + 1];
        let known = balls.iter().take(BALLS).chain(&actor.poke);
        let count = all.iter_mut().zip(known).map(|(a, b)| *a = *b).count();
        let around = Around {
            balls: &all[..count],
            ..around
        };
        for (i, part) in self.parts.iter().enumerate() {
            // what comes later in the list is worn over what comes before
            let (below, rest) = actor.cloths.split_at_mut(i + 1);
            let cloth = &mut rest[0];
            if let Shape::Cloth(garment, _) = &part.shape {
                let (skeleton, pose) = (&self.skeleton, &self.pose);
                let mut seconds = seconds;
                if far {
                    cloth.restart();
                    seconds = 0.0;
                }
                cloth.soak(garment, |p| actor.soaked.wets(p));
                cloth.step_over(pool, garment, skeleton, pose, seconds, &around, below);
            }
        }
        // the hair last: it falls over the clothes
        if let Some(swing) = &mut actor.swing {
            actor.below_hair.lie(&self.below_hair, &self.pose);
            let below = actor.cloths[1..].iter().rev().chain([&actor.below_hair]);
            let (skeleton, pose) = (&self.skeleton, &mut self.scratch);
            swing.soak(actor.soaked.hair());
            swing.step_over(skeleton, pose, place, seconds, &around, below);
            palette(skeleton, pose);
            core::mem::swap(&mut self.pose, &mut self.scratch);
        }
        actor.response = Default::default();
        if let Some(look) = &self.look {
            let eyes = look.eyes.map(|j| self.skeleton.rest(j).translation);
            let span = (eyes[0] - eyes[1]).length();
            let head = self.pose[usize::from(look.head)];
            actor.response = knorke_scene3d::FaceLight {
                cheeks: eyes.map(|p| head.apply(p + Vec3::new(0., -0.51 * span, 0.17 * span))),
                flush: expression.flush,
                sheen: expression.sheen,
                pupil: expression.pupil,
            };
        }
        let mut weights = [0.; FACE.len() + 2];
        weights[FACE.len() + 1] = expression.nostrils;
        weights[..FACE.len()].copy_from_slice(actor.face.weights());
        if !actor.face.talking() {
            weights[FACE.len()] = expression.swallow;
        }
        for (part, skin) in self.parts.iter().zip(&mut actor.skins) {
            if let (Shape::Face(morph, _), false) = (&part.shape, stiff) {
                morph.bend(&weights, &self.pose, skin);
            }
        }
        if let (Some(fold), true) = (&self.fold, actor.folded) {
            let (presses, gives) = (&self.presses, &self.gives);
            let (skin, normals) = (&mut actor.fold, &mut self.normals);
            fold.bend(pool, &self.pose, folds, skin, normals, |p, n, on| {
                let on = on.joints.iter().zip(&on.weights);
                let soft = on.map(|(&j, w)| gives[usize::from(j)] * w).sum();
                presses.iter().fold(p, |p, press| press.moved(p, n, soft))
            });
        }
        let (joint, rest) = self.muzzle?;
        Some(self.pose[usize::from(joint)].apply(rest))
    }

    /// Finds what touches the soft parts of the body in `pose`, a palette in the world, and by how
    /// much that shoves each of [`Figure::softs`].
    fn press(&mut self, around: &Around<'_>) {
        self.presses.clear();
        self.pushes.clear();
        let Some(l) = &self.limbs else {
            return;
        };
        let (pose, skeleton) = (&self.scratch, &self.skeleton);
        let at = |j: u16| pose[usize::from(j)].apply(skeleton.rest(j).translation);
        let limbs = (0..2).flat_map(|i| {
            let ([hip, knee, foot], [_, elbow, hand]) = (l.legs[i], l.arms[i]);
            let (hip, knee) = (at(hip), at(knee));
            [
                // where the thigh begins it is one with the belly
                [(hip + (knee - hip) * 0.25, 0.085), (knee, 0.06)],
                [(knee, 0.06), (at(foot), 0.04)],
                [(at(elbow), 0.04), (at(hand), 0.03)],
            ]
        });
        let middle = at(l.pelvis);
        let floor = Vec3::new(middle.x, around.floor - 1.0, middle.z);
        let floor = Hard::Box(floor, Vec3::new(3.0, 1.0, 3.0), Quat::IDENTITY);
        let blocks = around.blocks.iter().map(|b| {
            let (middle, half) = ((b.low + b.high) * 0.5, (b.high - b.low) * 0.5);
            if b.round {
                let up = Vec3::new(0.0, half.y - half.x, 0.0);
                Hard::Bone([(middle - up, half.x), (middle + up, half.x)])
            } else {
                Hard::Box(middle, half, b.turn)
            }
        });
        let balls = around.balls.iter().map(|b| Hard::Ball(b.at[1], b.radius));
        let softs = &self.softs;
        let middle =
            |s: &Soft| pose[usize::from(s.joint)].apply(skeleton.rest(s.joint).apply(s.at));
        // how deep it is in the soft parts, and for what is not of the body in hips and thighs
        let deep = |p: &Hard, own: bool| {
            let softs = softs.iter().map(|s| s.round - p.out(middle(s)).1);
            let hips = l.legs.map(|leg| (at(leg[0]) + at(leg[1])) * 0.5);
            let body = [at(l.pelvis), hips[0], hips[1]].map(|b| HIPS - p.out(b).1);
            let body = body.into_iter().filter(|_| !own);
            softs.chain(body).fold(f32::NEG_INFINITY, det::max)
        };
        let world = [floor].into_iter().chain(blocks).chain(balls);
        let world = world.map(|p| (p, deep(&p, false)));
        let own = limbs.map(Hard::Bone).map(|p| (p, deep(&p, true)));
        let near = world.chain(own).filter(|p| p.1 > -NEAR).take(PRESSES);
        self.presses.extend(near.map(|(by, deep)| Press {
            by,
            bulge: BULGES * deep.clamp(0.0, 0.06),
        }));
        self.pushes.extend(softs.iter().map(|s| {
            let shoves = self.presses.iter().map(|p| {
                let (way, far) = p.by.out(middle(s));
                way * (0.5 * det::max(s.round - far, 0.0))
            });
            shoves.fold(Vec3::default(), |a, b| a + b)
        }));
    }

    /// Where the head is in the pose last taken; needs [`Model::limbs`].
    pub fn head(&self) -> Option<Vec3> {
        let (joint, rest) = self.head?;
        Some(self.pose[usize::from(joint)].apply(rest))
    }

    /// Where something that comes to `at` along the unit vector `way` hits the figure in the pose
    /// last taken: there, and in the rest pose. `None`: it goes past, or the figure has no
    /// [`Model::limbs`].
    pub fn struck(&self, at: Vec3, way: Vec3) -> Option<[Vec3; 2]> {
        let l = self.limbs.as_ref()?;
        let place = |j: u16| {
            let rest = self.skeleton.rest(j).translation;
            self.pose[usize::from(j)].apply(rest)
        };
        // two joints and how thick the body is around the line between them
        let mut bones = vec![
            ([l.pelvis, l.chest], 0.13),
            ([l.chest, l.neck], 0.12),
            ([l.head, l.head], 0.11),
        ];
        for side in 0..2 {
            let ([a, b, c], [d, e, f]) = (l.arms[side], l.legs[side]);
            bones.extend([([a, b], 0.045), ([b, c], 0.035), ([d, e], 0.075)]);
            bones.extend([([e, f], 0.05), ([f, l.toes[side]], 0.04)]);
        }
        let from = at - way * 0.3;
        let mut first: Option<(f32, u16)> = None;
        for (joints, thick) in bones {
            let [a, b] = joints.map(place);
            let bone = b - a;
            // the nearest points of the ray and the bone
            let (along, long) = (bone.dot(way), bone.length_squared());
            let off = from - a;
            let flat = long - along * along;
            let share = if flat > 1e-6 {
                ((off.dot(bone) - off.dot(way) * along) / flat).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let on = a + bone * share;
            let t = (on - from).dot(way);
            let miss = (from + way * t - on).length_squared();
            // a jet is wider than a line
            let reach = thick + 0.03;
            if t < 0.0 || miss > reach * reach {
                continue;
            }
            let t = t - det::max(thick * thick - miss, 0.0).sqrt();
            if first.is_none_or(|f| t < f.0) {
                first = Some((t, joints[usize::from(share > 0.5)]));
            }
        }
        let (t, joint) = first?;
        let hit = from + way * t;
        Some([hit, self.pose[usize::from(joint)].inverse().apply(hit)])
    }

    /// The soles in the pose last taken, left before right: below the ankle and below the ball
    /// of the foot; needs [`Model::limbs`].
    pub fn soles(&self) -> Option<[[Vec3; 2]; 2]> {
        self.limbs.is_some().then_some(self.soles)
    }

    /// Rest meshes for surface queries with the current palette. Excludes loose
    /// cloth and hair. Uses the rigid face proxy even when the face moves.
    pub fn surfaces<'a>(&'a self, scene: &'a Scene3d) -> impl Iterator<Item = &'a Mesh> {
        self.parts.iter().filter_map(|part| match part.shape {
            Shape::Body(id) if !part.hair => scene.meshes.get(id),
            _ => None,
        })
    }

    /// Joint labels and hierarchy for attaching gameplay zones.
    pub fn anatomy(&self) -> (Option<&Limbs>, &Skeleton) {
        (self.limbs.as_ref(), &self.skeleton)
    }

    /// Per joint how it moves the skin of the pose last taken, already in the world.
    pub fn palette(&self) -> &[Xform] {
        &self.pose
    }

    /// The corners of each loose piece of clothing in the pose last taken, three a triangle.
    pub fn worn<'a>(
        &'a self,
        actor: &'a Actor,
    ) -> impl Iterator<Item = impl Iterator<Item = Vec3> + 'a> + 'a {
        let cloths = self.parts.iter().zip(&actor.cloths[1..]);
        cloths.filter_map(|(part, cloth)| match &part.shape {
            Shape::Cloth(garment, _) => Some(cloth.corners(garment).map(|c| c.0)),
            _ => None,
        })
    }

    /// Adds `actor` in the pose last taken to `list`: `light` times as bright, without the loose
    /// pieces of clothing whose bit is set in `laid_off`; `stiff` as in its [`Moment`]. `near`,
    /// from 0 to 1, is how much of its single hairs shows, `cast` whether they cast shadows.
    pub fn draw(
        &self,
        actor: &Actor,
        (stiff, light, laid_off, (near, cast)): (bool, f32, u32, (f32, bool)),
        scene: &mut Scene3d,
        list: &mut DrawList,
    ) {
        let mut loose = 0;
        for (i, part) in self.parts.iter().enumerate() {
            let cloth = matches!(part.shape, Shape::Cloth(..));
            if cloth {
                loose += 1;
                if laid_off >> (loose - 1) & 1 != 0 {
                    continue;
                }
            }
            let shows = match part.when {
                When::Always => true,
                When::Stiff(only) => only == stiff,
                When::Folded(only) => only == actor.folded,
            };
            if !shows {
                continue;
            }
            let handle = actor.meshes[i];
            let mesh = scene.meshes.get_mut(handle).expect("the actor's scene");
            self.show(i, actor, mesh);
            // cloth shows its lining
            let draw = MeshDraw {
                face: match part.finish {
                    Finish::Skin => knorke_scene3d::FaceLight {
                        pupil: 0.,
                        ..actor.response
                    },
                    Finish::Eye => knorke_scene3d::FaceLight {
                        pupil: actor.response.pupil,
                        ..Default::default()
                    },
                    _ => Default::default(),
                },
                wet: if part.hair && actor.soaked.hair() > actor.wet.much {
                    Wet {
                        to: f32::MAX,
                        much: actor.soaked.hair(),
                        slime: if actor.soaked.slimy() {
                            actor.slime
                        } else {
                            Srgba8::default()
                        },
                        ..Wet::default()
                    }
                } else {
                    let a = (255.0 * part.sheer) as u8;
                    let slimy = actor.soaked.places().iter().any(|p| p.slime);
                    Wet {
                        under: Srgba8 { a, ..self.skin },
                        slime: if slimy {
                            Srgba8 {
                                a: 0,
                                ..actor.slime
                            }
                        } else {
                            Srgba8::default()
                        },
                        ..actor.wet
                    }
                },
                hairs: part.hairs.map(|(hairs, texture)| HairShow {
                    hairs,
                    texture,
                    share: near,
                    cast,
                }),
                ..MeshDraw::new(part.texture, light, !cloth)
            };
            list.push(DrawItem::Mesh(handle, draw));
        }
    }

    /// Brings the `mesh` of part `i` into the pose last taken.
    fn show(&self, i: usize, actor: &Actor, mesh: &mut Mesh) {
        match &self.parts[i].shape {
            Shape::Body(_) => {
                mesh.set_pose(self.pose.iter().enumerate().map(|(j, x)| -> JointMotion {
                    let (q, t) = (x.rotation, x.translation);
                    [[q.x, q.y, q.z, q.w], [t.x, t.y, t.z, self.gives[j]]]
                }));
                mesh.set_presses(&self.presses);
                mesh.set_soaks(if self.parts[i].hair {
                    actor.soaked.head()
                } else {
                    actor.soaked.places()
                });
            }
            Shape::Face(morph, uv) => {
                let skin = &actor.skins[i];
                mesh.set_round(morph.corners().iter().zip(uv).map(|(&c, &[u, v])| {
                    let (Vec3 { x, y, z }, n) = skin[c as usize];
                    (Vertex { x, y, z, u, v }, n)
                }));
            }
            Shape::Hips(own, uv) => {
                let corners = self.fold.iter().flat_map(|f| &f.corners()[own.clone()]);
                mesh.set_round(corners.zip(uv).map(|(&c, &[u, v])| {
                    let (Vec3 { x, y, z }, n) = actor.fold[c as usize];
                    (Vertex { x, y, z, u, v }, n)
                }));
            }
            Shape::Cloth(garment, uv) => {
                let corners = actor.cloths[i + 1].corners(garment).zip(uv);
                let corners = corners.zip(&self.parts[i].rest);
                mesh.set_round(corners.map(|(((p, n), &[u, v]), &rest)| {
                    let (x, y, z) = (p.x, p.y, p.z);
                    let wet = actor.soaked.shows(rest);
                    (Vertex { x, y, z, u, v }, Wet::on(n, wet))
                }));
            }
        }
    }
}
