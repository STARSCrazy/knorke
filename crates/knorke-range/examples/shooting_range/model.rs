//! A guard from a mesh file: turns what `knorke-assets` reads (`knorke-mesh/3`, ADR 0028) into
//! the [`Model`] the view draws.
//!
//! The file needs a skin. Its animations are taken by name ([`MOTIONS`], any case); one that
//! is missing leaves the guard in its rest pose. A joint named `muzzle` marks the mouth of
//! the gun. Every part hangs on the skeleton and has a texture, one plain colour or a colour
//! per vertex; of the last each triangle keeps the mean of its corners.

use knorke_animation::{Binding, Clip, Form, Joint, Key, Look, Track, Xform};
use knorke_assets::{Mesh, MeshShape, Rig, RigClip, RigJoint, RigKey, RigTrack, Surface};
use knorke_math::{LinearRgba, Vec3};
use knorke_range::view::{MOTIONS, Model, ModelPart};
use knorke_scene3d::{Texture, Vertex};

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
pub(crate) fn clip_of(clip: &RigClip) -> Clip {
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

/// The guard in `mesh`, or what keeps the file from being one.
pub(crate) fn model(mesh: &Mesh) -> Result<Model, String> {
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
    for part in &mesh.parts {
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
        let per_triangle = matches!(part.surface, Surface::Colors(_));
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
                Vec3::new(x, y, z)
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
        let (vertices, bindings) = corners
            .map(|(normal, vertex, binding)| {
                normals.extend(normal);
                (vertex, binding)
            })
            .unzip();
        parts.push(ModelPart {
            vertices,
            normals,
            bindings,
            texture,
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
    Ok(Model {
        look,
        joints,
        clips,
        paces: [0.0; 2],
        parts,
        muzzle: joint("muzzle"),
        chains: Vec::new(),
        capsules: Vec::new(),
    })
}
