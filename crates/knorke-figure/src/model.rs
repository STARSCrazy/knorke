//! A figure's body as plain data, and how to read one from what `knorke-assets` reads
//! (`knorke-mesh/3`, ADR 0028).
//!
//! The file needs a skin. Its animations are taken by name ([`MOTIONS`], any case); one that
//! is missing leaves the figure in its rest pose. A joint named `muzzle` marks the mouth of
//! the gun. Every part hangs on the skeleton and has a texture, one plain colour or a colour
//! per vertex; of the last each triangle keeps the mean of its corners. Parts called `body`,
//! `hair` and `eyes` (or `koerper`, `haare`, `augen`) take the light as such.

use knorke_animation::{
    Binding, Capsule, Chain, Clip, Fabric, Form, Joint, Key, Limbs, Look, Soft, Track, Xform,
};
use knorke_assets::{Mesh, MeshShape, Relief, Rig, RigClip, RigJoint, RigKey, RigTrack, Surface};
use knorke_math::{LinearRgba, Srgba8, Vec3, Vec3Ext, det};
use knorke_scene3d::textures::{Finish, Surface as Finished};
use knorke_scene3d::{Clung, Hairs, Texture, Vertex};
use knorke_types::{Diagnostic, splitmix64, unit_f32};
use std::f32::consts::TAU;

use crate::wrong;

/// The motions a figure without a player shows, in the order of [`Model::clips`].
pub const MOTIONS: [&str; 6] = ["idle", "walk", "aim", "fire", "dead", "run"];

/// How often a breast swings by itself, per second, and how far it goes for its size (the mean
/// distance of its points from the middle). Both set by eye.
const SWAY: f32 = 3.0;
const REACH: f32 = 0.5;

/// A figure's body and motions as plain data. It stands on the floor at the origin of its own
/// space, is about 1.8 units tall and looks along +z.
pub struct Model {
    /// The skeleton, parents before children.
    pub joints: Vec<Joint>,
    /// One clip per entry of [`MOTIONS`]; without one the figure holds its rest pose.
    pub clips: [Option<Clip>; 6],
    /// More motions for [`Led`](crate::steer::Led), numbered on from [`MOTIONS`].
    pub more: Vec<Clip>,
    /// Units a second a figure goes in `walk` and in `run` ([`knorke_animation::pace`]); the
    /// clip plays as much faster or slower as the figure goes. 0: as it is, and never `run`.
    pub paces: [f32; 2],
    /// What is drawn.
    pub parts: Vec<ModelPart>,
    /// The joint at the mouth of the gun, where a shot flashes; `None` for a fixed place.
    pub muzzle: Option<u16>,
    /// Joints that swing by themselves: hair, straps.
    pub chains: Vec<Chain>,
    /// Breasts, if the skeleton has the joints `breast_l` and `breast_r`.
    pub softs: Vec<Soft>,
    /// How much its clothes hold them, whatever [`Bra`](crate::body::Bra) is below: 0 to 1.
    pub support: f32,
    /// The light its clothes throw around it; `None`: they do not glow.
    pub glow: Option<Srgba8>,
    /// The body as chains and clothes feel it.
    pub capsules: Vec<Capsule>,
    /// The joints that turn to what is interesting; `None`: it only looks where the clip does.
    pub look: Option<Look>,
    /// The joints it falls over with; `None`: only as the clips do.
    pub limbs: Option<Limbs>,
    /// Optional three-joint finger chains per hand in the Figure rig.
    /// Index, middle, ring, little finger, thumb.
    pub digits: [[Option<[u16; 3]>; 5]; 2],
}

/// One part of a [`Model`] with its own texture.
pub struct ModelPart {
    /// Triangles in the rest pose, three vertices each, clockwise seen from outside.
    pub vertices: Vec<Vertex>,
    /// Shades it round: one outward unit normal per vertex. Empty: flat faces.
    pub normals: Vec<Vec3>,
    /// The way strands of hair run at each vertex ([`Mesh::with_strands`](knorke_scene3d::Mesh::with_strands)); empty: none.
    pub strands: Vec<Vec3>,
    /// Its single hairs, laid for its triangles, and their colour. `None`: hair whose file tells
    /// its strands gets some of its own.
    pub hairs: Option<(Hairs, Srgba8)>,
    /// Single hairs may be laid along `strands`; not on the stubble under a hairstyle.
    pub long: bool,
    /// The joints each vertex hangs on.
    pub bindings: Vec<Binding>,
    /// Its colours.
    pub texture: Texture,
    /// A normal map and how often it repeats within the coordinates of `texture`.
    pub relief: Option<(Texture, u16)>,
    /// How it takes the light; `None`: matte.
    pub surface: Option<Finished>,
    /// Per vertex how it lies when it is soaked, and how much of the skin then shows through,
    /// 0 to 1; empty: as when it is dry.
    pub wet: (Vec<Clung>, f32),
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

/// Texels a row of the texture made from vertex colours.
const COLOR_ROW: usize = 64;

pub(crate) fn joints_of(rig: &Rig) -> Vec<Joint> {
    let joint = |j: &RigJoint| Joint {
        parent: j.parent,
        rest: Xform::from_parts(j.translation, j.rotation),
    };
    rig.joints.iter().map(joint).collect()
}

/// A clip that ends in its last pose.
pub fn clip_of(clip: &RigClip) -> Clip {
    let key = |k: &RigKey| Key {
        time: k.time,
        xform: Xform::from_parts(k.translation, k.rotation),
    };
    let track = |t: &RigTrack| Track {
        joint: t.joint,
        keys: t.keys.iter().map(key).collect(),
    };
    Clip {
        duration: clip.duration,
        looped: false,
        tracks: clip.tracks.iter().map(track).collect(),
    }
}

/// The way the texture's v grows at each vertex, the mean of its triangles, square to its normal.
fn strands_of(at: &[[f32; 3]], normals: &[[f32; 3]], uv: &[[f32; 2]], tris: &[u32]) -> Vec<Vec3> {
    let mut runs = vec![Vec3::default(); at.len()];
    for t in tris.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| Vec3::from(at[i as usize]));
        let [p, q, r] = t.map(|i| uv[i as usize]);
        let (du1, du2) = (q[0] - p[0], r[0] - p[0]);
        let (dv1, dv2) = (q[1] - p[1], r[1] - p[1]);
        let turned = du1 * dv2 - du2 * dv1;
        // as long as the triangle is large: a sliver says little
        let way = ((c - a) * du1 - (b - a) * du2) * turned.signum();
        for &i in t {
            runs[i as usize] += way;
        }
    }
    for (run, &n) in runs.iter_mut().zip(normals) {
        let n = Vec3::from(n);
        *run = (*run - n * n.dot(*run)).normalized();
        if *run == Vec3::default() {
            *run = any_across(n);
        }
    }
    runs
}

fn any_across(n: Vec3) -> Vec3 {
    let least = if n.x.abs() < 0.7 {
        Vec3::new(1.0, 0.0, 0.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    n.cross(least).normalized()
}

fn finish(roughness: f32, finish: Finish) -> Option<Finished> {
    Some(Finished {
        roughness,
        finish,
        ..Finished::default()
    })
}

/// A normal map with its strength worked in.
fn relief(from: &Relief) -> Option<(Texture, u16)> {
    let texel = |t: &[u8; 4]| {
        let [x, y, z] = [t[0], t[1], t[2]].map(|c| f32::from(c) / 127.5 - 1.0);
        let n = Vec3::new(x * from.strength, y * from.strength, z).normalized();
        let [r, g, b] = [n.x, n.y, n.z].map(|c| ((c + 1.0) * 127.5).round() as u8);
        [r, g, b, 255]
    };
    let image = &from.image;
    let texels = image.rgba.as_chunks::<4>().0.iter();
    let rgba: Vec<u8> = texels.flat_map(texel).collect();
    let map = Texture::from_rgba(image.width as usize, image.height as usize, &rgba)?;
    Some((map.smoothed(), from.repeat))
}

/// Strands along v, `color` (linear) in the mean, for [`comb`].
fn strands(color: [f32; 3]) -> Texture {
    const SIZE: usize = 256;
    let seed = |k: usize| unit_f32(splitmix64(k as u64));
    // per column how bright a strand is and where along it light and dark change
    let texel = |i: usize| {
        let (x, y) = (i % SIZE, i / SIZE);
        let lock = seed(1000 + x / 8);
        let wave = det::sin(TAU * (y as f32 / SIZE as f32 + seed(2000 + x)));
        let light = 0.45 + 0.75 * seed(x) + 0.25 * lock + 0.1 * wave;
        let [r, g, b] = color.map(|c| c * light);
        let c = LinearRgba::new(r, g, b, 1.0).to_srgba8();
        [c.r, c.g, c.b, 255]
    };
    let rgba: Vec<u8> = (0..SIZE * SIZE).flat_map(texel).collect();
    let texture = Texture::from_rgba(SIZE, SIZE, &rgba).expect("texture size");
    texture.smoothed()
}

/// Lays [`strands`] over hair that has no texture coordinates: they run from the crown outwards
/// and down, side by side around the head's upright axis.
fn comb(vertices: &mut [Vertex]) {
    /// Times the texture goes round the head: a strand is about half a millimetre wide.
    const ROUND: f32 = 4.0;
    let top = vertices.iter().map(|v| v.y).fold(f32::MIN, det::max);
    // the middle of the head: of the hair near the top, the lengths hang behind it
    let (sum, count) = (vertices.iter().filter(|v| v.y > top - 0.12))
        .fold((0.0, 0.0), |(sum, count), v| (sum + v.z, count + 1.0));
    let middle = sum / count;
    for corners in vertices.as_chunks_mut::<3>().0 {
        let mut first = 0.0;
        for (k, v) in corners.iter_mut().enumerate() {
            let (x, z) = (v.x, v.z - middle);
            let round = (x * x + z * z).sqrt();
            v.v = round - v.y;
            v.u = det::atan2(x, z) / TAU;
            // a triangle across the seam goes on past it
            if k == 0 {
                first = v.u;
            }
            v.u = (v.u - (v.u - first).round()) * ROUND;
            // Lengths that point away from the head's axis keep the angle: there the way to the
            // side tells the strands apart. Behind the head it runs against the angle.
            let hanging = ((top - 0.15 - v.y) / 0.15).clamp(0.0, 1.0);
            v.u += hanging * x * z / det::max(round, 1e-3) * ROUND / (TAU * 0.12);
        }
    }
}

impl Model {
    /// The figure in `mesh`, or what keeps the file from being one.
    pub fn from_mesh(mesh: &Mesh) -> Result<Self, Diagnostic> {
        read(mesh).map_err(wrong)
    }
}

fn read(mesh: &Mesh) -> Result<Model, String> {
    let rig = mesh.rig.as_ref().ok_or("the file has no skin")?;
    let joints = joints_of(rig);
    let mut clips = MOTIONS.map(|name| {
        let clip = rig
            .clips
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))?;
        Some(clip_of(clip))
    });
    // Standing, walking and running go round; the others end in their last pose.
    for i in [0, 1, 5] {
        if let Some(clip) = &mut clips[i] {
            clip.looped = true;
        }
    }
    let mut parts = Vec::with_capacity(mesh.parts.len());
    // the hair that says how its strands run
    let told = mesh
        .parts
        .iter()
        .find_map(|p| Some((p, p.strands.as_ref()?)));
    for part in &mesh.parts {
        let is = |names: &[&str]| names.iter().any(|n| part.name.eq_ignore_ascii_case(n));
        let hair = is(&["hair", "haare"]);
        let skin = part
            .skin
            .as_ref()
            .ok_or_else(|| format!("part `{}` does not hang on the skeleton", part.name))?;
        let (uv, texture) = match &part.surface {
            Surface::Texture { uv, image } => (
                Some(uv),
                Texture::from_rgba(image.width as usize, image.height as usize, &image.rgba)
                    .map(Texture::smoothed),
            ),
            Surface::Plain => {
                let [r, g, b, a] = part.base_color;
                let c = LinearRgba::new(r, g, b, a).to_srgba8();
                (None, Texture::from_rgba(1, 1, &[c.r, c.g, c.b, c.a]))
            }
            Surface::Colors(colors) if hair => {
                let n = colors.len().max(1) as f32;
                let mean =
                    |c: usize| colors.iter().map(|k| k[c]).sum::<f32>() / n * part.base_color[c];
                (None, Some(strands([0, 1, 2].map(mean))))
            }
            Surface::Colors(colors) => {
                // one texel per triangle, in rows of 64
                let triangles = part.indices.as_chunks::<3>().0;
                let height = triangles.len().div_ceil(COLOR_ROW).max(1);
                let mut rgba = vec![255; 4 * COLOR_ROW * height];
                for (texel, corners) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(triangles) {
                    let mean = |c: usize| {
                        let sum: f32 = corners.iter().map(|&i| colors[i as usize][c]).sum();
                        sum / 3.0 * part.base_color[c]
                    };
                    let c = LinearRgba::new(mean(0), mean(1), mean(2), mean(3)).to_srgba8();
                    *texel = [c.r, c.g, c.b, c.a];
                }
                (None, Texture::from_rgba(COLOR_ROW, height, &rgba))
            }
        };
        let texture = texture.ok_or_else(|| format!("part `{}`: empty texture", part.name))?;
        let per_triangle = !hair && matches!(part.surface, Surface::Colors(_));
        let height = texture.height as f32;
        let corner = |(triangle, i): (usize, u32)| {
            let i = i as usize;
            let [x, y, z] = part.positions[i];
            let [u, v] = match uv {
                Some(uv) => uv[i],
                None if per_triangle => [
                    ((triangle % COLOR_ROW) as f32 + 0.5) / COLOR_ROW as f32,
                    ((triangle / COLOR_ROW) as f32 + 0.5) / height,
                ],
                None => [0.5; 2],
            };
            let normal = part.normals.as_ref().map(|n| {
                let [x, y, z] = n[i];
                // The low-poly dental arch shares its edge normal with the
                // underside. Keep front enamel distinct from the dark tongue.
                if is(&["mouth", "mund"])
                    && z > 0.3
                    && y < -0.15
                    && let Surface::Colors(c) = &part.surface
                    && c[i][1] > 0.45
                    && c[i][2] > 0.4
                {
                    Vec3::new(x, y * 0.2, z).normalized()
                } else {
                    Vec3::new(x, y, z)
                }
            });
            (
                normal,
                Vertex { x, y, z, u, v },
                Binding {
                    joints: skin.joints[i],
                    weights: skin.weights[i],
                },
            )
        };
        // The file's triangles turn the other way round than the scene's.
        let corners = part
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
            .flat_map(|(t, &[a, b, c])| [(t, a), (t, c), (t, b)])
            .map(corner);
        // The corners of each vertex, for the forms: they are given by vertex.
        let mut uses = vec![Vec::new(); part.positions.len()];
        for (t, &[a, b, c]) in part.indices.as_chunks::<3>().0.iter().enumerate() {
            for (k, i) in [a, c, b].into_iter().enumerate() {
                uses[i as usize].push((3 * t + k) as u32);
            }
        }
        let form = |s: &MeshShape| Form {
            name: s.name.clone(),
            moves: (s.moves.iter())
                .flat_map(|&(i, [x, y, z])| {
                    let way = Vec3::new(x, y, z);
                    uses[i as usize].iter().map(move |&corner| (corner, way))
                })
                .collect(),
        };
        let forms = part.shapes.iter().map(form).collect();
        let mut normals = Vec::new();
        let (mut vertices, bindings) = corners
            .map(|(normal, vertex, binding)| {
                normals.extend(normal);
                (vertex, binding)
            })
            .unzip::<_, _, Vec<_>, _>();
        let strands = match (&part.normals, uv) {
            (Some(normals), Some(uv)) if hair => {
                let runs = match (&part.strands, told) {
                    (Some(own), _) => own.iter().map(|&s| s.into()).collect(),
                    // the stubble under it shows between its cards: as the nearest of them
                    (None, Some((long, runs))) => (part.positions.iter())
                        .map(|&p| {
                            let far = |q: &[f32; 3]| (Vec3::from(*q) - p.into()).length_squared();
                            let near = long.positions.iter().zip(runs);
                            let near = near.min_by(|a, b| far(a.0).total_cmp(&far(b.0)));
                            near.map_or(Vec3::default(), |(_, &run)| run.into())
                        })
                        .collect(),
                    (None, None) => strands_of(&part.positions, normals, uv, &part.indices),
                };
                let corners = part.indices.as_chunks::<3>().0.iter();
                let corners = corners.flat_map(|&[a, b, c]| [a, c, b]);
                let mut runs: Vec<Vec3> = corners.map(|i| runs[i as usize]).collect();
                // a file may give either way along the strand: one per triangle, or the mean of
                // its corners is none
                for [a, b, c] in runs.as_chunks_mut().0 {
                    for other in [b, c] {
                        *other = *other * if a.dot(*other) < 0.0 { -1.0 } else { 1.0 };
                    }
                }
                runs
            }
            _ => Vec::new(),
        };
        if hair && uv.is_none() {
            comb(&mut vertices);
        }
        parts.push(ModelPart {
            vertices,
            normals,
            strands,
            hairs: None,
            long: hair && (part.strands.is_some() || told.is_none()),
            bindings,
            texture,
            relief: part.relief.as_ref().and_then(relief),
            surface: if hair {
                finish(0.6, Finish::Hair)
            } else if is(&["body", "koerper"]) {
                finish(0.5, Finish::Skin)
            } else if is(&["eyes", "augen"]) {
                finish(0.12, Finish::Eye)
            } else {
                None
            },
            wet: (Vec::new(), 0.0),
            loose: None,
            forms,
        });
    }
    let joint = |name: &str| {
        let at = rig
            .joints
            .iter()
            .position(|j| j.name.eq_ignore_ascii_case(name));
        at.map(|j| j as u16)
    };
    // A head and two eyes are enough to look somewhere; chest and neck help if they are there.
    let look = (joint("head").zip(joint("eye_l").zip(joint("eye_r")))).map(|(head, eyes)| Look {
        head,
        turning: [("spine_03", 0.15), ("neck_01", 0.35), ("head", 0.5)]
            .iter()
            .filter_map(|&(name, share)| Some((joint(name)?, share)))
            .collect(),
        eyes: [eyes.0, eyes.1],
    });
    let limb = |names: [&str; 3], side: &str| -> Option<[u16; 3]> {
        let [a, b, c] = names.map(|n| joint(&format!("{n}_{side}")));
        Some([a?, b?, c?])
    };
    let both = |names| Some([limb(names, "l")?, limb(names, "r")?]);
    let pair = |name: &str| Some([joint(&format!("{name}_l"))?, joint(&format!("{name}_r"))?]);
    let limbs = || {
        Some(Limbs {
            pelvis: joint("pelvis")?,
            chest: joint("spine_03")?,
            neck: joint("neck_01")?,
            head: joint("head")?,
            arms: both(["upperarm", "lowerarm", "hand"])?,
            legs: both(["thigh", "calf", "foot"])?,
            fingers: pair("middle_02")?,
            toes: pair("ball")?,
        })
    };
    let softs = (pair("breast").into_iter().flatten())
        .filter_map(|j| soft(&joints, &parts, j))
        .collect();
    Ok(Model {
        look,
        limbs: limbs(),
        digits: ["l", "r"].map(|side| {
            ["index", "middle", "ring", "pinky", "thumb"].map(|name| {
                let [a, b, c] = ["01", "02", "03"].map(|k| joint(&format!("{name}_{k}_{side}")));
                Some([a?, b?, c?])
            })
        }),
        joints,
        clips,
        more: Vec::new(),
        paces: [0.0; 2],
        parts,
        muzzle: joint("muzzle"),
        chains: Vec::new(),
        softs,
        support: 0.0,
        glow: None,
        capsules: Vec::new(),
    })
}

/// The soft part around `joint`, as big as what hangs on it; `None` if nothing does.
fn soft(joints: &[Joint], parts: &[ModelPart], joint: u16) -> Option<Soft> {
    let points = || {
        let all = parts
            .iter()
            .flat_map(|p| p.vertices.iter().zip(&p.bindings));
        all.filter_map(move |(v, b)| {
            let on = b.joints.iter().zip(b.weights).filter(|&(&j, _)| j == joint);
            let weight: f32 = on.map(|(_, w)| w).sum();
            (weight > 0.0).then_some((Vec3::new(v.x, v.y, v.z), weight))
        })
    };
    let whole: f32 = points().map(|(_, w)| w).sum();
    if whole <= 0.0 {
        return None;
    }
    let per = 1.0 / whole;
    let middle = points().fold(Vec3::default(), |sum, (p, w)| sum + p * (w * per));
    let wide = points().map(|(p, w)| (p - middle).length_squared() * w * per);
    let round = wide.sum::<f32>().sqrt();
    let mut frame = Xform::IDENTITY;
    let mut at = Some(joint);
    while let Some(j) = at {
        let j = &joints[usize::from(j)];
        frame = j.rest.then(frame);
        at = j.parent;
    }
    Some(Soft {
        joint,
        at: frame.inverse().apply(middle),
        round,
        pace: SWAY,
        reach: REACH * round,
        share: points().map(|(_, w)| w).fold(0.0, det::max),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strands_run_along_v_and_bend_evenly() {
        // a strip up y that bends towards z in its middle, u to the left
        let at = [0.0, 1.0, 2.0].map(|v: f32| {
            [
                [0.0, det::min(v, 1.0), det::max(v - 1.0, 0.0)],
                [-1.0, det::min(v, 1.0), det::max(v - 1.0, 0.0)],
            ]
        });
        let uv = [0.0, 1.0, 2.0].map(|v| [[0.0, v], [1.0, v]]);
        let normals = [
            [0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0],
            [0.0, -0.6, 0.8],
            [0.0, -0.6, 0.8],
        ];
        let normals = [normals.as_slice(), &[[0.0, -1.0, 0.0]; 2]].concat();
        let tris = [0, 2, 1, 1, 2, 3, 2, 4, 3, 3, 4, 5];
        let runs = strands_of(at.as_flattened(), &normals, uv.as_flattened(), &tris);
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-5;
        assert!(near(runs[0], Vec3::new(0.0, 1.0, 0.0)), "{runs:?}");
        assert!(near(runs[2], Vec3::new(0.0, 0.8, 0.6)), "{runs:?}");
        assert!(near(runs[5], Vec3::new(0.0, 0.0, 1.0)), "{runs:?}");
    }
}
