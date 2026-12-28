//! A guard from a mesh file: what `knorke-assets` reads becomes the model the view draws.

use knorke_figure::model::Model;

use knorke_assets::{
    Image, Mesh, MeshPart, Rig, RigClip, RigJoint, RigKey, RigTrack, Skin, Surface,
};

const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Two joints, a textured triangle on both and clips named like two of the motions.
fn mesh() -> Mesh {
    let joint = |name: &str, parent| RigJoint {
        name: name.into(),
        parent,
        translation: [0.0, 1.0, 0.0],
        rotation: STILL,
    };
    let clip = |name: &str| RigClip {
        name: name.into(),
        duration: 0.5,
        tracks: vec![RigTrack {
            joint: 1,
            keys: vec![RigKey {
                time: 0.5,
                translation: [0.0, 2.0, 0.0],
                rotation: STILL,
            }],
        }],
    };
    Mesh {
        parts: vec![MeshPart {
            name: "body".into(),
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            normals: None,
            strands: None,
            indices: vec![0, 1, 2],
            surface: Surface::Texture {
                uv: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                image: Image {
                    width: 1,
                    height: 1,
                    rgba: vec![200, 40, 30, 255],
                },
            },
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            maps: knorke_assets::Maps::default(),
            shapes: Vec::new(),
            skin: Some(Skin {
                joints: vec![[0, 0, 0, 0], [0, 0, 0, 0], [1, 0, 0, 0]],
                weights: vec![[1.0, 0.0, 0.0, 0.0]; 3],
            }),
        }],
        notes: Vec::new(),
        rig: Some(Rig {
            joints: vec![joint("root", None), joint("Muzzle", Some(0))],
            clips: vec![clip("Walk"), clip("DEAD"), clip("dance")],
        }),
    }
}

#[test]
fn a_skinned_mesh_becomes_a_guard() {
    let m = Model::from_mesh(&mesh()).unwrap();
    assert_eq!(m.joints.len(), 2);
    assert_eq!(m.joints[1].parent, Some(0));
    assert_eq!(m.muzzle, Some(1));
    // Clips by name in any case: walking goes round, the fall ends; the rest is missing.
    let looped: Vec<_> = m
        .clips
        .iter()
        .map(|c| c.as_ref().map(|c| c.looped))
        .collect();
    assert_eq!(looped, [None, Some(true), None, None, Some(false), None]);
    let key = m.clips[4].as_ref().unwrap().tracks[0].keys[0];
    assert_eq!((key.time, key.xform.translation.y), (0.5, 2.0));
    // One triangle, turned round for the scene, each corner with its joint.
    let [part] = &m.parts[..] else { panic!() };
    let seen: Vec<_> = part.vertices.iter().map(|v| (v.x, v.y, v.u, v.v)).collect();
    assert_eq!(
        seen,
        [
            (0.0, 0.0, 0.0, 0.0),
            (0.0, 2.0, 0.0, 1.0),
            (1.0, 0.0, 1.0, 0.0)
        ]
    );
    let joints: Vec<_> = part.bindings.iter().map(|b| b.joints[0]).collect();
    assert_eq!(joints, [0, 1, 0]);
}

#[test]
fn what_is_no_guard_says_why() {
    let why = |change: fn(&mut Mesh)| {
        let mut m = mesh();
        change(&mut m);
        Model::from_mesh(&m).err().expect("no guard")
    };
    assert!(why(|m| m.rig = None).message.contains("skin"));
    assert!(why(|m| m.parts[0].skin = None).message.contains("`body`"));
    // One plain colour is fine.
    let mut plain = mesh();
    plain.parts[0].surface = Surface::Plain;
    assert!(Model::from_mesh(&plain).is_ok());
}

#[test]
fn vertex_colours_become_a_texel_per_triangle() {
    let mut m = mesh();
    m.parts[0].indices = vec![0, 1, 2, 0, 0, 0];
    let red = [1.0, 0.0, 0.0, 1.0];
    m.parts[0].surface = Surface::Colors(vec![red, [0.0, 0.0, 0.0, 1.0], red]);
    let m = Model::from_mesh(&m).unwrap();
    let part = &m.parts[0];
    let at = |i: usize| {
        let (w, h) = (part.texture.width as f32, part.texture.height as f32);
        let v = &part.vertices[i];
        ((v.u * w) as usize, (v.v * h) as usize)
    };
    assert_eq!([at(0), at(1), at(2)], [(0, 0); 3], "one colour each");
    assert_eq!(at(3), (1, 0));
    let mixed = knorke_math::LinearRgba::new(2.0 / 3.0, 0.0, 0.0, 1.0).to_srgba8();
    let texel = |x: usize| part.texture.texels[x];
    assert_eq!((texel(0)[0], texel(1)[0]), (mixed.r, 255));
}

#[test]
fn breasts_swing_if_the_skeleton_has_them() {
    assert!(Model::from_mesh(&mesh()).unwrap().softs.is_empty());
    let mut mesh = mesh();
    let joints = &mut mesh.rig.as_mut().unwrap().joints;
    joints[1].name = "breast_l".into();
    // the other one moves no skin
    joints.push(RigJoint {
        name: "breast_r".into(),
        ..joints[1].clone()
    });
    let skin = mesh.parts[0].skin.as_mut().unwrap();
    skin.joints[1] = [1, 0, 0, 0];
    skin.weights = vec![[0.4, 0.0, 0.0, 0.0]; 3];
    let softs = Model::from_mesh(&mesh).unwrap().softs;
    assert_eq!(softs.len(), 1);
    // half way between (1, 0, 0) and (0, 2, 0), seen from the joint at a height of 2
    let at = softs[0].at;
    assert!(
        (at.x.abs() - 0.5).abs() < 1e-5 && (at.y + 1.0).abs() < 1e-5,
        "{at:?}"
    );
    assert_eq!((softs[0].joint, softs[0].share), (1, 0.4));
}
