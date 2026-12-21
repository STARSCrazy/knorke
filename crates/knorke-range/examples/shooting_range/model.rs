//! A guard from a mesh file: turns what `knorke-assets` reads (`knorke-mesh/2`, ADR 0028) into
//! the [`Model`] the view draws.
//!
//! The file needs a skin. Its animations are taken by name ([`MOTIONS`], any case); one that
//! is missing leaves the guard in its rest pose. A joint named `muzzle` marks the mouth of
//! the gun. Every part hangs on the skeleton and has a texture or one plain colour.

use knorke_animation::{Binding, Clip, Joint, Key, Track, Xform};
use knorke_assets::{Mesh, Surface};
use knorke_math::LinearRgba;
use knorke_range::view::{MOTIONS, Model, ModelPart};
use knorke_scene3d::{Texture, Vertex};

/// The guard in `mesh`, or what keeps the file from being one.
pub(crate) fn model(mesh: &Mesh) -> Result<Model, String> {
    let rig = mesh.rig.as_ref().ok_or("the file has no skin")?;
    let joints = rig
        .joints
        .iter()
        .map(|j| Joint {
            parent: j.parent,
            rest: Xform::from_parts(j.translation, j.rotation),
        })
        .collect();
    let mut clips = MOTIONS.map(|name| {
        let clip = rig
            .clips
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name))?;
        Some(Clip {
            duration: clip.duration,
            looped: false,
            tracks: clip
                .tracks
                .iter()
                .map(|t| Track {
                    joint: t.joint,
                    keys: t
                        .keys
                        .iter()
                        .map(|k| Key {
                            time: k.time,
                            xform: Xform::from_parts(k.translation, k.rotation),
                        })
                        .collect(),
                })
                .collect(),
        })
    });
    // Standing and walking go round; aiming, the shot and the fall end in their last pose.
    for clip in clips.iter_mut().take(2).flatten() {
        clip.looped = true;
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
                Texture::from_rgba(image.width as usize, image.height as usize, &image.rgba),
            ),
            Surface::Plain => {
                let [r, g, b, a] = part.base_color;
                let c = LinearRgba::new(r, g, b, a).to_srgba8();
                (None, Texture::from_rgba(1, 1, &[c.r, c.g, c.b, c.a]))
            }
            Surface::Colors(_) => {
                return Err(format!(
                    "part `{}` has vertex colours; a guard needs a texture or one colour",
                    part.name
                ));
            }
        };
        let texture = texture.ok_or_else(|| format!("part `{}`: empty texture", part.name))?;
        let corner = |i: u32| {
            let i = i as usize;
            let [x, y, z] = part.positions[i];
            let [u, v] = uv.map_or([0.5; 2], |uv| uv[i]);
            (
                Vertex { x, y, z, u, v },
                Binding {
                    joints: skin.joints[i],
                    weights: skin.weights[i],
                },
            )
        };
        // The file's triangles turn the other way round than the scene's.
        let (vertices, bindings) = part
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[a, b, c]| [a, c, b])
            .map(corner)
            .unzip();
        parts.push(ModelPart {
            vertices,
            bindings,
            texture,
        });
    }
    Ok(Model {
        joints,
        clips,
        parts,
        muzzle: rig
            .joints
            .iter()
            .position(|j| j.name.eq_ignore_ascii_case("muzzle"))
            .map(|j| j as u16),
    })
}
