//! The guard as a jointed body of boxes, moved by `knorke-animation`: the skeleton, its clips
//! and the skinned vertices for one pose.

use knorke_animation::{Animator, Binding, Clip, Joint, Key, Skeleton, Track, Xform, skin};
use knorke_math::{Quat, Vec3};
use knorke_scene3d::{Texture, Vertex};

use super::{quad, texture};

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

/// Where the gun's mouth is while aiming, in the figure's own space (it looks along +z).
pub(super) const MUZZLE: Vec3 = Vec3::new(-0.29, 1.43, 0.92);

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
pub(super) fn colors() -> Texture {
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

/// The guard's body and motions; one for all guards.
pub(super) struct Figure {
    skeleton: Skeleton,
    clips: Vec<Clip>,
    /// The vertices in the rest pose and the joint each one hangs on.
    rest: Vec<Vertex>,
    points: Vec<Vec3>,
    bindings: Vec<Binding>,
    pose: Vec<Xform>,
    scratch: Vec<Xform>,
    skinned: Vec<Vec3>,
}

impl Default for Figure {
    fn default() -> Self {
        Self::new()
    }
}

impl Figure {
    /// Builds the skeleton, the boxes and the clips.
    pub(super) fn new() -> Self {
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
        let skeleton = Skeleton::new(joints).expect("parents come first");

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
        let points = rest.iter().map(|v| Vec3::new(v.x, v.y, v.z)).collect();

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
        let clips = vec![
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
            skeleton,
            clips,
            rest,
            points,
            bindings,
            pose: Vec::new(),
            scratch: Vec::new(),
            skinned: Vec::new(),
        }
    }

    /// The figure in the pose of `animator`, placed by `place`, as triangles into `out`.
    pub(super) fn vertices(&mut self, animator: &Animator, place: Xform, out: &mut Vec<Vertex>) {
        animator.pose(
            &self.skeleton,
            &self.clips,
            &mut self.pose,
            &mut self.scratch,
        );
        self.skeleton.palette(&mut self.pose);
        for joint in &mut self.pose {
            *joint = place.then(*joint);
        }
        skin(&self.points, &self.bindings, &self.pose, &mut self.skinned);
        out.clear();
        out.extend(self.rest.iter().zip(&self.skinned).map(|(v, p)| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            ..*v
        }));
    }
}
