//! The skin of a GLB file as a [`Rig`]: joints that move rigidly, and the animations on them.
//!
//! glTF lets every node scale; a rig here only turns and moves. So a scale above the joints
//! (an armature in centimetres) is folded into the translations and into the rest positions
//! of the vertices, and anything that scales unevenly or over time is refused.

use std::collections::BTreeMap;

use super::{
    Doc, IDENTITY, Mat, MeshShape, Rig, RigClip, RigJoint, RigKey, RigTrack, Skin, Tree, fail,
    floats, index, mul, trs,
};
use crate::json::Json;

/// What the parts need of the skin, besides the [`Rig`] itself.
pub(super) struct Bones {
    pub(super) rig: Rig,
    /// Node to joint of the rig.
    slot: Vec<Option<u16>>,
    /// Per joint of the skin, in the order `JOINTS_0` counts in: its joint of the rig and the
    /// matrix that takes a vertex of the mesh to model space in the rest pose.
    skin: Vec<(u16, Mat)>,
}

/// What a key frame of a joint is seen through: the node above it, without its scale and
/// relative to the parent joint, and that scale.
struct Frame {
    node: usize,
    pre: Mat,
    scale: f32,
}

fn column(m: &Mat, c: usize) -> [f32; 3] {
    [m[c * 4], m[c * 4 + 1], m[c * 4 + 2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `m` without its scale, and that scale. Fails unless the scale is the same along all axes.
fn rigid(m: &Mat, node: usize) -> Result<(Mat, f32), String> {
    let cols = [0, 1, 2].map(|c| column(m, c));
    let lens = cols.map(|c| dot(c, c).sqrt());
    let scale = (lens[0] + lens[1] + lens[2]) / 3.0;
    if scale <= 1e-12 || lens.iter().any(|l| (l - scale).abs() > 0.01 * scale) {
        return Err(fail(
            "skinning",
            format!("node {node}: a joint and the nodes above it need the same scale on all axes"),
        ));
    }
    let [a, b, c] = cols;
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    if dot(cross, c) <= 0.0 {
        return Err(fail(
            "skinning",
            format!("node {node}: a joint is mirrored"),
        ));
    }
    let mut out = *m;
    for c in 0..3 {
        for r in 0..3 {
            out[c * 4 + r] = cols[c][r] / lens[c];
        }
    }
    Ok((out, scale))
}

/// Undoes a matrix without scale.
fn undo(m: &Mat) -> Mat {
    let mut out = IDENTITY;
    for c in 0..3 {
        for r in 0..3 {
            out[c * 4 + r] = m[r * 4 + c];
        }
    }
    let t = [m[12], m[13], m[14]];
    for r in 0..3 {
        out[12 + r] = -dot([out[r], out[4 + r], out[8 + r]], t);
    }
    out
}

/// The rotation of a matrix without scale as a unit quaternion `[x, y, z, w]`.
fn quat(m: &Mat) -> [f32; 4] {
    let at = |r: usize, c: usize| m[c * 4 + r];
    let (xx, yy, zz) = (at(0, 0), at(1, 1), at(2, 2));
    // The largest of the four squares decides which one to divide by.
    let q = if xx + yy + zz > 0.0 {
        let s = (xx + yy + zz + 1.0).sqrt() * 2.0;
        [
            (at(2, 1) - at(1, 2)) / s,
            (at(0, 2) - at(2, 0)) / s,
            (at(1, 0) - at(0, 1)) / s,
            s / 4.0,
        ]
    } else if xx > yy && xx > zz {
        let s = (1.0 + xx - yy - zz).sqrt() * 2.0;
        [
            s / 4.0,
            (at(0, 1) + at(1, 0)) / s,
            (at(0, 2) + at(2, 0)) / s,
            (at(2, 1) - at(1, 2)) / s,
        ]
    } else if yy > zz {
        let s = (1.0 + yy - xx - zz).sqrt() * 2.0;
        [
            (at(0, 1) + at(1, 0)) / s,
            s / 4.0,
            (at(1, 2) + at(2, 1)) / s,
            (at(0, 2) - at(2, 0)) / s,
        ]
    } else {
        let s = (1.0 + zz - xx - yy).sqrt() * 2.0;
        [
            (at(0, 2) + at(2, 0)) / s,
            (at(1, 2) + at(2, 1)) / s,
            s / 4.0,
            (at(1, 0) - at(0, 1)) / s,
        ]
    };
    unit(q)
}

fn unit<const N: usize>(v: [f32; N]) -> [f32; N] {
    let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len > 0.0 { v.map(|x| x / len) } else { v }
}

/// The value of a channel at `time`: linear between its keys, held before and after them.
/// `turn` treats the values as rotations, which go the shorter way and stay unit length.
fn sample<const N: usize>(times: &[f32], values: &[f32], time: f32, turn: bool) -> [f32; N] {
    let key = |i: usize| -> [f32; N] { std::array::from_fn(|k| values[i * N + k]) };
    let next = times.partition_point(|&t| t <= time);
    let v = match (next.checked_sub(1), next < times.len()) {
        (Some(a), true) => {
            let f = (time - times[a]) / (times[next] - times[a]);
            let (from, mut to) = (key(a), key(next));
            if turn && from.iter().zip(&to).map(|(x, y)| x * y).sum::<f32>() < 0.0 {
                to = to.map(|x| -x);
            }
            std::array::from_fn(|k| from[k] + (to[k] - from[k]) * f)
        }
        (Some(a), false) => key(a),
        (None, _) => key(0),
    };
    if turn { unit(v) } else { v }
}

/// The skin of the file, or `None` without one.
pub(super) fn read(doc: &Doc<'_>, tree: &Tree) -> Result<Option<Bones>, String> {
    let nodes = doc.list("nodes");
    let skin = match doc.list("skins") {
        [] if doc.list("animations").is_empty() => return Ok(None),
        [] => {
            return Err(fail(
                "gltf_animation",
                "animations without a skin; nodes move with `extras[\"knorke.anim\"]`",
            ));
        }
        [skin] => skin,
        _ => return Err(fail("skinning", "more than one skin")),
    };
    let listed: Vec<usize> = doc
        .list_of(skin, "joints")
        .iter()
        .map(|j| index(j, nodes.len(), "nodes", "skin joint"))
        .collect::<Result<_, _>>()?;
    if listed.is_empty() || listed.len() > usize::from(u16::MAX) {
        return Err(fail(
            "skinning",
            format!("{} joints, 1 to {}", listed.len(), u16::MAX),
        ));
    }
    let inverse: Vec<Mat> = match skin.get("inverseBindMatrices") {
        Some(a) => {
            let (v, _) = doc.floats(a, &["MAT4"], "skin")?;
            let (m, _) = v.as_chunks::<16>();
            if m.len() != listed.len() {
                return Err(fail(
                    "accessor",
                    format!(
                        "{} inverse bind matrices for {} joints",
                        m.len(),
                        listed.len()
                    ),
                ));
            }
            m.to_vec()
        }
        None => vec![IDENTITY; listed.len()],
    };

    // The rig counts its joints in the order of the scene, so parents come first.
    let mut is_joint = vec![false; nodes.len()];
    for &n in &listed {
        if std::mem::replace(&mut is_joint[n], true) || tree.world[n].is_none() {
            return Err(fail(
                "skinning",
                format!("node {n} is a joint twice or outside the scene"),
            ));
        }
    }
    let mut slot = vec![None; nodes.len()];
    let mut joints: Vec<RigJoint> = Vec::with_capacity(listed.len());
    let mut frames = Vec::with_capacity(listed.len());
    // Per joint of the rig: node to model space without scale.
    let mut rigids: Vec<Mat> = Vec::with_capacity(listed.len());
    for &n in tree.order.iter().filter(|&&n| is_joint[n]) {
        let world = tree.world[n].unwrap_or(IDENTITY);
        let (own, _) = rigid(&world, n)?;
        let (up, scale) = match tree.above[n] {
            Some(p) => rigid(&tree.world[p].unwrap_or(IDENTITY), p)?,
            None => (IDENTITY, 1.0),
        };
        let parent = carrier(&slot, tree, tree.above[n]);
        let back = parent.map_or(IDENTITY, |p| undo(&rigids[usize::from(p)]));
        let rest = mul(&back, &own);
        let i = joints.len();
        slot[n] = Some(i as u16);
        joints.push(RigJoint {
            name: nodes[n]
                .get("name")
                .and_then(Json::as_str)
                .map_or_else(|| format!("joint{i}"), str::to_owned),
            parent,
            translation: [rest[12], rest[13], rest[14]],
            rotation: quat(&rest),
        });
        frames.push(Frame {
            node: n,
            pre: mul(&back, &up),
            scale,
        });
        rigids.push(own);
    }
    let skin = listed
        .iter()
        .zip(&inverse)
        .map(|(&n, inverse)| {
            let joint = slot[n].unwrap_or(0);
            (joint, mul(&tree.world[n].unwrap_or(IDENTITY), inverse))
        })
        .collect();
    let clips = doc
        .list("animations")
        .iter()
        .enumerate()
        .map(|(i, a)| clip(doc, i, a, &slot, &frames))
        .collect::<Result<_, _>>()?;
    Ok(Some(Bones {
        rig: Rig { joints, clips },
        slot,
        skin,
    }))
}

/// The joint the node `n` is or hangs below.
fn carrier(slot: &[Option<u16>], tree: &Tree, mut n: Option<usize>) -> Option<u16> {
    while let Some(node) = n {
        if slot[node].is_some() {
            return slot[node];
        }
        n = tree.above[node];
    }
    None
}

/// Times and values of the translation and of the rotation channel of one joint.
type Channels = [Option<(Vec<f32>, Vec<f32>)>; 2];

fn clip(
    doc: &Doc<'_>,
    i: usize,
    a: &Json,
    slot: &[Option<u16>],
    frames: &[Frame],
) -> Result<RigClip, String> {
    let nodes = doc.list("nodes");
    let name = a
        .get("name")
        .and_then(Json::as_str)
        .map_or_else(|| format!("clip{i}"), str::to_owned);
    let samplers = doc.list_of(a, "samplers");
    let mut moves: BTreeMap<u16, Channels> = BTreeMap::new();
    let mut duration = 0.0f32;
    for c in doc.list_of(a, "channels") {
        let target = c.get("target").unwrap_or(&Json::Null);
        // A channel without a node belongs to an extension.
        let Some(node) = target.get("node") else {
            continue;
        };
        let node = index(node, nodes.len(), "nodes", "animation target")?;
        let at = format!("animation `{name}`, node {node}");
        let path = target.get("path").and_then(Json::as_str).unwrap_or("");
        let (width, kind) = match path {
            "translation" => (3, 0),
            "rotation" => (4, 1),
            "scale" => (3, 2),
            "weights" => return Err(fail("morph_targets", at)),
            other => return Err(fail("gltf_animation", format!("{at}: path `{other}`"))),
        };
        let joint = slot[node].ok_or_else(|| {
            fail(
                "gltf_animation",
                format!("{at}: only joints of the skin may move"),
            )
        })?;
        let sampler = c.get("sampler").unwrap_or(&Json::Null);
        let sampler = &samplers[index(sampler, samplers.len(), "samplers", "channel")?];
        let curve = sampler.get("interpolation").and_then(Json::as_str);
        if curve.is_some_and(|c| c != "LINEAR") {
            return Err(fail(
                "gltf_animation",
                format!("{at}: {}, only LINEAR", curve.unwrap_or("")),
            ));
        }
        let accessor = |key: &str| {
            sampler
                .get(key)
                .ok_or_else(|| fail("accessor", format!("{at}: sampler without `{key}`")))
        };
        let (times, _) = doc.floats(accessor("input")?, &["SCALAR"], &at)?;
        let ty = if width == 4 { "VEC4" } else { "VEC3" };
        let (values, _) = doc.floats(accessor("output")?, &[ty], &at)?;
        if times.is_empty()
            || values.len() != times.len() * width
            || times.windows(2).any(|w| w[0] >= w[1])
        {
            return Err(fail(
                "accessor",
                format!("{at}: key times must rise, with one value each"),
            ));
        }
        if kind == 2 {
            let rest = floats(nodes[node].get("scale"), [1.0; 3], "scale")?;
            if values
                .as_chunks::<3>()
                .0
                .iter()
                .any(|v| v.iter().zip(rest).any(|(a, b)| (a - b).abs() > 1e-3))
            {
                return Err(fail(
                    "gltf_animation",
                    format!("{at}: a joint may not change its scale"),
                ));
            }
            continue;
        }
        if let Some(&last) = times.last()
            && last > duration
        {
            duration = last;
        }
        if moves.entry(joint).or_default()[kind]
            .replace((times, values))
            .is_some()
        {
            return Err(fail(
                "gltf_animation",
                format!("{at}: two channels for `{path}`"),
            ));
        }
    }
    let mut tracks = Vec::with_capacity(moves.len());
    for (joint, [moved, turned]) in moves {
        let frame = &frames[usize::from(joint)];
        let node = &nodes[frame.node];
        if node.get("matrix").is_some() {
            return Err(fail(
                "gltf_animation",
                format!(
                    "animation `{name}`, node {}: a moving joint needs `translation` and `rotation`, not `matrix`",
                    frame.node
                ),
            ));
        }
        let rest_move = floats(node.get("translation"), [0.0; 3], "translation")?;
        let rest_turn = floats(node.get("rotation"), [0.0, 0.0, 0.0, 1.0], "rotation")?;
        let mut times: Vec<f32> = [&moved, &turned]
            .into_iter()
            .flatten()
            .flat_map(|(times, _)| times.iter().copied())
            .collect();
        times.sort_by(f32::total_cmp);
        times.dedup();
        let keys = times
            .into_iter()
            .map(|time| {
                let t: [f32; 3] = moved
                    .as_ref()
                    .map_or(rest_move, |(at, v)| sample(at, v, time, false));
                let r: [f32; 4] = turned
                    .as_ref()
                    .map_or(rest_turn, |(at, v)| sample(at, v, time, true));
                let m = mul(&frame.pre, &trs(t.map(|x| x * frame.scale), r, [1.0; 3]));
                RigKey {
                    time,
                    translation: [m[12], m[13], m[14]],
                    rotation: quat(&m),
                }
            })
            .collect();
        tracks.push(RigTrack { joint, keys });
    }
    Ok(RigClip {
        name,
        duration,
        tracks,
    })
}

impl Bones {
    /// The joint the node `n` is or hangs below.
    pub(super) fn carrier(&self, tree: &Tree, n: usize) -> Option<u16> {
        carrier(&self.slot, tree, Some(n))
    }

    /// Reads `JOINTS_0` and `WEIGHTS_0` of a primitive and moves its positions and normals
    /// into the rest pose in model space.
    pub(super) fn weigh(
        &self,
        doc: &Doc<'_>,
        attrs: &Json,
        at: &str,
        positions: &mut [[f32; 3]],
        mut normals: Option<&mut [[f32; 3]]>,
        shapes: &mut [MeshShape],
    ) -> Result<Skin, String> {
        let need = |key: &str| {
            attrs
                .get(key)
                .ok_or_else(|| fail("skinning", format!("{at}: a skin needs {key}")))
        };
        if attrs.get("JOINTS_1").is_some() {
            return Err(fail(
                "skinning",
                format!("{at}: more than four joints per vertex"),
            ));
        }
        let (comp, _, normalized, elems) = doc.elements(need("JOINTS_0")?, &["VEC4"], at)?;
        let wide = match comp as u32 {
            5121 if !normalized => false,
            5123 if !normalized => true,
            _ => {
                return Err(fail(
                    "accessor",
                    format!("{at}: JOINTS_0 must be u8 or u16"),
                ));
            }
        };
        let (weights, _) = doc.floats(need("WEIGHTS_0")?, &["VEC4"], at)?;
        let count = positions.len();
        if elems.len() != count || weights.len() != 4 * count {
            return Err(fail(
                "accessor",
                format!("{at}: joints and weights for {count} vertices"),
            ));
        }
        let mut skin = Skin {
            joints: Vec::with_capacity(count),
            weights: Vec::with_capacity(count),
        };
        // The next move of each shape: they are in the order of the vertices.
        let mut next = vec![0; shapes.len()];
        for v in 0..count {
            let e = elems[v];
            let raw: [usize; 4] = std::array::from_fn(|k| {
                if wide {
                    usize::from(u16::from_le_bytes([e[2 * k], e[2 * k + 1]]))
                } else {
                    usize::from(e[k])
                }
            });
            let w: [f32; 4] = std::array::from_fn(|k| weights[4 * v + k]);
            let sum: f32 = w.iter().sum();
            let known = (0..4).all(|k| w[k] == 0.0 || raw[k] < self.skin.len());
            if !known || sum.is_nan() || sum <= 0.0 || w.iter().any(|&x| x < 0.0) {
                return Err(fail(
                    "accessor",
                    format!("{at}: vertex {v} needs weights above 0 on joints of the skin"),
                ));
            }
            let w = w.map(|x| x / sum);
            let blend = |p: [f32; 3], offset: f32| {
                let mut out = [0.0; 3];
                for k in (0..4).filter(|&k| w[k] > 0.0) {
                    let m = &self.skin[raw[k]].1;
                    for (r, o) in out.iter_mut().enumerate() {
                        *o += w[k]
                            * (m[r] * p[0]
                                + m[4 + r] * p[1]
                                + m[8 + r] * p[2]
                                + m[12 + r] * offset);
                    }
                }
                out
            };
            positions[v] = blend(positions[v], 1.0);
            if let Some(normals) = normals.as_deref_mut() {
                // The scale is the same on all axes, so the matrix itself turns a normal.
                normals[v] = unit(blend(normals[v], 0.0));
            }
            for (shape, next) in shapes.iter_mut().zip(&mut next) {
                if let Some((_, d)) = shape.moves.get_mut(*next).filter(|m| m.0 as usize == v) {
                    *d = blend(*d, 0.0);
                    *next += 1;
                }
            }
            let mut order = [0, 1, 2, 3];
            order.sort_by(|&a, &b| w[b].total_cmp(&w[a]));
            skin.joints
                .push(order.map(|k| if w[k] > 0.0 { self.skin[raw[k]].0 } else { 0 }));
            skin.weights.push(order.map(|k| w[k]));
        }
        Ok(skin)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Glb;
    use super::super::{Mesh, decode};
    use super::*;

    const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

    /// An armature (`armature` is spliced into its node) with the joints `a` and `b` above
    /// each other, a skinned triangle in the armature's units and a plain one below `b`.
    /// `attrs` goes into the skinned primitive; `channels` and `samplers` add to the animation
    /// `bend`, which turns `b` and lifts `a`.
    fn rigged(armature: &str, attrs: &str, channels: &str, samplers: &str) -> Vec<u8> {
        let mut g = Glb::default();
        let pos = g.f32s(&[0.0, 1.0, 0.0, 0.0, 2.0, 0.0, 0.5, 2.0, 0.0], "VEC3");
        let nrm = g.f32s(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], "VEC3");
        // The skin counts `b` first, the rig will not.
        let joints = g.acc(&[1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0], 5121, "VEC4", 3, "");
        let weights = g.f32s(
            &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.25, 0.75, 0.0, 0.0],
            "VEC4",
        );
        let at = |y: f32| {
            let mut m = IDENTITY;
            m[13] = y;
            m
        };
        let inverse: Vec<u8> = [at(-2.0), at(-1.0)]
            .iter()
            .flatten()
            .flat_map(|f| f.to_le_bytes())
            .collect();
        let inverse = g.acc(&inverse, 5126, "MAT4", 2, "");
        let gun = g.f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0], "VEC3");
        let scalar = |g: &mut Glb, v: &[f32]| {
            let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
            g.acc(&bytes, 5126, "SCALAR", v.len(), "")
        };
        let whole = scalar(&mut g, &[0.0, 1.0]);
        let half = scalar(&mut g, &[0.0, 0.5]);
        let turn = g.f32s(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, HALF, HALF], "VEC4");
        let lift = g.f32s(&[0.0, 1.0, 0.0, 0.0, 2.0, 0.0], "VEC3");
        let same = g.f32s(&[1.0; 6], "VEC3");
        let grow = g.f32s(&[1.0, 1.0, 1.0, 2.0, 2.0, 2.0], "VEC3");
        g.build(&format!(
            r#""scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[
              {{"name":"Armature","children":[1,3]{armature}}},
              {{"name":"a","translation":[0,1,0],"children":[2]}},
              {{"name":"b","translation":[0,1,0],"children":[4]}},
              {{"name":"Body","mesh":0,"skin":0,"translation":[9,9,9]}},
              {{"name":"Gun","mesh":1}}],
            "meshes":[
              {{"primitives":[{{"attributes":{{"POSITION":{pos},"NORMAL":{nrm},"JOINTS_0":{joints},"WEIGHTS_0":{weights}{attrs}}}}}]}},
              {{"primitives":[{{"attributes":{{"POSITION":{gun}}}}}]}}],
            "skins":[{{"joints":[2,1],"inverseBindMatrices":{inverse}}}],
            "animations":[{{"name":"bend",
              "channels":[
                {{"sampler":0,"target":{{"node":2,"path":"rotation"}}}},
                {{"sampler":1,"target":{{"node":1,"path":"translation"}}}},
                {{"sampler":2,"target":{{"node":2,"path":"scale"}}}}{channels}],
              "samplers":[
                {{"input":{whole},"output":{turn}}},
                {{"input":{half},"output":{lift},"interpolation":"LINEAR"}},
                {{"input":{whole},"output":{same}}},
                {{"input":{whole},"output":{grow}}}{samplers}]}}]"#
        ))
    }

    fn near<const N: usize>(a: [f32; N], b: [f32; N]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    fn rig(m: &Mesh) -> &Rig {
        m.rig.as_ref().expect("a rig")
    }

    const STILL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    #[test]
    fn shapes_come_into_the_rest_pose_like_the_skin() {
        // the positions themselves as a shape, in a skeleton twice as large
        let glb = rigged(
            r#","scale":[2,2,2]"#,
            r#"},"targets":[{"POSITION":0}],"extras":{"-":0"#,
            "",
            "",
        );
        let mesh = decode(&glb, "t").unwrap();
        let body = mesh.parts.iter().find(|p| p.name == "Body").unwrap();
        let moves = &body.shapes[0].moves;
        assert_eq!(moves.len(), 3);
        for (&(_, way), y) in moves.iter().zip([1.0, 2.0, 2.0]) {
            assert!((way[1] - 2.0 * y).abs() < 1e-5, "{way:?}");
        }
    }

    #[test]
    fn a_library_of_motions_is_read_without_its_body() {
        // a body with colours that are not there: the mesh is refused, its skeleton is not
        let glb = rigged("", r#","COLOR_0":99"#, "", "");
        assert!(decode(&glb, "t").is_err());
        let r = super::super::decode_rig(&glb).unwrap();
        assert_eq!((r.joints.len(), r.clips.len()), (2, 1));
        let bare = super::super::tests::two_parts();
        assert!(super::super::decode_rig(&bare).is_err());
    }

    #[test]
    fn joints_weights_and_clips_fold_the_scale_above_in() {
        let m = decode(&rigged(r#","scale":[2,2,2]"#, "", "", ""), "t").unwrap();
        let r = rig(&m);
        // Parents first, whatever order the skin lists them in; translations in model units.
        let names: Vec<_> = r
            .joints
            .iter()
            .map(|j| (j.name.as_str(), j.parent))
            .collect();
        assert_eq!(names, [("a", None), ("b", Some(0))]);
        for j in &r.joints {
            assert!(near(j.translation, [0.0, 2.0, 0.0]), "{j:?}");
            assert!(near(j.rotation, STILL), "{j:?}");
        }

        // Depth first: the gun below `b` comes before the body.
        let [gun, body] = &m.parts[..] else {
            panic!("{} parts", m.parts.len())
        };
        // In the rest pose in model space; the node's own move does not count.
        let want = [[0.0, 2.0, 0.0], [0.0, 4.0, 0.0], [1.0, 4.0, 0.0]];
        for (p, want) in body.positions.iter().zip(want) {
            assert!(near(*p, want), "{:?}", body.positions);
        }
        assert!(near(body.normals.as_ref().unwrap()[2], [0.0, 0.0, 1.0]));
        let skin = body.skin.as_ref().unwrap();
        assert_eq!(skin.joints, [[0, 0, 0, 0], [1, 0, 0, 0], [0, 1, 0, 0]]);
        assert_eq!(skin.weights[2], [0.75, 0.25, 0.0, 0.0]);
        // A plain mesh below a joint hangs on it.
        assert!(
            near(gun.positions[1], [2.0, 4.0, 0.0]),
            "{:?}",
            gun.positions
        );
        assert_eq!(gun.skin.as_ref().unwrap().joints, [[1, 0, 0, 0]; 3]);

        let [clip] = &r.clips[..] else { panic!() };
        assert_eq!((clip.name.as_str(), clip.duration), ("bend", 1.0));
        let [a, b] = &clip.tracks[..] else { panic!() };
        assert_eq!((a.joint, b.joint), (0, 1));
        assert_eq!(
            a.keys.iter().map(|k| k.time).collect::<Vec<_>>(),
            [0.0, 0.5]
        );
        assert!(near(a.keys[1].translation, [0.0, 4.0, 0.0]), "{a:?}");
        assert!(near(a.keys[1].rotation, STILL));
        // `b` only turns in the file; its place comes from the rest pose.
        assert!(near(b.keys[1].translation, [0.0, 2.0, 0.0]), "{b:?}");
        assert!(near(b.keys[0].rotation, STILL));
        assert!(near(b.keys[1].rotation, [0.0, 0.0, HALF, HALF]), "{b:?}");
    }

    #[test]
    fn a_turned_armature_turns_the_root_joint() {
        let turned = format!(r#","rotation":[0,0,{HALF},{HALF}]"#);
        let m = decode(&rigged(&turned, "", "", ""), "t").unwrap();
        let r = rig(&m);
        // Up in the armature is -x in the model.
        assert!(near(r.joints[0].translation, [-1.0, 0.0, 0.0]), "{r:?}");
        assert!(near(r.joints[0].rotation, [0.0, 0.0, HALF, HALF]));
        assert!(near(r.joints[1].translation, [0.0, 1.0, 0.0]));
        assert!(near(r.joints[1].rotation, STILL));
        let lifted = r.clips[0].tracks[0].keys[1];
        assert!(near(lifted.translation, [-2.0, 0.0, 0.0]), "{lifted:?}");
        assert!(near(lifted.rotation, [0.0, 0.0, HALF, HALF]));
        assert!(near(m.parts[1].positions[0], [-1.0, 0.0, 0.0]));
    }

    #[test]
    fn what_a_rig_cannot_do_is_refused() {
        let reason = |bytes: Vec<u8>| {
            let e = decode(&bytes, "t").unwrap_err();
            e.split('`').nth(1).unwrap_or("").to_owned()
        };
        let channel = |sampler: usize, node: usize, path: &str| {
            format!(r#",{{"sampler":{sampler},"target":{{"node":{node},"path":"{path}"}}}}"#)
        };
        assert_eq!(
            reason(rigged(r#","scale":[1,2,1]"#, "", "", "")),
            "skinning"
        );
        assert_eq!(
            reason(rigged(r#","scale":[-1,1,1]"#, "", "", "")),
            "skinning"
        );
        assert_eq!(reason(rigged("", r#","JOINTS_1":2"#, "", "")), "skinning");
        // The armature is no joint, the scale of a joint is fixed, and a path is taken once.
        for extra in [
            channel(1, 0, "translation"),
            channel(3, 1, "scale"),
            channel(0, 2, "rotation"),
        ] {
            assert_eq!(
                reason(rigged("", "", &extra, "")),
                "gltf_animation",
                "{extra}"
            );
        }
        assert_eq!(
            reason(rigged("", "", &channel(0, 3, "weights"), "")),
            "morph_targets"
        );
        let step = r#",{"input":10,"output":11,"interpolation":"STEP"}"#;
        assert_eq!(
            reason(rigged("", "", &channel(4, 1, "rotation"), step)),
            "gltf_animation"
        );
    }
}
