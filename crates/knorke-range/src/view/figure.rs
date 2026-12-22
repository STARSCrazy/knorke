//! The guard as a jointed body, moved by `knorke-animation`: a [`Model`] (the built-in one of
//! boxes, or one a host loaded from a file) and its clips; the renderer bends the body.

use knorke_animation::{
    Animator, Around, Binding, Capsule, Chain, Clip, Cloth, Fabric, Garment, Joint, Key, Skeleton,
    Swing, Track, Xform,
};
use knorke_math::{Quat, Vec3};
use knorke_scene3d::{JointMotion, Mesh, Scene3d, Skin, Texture, Vertex};
use knorke_types::{Diagnostic, DiagnosticCode, Handle};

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
    /// How loose clothes hang; `None` for the body and what sits on it as a second skin.
    pub loose: Option<Loose>,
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
    /// What it lies over besides the body: cloth does not feel other cloth, so a cloak needs
    /// the rough shape of the skirt below it.
    pub over: Vec<Capsule>,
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

/// Turned about the x axis: a negative angle swings a hanging limb forwards.
fn pitch(angle: f32) -> Quat {
    Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle)
}

pub(super) struct Part {
    pub(super) shape: Shape,
    pub(super) texture: i32,
}

pub(super) enum Shape {
    /// In the rest pose, with its skin.
    Body(Handle<Mesh>),
    /// Loose clothes, and the texture coordinates of the corners.
    Cloth(Box<Garment>, Vec<[f32; 2]>),
}

/// How the hair and the clothes of one guard hang.
pub(super) struct Wear {
    swing: Option<Swing>,
    /// One per part, unused for a body.
    cloths: Vec<Cloth>,
}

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
    /// The muzzle's joint and where that joint is in the rest pose.
    muzzle: Option<(u16, Vec3)>,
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
            paces: [0.0; 2],
            parts: vec![ModelPart {
                vertices: rest,
                normals: Vec::new(),
                bindings,
                texture: colors(),
                loose: None,
            }],
            muzzle: None,
            chains: Vec::new(),
            capsules: Vec::new(),
        }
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
                && p.bindings
                    .iter()
                    .all(|b| b.joints.iter().all(|&j| known(j)))
        });
        if !fits || !model.muzzle.is_none_or(known) {
            return Err(Diagnostic::error(
                FIGURE,
                format!("a part or the muzzle does not fit the model's {joints} joints"),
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
        let swing = if model.chains.is_empty() {
            None
        } else {
            let capsules = model.capsules.clone();
            Some(Swing::new(&skeleton, model.chains, capsules, STRAND)?)
        };
        let mut parts = Vec::with_capacity(model.parts.len());
        for p in model.parts {
            let shape = if let Some(loose) = p.loose {
                let corners: Vec<_> = p
                    .vertices
                    .iter()
                    .map(|v| Vec3::new(v.x, v.y, v.z))
                    .collect();
                let mut capsules = model.capsules.clone();
                capsules.extend(loose.over);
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
                Shape::Cloth(
                    Box::new(garment),
                    p.vertices.iter().map(|v| [v.u, v.v]).collect(),
                )
            } else {
                let (joints, weights) = p.bindings.iter().map(|b| (b.joints, b.weights)).unzip();
                let mut body = Mesh::new(&p.vertices).with_skin(Skin::new(joints, weights));
                if !p.normals.is_empty() {
                    body = body.with_vertex_normals(p.normals);
                }
                Shape::Body(scene.meshes.insert(body))
            };
            parts.push(Part {
                shape,
                texture: scene.textures.add(p.texture),
            });
        }
        Ok(Self {
            swing,
            parts,
            muzzle: model.muzzle.map(|j| (j, pose[usize::from(j)].translation)),
            skeleton,
            clips: model
                .clips
                .into_iter()
                .map(|c| c.unwrap_or_else(|| still.clone()))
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

    /// The hair and the clothes of one more guard.
    pub(super) fn wear(&self) -> Wear {
        Wear {
            swing: self.swing.clone(),
            cloths: self.parts.iter().map(|_| Cloth::default()).collect(),
        }
    }

    /// An empty mesh for each part of one more guard, for [`Figure::show`].
    pub(super) fn meshes(&self, scene: &mut Scene3d) -> Vec<Handle<Mesh>> {
        let mesh = |p: &Part| match p.shape {
            Shape::Body(body) => Mesh::posed(body),
            Shape::Cloth(..) => Mesh::default(),
        };
        let meshes = self.parts.iter().map(mesh);
        meshes.map(|m| scene.meshes.insert(m)).collect()
    }

    /// Shape and texture of each part.
    pub(super) fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Takes the pose of `animator`, placed by `place`, for [`Figure::show`], and moves hair
    /// and clothes on by `seconds`; `far` away the clothes just follow the body. Returns where
    /// the gun's mouth is.
    pub(super) fn pose(
        &mut self,
        animator: &Animator,
        place: Xform,
        wear: &mut Wear,
        seconds: f32,
        wind: Vec3,
        far: bool,
    ) -> Vec3 {
        let around = Around {
            wind,
            ..Around::default()
        };
        animator.pose(
            &self.skeleton,
            &self.clips,
            &mut self.pose,
            &mut self.scratch,
        );
        if let Some(swing) = &mut wear.swing {
            swing.step(&self.skeleton, &mut self.pose, place, seconds, &around);
        }
        self.skeleton.palette(&mut self.pose);
        for joint in &mut self.pose {
            *joint = place.then(*joint);
        }
        for (part, cloth) in self.parts.iter().zip(&mut wear.cloths) {
            if let Shape::Cloth(garment, _) = &part.shape {
                let (skeleton, pose) = (&self.skeleton, &self.pose);
                let mut seconds = seconds;
                if far {
                    cloth.restart();
                    seconds = 0.0;
                }
                cloth.step(garment, skeleton, pose, seconds, &around);
            }
        }
        match self.muzzle {
            Some((joint, rest)) => self.pose[usize::from(joint)].apply(rest),
            None => place.apply(MUZZLE),
        }
    }

    /// Brings the `mesh` of part `i` into the pose last taken.
    pub(super) fn show(&self, i: usize, wear: &Wear, mesh: &mut Mesh) {
        match &self.parts[i].shape {
            Shape::Body(_) => mesh.set_pose(self.pose.iter().map(|x| -> JointMotion {
                let (q, t) = (x.rotation, x.translation);
                [[q.x, q.y, q.z, q.w], [t.x, t.y, t.z, 0.0]]
            })),
            Shape::Cloth(garment, uv) => {
                let corners = wear.cloths[i].corners(garment).zip(uv);
                mesh.set_round(corners.map(|((p, n), &[u, v])| {
                    let (x, y, z) = (p.x, p.y, p.z);
                    (Vertex { x, y, z, u, v }, n)
                }));
            }
        }
    }
}
