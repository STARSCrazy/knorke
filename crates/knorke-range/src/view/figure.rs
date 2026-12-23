//! The guard as a jointed body, moved by `knorke-animation`: a [`Model`] (the built-in one of
//! boxes, or one a host loaded from a file) and its clips; the renderer bends the body.

use std::collections::BTreeSet;

use knorke_animation::{
    Animator, Around, Ball, Binding, Block, Capsule, Chain, Clip, Cloth, FACE, Fabric, Face, Form,
    Garment, Gaze, Interest, Joint, Key, Limbs, Limp, Look, Mood, Morph, Poser, Skeleton, Stance,
    Swing, Tight, Track, Tumble, Xform,
};
use knorke_math::{Quat, Vec3, det};
use knorke_scene3d::textures::Surface;
use knorke_scene3d::{JointMotion, Mesh, Scene3d, Skin, Texture, Vertex};
use knorke_types::{Diagnostic, DiagnosticCode, Handle, Parallel, Seed};

use super::{quad, texture};

/// The motions of a guard, in the order of [`Model::clips`].
pub const MOTIONS: [&str; 6] = ["idle", "walk", "aim", "fire", "dead", "run"];

/// A model whose parts do not fit its joints.
pub const FIGURE: DiagnosticCode = DiagnosticCode::new("knorke.range.figure");

/// A guard's body and motions as plain data. It stands on the floor at the origin of its own
/// space, is about 1.8 units tall and looks along +z.
pub struct Model {
    /// The skeleton, parents before children.
    pub joints: Vec<Joint>,
    /// One clip per entry of [`MOTIONS`]; without one the guard holds its rest pose.
    pub clips: [Option<Clip>; 6],
    /// More motions for [`super::Led`], numbered on from [`MOTIONS`].
    pub more: Vec<Clip>,
    /// Units a second a figure goes in `walk` and in `run` ([`knorke_animation::pace`]); the
    /// clip plays as much faster or slower as the guard goes. 0: as it is, and never `run`.
    pub paces: [f32; 2],
    /// What is drawn.
    pub parts: Vec<ModelPart>,
    /// The joint at the mouth of the gun, where a shot flashes; `None` for a fixed place.
    pub muzzle: Option<u16>,
    /// Joints that swing by themselves: hair, straps.
    pub chains: Vec<Chain>,
    /// The body as chains and clothes feel it.
    pub capsules: Vec<Capsule>,
    /// The joints that turn to what is interesting; `None`: it only looks where the clip does.
    pub look: Option<Look>,
    /// The joints it falls over with; `None`: only as the clips do.
    pub limbs: Option<Limbs>,
}

/// One part of a [`Model`] with its own texture.
pub struct ModelPart {
    /// Triangles in the rest pose, three vertices each, clockwise seen from outside.
    pub vertices: Vec<Vertex>,
    /// Shades it round: one outward unit normal per vertex. Empty: flat faces.
    pub normals: Vec<Vec3>,
    /// The joints each vertex hangs on.
    pub bindings: Vec<Binding>,
    /// Its colours.
    pub texture: Texture,
    /// How it takes the light; `None`: matte.
    pub surface: Option<Surface>,
    /// How loose clothes hang; `None` for the body and what sits on it as a second skin.
    pub loose: Option<Loose>,
    /// The forms of [`FACE`] it can take on, by vertex; needs `normals`. Empty: a stiff face.
    pub forms: Vec<Form>,
}

/// Loose clothes, see [`Garment`].
pub struct Loose {
    /// Per vertex how far it may leave the body.
    pub freedom: Vec<f32>,
    /// What it is made of.
    pub fabric: Fabric,
    /// Per vertex where it is in the shape the cloth is cut from (see [`Garment::with_cut`]);
    /// empty: as modelled.
    pub cut: Vec<Vec3>,
    /// Per vertex how much further it may sink towards the body ([`Garment::with_sag`]);
    /// empty: not at all.
    pub sag: Vec<f32>,
    /// Joints of the limbs that lie on it ([`Garment::with_outer`]): the arms on a skirt.
    pub outer: Vec<u16>,
}

/// Standing still, asleep.
pub(super) const IDLE: u32 = 0;
/// Walking.
pub(super) const WALK: u32 = 1;
/// Standing with the gun up.
pub(super) const AIM: u32 = 2;
/// The kick of a shot; ends in [`AIM`].
pub(super) const FIRE: u32 = 3;
/// Falling on its back and lying there.
pub(super) const DEAD: u32 = 4;

/// Walking fast.
pub(super) const RUN: u32 = 5;

/// Where the gun's mouth is while aiming, in the figure's own space (it looks along +z).
const MUZZLE: Vec3 = Vec3::new(-0.29, 1.43, 0.92);

const HIPS: u16 = 0;
const CHEST: u16 = 1;
const HEAD: u16 = 2;
/// Upper arm, then forearm; right, then left. Looking along +z, the right side is -x.
const ARMS: [u16; 2] = [3, 5];
/// Thigh, then shin; right, then left.
const LEGS: [u16; 2] = [7, 9];
const HIP_HEIGHT: f32 = 0.95;

/// Where each joint sits in the figure's space while it stands at rest.
const JOINTS: [(Option<u16>, Vec3); 11] = [
    (None, Vec3::new(0.0, HIP_HEIGHT, 0.0)),
    (Some(HIPS), Vec3::new(0.0, 1.0, 0.0)),
    (Some(CHEST), Vec3::new(0.0, 1.5, 0.0)),
    (Some(CHEST), Vec3::new(-0.29, 1.45, 0.0)),
    (Some(3), Vec3::new(-0.29, 1.15, 0.0)),
    (Some(CHEST), Vec3::new(0.29, 1.45, 0.0)),
    (Some(5), Vec3::new(0.29, 1.15, 0.0)),
    (Some(HIPS), Vec3::new(-0.11, HIP_HEIGHT, 0.0)),
    (Some(7), Vec3::new(-0.11, 0.5, 0.0)),
    (Some(HIPS), Vec3::new(0.11, HIP_HEIGHT, 0.0)),
    (Some(9), Vec3::new(0.11, 0.5, 0.0)),
];

/// The boxes: joint, lower corner, upper corner, colour tile.
const BOXES: [(u16, [f32; 3], [f32; 3], usize); 17] = [
    (HIPS, [-0.2, 0.86, -0.11], [0.2, 0.99, 0.11], 6),
    (CHEST, [-0.22, 0.99, -0.12], [0.22, 1.48, 0.12], 0),
    (HEAD, [-0.1, 1.5, -0.1], [0.1, 1.72, 0.1], 2),
    (HEAD, [-0.13, 1.68, -0.13], [0.13, 1.8, 0.13], 3),
    // The eyes, so that front and back differ.
    (HEAD, [-0.07, 1.6, 0.1], [0.07, 1.64, 0.11], 5),
    (3, [-0.35, 1.15, -0.06], [-0.23, 1.47, 0.06], 1),
    (4, [-0.34, 0.85, -0.05], [-0.24, 1.15, 0.05], 2),
    // The gun runs on from the right forearm.
    (4, [-0.315, 0.56, -0.03], [-0.265, 0.9, 0.03], 7),
    (4, [-0.315, 0.8, -0.14], [-0.265, 0.88, -0.03], 7),
    (5, [0.23, 1.15, -0.06], [0.35, 1.47, 0.06], 1),
    (6, [0.24, 0.85, -0.05], [0.34, 1.15, 0.05], 2),
    (7, [-0.19, 0.5, -0.08], [-0.03, 0.95, 0.08], 4),
    (8, [-0.18, 0.06, -0.07], [-0.04, 0.5, 0.07], 4),
    (8, [-0.19, 0.0, -0.08], [-0.03, 0.08, 0.17], 5),
    (9, [0.03, 0.5, -0.08], [0.19, 0.95, 0.08], 4),
    (10, [0.04, 0.06, -0.07], [0.18, 0.5, 0.07], 4),
    (10, [0.03, 0.0, -0.08], [0.19, 0.08, 0.17], 5),
];

/// Coat, sleeves, skin, helmet, trousers, boots, belt, gun: eight plain tiles in a row.
fn colors() -> Texture {
    const TILES: [[u8; 3]; 8] = [
        [70, 84, 66],
        [58, 70, 56],
        [214, 170, 132],
        [52, 60, 54],
        [48, 52, 60],
        [26, 24, 22],
        [38, 34, 30],
        [20, 20, 24],
    ];
    texture(32, 4, |x, _| {
        let [r, g, b] = TILES[x / 4];
        [r, g, b, 255]
    })
}

fn corner(v: &Vertex) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Turned about the x axis: a negative angle swings a hanging limb forwards.
fn pitch(angle: f32) -> Quat {
    Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle)
}

pub(super) struct Part {
    pub(super) shape: Shape,
    pub(super) texture: i32,
    /// Drawn only in place of a face that moves (true) or as one (false); `None`: always.
    pub(super) stiff: Option<bool>,
}

pub(super) enum Shape {
    /// In the rest pose, with its skin.
    Body(Handle<Mesh>),
    /// Loose clothes, and the texture coordinates of the corners.
    Cloth(Box<Garment>, Vec<[f32; 2]>),
    /// Skin that changes its form, and the texture coordinates of the corners.
    Face(Box<Morph>, Vec<[f32; 2]>),
}

/// How the hair and the clothes of one guard hang, and what its face does.
pub(super) struct Wear {
    pub(super) gaze: Gaze,
    pub(super) face: Face,
    /// One per part: place and normal of each point of a face.
    skins: Vec<Vec<(Vec3, Vec3)>>,
    swing: Option<Swing>,
    tumble: Tumble,
    /// What is tight, then one per part, unused for a body.
    cloths: Vec<Cloth>,
    /// See [`View::poke`](super::View::poke).
    pub(super) poke: Option<Ball>,
}

/// The ball of [`View::poke`](super::View::poke): its radius, how much room it leaves for
/// clothes between itself and the skin, and its speed at most.
const POKE: (f32, f32, f32) = (0.09, 0.022, 2.0);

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

/// What a guard is in the middle of when its picture is taken.
pub(super) struct Moment<'a> {
    pub(super) place: Xform,
    /// Since the last picture.
    pub(super) seconds: f32,
    pub(super) wind: Vec3,
    /// Crates it may brush against.
    pub(super) blocks: &'a [Block],
    /// What flies and rolls about.
    pub(super) balls: &'a [Ball],
    /// Where the ball of [`View::poke`](super::View::poke) comes from and its way.
    pub(super) poke: Option<[Vec3; 2]>,
    /// Too far away for clothes that move.
    pub(super) far: bool,
    /// Too far away for a face that moves.
    pub(super) stiff: bool,
    pub(super) mood: Mood,
    pub(super) stance: Option<(Stance, f32)>,
    /// See [`Led::reach`](super::Led::reach).
    pub(super) reach: Option<[(Vec3, f32); 2]>,
    pub(super) limp: Option<Limp>,
    pub(super) interests: &'a [Interest],
}

/// So many balls at once move the clothes.
const BALLS: usize = 7;

/// Half the thickness of a strand of hair.
const STRAND: f32 = 0.012;

/// The guard's body and motions; one for all guards.
pub(super) struct Figure {
    skeleton: Skeleton,
    clips: Vec<Clip>,
    paces: [f32; 2],
    parts: Vec<Part>,
    /// The hair as modelled.
    swing: Option<Swing>,
    /// Skin and tight clothes, for loose ones to lie on.
    tight: Tight,
    look: Option<Look>,
    limbs: Option<Limbs>,
    poser: Poser,
    /// The muzzle's joint and where that joint is in the rest pose.
    muzzle: Option<(u16, Vec3)>,
    /// The same of its head.
    head: Option<(u16, Vec3)>,
    /// The palette of the pose last asked for, already placed in the yard.
    pose: Vec<Xform>,
    scratch: Vec<Xform>,
}

impl Model {
    /// The built-in guard: boxes on eleven joints.
    pub fn guard() -> Self {
        let offset = |i: usize| match JOINTS[i].0 {
            Some(parent) => JOINTS[i].1 - JOINTS[usize::from(parent)].1,
            None => JOINTS[i].1,
        };
        let joints = (0..JOINTS.len())
            .map(|i| Joint {
                parent: JOINTS[i].0,
                rest: Xform::at(offset(i)),
            })
            .collect();

        let mut rest = Vec::new();
        let mut bindings = Vec::new();
        for &(joint, [x0, y0, z0], [x1, y1, z1], tile) in &BOXES {
            let u = (tile as f32 + 0.5) / 8.0;
            let uv = [u, 0.5, u, 0.5];
            let (dx, dy, dz) = (
                Vec3::new(x1 - x0, 0.0, 0.0),
                Vec3::new(0.0, y1 - y0, 0.0),
                Vec3::new(0.0, 0.0, z1 - z0),
            );
            let (low, high) = (Vec3::new(x0, y0, z0), Vec3::new(x1, y1, z1));
            // Each face with its outside towards `du × dv`.
            quad(&mut rest, low + dz, dx, dy, uv);
            quad(&mut rest, low + dx, dx * -1.0, dy, uv);
            quad(&mut rest, high - dy, dz * -1.0, dy, uv);
            quad(&mut rest, low, dz, dy, uv);
            quad(&mut rest, low + dy, dz, dx, uv);
            quad(&mut rest, low, dx, dz, uv);
            bindings.resize(rest.len(), Binding::rigid(joint));
        }

        // A track of turns about x at the joint's place, as (time, angle).
        let turns = |joint: u16, keys: &[(f32, f32)]| Track {
            joint,
            keys: keys
                .iter()
                .map(|&(time, angle)| Key {
                    time,
                    xform: Xform::new(offset(usize::from(joint)), pitch(angle)),
                })
                .collect(),
        };
        // The hips: (time, height, angle).
        let hips = |keys: &[(f32, f32, f32)]| Track {
            joint: HIPS,
            keys: keys
                .iter()
                .map(|&(time, height, angle)| Key {
                    time,
                    xform: Xform::new(Vec3::new(0.0, height, 0.0), pitch(angle)),
                })
                .collect(),
        };
        let [right_arm, left_arm] = ARMS;
        let [right_leg, left_leg] = LEGS;
        // Gun up: the right arm straight ahead, the left one bent towards it.
        let aim = |kick: &[(f32, f32)]| {
            vec![
                turns(right_arm, kick),
                turns(left_arm, &[(0.0, -0.9)]),
                turns(left_arm + 1, &[(0.0, -0.7)]),
            ]
        };
        let swing = |joint, a: f32| {
            turns(
                joint,
                &[(0.0, a), (0.2, 0.0), (0.4, -a), (0.6, 0.0), (0.8, a)],
            )
        };
        // The shin folds back while its leg swings forwards.
        let fold = |joint, t: f32| {
            let at = |k: f32| (t + k) % 0.8;
            let mut keys = [
                (at(0.0), 0.1),
                (at(0.2), 0.9),
                (at(0.4), 0.1),
                (at(0.6), 0.0),
            ];
            keys.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut keys = keys.to_vec();
            let first = keys[0].1;
            if keys[0].0 > 0.0 {
                keys.insert(0, (0.0, first));
            }
            keys.push((0.8, keys[0].1));
            turns(joint, &keys)
        };
        let clips = [
            Clip {
                duration: 2.4,
                looped: true,
                tracks: vec![
                    turns(CHEST, &[(0.0, 0.0), (1.2, 0.04), (2.4, 0.0)]),
                    turns(HEAD, &[(0.0, 0.0), (1.2, -0.05), (2.4, 0.0)]),
                ],
            },
            Clip {
                duration: 0.8,
                looped: true,
                tracks: vec![
                    hips(&[
                        (0.0, HIP_HEIGHT, 0.0),
                        (0.2, HIP_HEIGHT - 0.03, 0.0),
                        (0.4, HIP_HEIGHT, 0.0),
                        (0.6, HIP_HEIGHT - 0.03, 0.0),
                        (0.8, HIP_HEIGHT, 0.0),
                    ]),
                    turns(CHEST, &[(0.0, 0.08)]),
                    swing(left_leg, 0.55),
                    swing(right_leg, -0.55),
                    fold(left_leg + 1, 0.0),
                    fold(right_leg + 1, 0.4),
                    swing(left_arm, -0.4),
                    swing(right_arm, 0.4),
                    turns(left_arm + 1, &[(0.0, -0.3)]),
                    turns(right_arm + 1, &[(0.0, -0.3)]),
                ],
            },
            Clip {
                duration: 1.0,
                looped: false,
                tracks: aim(&[(0.0, -1.5)]),
            },
            Clip {
                duration: 0.3,
                looped: false,
                tracks: aim(&[(0.0, -1.5), (0.05, -1.95), (0.3, -1.5)]),
            },
            Clip {
                duration: 0.7,
                looped: false,
                tracks: vec![
                    hips(&[
                        (0.0, HIP_HEIGHT, 0.0),
                        (0.25, 0.8, -0.5),
                        (0.55, 0.16, -1.5),
                        (0.62, 0.2, -1.5),
                        (0.7, 0.14, -core::f32::consts::FRAC_PI_2),
                    ]),
                    turns(HEAD, &[(0.0, 0.0), (0.3, 0.5), (0.7, 0.1)]),
                    turns(left_arm, &[(0.0, 0.0), (0.4, -1.2), (0.7, -0.5)]),
                    turns(right_arm, &[(0.0, 0.0), (0.4, -1.0), (0.7, -0.3)]),
                    turns(left_leg, &[(0.0, 0.0), (0.4, -0.5), (0.7, -0.1)]),
                    turns(right_leg + 1, &[(0.0, 0.0), (0.4, 0.6), (0.7, 0.25)]),
                ],
            },
        ];
        Self {
            joints,
            clips: {
                let [idle, walk, aim, fire, dead] = clips.map(Some);
                [idle, walk, aim, fire, dead, None]
            },
            more: Vec::new(),
            paces: [0.0; 2],
            parts: vec![ModelPart {
                vertices: rest,
                normals: Vec::new(),
                bindings,
                texture: colors(),
                surface: None,
                loose: None,
                forms: Vec::new(),
            }],
            muzzle: None,
            chains: Vec::new(),
            capsules: Vec::new(),
            look: None,
            limbs: None,
        }
    }
}

impl ModelPart {
    /// Splits off the triangles whose points change their form, and one row around them that
    /// both keep, so that no gap shows between the two.
    fn split(&self) -> (Vec<usize>, Vec<usize>) {
        let key = |c: usize| {
            let v = &self.vertices[c];
            [v.x, v.y, v.z].map(f32::to_bits)
        };
        let forms = self.forms.iter().filter(|f| FACE.contains(&&*f.name));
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
        let mesh = Mesh::new(&vertices).with_skin(Skin::new(joints, weights));
        if self.normals.is_empty() {
            mesh
        } else {
            mesh.with_vertex_normals(corners().map(|c| self.normals[c]).collect())
        }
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
        let morph = Morph::new(&points, &normals, &bindings, &forms, &FACE)?;
        let uv = corners
            .iter()
            .map(|&c| [self.vertices[c].u, self.vertices[c].v]);
        Ok(Shape::Face(Box::new(morph), uv.collect()))
    }
}

impl Figure {
    /// Puts the model's bodies and textures into `scene`. Fails with
    /// [`FIGURE`] if a part or the muzzle names a joint the model does not have or a part's
    /// vertices and bindings differ in number, and like [`Skeleton::new`], [`Swing::new`] and
    /// [`Garment::new`].
    pub(super) fn new(model: Model, scene: &mut Scene3d) -> Result<Self, Diagnostic> {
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
        if !fits || !sees || !model.muzzle.is_none_or(known) {
            return Err(Diagnostic::error(
                FIGURE,
                format!("a part, the look or the muzzle does not fit the model's {joints} joints"),
            ));
        }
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
        // what loose clothes lie on; hair moves by itself
        let mut tight = (Vec::new(), Vec::new());
        if model.parts.iter().any(|p| p.loose.is_some()) {
            let swings = |j: &u16| model.chains.iter().any(|c| c.joints.contains(j));
            for p in model.parts.iter().filter(|p| p.loose.is_none()) {
                if !p.bindings.iter().any(|b| b.joints.iter().any(swings)) {
                    tight.0.extend(p.vertices.iter().map(corner));
                    tight.1.extend_from_slice(&p.bindings);
                }
            }
        }
        let tight = Tight::new(&tight.0, &tight.1);
        let swing = if model.chains.is_empty() {
            None
        } else {
            let capsules = model.capsules.clone();
            Some(Swing::new(&skeleton, model.chains, capsules, STRAND)?)
        };
        let mut parts = Vec::with_capacity(model.parts.len());
        for p in model.parts {
            let mut shapes = Vec::new();
            if p.loose.is_none() && !p.forms.is_empty() && !p.normals.is_empty() {
                let (body, face) = p.split();
                if !body.is_empty() {
                    shapes.push((Shape::Body(scene.meshes.insert(p.only(&body))), None));
                }
                if !face.is_empty() {
                    shapes.push((p.morph(&face)?, Some(false)));
                    let stiff = scene.meshes.insert(p.only(&face));
                    shapes.push((Shape::Body(stiff), Some(true)));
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
                shapes.push((Shape::Cloth(Box::new(garment), uv), None));
            } else {
                let (joints, weights) = p.bindings.iter().map(|b| (b.joints, b.weights)).unzip();
                let mut body = Mesh::new(&p.vertices).with_skin(Skin::new(joints, weights));
                if !p.normals.is_empty() {
                    body = body.with_vertex_normals(p.normals);
                }
                shapes.push((Shape::Body(scene.meshes.insert(body)), None));
            }
            let texture = scene.textures.add(p.texture);
            scene.textures.set_surface(texture, p.surface);
            let part = |(shape, stiff)| Part {
                shape,
                texture,
                stiff,
            };
            parts.extend(shapes.into_iter().map(part));
        }
        Ok(Self {
            limbs: model.limbs,
            poser: Poser::default(),
            swing,
            tight,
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

    /// The clip for going `speed` units a second, and how much faster than made it plays.
    pub(super) fn gait(&self, speed: f32) -> (u32, f32) {
        let [walk, run] = self.paces;
        if run > 0.0 && speed > (walk + run) * 0.5 {
            (RUN, speed / run)
        } else if walk > 0.0 {
            (WALK, speed / walk)
        } else {
            (WALK, 1.0)
        }
    }

    /// The hair, the clothes and the face of one more guard.
    pub(super) fn wear(&self, seed: Seed) -> Wear {
        Wear {
            gaze: Gaze::new(seed.derive(0)),
            face: Face::new(seed.derive(1)),
            skins: vec![Vec::new(); self.parts.len()],
            swing: self.swing.clone(),
            tumble: Tumble::default(),
            cloths: vec![Cloth::default(); self.parts.len() + 1],
            poke: None,
        }
    }

    /// An empty mesh for each part of one more guard, for [`Figure::show`].
    pub(super) fn meshes(&self, scene: &mut Scene3d) -> Vec<Handle<Mesh>> {
        let mesh = |p: &Part| match p.shape {
            Shape::Body(body) => Mesh::posed(body),
            Shape::Cloth(..) | Shape::Face(..) => Mesh::default(),
        };
        let meshes = self.parts.iter().map(mesh);
        meshes.map(|m| scene.meshes.insert(m)).collect()
    }

    /// Shape and texture of each part.
    pub(super) fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Takes the pose of `animator` for [`Figure::show`], turns the head to what is
    /// interesting and moves hair, clothes and face on. Returns where the gun's mouth is.
    pub(super) fn pose(
        &mut self,
        pool: &impl Parallel,
        animator: &Animator,
        wear: &mut Wear,
        moment: &Moment<'_>,
    ) -> Vec3 {
        let &Moment {
            place,
            seconds,
            wind,
            blocks,
            balls,
            poke: ray,
            far,
            stiff,
            mood,
            stance,
            reach,
            limp,
            interests,
        } = moment;
        let around = Around {
            wind,
            blocks,
            ..Around::default()
        };
        animator.pose(
            &self.skeleton,
            &self.clips,
            &mut self.pose,
            &mut self.scratch,
        );
        if let (Some(limbs), Some((stance, weight))) = (&self.limbs, &stance) {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            (self.poser).pose(limbs, skeleton, pose, stance, *weight);
        }
        if let (Some(limbs), Some(hands)) = (&self.limbs, reach) {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            self.poser.reach(limbs, skeleton, pose, hands);
        }
        let mut eyes = [0.0; 2];
        if let Some(look) = &self.look {
            let interests = (mood != Mood::Dead && limp.is_none()).then_some(interests);
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            eyes = (wear.gaze).step(look, skeleton, pose, place, interests, seconds);
        }
        wear.face.feel(mood);
        wear.face.step(seconds, eyes);
        if let Some(limbs) = &self.limbs {
            let (skeleton, pose) = (&self.skeleton, &mut self.pose);
            (wear.tumble).step(limbs, skeleton, pose, place, seconds, &around, limp);
        }
        let palette = |pose: &mut Vec<Xform>| {
            self.skeleton.palette(pose);
            for joint in pose {
                *joint = place.then(*joint);
            }
        };
        self.scratch.clone_from(&self.pose);
        palette(&mut self.pose);
        wear.cloths[0].lie(&self.tight, &self.pose);
        wear.poke = ray.map(|ray| poke(wear.poke, ray, &wear.cloths[0], seconds));
        let mut all = [Ball::default(); BALLS + 1];
        let known = balls.iter().take(BALLS).chain(&wear.poke);
        let count = all.iter_mut().zip(known).map(|(a, b)| *a = *b).count();
        let around = Around {
            balls: &all[..count],
            ..around
        };
        for (i, part) in self.parts.iter().enumerate() {
            // what comes later in the list is worn over what comes before
            let (below, rest) = wear.cloths.split_at_mut(i + 1);
            let cloth = &mut rest[0];
            if let Shape::Cloth(garment, _) = &part.shape {
                let (skeleton, pose) = (&self.skeleton, &self.pose);
                let mut seconds = seconds;
                if far {
                    cloth.restart();
                    seconds = 0.0;
                }
                cloth.step_over(pool, garment, skeleton, pose, seconds, &around, below);
            }
        }
        // the hair last: it falls over the clothes
        if let Some(swing) = &mut wear.swing {
            let (skeleton, pose) = (&self.skeleton, &mut self.scratch);
            swing.step_over(skeleton, pose, place, seconds, &around, &wear.cloths[1..]);
            palette(pose);
            core::mem::swap(&mut self.pose, &mut self.scratch);
        }
        for (part, skin) in self.parts.iter().zip(&mut wear.skins) {
            if let (Shape::Face(morph, _), false) = (&part.shape, stiff) {
                morph.bend(wear.face.weights(), &self.pose, skin);
            }
        }
        match self.muzzle {
            Some((joint, rest)) => self.pose[usize::from(joint)].apply(rest),
            None => place.apply(MUZZLE),
        }
    }

    /// Where the head is in the pose last taken; needs [`Model::limbs`].
    pub(super) fn head(&self) -> Option<Vec3> {
        let (joint, rest) = self.head?;
        Some(self.pose[usize::from(joint)].apply(rest))
    }

    /// See [`View::palette`](super::View::palette).
    pub(super) fn palette(&self) -> &[Xform] {
        &self.pose
    }

    /// See [`View::worn`](super::View::worn).
    pub(super) fn worn<'a>(
        &'a self,
        wear: &'a Wear,
    ) -> impl Iterator<Item = impl Iterator<Item = Vec3> + 'a> + 'a {
        let cloths = self.parts.iter().zip(&wear.cloths[1..]);
        cloths.filter_map(|(part, cloth)| match &part.shape {
            Shape::Cloth(garment, _) => Some(cloth.corners(garment).map(|c| c.0)),
            _ => None,
        })
    }

    /// Brings the `mesh` of part `i` into the pose last taken.
    pub(super) fn show(&self, i: usize, wear: &Wear, mesh: &mut Mesh) {
        match &self.parts[i].shape {
            Shape::Body(_) => mesh.set_pose(self.pose.iter().map(|x| -> JointMotion {
                let (q, t) = (x.rotation, x.translation);
                [[q.x, q.y, q.z, q.w], [t.x, t.y, t.z, 0.0]]
            })),
            Shape::Face(morph, uv) => {
                let skin = &wear.skins[i];
                mesh.set_round(morph.corners().iter().zip(uv).map(|(&c, &[u, v])| {
                    let (Vec3 { x, y, z }, n) = skin[c as usize];
                    (Vertex { x, y, z, u, v }, n)
                }));
            }
            Shape::Cloth(garment, uv) => {
                let corners = wear.cloths[i + 1].corners(garment).zip(uv);
                mesh.set_round(corners.map(|((p, n), &[u, v])| {
                    let (x, y, z) = (p.x, p.y, p.z);
                    (Vertex { x, y, z, u, v }, n)
                }));
            }
        }
    }
}
