//! Own GLB reader for the subset `knorke-mesh/4` (ADR 0028): meshes in parts, with a skeleton
//! and its motions if the file has a skin; no `gltf` crate.

mod rig;

use crate::image::{self, Image};
use crate::json::{self, Json};
use knorke_types::{Diagnostic, DiagnosticCode};

/// An animation kind written on a part (`extras["knorke.anim"]`). Played back with Plan 17.4.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anim {
    /// Texture coordinates move by `speed` (UV units per second), e.g. running water.
    UvScroll {
        /// `[u, v]` per second.
        speed: [f32; 2],
    },
    /// The surface waves: height `amplitude` (model units), `frequency` in Hz.
    Ripple {
        /// Wave height in model units.
        amplitude: f32,
        /// Waves per second.
        frequency: f32,
    },
}

/// How a part is coloured, besides [`MeshPart::base_color`].
#[derive(Clone, Debug, PartialEq)]
pub enum Surface {
    /// Base colour only.
    Plain,
    /// One linear RGBA colour per vertex (`COLOR_0`; `VEC3` gets alpha 1).
    Colors(Vec<[f32; 4]>),
    /// Texture coordinates per vertex and the base colour texture (sRGB bytes).
    Texture {
        /// `[u, v]` per vertex, glTF convention (origin top left).
        uv: Vec<[f32; 2]>,
        /// The decoded PNG.
        image: Image,
    },
}

/// A normal map as in glTF: tangent space, red along u, green against v.
#[derive(Clone, Debug, PartialEq)]
pub struct Relief {
    /// The decoded PNG.
    pub image: Image,
    /// How strong: a factor for red and green (`scale`).
    pub strength: f32,
    /// How often it goes into the coordinates of [`Surface::Texture`]; 1 in a file.
    pub repeat: u16,
}

/// What else a file says about a part with a [`Surface::Texture`], in the same coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Maps {
    /// How it reflects light: red = how much of the light from all around gets there (white
    /// where the file's `occlusionTexture` is another picture or none), green = roughness, blue = metallic.
    pub reflection: Option<Image>,
    /// Factors on green and blue of `reflection` (`roughnessFactor`, `metallicFactor`).
    pub roughness: f32,
    /// See `roughness`.
    pub metallic: f32,
    /// The light it gives off (sRGB bytes).
    pub glow: Option<Image>,
    /// Factor on `glow`: the largest of `emissiveFactor` times `emissiveStrength`.
    pub glow_strength: f32,
}

/// One part of a mesh: one node of the file, already in model space.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshPart {
    /// Node name, e.g. `Wasser`.
    pub name: String,
    /// Vertex positions, node transforms applied.
    pub positions: Vec<[f32; 3]>,
    /// Unit normals per vertex, if the file has them.
    pub normals: Option<Vec<[f32; 3]>>,
    /// Which way strands of hair run at each vertex, from root to tip, if the file says it.
    pub strands: Option<Vec<[f32; 3]>>,
    /// Triangle list, counter-clockwise front faces (mirroring transforms are corrected).
    pub indices: Vec<u32>,
    /// Vertex colours or texture.
    pub surface: Surface,
    /// `baseColorFactor` (linear RGBA), `[1; 4]` without material.
    pub base_color: [f32; 4],
    /// Animation kind, `None` for a static part.
    pub anim: Option<Anim>,
    /// Which way it faces, finer than its triangles.
    pub relief: Option<Relief>,
    /// How it shines, from place to place.
    pub maps: Maps,
    /// The joints of [`Mesh::rig`] each vertex hangs on; `None` for a part that does not move
    /// with the skeleton.
    pub skin: Option<Skin>,
    /// Other forms of the same surface (glTF morph targets), such as a closed eyelid.
    pub shapes: Vec<MeshShape>,
}

/// One form a [`MeshPart`] can take on, as what differs from its positions.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshShape {
    /// From `targetNames`, else `shape<i>`.
    pub name: String,
    /// The vertices that move, in ascending order, and how far.
    pub moves: Vec<(u32, [f32; 3])>,
}

/// Per vertex up to four joints of a [`Rig`] and how much each one pulls. The weights of a
/// vertex add up to 1, the heaviest comes first, and a weight of 0 ends the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skin {
    /// Indices into [`Rig::joints`].
    pub joints: Vec<[u16; 4]>,
    /// One weight per joint.
    pub weights: Vec<[f32; 4]>,
}

/// The skeleton of a mesh and its motions. Joints move rigidly: a translation and a unit
/// quaternion `[x, y, z, w]` relative to the parent joint, in model units.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    /// Parents before children.
    pub joints: Vec<RigJoint>,
    /// The animations of the file, in file order.
    pub clips: Vec<RigClip>,
}

/// One joint of a [`Rig`] in the rest pose, the pose the positions of the parts are in.
#[derive(Clone, Debug, PartialEq)]
pub struct RigJoint {
    /// Node name, else `joint<i>`.
    pub name: String,
    /// Index of the parent joint, which comes earlier; `None` for a root.
    pub parent: Option<u16>,
    /// Relative to the parent joint (a root: to the model).
    pub translation: [f32; 3],
    /// Relative to the parent joint.
    pub rotation: [f32; 4],
}

/// One animation of a [`Rig`].
#[derive(Clone, Debug, PartialEq)]
pub struct RigClip {
    /// Animation name, else `clip<i>`.
    pub name: String,
    /// The time of the last key in seconds.
    pub duration: f32,
    /// One track per moving joint, in joint order.
    pub tracks: Vec<RigTrack>,
}

/// The key frames of one joint, in order of time; between two keys the motion is linear.
#[derive(Clone, Debug, PartialEq)]
pub struct RigTrack {
    /// Index into [`Rig::joints`].
    pub joint: u16,
    /// At least one key.
    pub keys: Vec<RigKey>,
}

/// One key frame: the joint relative to its parent joint at `time`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RigKey {
    /// Seconds from the start of the clip.
    pub time: f32,
    /// Like [`RigJoint::translation`].
    pub translation: [f32; 3],
    /// Like [`RigJoint::rotation`].
    pub rotation: [f32; 4],
}

/// Whether a node or mesh starts out in one of its forms.
fn weighted(at: &Json) -> bool {
    let weights = at.get("weights").and_then(Json::as_arr);
    weights.is_some_and(|w| w.iter().any(|w| w.as_f64() != Some(0.0)))
}

/// A mesh asset: its parts in scene order. Format `knorke-mesh/4` (ADR 0028):
///
/// | glTF feature | knorke-mesh/4 |
/// |---|---|
/// | Container | binary `.glb` (version 2), JSON chunk + one BIN chunk; all data in the BIN chunk |
/// | Part | every node with a `mesh` in the scene (`scene`, else `scenes[0]`, else all root nodes); name = node name, else mesh name, else `node<i>` |
/// | Transform | `matrix` or `translation`/`rotation`/`scale`, parents applied; positions and normals arrive in model space |
/// | Primitives | triangles (`mode` 4) only; several primitives of one mesh merge into one part if they share the material |
/// | `POSITION` | `VEC3` f32 (required) |
/// | Indices | u8, u16 or u32; without indices the vertices are taken in order |
/// | `NORMAL` | `VEC3` f32, optional |
/// | `_STRAND` | `VEC3` f32, optional: unit vector along the hair → [`MeshPart::strands`] |
/// | `COLOR_0` | `VEC3`/`VEC4`, f32 or normalized u8/u16 → [`Surface::Colors`] |
/// | `TEXCOORD_0` + `baseColorTexture` | `VEC2` f32 or normalized u8/u16, one PNG in the BIN chunk → [`Surface::Texture`] |
/// | `normalTexture` | with a `baseColorTexture` and `TEXCOORD_0` only, one PNG, `scale` → [`MeshPart::relief`]; otherwise ignored |
/// | `metallicRoughnessTexture`, `emissiveTexture` | likewise, with their factors and `KHR_materials_emissive_strength` → [`MeshPart::maps`]; `occlusionTexture` only where it is the same picture as the first |
/// | `baseColorFactor` | [`MeshPart::base_color`]; the drawer multiplies it |
/// | `alphaMode` `MASK` + `alphaCutoff` | the alpha of the texture is bent so that the cut lies at one half; `OPAQUE` and `BLEND` are ignored |
/// | `extras` on the node | `{"knorke.anim": "uv_scroll", "speed": [u, v]}` or `{"knorke.anim": "ripple", "amplitude": a, "frequency": f}`; unknown kind → warning `knorke.assets.anim` in [`Mesh::notes`], part static |
/// | Skin | at most one; joints move rigidly (the same scale on all axes, never animated) → [`Mesh::rig`], parents first |
/// | `JOINTS_0` + `WEIGHTS_0` | on a node with `skin`: u8/u16 joints, f32 or normalized weights → [`MeshPart::skin`]; positions and normals arrive in the rest pose in model space |
/// | Mesh below a joint, without `skin` | hangs rigidly on that joint |
/// | `targets` | `POSITION` as `VEC3` f32, also sparse without a `bufferView` of its own; names from `extras.targetNames` of the mesh → [`MeshPart::shapes`]; `NORMAL` and `TANGENT` are ignored |
/// | Animations | with a skin only: `translation` and `rotation` of joints, `LINEAR` → [`Rig::clips`] |
/// | Ignored | an `occlusionTexture` of its own; cameras; `extras` elsewhere; `TEXCOORD_0` without base texture |
///
/// Everything else is `knorke.assets.decode`, and the message names the reason in
/// backticks: `not_glb`, `json`, `webp`, `skinning` (a second skin, uneven or mirrored scale
/// at a joint, more than four joints per vertex), `morph_targets` (weights
/// other than 0 in the file, primitives with different targets), `gltf_animation` (without
/// a skin, on a node that is no joint, a changing scale, `STEP` or `CUBICSPLINE`),
/// `external_uri`, `sparse`, `extension`, `mode`, `accessor`, `color_and_texture`,
/// `texture`, `multiple_materials`, `nodes`, `anim`. Nothing outside the subset is dropped
/// silently. There are no triangle limits here; the consumer sets them (ADR 0028, 5).
#[derive(Clone, Debug, PartialEq)]
pub struct Mesh {
    /// Parts in the order of the scene graph (depth first).
    pub parts: Vec<MeshPart>,
    /// Warnings that did not stop loading (e.g. unknown animation kind).
    pub notes: Vec<Diagnostic>,
    /// The skeleton and its motions, if the file has a skin.
    pub rig: Option<Rig>,
}

/// Unknown animation kind in `extras`; the part stays static.
pub const ANIM: DiagnosticCode = DiagnosticCode::new("knorke.assets.anim");

type Mat = [f32; 16];
const IDENTITY: Mat = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

fn fail(reason: &str, detail: impl std::fmt::Display) -> String {
    format!("GLB `{reason}`: {detail}")
}

/// Bends the alpha of `image` so that what `cutoff` cuts away is what one half cuts away: the
/// drawers know no other limit.
fn cut_at_half(image: &mut Image, cutoff: f32) {
    if cutoff == 0.5 {
        return;
    }
    let cut = cutoff.clamp(0.0, 0.999) * 255.0;
    for [.., alpha] in image.rgba.as_chunks_mut::<4>().0 {
        let a = f32::from(*alpha);
        *alpha = if a < cut {
            a / cut * 127.0
        } else {
            128.0 + (a - cut) / (255.0 - cut) * 127.0
        } as u8;
    }
}

/// The nodes of the scene: where each one is and what it hangs on.
struct Tree {
    /// Node to model space; `None` for a node outside the scene.
    world: Vec<Option<Mat>>,
    /// The parent node.
    above: Vec<Option<usize>>,
    /// The nodes of the scene, depth first in file order.
    order: Vec<usize>,
}

/// Decodes a GLB file in the subset `knorke-mesh/4`; `id` only names the asset in notes.
pub(crate) fn decode(bytes: &[u8], id: &str) -> Result<Mesh, String> {
    read(bytes, id, true)
}

/// Only the skeleton and its motions; what the file draws is not looked at.
pub(crate) fn decode_rig(bytes: &[u8]) -> Result<Rig, String> {
    let rig = read(bytes, "", false)?.rig;
    rig.ok_or_else(|| fail("skinning", "the file has no skin"))
}

fn read(bytes: &[u8], id: &str, shapes: bool) -> Result<Mesh, String> {
    let (doc, bin) = container(bytes)?;
    let doc = Doc { j: &doc, bin };
    doc.check_global()?;
    let nodes = doc.list("nodes");
    let mut parents = vec![false; nodes.len()];
    for n in nodes {
        for c in doc.list_of(n, "children") {
            let c = index(c, nodes.len(), "nodes", "child")?;
            if std::mem::replace(&mut parents[c], true) {
                return Err(fail("nodes", format!("node {c} has two parents")));
            }
        }
    }
    let has_scene = doc
        .j
        .get("scenes")
        .and_then(Json::as_arr)
        .is_some_and(|s| !s.is_empty());
    let roots: Vec<usize> = match doc.j.get("scenes").and_then(Json::as_arr) {
        Some(scenes) if !scenes.is_empty() => {
            let s = match doc.j.get("scene") {
                Some(s) => index(s, scenes.len(), "nodes", "scene")?,
                None => 0,
            };
            doc.list_of(&scenes[s], "nodes")
                .iter()
                .map(|n| index(n, nodes.len(), "nodes", "scene node"))
                .collect::<Result<_, _>>()?
        }
        _ => (0..nodes.len()).filter(|&i| !parents[i]).collect(),
    };
    let mut tree = Tree {
        world: vec![None; nodes.len()],
        above: vec![None; nodes.len()],
        order: Vec::new(),
    };
    // Depth first in file order; the stack holds (node, parent).
    let mut stack: Vec<(usize, Option<usize>)> = roots.iter().rev().map(|&r| (r, None)).collect();
    while let Some((n, parent)) = stack.pop() {
        if tree.world[n].is_some() {
            return Err(fail("nodes", format!("node {n} is reached twice")));
        }
        let up = parent.and_then(|p| tree.world[p]).unwrap_or(IDENTITY);
        tree.world[n] = Some(mul(&up, &local(&nodes[n])?));
        tree.above[n] = parent;
        tree.order.push(n);
        for c in doc.list_of(&nodes[n], "children").iter().rev() {
            stack.push((index(c, nodes.len(), "nodes", "child")?, Some(n)));
        }
    }
    if !has_scene && tree.world.contains(&None) {
        return Err(fail("nodes", "the node graph has a cycle"));
    }
    let bones = rig::read(&doc, &tree)?;
    let mut out = Mesh {
        parts: Vec::new(),
        notes: Vec::new(),
        rig: None,
    };
    let mut images = vec![None; doc.list("images").len()];
    for &n in &tree.order {
        let node = &nodes[n];
        if let Some(m) = node.get("mesh").filter(|_| shapes) {
            let part = doc.part(n, node, m, &tree, bones.as_ref(), &mut images)?;
            let anim = anim(node).map_err(|e| fail("anim", format!("node {n}: {e}")))?;
            let anim = match anim {
                Ok(a) => a,
                Err(kind) => {
                    out.notes.push(Diagnostic::warning(
                        ANIM,
                        format!(
                            "asset `{id}`: part `{}` has unknown animation `{kind}`; it stays static",
                            part.name
                        ),
                    ));
                    None
                }
            };
            out.parts.push(MeshPart { anim, ..part });
        }
    }
    out.rig = bones.map(|b| b.rig);
    Ok(out)
}

/// Splits the GLB container into the JSON document and the BIN chunk.
fn container(bytes: &[u8]) -> Result<(Json, &[u8]), String> {
    let u32_at = |i: usize| {
        bytes
            .get(i..i + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    };
    if bytes.get(0..4) != Some(b"glTF") || u32_at(4) != Some(2) {
        return Err(fail("not_glb", "no binary glTF 2.0 header"));
    }
    let total = u32_at(8)
        .filter(|&t| t <= bytes.len())
        .ok_or_else(|| fail("not_glb", "length runs past the end"))?;
    let mut json = None;
    let mut bin: &[u8] = &[];
    let mut at = 12;
    while at + 8 <= total {
        let len = u32_at(at).unwrap_or(0);
        let body = bytes
            .get(at + 8..at + 8 + len)
            .ok_or_else(|| fail("not_glb", "chunk runs past the end"))?;
        match u32_at(at + 4) {
            Some(0x4E4F_534A) if json.is_none() => json = Some(body),
            Some(0x004E_4942) if bin.is_empty() => bin = body,
            _ => {}
        }
        at += 8 + len;
    }
    let json = json.ok_or_else(|| fail("not_glb", "no JSON chunk"))?;
    let text = std::str::from_utf8(json).map_err(|_| fail("json", "not UTF-8"))?;
    let doc = json::parse(text).map_err(|e| fail("json", e))?;
    Ok((doc, bin))
}

fn index(v: &Json, len: usize, what: &str, from: &str) -> Result<usize, String> {
    v.as_f64()
        .filter(|&f| f >= 0.0 && f.fract() == 0.0 && f < len as f64)
        .map(|f| f as usize)
        .ok_or_else(|| {
            fail(
                "accessor",
                format!("{from} points to a missing entry in `{what}`"),
            )
        })
}

fn num(v: Option<&Json>, default: f64) -> f64 {
    v.and_then(Json::as_f64).unwrap_or(default)
}

/// Floats of a fixed-length number array, or `default` when absent.
fn floats<const N: usize>(
    v: Option<&Json>,
    default: [f32; N],
    what: &str,
) -> Result<[f32; N], String> {
    let Some(v) = v else { return Ok(default) };
    let a = v.as_arr().filter(|a| a.len() == N);
    let mut out = default;
    for (o, x) in out
        .iter_mut()
        .zip(a.ok_or_else(|| fail("accessor", format!("`{what}` needs {N} numbers")))?)
    {
        *o = x
            .as_f64()
            .ok_or_else(|| fail("accessor", format!("`{what}` needs {N} numbers")))?
            as f32;
    }
    Ok(out)
}

/// Local transform of a node, column-major like glTF.
fn local(node: &Json) -> Result<Mat, String> {
    if let Some(m) = node.get("matrix") {
        return floats(Some(m), IDENTITY, "matrix");
    }
    Ok(trs(
        floats(node.get("translation"), [0.0; 3], "translation")?,
        floats(node.get("rotation"), [0.0, 0.0, 0.0, 1.0], "rotation")?,
        floats(node.get("scale"), [1.0; 3], "scale")?,
    ))
}

/// Scale, then rotate by the unit quaternion, then move.
fn trs([tx, ty, tz]: [f32; 3], [x, y, z, w]: [f32; 4], s: [f32; 3]) -> Mat {
    // Rotation matrix of the unit quaternion, columns scaled.
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
        ],
        [
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
        ],
        [
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let mut m = IDENTITY;
    for c in 0..3 {
        for row in 0..3 {
            m[c * 4 + row] = r[c][row] * s[c];
        }
    }
    m[12] = tx;
    m[13] = ty;
    m[14] = tz;
    m
}

fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut m = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            m[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    m
}

/// `Ok(Ok(anim))` for a known or no animation, `Ok(Err(kind))` for an unknown kind.
fn anim(node: &Json) -> Result<Result<Option<Anim>, String>, String> {
    let Some(extras) = node.get("extras") else {
        return Ok(Ok(None));
    };
    let Some(kind) = extras.get("knorke.anim") else {
        return Ok(Ok(None));
    };
    let kind = kind.as_str().ok_or("`knorke.anim` must be a string")?;
    let number = |key: &str| {
        extras
            .get(key)
            .and_then(Json::as_f64)
            .map(|f| f as f32)
            .ok_or_else(|| format!("`{kind}` needs a number `{key}`"))
    };
    Ok(Ok(Some(match kind {
        "uv_scroll" => Anim::UvScroll {
            speed: floats(extras.get("speed"), [f32::NAN; 2], "speed")
                .ok()
                .filter(|s| !s[0].is_nan() && !s[1].is_nan())
                .ok_or("`uv_scroll` needs `speed: [u, v]`")?,
        },
        "ripple" => Anim::Ripple {
            amplitude: number("amplitude")?,
            frequency: number("frequency")?,
        },
        other => return Ok(Err(other.to_owned())),
    })))
}

struct Doc<'a> {
    j: &'a Json,
    bin: &'a [u8],
}

const FLOAT: f64 = 5126.0;

/// Component type, components per element, `normalized`, element bytes.
type Elements<'a> = (f64, usize, bool, Vec<&'a [u8]>);

impl<'a> Doc<'a> {
    fn list(&self, key: &str) -> &'a [Json] {
        self.j.get(key).and_then(Json::as_arr).unwrap_or(&[])
    }

    fn list_of(&self, v: &'a Json, key: &str) -> &'a [Json] {
        v.get(key).and_then(Json::as_arr).unwrap_or(&[])
    }

    fn entry(&self, key: &str, v: &Json, from: &str) -> Result<&'a Json, String> {
        let list = self.list(key);
        Ok(&list[index(v, list.len(), key, from)?])
    }

    /// Features of the whole file that leave the subset.
    fn check_global(&self) -> Result<(), String> {
        for key in ["extensionsRequired", "extensionsUsed"] {
            for e in self.list(key) {
                if e.as_str() == Some("EXT_texture_webp") {
                    return Err(fail("webp", "EXT_texture_webp; RelicForge exports PNG"));
                }
            }
        }
        if let Some(e) = self.list("extensionsRequired").first() {
            return Err(fail(
                "extension",
                format!("required extension {}", e.as_str().unwrap_or("?")),
            ));
        }
        for b in self.list("buffers") {
            if b.get("uri").is_some() {
                return Err(fail(
                    "external_uri",
                    "buffer with `uri`; all data must be in the BIN chunk",
                ));
            }
        }
        for i in self.list("images") {
            if i.get("uri").is_some() {
                return Err(fail(
                    "external_uri",
                    "image with `uri`; images must be in the BIN chunk",
                ));
            }
        }
        Ok(())
    }

    fn part(
        &self,
        n: usize,
        node: &Json,
        m: &Json,
        tree: &Tree,
        bones: Option<&rig::Bones>,
        images: &mut [Option<Image>],
    ) -> Result<MeshPart, String> {
        let skinned = match node.get("skin") {
            Some(s) => {
                let bones = bones.ok_or_else(|| {
                    fail(
                        "skinning",
                        format!("node {n} has a skin, the file has none"),
                    )
                })?;
                index(s, self.list("skins").len(), "skins", "node skin")?;
                Some(bones)
            }
            None => None,
        };
        if weighted(node) {
            return Err(fail("morph_targets", format!("node {n} has morph weights")));
        }
        let mesh = self.entry("meshes", m, "node mesh")?;
        if weighted(mesh) {
            return Err(fail(
                "morph_targets",
                format!("mesh of node {n} has morph weights"),
            ));
        }
        let name = node
            .get("name")
            .or_else(|| mesh.get("name"))
            .and_then(Json::as_str)
            .map_or_else(|| format!("node{n}"), str::to_owned);
        let mut part = MeshPart {
            name,
            positions: Vec::new(),
            normals: None,
            strands: None,
            indices: Vec::new(),
            surface: Surface::Plain,
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            maps: Maps::default(),
            skin: None,
            shapes: Vec::new(),
        };
        let mut material = None;
        for (p, prim) in self.list_of(mesh, "primitives").iter().enumerate() {
            let at = format!("node {n} primitive {p}");
            if num(prim.get("mode"), 4.0) != 4.0 {
                return Err(fail("mode", format!("{at}: only triangle lists (mode 4)")));
            }
            let mut shapes = self.shapes(mesh, prim, &at)?;
            let attrs = prim
                .get("attributes")
                .ok_or_else(|| fail("accessor", format!("{at}: no attributes")))?;
            for key in ["JOINTS_0", "WEIGHTS_0"] {
                if skinned.is_none() && attrs.get(key).is_some() {
                    return Err(fail(
                        "skinning",
                        format!("{at}: {key} on a node without skin"),
                    ));
                }
            }
            let mat = prim.get("material").and_then(Json::as_f64);
            if p > 0 && mat != material {
                return Err(fail(
                    "multiple_materials",
                    format!("{at}: one part has one material (and at most one texture)"),
                ));
            }
            material = mat;
            let mut positions = self.vec3(
                attrs
                    .get("POSITION")
                    .ok_or_else(|| fail("accessor", format!("{at}: no POSITION")))?,
                &at,
                true,
            )?;
            let mut normals = attrs
                .get("NORMAL")
                .map(|a| self.vec3(a, &at, false))
                .transpose()?;
            let mut strands = attrs
                .get("_STRAND")
                .map(|a| self.vec3(a, &at, false))
                .transpose()?;
            if let Some(bones) = skinned {
                // Into the rest pose in model space; the node's own transform does not count.
                let skin = bones.weigh(
                    self,
                    attrs,
                    &at,
                    &mut positions,
                    [normals.as_deref_mut(), strands.as_deref_mut()],
                    &mut shapes,
                )?;
                let all = part.skin.get_or_insert_default();
                all.joints.extend(skin.joints);
                all.weights.extend(skin.weights);
            }
            let count = positions.len();
            let base = part.positions.len() as u32;
            if shapes
                .iter()
                .flat_map(|s| &s.moves)
                .any(|m| m.0 as usize >= count)
            {
                return Err(fail(
                    "accessor",
                    format!("{at}: a target past {count} vertices"),
                ));
            }
            if p == 0 {
                part.shapes = shapes;
            } else if part.shapes.len() == shapes.len() {
                for (all, more) in part.shapes.iter_mut().zip(shapes) {
                    all.moves
                        .extend(more.moves.iter().map(|&(i, d)| (i + base, d)));
                }
            } else {
                return Err(fail(
                    "morph_targets",
                    format!("{at}: other targets than before"),
                ));
            }
            let local_indices = match prim.get("indices") {
                Some(i) => self.indices(i, count, &at)?,
                None => (0..count as u32).collect(),
            };
            if local_indices.len() % 3 != 0 {
                return Err(fail(
                    "accessor",
                    format!("{at}: index count is not a multiple of 3"),
                ));
            }
            part.indices.extend(local_indices.iter().map(|i| i + base));
            part.positions.extend(positions);
            for (key, own, all) in [
                ("NORMAL", normals, &mut part.normals),
                ("_STRAND", strands, &mut part.strands),
            ] {
                match (p, own, all) {
                    (0, n, slot) => *slot = n,
                    (_, Some(n), Some(all)) => all.extend(n),
                    (_, None, None) => {}
                    _ => {
                        return Err(fail(
                            "accessor",
                            format!("{at}: {key} on some primitives only"),
                        ));
                    }
                }
            }
            let surface = self.surface(attrs, mat, &at, count, images)?;
            part.surface = match (
                p,
                surface,
                std::mem::replace(&mut part.surface, Surface::Plain),
            ) {
                (0, s, _) => s,
                (_, Surface::Plain, Surface::Plain) => Surface::Plain,
                (_, Surface::Colors(c), Surface::Colors(mut all)) => {
                    all.extend(c);
                    Surface::Colors(all)
                }
                (_, Surface::Texture { uv, .. }, Surface::Texture { uv: mut all, image }) => {
                    all.extend(uv);
                    Surface::Texture { uv: all, image }
                }
                _ => {
                    return Err(fail(
                        "accessor",
                        format!("{at}: primitives differ in colours/texture"),
                    ));
                }
            };
        }
        if part.positions.is_empty() {
            return Err(fail(
                "accessor",
                format!("node {n}: mesh without primitives"),
            ));
        }
        if let Some(m) = material {
            let mat = self.entry("materials", &Json::Num(m), "primitive material")?;
            let pbr = mat.get("pbrMetallicRoughness");
            part.base_color = floats(
                pbr.and_then(|p| p.get("baseColorFactor")),
                [1.0; 4],
                "baseColorFactor",
            )?;
            if let Surface::Texture { image, .. } = &mut part.surface
                && mat.get("alphaMode").and_then(Json::as_str) == Some("MASK")
            {
                cut_at_half(image, num(mat.get("alphaCutoff"), 0.5) as f32);
            }
            if let Surface::Texture { .. } = &part.surface {
                part.maps = self.maps(mat, &format!("node {n}"), images)?;
            }
            let map = mat.get("normalTexture");
            let map = map.filter(|t| num(t.get("texCoord"), 0.0) == 0.0);
            if let (Some(t), Surface::Texture { .. }) = (map, &part.surface) {
                let at = format!("node {n}");
                part.relief = Some(Relief {
                    image: self.texture(t, "normalTexture", &at, images)?,
                    strength: num(t.get("scale"), 1.0) as f32,
                    repeat: 1,
                });
            }
        }
        if skinned.is_none() {
            transform(&mut part, &tree.world[n].unwrap_or(IDENTITY));
            // A plain mesh below a joint goes where the joint goes.
            if let Some(joint) = bones.and_then(|b| b.carrier(tree, n)) {
                let count = part.positions.len();
                part.skin = Some(Skin {
                    joints: vec![[joint, 0, 0, 0]; count],
                    weights: vec![[1.0, 0.0, 0.0, 0.0]; count],
                });
            }
        }
        Ok(part)
    }

    /// What material `mat` says of how its surface shines.
    fn maps(&self, mat: &Json, at: &str, images: &mut [Option<Image>]) -> Result<Maps, String> {
        let own = |of: Option<&Json>, key: &str, images: &mut [Option<Image>]| {
            let t = of.and_then(|o| o.get(key));
            let t = t.filter(|t| num(t.get("texCoord"), 0.0) == 0.0);
            t.map(|t| self.texture(t, key, at, images)).transpose()
        };
        let pbr = mat.get("pbrMetallicRoughness");
        let mut reflection = own(pbr, "metallicRoughnessTexture", images)?;
        let picture = |t: Option<&Json>| t.and_then(|t| t.get("index")).and_then(Json::as_f64);
        let packed = picture(pbr.and_then(|p| p.get("metallicRoughnessTexture")));
        if packed != picture(mat.get("occlusionTexture"))
            && let Some(image) = &mut reflection
        {
            for [red, ..] in image.rgba.as_chunks_mut::<4>().0 {
                *red = 255;
            }
        }
        let factor = |key: &str| num(pbr.and_then(|p| p.get(key)), 1.0) as f32;
        let light: [f32; 3] = floats(mat.get("emissiveFactor"), [0.0; 3], "emissiveFactor")?;
        let more = mat.get("extensions");
        let more = more.and_then(|e| e.get("KHR_materials_emissive_strength"));
        Ok(Maps {
            reflection,
            roughness: factor("roughnessFactor"),
            metallic: factor("metallicFactor"),
            glow: own(Some(mat), "emissiveTexture", images)?,
            glow_strength: light
                .into_iter()
                .fold(0.0, |a: f32, b| if b > a { b } else { a })
                * num(more.and_then(|m| m.get("emissiveStrength")), 1.0) as f32,
        })
    }

    /// The morph targets of a primitive as the file has them.
    fn shapes(&self, mesh: &Json, prim: &Json, at: &str) -> Result<Vec<MeshShape>, String> {
        let names = mesh.get("extras").and_then(|e| e.get("targetNames"));
        let names = names.and_then(Json::as_arr).unwrap_or(&[]);
        let mut shapes = Vec::new();
        for (i, target) in self.list_of(prim, "targets").iter().enumerate() {
            let name = names.get(i).and_then(Json::as_str);
            let name = name.map_or_else(|| format!("shape{i}"), str::to_owned);
            let moves = match target.get("POSITION") {
                Some(a) => self.moves(a, &format!("{at} target {i}"))?,
                None => Vec::new(),
            };
            shapes.push(MeshShape { name, moves });
        }
        Ok(shapes)
    }

    /// The entries of a `VEC3` accessor that are not zero, by index.
    fn moves(&self, a: &Json, at: &str) -> Result<Vec<(u32, [f32; 3])>, String> {
        let acc = self.entry("accessors", a, "target")?;
        let sparse = acc
            .get("sparse")
            .filter(|_| acc.get("bufferView").is_none());
        let Some(sparse) = sparse else {
            if acc.get("bufferView").is_none() {
                return Ok(Vec::new());
            }
            let all = (0..).zip(self.vec3(a, at, true)?);
            return Ok(all.filter(|(_, d)| *d != [0.0; 3]).collect());
        };
        if num(acc.get("componentType"), 0.0) != FLOAT
            || acc.get("type").and_then(Json::as_str) != Some("VEC3")
        {
            return Err(fail("accessor", format!("{at}: must be VEC3 of f32")));
        }
        let count = num(sparse.get("count"), 0.0) as usize;
        let bytes = |key: &str, size: usize| {
            let part = sparse.get(key).unwrap_or(&Json::Null);
            let view = part.get("bufferView").unwrap_or(&Json::Null);
            let from = num(part.get("byteOffset"), 0.0) as usize;
            let len = count.saturating_mul(size);
            let data = self.view(view, at)?.0.get(from..from.saturating_add(len));
            data.ok_or_else(|| {
                fail(
                    "accessor",
                    format!("{at}: sparse {key} run past their view"),
                )
            })
        };
        let kind = sparse.get("indices").and_then(|i| i.get("componentType"));
        let indices: Vec<u32> = match num(kind, 0.0) as u32 {
            5121 => bytes("indices", 1)?.iter().map(|&b| b.into()).collect(),
            5123 => {
                let pairs = bytes("indices", 2)?.as_chunks::<2>().0;
                pairs
                    .iter()
                    .map(|&b| u16::from_le_bytes(b).into())
                    .collect()
            }
            5125 => {
                let words = bytes("indices", 4)?.as_chunks::<4>().0;
                words.iter().map(|&b| u32::from_le_bytes(b)).collect()
            }
            other => return Err(fail("accessor", format!("{at}: indices of type {other}"))),
        };
        if !indices.is_sorted_by(|a, b| a < b) {
            return Err(fail(
                "accessor",
                format!("{at}: sparse indices must ascend"),
            ));
        }
        let floats = bytes("values", 12)?.as_chunks::<4>().0;
        let floats: Vec<f32> = floats.iter().map(|&b| f32::from_le_bytes(b)).collect();
        Ok(indices
            .into_iter()
            .zip(floats.as_chunks::<3>().0.iter().copied())
            .collect())
    }

    fn surface(
        &self,
        attrs: &Json,
        mat: Option<f64>,
        at: &str,
        count: usize,
        images: &mut [Option<Image>],
    ) -> Result<Surface, String> {
        let tex = match mat {
            Some(m) => self
                .entry("materials", &Json::Num(m), "primitive material")?
                .get("pbrMetallicRoughness")
                .and_then(|p| p.get("baseColorTexture")),
            None => None,
        };
        let colors = attrs.get("COLOR_0");
        match (colors, tex) {
            (Some(_), Some(_)) => Err(fail(
                "color_and_texture",
                format!("{at}: COLOR_0 and a base texture; use one"),
            )),
            (Some(c), None) => {
                let (v, k) = self.floats(c, &["VEC3", "VEC4"], at)?;
                Ok(Surface::Colors(
                    v.chunks_exact(k)
                        .map(|c| [c[0], c[1], c[2], if k == 4 { c[3] } else { 1.0 }])
                        .collect(),
                ))
                .and_then(|s| check_len(s, count, at))
            }
            (None, Some(t)) => {
                if num(t.get("texCoord"), 0.0) != 0.0 {
                    return Err(fail(
                        "texture",
                        format!("{at}: base texture must use TEXCOORD_0"),
                    ));
                }
                let uv = attrs.get("TEXCOORD_0").ok_or_else(|| {
                    fail("texture", format!("{at}: base texture without TEXCOORD_0"))
                })?;
                let (v, _) = self.floats(uv, &["VEC2"], at)?;
                let image = self.texture(t, "baseColorTexture", at, images)?;
                let uv = v.as_chunks::<2>().0.to_vec();
                check_len(Surface::Texture { uv, image }, count, at)
            }
            (None, None) => Ok(Surface::Plain),
        }
    }

    /// The picture of texture reference `t`. Parts often share one; it is decoded once.
    fn texture(
        &self,
        t: &Json,
        what: &str,
        at: &str,
        images: &mut [Option<Image>],
    ) -> Result<Image, String> {
        let texture = self.entry("textures", t.get("index").unwrap_or(&Json::Null), what)?;
        let webp = (texture.get("extensions")).and_then(|e| e.get("EXT_texture_webp"));
        if webp.is_some() {
            return Err(fail("webp", format!("{at}: EXT_texture_webp")));
        }
        let source = texture
            .get("source")
            .ok_or_else(|| fail("texture", format!("{at}: texture without source")))?;
        let i = index(source, images.len(), "images", "texture source")?;
        if let Some(image) = &images[i] {
            return Ok(image.clone());
        }
        let image = self.image(i, at)?;
        Ok(images[i].insert(image).clone())
    }

    fn image(&self, i: usize, at: &str) -> Result<Image, String> {
        let img = &self.list("images")[i];
        match img.get("mimeType").and_then(Json::as_str) {
            Some("image/png") => {}
            Some("image/webp") => return Err(fail("webp", format!("{at}: image {i} is WebP"))),
            other => {
                return Err(fail(
                    "texture",
                    format!(
                        "{at}: image {i} is {}, only PNG",
                        other.unwrap_or("untyped")
                    ),
                ));
            }
        }
        let view = img
            .get("bufferView")
            .ok_or_else(|| fail("texture", format!("{at}: image {i} without bufferView")))?;
        let (bytes, _) = self.view(view, at)?;
        image::decode(bytes).map_err(|e| fail("texture", format!("{at}: image {i}: {e}")))
    }

    /// Bytes of a buffer view and its stride.
    fn view(&self, v: &Json, at: &str) -> Result<(&'a [u8], Option<usize>), String> {
        let view = self.entry("bufferViews", v, "accessor")?;
        if num(view.get("buffer"), 0.0) != 0.0 {
            return Err(fail(
                "external_uri",
                format!("{at}: only buffer 0 (the BIN chunk)"),
            ));
        }
        let off = num(view.get("byteOffset"), 0.0) as usize;
        let len = num(view.get("byteLength"), -1.0);
        if len < 0.0 {
            return Err(fail(
                "accessor",
                format!("{at}: bufferView without byteLength"),
            ));
        }
        let bytes = self
            .bin
            .get(off..off.saturating_add(len as usize))
            .ok_or_else(|| {
                fail(
                    "accessor",
                    format!("{at}: bufferView runs past the BIN chunk"),
                )
            })?;
        Ok((
            bytes,
            view.get("byteStride")
                .and_then(Json::as_f64)
                .map(|s| s as usize),
        ))
    }

    /// Element bytes of an accessor: (component type, components, normalized, elements).
    fn elements(&self, a: &Json, types: &[&str], at: &str) -> Result<Elements<'a>, String> {
        let acc = self.entry("accessors", a, "attribute")?;
        if acc.get("sparse").is_some() {
            return Err(fail("sparse", format!("{at}: sparse accessor")));
        }
        let ty = acc.get("type").and_then(Json::as_str).unwrap_or("");
        if !types.contains(&ty) {
            return Err(fail(
                "accessor",
                format!("{at}: type {ty}, expected {}", types.join(" or ")),
            ));
        }
        let comps = match ty {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "MAT4" => 16,
            _ => 4,
        };
        let comp = num(acc.get("componentType"), 0.0);
        let size = match comp as u32 {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            other => return Err(fail("accessor", format!("{at}: component type {other}"))),
        };
        let count = num(acc.get("count"), 0.0) as usize;
        let elem = comps * size;
        let view = acc
            .get("bufferView")
            .ok_or_else(|| fail("accessor", format!("{at}: accessor without bufferView")))?;
        let (bytes, stride) = self.view(view, at)?;
        let stride = stride.unwrap_or(elem);
        let off = num(acc.get("byteOffset"), 0.0) as usize;
        if stride < elem {
            return Err(fail(
                "accessor",
                format!("{at}: byteStride smaller than an element"),
            ));
        }
        let mut out = Vec::with_capacity(count);
        for k in 0..count {
            let s = off + k * stride;
            out.push(bytes.get(s..s + elem).ok_or_else(|| {
                fail(
                    "accessor",
                    format!("{at}: accessor runs past its bufferView"),
                )
            })?);
        }
        let normalized = acc
            .get("normalized")
            .and_then(Json::as_bool)
            .unwrap_or(false);
        Ok((comp, comps, normalized, out))
    }

    /// Floats of an accessor: f32, or normalized u8/u16 (and i8/i16).
    fn floats(&self, a: &Json, types: &[&str], at: &str) -> Result<(Vec<f32>, usize), String> {
        let (comp, comps, normalized, elems) = self.elements(a, types, at)?;
        if comp != FLOAT && !normalized {
            return Err(fail(
                "accessor",
                format!("{at}: integer data must be normalized"),
            ));
        }
        let mut v = Vec::with_capacity(elems.len() * comps);
        for e in elems {
            match comp as u32 {
                5126 => v.extend(e.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b))),
                5121 => v.extend(e.iter().map(|&b| f32::from(b) / 255.0)),
                5123 => v.extend(
                    e.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| f32::from(u16::from_le_bytes(*b)) / 65_535.0),
                ),
                // Signed normalized: -128 and -127 both map to -1.
                5120 => v.extend(
                    e.iter()
                        .map(|&b| (f32::from(b as i8) / 127.0).clamp(-1.0, 1.0)),
                ),
                5122 => v.extend(
                    e.as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| (f32::from(i16::from_le_bytes(*b)) / 32_767.0).clamp(-1.0, 1.0)),
                ),
                other => {
                    return Err(fail(
                        "accessor",
                        format!("{at}: component type {other} for floats"),
                    ));
                }
            }
        }
        Ok((v, comps))
    }

    fn vec3(&self, a: &Json, at: &str, position: bool) -> Result<Vec<[f32; 3]>, String> {
        let (comp, ..) = self.elements(a, &["VEC3"], at)?;
        if comp != FLOAT {
            let what = if position { "POSITION" } else { "NORMAL" };
            return Err(fail("accessor", format!("{at}: {what} must be f32")));
        }
        let (v, _) = self.floats(a, &["VEC3"], at)?;
        Ok(v.as_chunks::<3>().0.to_vec())
    }

    fn indices(&self, a: &Json, count: usize, at: &str) -> Result<Vec<u32>, String> {
        let (comp, _, _, elems) = self.elements(a, &["SCALAR"], at)?;
        let read = |e: &[u8]| match comp as u32 {
            5121 => Ok(u32::from(e[0])),
            5123 => Ok(u32::from(u16::from_le_bytes([e[0], e[1]]))),
            5125 => Ok(u32::from_le_bytes([e[0], e[1], e[2], e[3]])),
            other => Err(fail(
                "accessor",
                format!("{at}: indices of component type {other}"),
            )),
        };
        elems
            .into_iter()
            .map(|e| {
                read(e).and_then(|i| {
                    if (i as usize) < count {
                        Ok(i)
                    } else {
                        Err(fail(
                            "accessor",
                            format!("{at}: index {i} past {count} vertices"),
                        ))
                    }
                })
            })
            .collect()
    }
}

fn check_len(s: Surface, count: usize, at: &str) -> Result<Surface, String> {
    let len = match &s {
        Surface::Plain => count,
        Surface::Colors(c) => c.len(),
        Surface::Texture { uv, .. } => uv.len(),
    };
    if len == count {
        Ok(s)
    } else {
        Err(fail(
            "accessor",
            format!("{at}: {len} values for {count} vertices"),
        ))
    }
}

/// Moves a part into model space; normals by the cofactor matrix (inverse transpose up to scale).
fn transform(part: &mut MeshPart, m: &Mat) {
    if *m == IDENTITY {
        return;
    }
    for p in &mut part.positions {
        let [x, y, z] = *p;
        *p = [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z + m[12 + r]);
    }
    for (_, d) in part.shapes.iter_mut().flat_map(|s| &mut s.moves) {
        let [x, y, z] = *d;
        *d = [0, 1, 2].map(|r| m[r] * x + m[4 + r] * y + m[8 + r] * z);
    }
    let a = |r: usize, c: usize| m[c * 4 + r];
    // Cofactor matrix of the upper 3x3: rows of the result are cross products of columns.
    let col = |c: usize| [a(0, c), a(1, c), a(2, c)];
    let cross = |u: [f32; 3], v: [f32; 3]| {
        [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]
    };
    let cof = [
        cross(col(1), col(2)),
        cross(col(2), col(0)),
        cross(col(0), col(1)),
    ];
    let det: f32 = (0..3).map(|i| col(0)[i] * cof[0][i]).sum();
    let sign = if det < 0.0 { -1.0 } else { 1.0 };
    for ways in [&mut part.normals, &mut part.strands].into_iter().flatten() {
        for n in ways {
            let v =
                [0, 1, 2].map(|r| sign * (cof[0][r] * n[0] + cof[1][r] * n[1] + cof[2][r] * n[2]));
            let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if len > 0.0 {
                *n = v.map(|x| x / len);
            }
        }
    }
    if det < 0.0 {
        // A mirror turns the winding; swap two corners to keep counter-clockwise fronts.
        for t in part.indices.as_chunks_mut::<3>().0 {
            t.swap(1, 2);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds small GLB files in tests: data goes into one BIN chunk, the JSON is written by hand.
    #[derive(Default)]
    pub(crate) struct Glb {
        bin: Vec<u8>,
        views: Vec<String>,
        accessors: Vec<String>,
    }

    impl Glb {
        /// Adds raw bytes as a buffer view; returns its index.
        pub(crate) fn view(&mut self, bytes: &[u8]) -> usize {
            while !self.bin.len().is_multiple_of(4) {
                self.bin.push(0);
            }
            self.views.push(format!(
                r#"{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
                self.bin.len(),
                bytes.len()
            ));
            self.bin.extend_from_slice(bytes);
            self.views.len() - 1
        }

        /// Adds an accessor over new data; `extra` is spliced into its JSON.
        pub(crate) fn acc(
            &mut self,
            bytes: &[u8],
            comp: u32,
            ty: &str,
            count: usize,
            extra: &str,
        ) -> usize {
            let v = self.view(bytes);
            let extra = if extra.is_empty() {
                String::new()
            } else {
                format!(",{extra}")
            };
            self.accessors.push(format!(
                r#"{{"bufferView":{v},"componentType":{comp},"type":"{ty}","count":{count}{extra}}}"#
            ));
            self.accessors.len() - 1
        }

        pub(crate) fn f32s(&mut self, v: &[f32], ty: &str) -> usize {
            let n = match ty {
                "VEC2" => 2,
                "VEC3" => 3,
                _ => 4,
            };
            let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
            self.acc(&bytes, 5126, ty, v.len() / n, "")
        }

        /// The GLB file; `rest` holds the other top-level members (nodes, meshes, ...).
        pub(crate) fn build(&self, rest: &str) -> Vec<u8> {
            let mut json = format!(
                r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{}}}],"bufferViews":[{}],"accessors":[{}]{}{rest}}}"#,
                self.bin.len(),
                self.views.join(","),
                self.accessors.join(","),
                if rest.is_empty() { "" } else { "," }
            )
            .into_bytes();
            while !json.len().is_multiple_of(4) {
                json.push(b' ');
            }
            let mut bin = self.bin.clone();
            while !bin.len().is_multiple_of(4) {
                bin.push(0);
            }
            let mut out = b"glTF".to_vec();
            out.extend(2u32.to_le_bytes());
            out.extend(((12 + 8 + json.len() + 8 + bin.len()) as u32).to_le_bytes());
            out.extend((json.len() as u32).to_le_bytes());
            out.extend(0x4E4F_534Au32.to_le_bytes());
            out.extend(json);
            out.extend((bin.len() as u32).to_le_bytes());
            out.extend(0x004E_4942u32.to_le_bytes());
            out.extend(bin);
            out
        }
    }

    const TRI: [f32; 9] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    const UP: [f32; 9] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];

    fn png_bytes() -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, 1, 1);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[10, 20, 30, 40])
            .unwrap();
        out
    }

    /// Two parts: `Koerper` with u8 colours (VEC3) and u16 indices, `Wasser` with UV and PNG
    /// texture, a ripple, a parent with translation and a rotated child.
    pub(crate) fn two_parts() -> Vec<u8> {
        let mut g = Glb::default();
        let pos = g.f32s(&TRI, "VEC3");
        let idx = g.acc(&[0, 0, 1, 0, 2, 0], 5123, "SCALAR", 3, "");
        let col = g.acc(
            &[255, 0, 0, 0, 255, 0, 0, 0, 255],
            5121,
            "VEC3",
            3,
            r#""normalized":true"#,
        );
        let pos2 = g.f32s(&TRI, "VEC3");
        let nrm = g.f32s(&UP, "VEC3");
        let uv = g.f32s(&[0.0, 0.0, 1.0, 0.0, 0.0, 1.0], "VEC2");
        let img = g.view(&png_bytes());
        g.build(&format!(
            r#""scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[
              {{"name":"Koerper","mesh":0,"translation":[10,0,0],"children":[1]}},
              {{"name":"Wasser","mesh":1,"rotation":[0,0,0.70710677,0.70710677],
                "extras":{{"knorke.anim":"ripple","amplitude":0.5,"frequency":2}}}}],
            "meshes":[
              {{"primitives":[{{"attributes":{{"POSITION":{pos},"COLOR_0":{col}}},"indices":{idx}}}]}},
              {{"primitives":[{{"attributes":{{"POSITION":{pos2},"NORMAL":{nrm},"_STRAND":{nrm},"TEXCOORD_0":{uv}}},"material":0}}]}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,0.5,0.25,1],
               "baseColorTexture":{{"index":0}},"metallicRoughnessTexture":{{"index":0}}}}}}],
            "textures":[{{"source":0}}],
            "images":[{{"bufferView":{img},"mimeType":"image/png"}}]"#
        ))
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    #[test]
    fn a_cutoff_moves_to_one_half() {
        let bent = |cutoff, alphas: [u8; 4]| {
            let mut image = Image {
                width: 4,
                height: 1,
                rgba: alphas.iter().flat_map(|&a| [9, 9, 9, a]).collect(),
            };
            cut_at_half(&mut image, cutoff);
            [3, 7, 11, 15].map(|i| image.rgba[i])
        };
        assert_eq!(bent(0.5, [0, 127, 128, 255]), [0, 127, 128, 255]);
        // 0.3 of 255 is 76.5
        assert_eq!(bent(0.3, [0, 76, 77, 255]), [0, 126, 128, 255]);
        assert_eq!(bent(0.0, [0, 1, 128, 255]), [128, 128, 191, 255]);
        assert_eq!(bent(1.0, [0, 127, 254, 255]), [0, 63, 126, 255]);
    }

    #[test]
    fn parts_colors_texture_transform_anim() {
        let m = decode(&two_parts(), "t").unwrap();
        assert!(m.notes.is_empty());
        let [k, w] = &m.parts[..] else {
            panic!("{} parts", m.parts.len())
        };
        assert_eq!((k.name.as_str(), w.name.as_str()), ("Koerper", "Wasser"));
        assert_eq!(
            k.positions,
            vec![[10.0, 0.0, 0.0], [11.0, 0.0, 0.0], [10.0, 1.0, 0.0]]
        );
        assert_eq!(k.indices, vec![0, 1, 2]);
        assert_eq!(
            k.surface,
            Surface::Colors(vec![
                [1.0, 0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0, 1.0]
            ])
        );
        assert_eq!((k.base_color, k.anim, &k.normals), ([1.0; 4], None, &None));
        // The child turns 90 degrees about z and inherits the parent's translation.
        assert!(close(w.positions[1], [10.0, 1.0, 0.0]), "{:?}", w.positions);
        assert!(close(w.positions[2], [9.0, 0.0, 0.0]), "{:?}", w.positions);
        assert_eq!(w.indices, vec![0, 1, 2]);
        assert!(close(w.normals.as_ref().unwrap()[0], [0.0, 0.0, 1.0]));
        assert_eq!((&w.strands, &k.strands), (&w.normals, &None));
        assert_eq!(w.base_color, [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(
            w.anim,
            Some(Anim::Ripple {
                amplitude: 0.5,
                frequency: 2.0
            })
        );
        let Surface::Texture { uv, image } = &w.surface else {
            panic!("{:?}", w.surface)
        };
        assert_eq!(uv, &vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
        assert_eq!(
            (image.width, image.height, image.rgba.clone()),
            (1, 1, vec![10, 20, 30, 40])
        );
    }

    #[test]
    fn matrix_mirror_u32_indices_uv_scroll_and_unknown_anim() {
        let mut g = Glb::default();
        let pos = g.f32s(&TRI, "VEC3");
        let nrm = g.f32s(&UP, "VEC3");
        let idx: Vec<u8> = [0u32, 1, 2].iter().flat_map(|i| i.to_le_bytes()).collect();
        let idx = g.acc(&idx, 5125, "SCALAR", 3, "");
        let col: Vec<u8> = [65_535u16, 0, 0, 32_768]
            .iter()
            .flat_map(|c| c.to_le_bytes())
            .collect();
        let col = g.acc(&col.repeat(3), 5123, "VEC4", 3, r#""normalized":true"#);
        let pos2 = g.f32s(&TRI, "VEC3");
        let glb = g.build(&format!(
            r#""nodes":[
              {{"mesh":0,"matrix":[-2,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1],
                "extras":{{"knorke.anim":"uv_scroll","speed":[0.25,-1]}}}},
              {{"name":"Rauch","mesh":1,"extras":{{"knorke.anim":"smoke"}}}}],
            "meshes":[
              {{"name":"Spiegel","primitives":[{{"attributes":{{"POSITION":{pos},"NORMAL":{nrm},"COLOR_0":{col}}},"indices":{idx}}}]}},
              {{"primitives":[{{"attributes":{{"POSITION":{pos2}}}}}]}}]"#
        ));
        let m = decode(&glb, "t").unwrap();
        let [s, r] = &m.parts[..] else { panic!() };
        // No scene: root nodes in file order; mesh name as fallback.
        assert_eq!(s.name, "Spiegel");
        assert_eq!(
            s.positions,
            vec![[0.0, 0.0, 0.0], [-2.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        );
        // The mirror keeps the normal on +z but turns the winding back.
        assert!(close(s.normals.as_ref().unwrap()[0], [0.0, 0.0, 1.0]));
        assert_eq!(s.indices, vec![0, 2, 1]);
        let Surface::Colors(c) = &s.surface else {
            panic!()
        };
        assert_eq!(c[0], [1.0, 0.0, 0.0, 32_768.0 / 65_535.0]);
        assert_eq!(
            s.anim,
            Some(Anim::UvScroll {
                speed: [0.25, -1.0]
            })
        );
        // No indices: vertices in order. Unknown anim: warning, part static.
        assert_eq!(
            (r.indices.clone(), r.surface.clone(), r.anim),
            (vec![0, 1, 2], Surface::Plain, None)
        );
        assert_eq!(m.notes.len(), 1);
        assert_eq!(m.notes[0].code, ANIM);
        assert!(
            m.notes[0].message.contains("smoke"),
            "{}",
            m.notes[0].message
        );
    }

    #[test]
    fn primitives_with_one_material_merge() {
        let mut g = Glb::default();
        let a = g.f32s(&TRI, "VEC3");
        let b = g.f32s(&TRI, "VEC3");
        let glb = g.build(&format!(
            r#""nodes":[{{"name":"p","mesh":0}}],"meshes":[{{"primitives":[
              {{"attributes":{{"POSITION":{a}}}}},{{"attributes":{{"POSITION":{b}}}}}]}}]"#
        ));
        let m = decode(&glb, "t").unwrap();
        assert_eq!(m.parts[0].positions.len(), 6);
        assert_eq!(m.parts[0].indices, vec![0, 1, 2, 3, 4, 5]);
    }

    /// One textured triangle part; `node`, `prim`, `attrs` and `rest` are spliced into the JSON.
    fn variant(node: &str, prim: &str, attrs: &str, rest: &str) -> Vec<u8> {
        with_material(node, prim, attrs, [""; 2], rest)
    }

    /// `pbr` goes into the material's `pbrMetallicRoughness`, `more` beside it.
    fn with_material(
        node: &str,
        prim: &str,
        attrs: &str,
        [pbr, more]: [&str; 2],
        rest: &str,
    ) -> Vec<u8> {
        let mut g = Glb::default();
        let pos = g.f32s(&TRI, "VEC3");
        let uv = g.f32s(&[0.0; 6], "VEC2");
        let img = g.view(&png_bytes());
        g.build(&format!(
            r#""nodes":[{{"mesh":0{node}}}],
            "meshes":[{{"primitives":[{{"attributes":{{"POSITION":{pos},"TEXCOORD_0":{uv}{attrs}}},"material":0{prim}}}]}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}{pbr}}}{more}}}],
            "textures":[{{"source":0}}],
            "images":[{{"bufferView":{img},"mimeType":"image/png"}}]{rest}"#
        ))
    }

    /// The reason in backticks of a decode error.
    fn reason(bytes: &[u8]) -> String {
        let e = decode(bytes, "t").unwrap_err();
        e.split('`').nth(1).unwrap_or("").to_owned()
    }

    #[test]
    fn a_normal_map_comes_with_its_scale() {
        let plain = variant("", "", "", "");
        assert_eq!(decode(&plain, "t").unwrap().parts[0].relief, None);
        let with = |map: &str| {
            let map = format!(r#","normalTexture":{map}"#);
            with_material("", "", "", ["", &map], "")
        };
        let m = decode(&with(r#"{"index":0,"scale":0.5}"#), "t").unwrap();
        let relief = m.parts[0].relief.as_ref().unwrap();
        assert_eq!((relief.strength, relief.repeat), (0.5, 1));
        assert_eq!(relief.image.rgba.len(), 4);
        // other coordinates than the colour's: left out
        let m = decode(&with(r#"{"index":0,"texCoord":1}"#), "t").unwrap();
        assert_eq!(m.parts[0].relief, None);
    }

    #[test]
    fn maps_come_with_their_factors() {
        let with = |pbr: &str, more: &str| {
            decode(&with_material("", "", "", [pbr, more], ""), "t")
                .unwrap()
                .parts
                .remove(0)
                .maps
        };
        let plain = with("", "");
        assert_eq!((&plain.reflection, &plain.glow), (&None, &None));
        assert_eq!((plain.roughness, plain.metallic), (1.0, 1.0));
        let pbr = r#","metallicRoughnessTexture":{"index":0},"roughnessFactor":0.5,"metallicFactor":0.25"#;
        let glow = r#","emissiveTexture":{"index":0},"emissiveFactor":[0.5,1,0]"#;
        let strong = r#","extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":3}}"#;
        let maps = with(pbr, &format!("{glow}{strong}"));
        assert_eq!((maps.roughness, maps.metallic), (0.5, 0.25));
        assert_eq!(maps.glow_strength, 3.0);
        let own = maps.glow.unwrap().rgba;
        // without an occlusion of its own nothing keeps light out
        assert_eq!(maps.reflection.unwrap().rgba, [255, own[1], own[2], own[3]]);
        let packed = with(pbr, r#","occlusionTexture":{"index":0}"#);
        assert_eq!(packed.reflection.unwrap().rgba, own);
    }

    #[test]
    fn each_decode_reason() {
        assert!(decode(&variant("", "", "", r#","extras":{}"#), "t").is_ok());
        let cases = [
            (
                variant("", "", "", r#","extensionsUsed":["EXT_texture_webp"]"#),
                "webp",
            ),
            (
                variant(
                    "",
                    "",
                    "",
                    r#","extensionsRequired":["KHR_draco_mesh_compression"]"#,
                ),
                "extension",
            ),
            (variant(r#","skin":0"#, "", "", ""), "skinning"),
            (variant("", "", r#","JOINTS_0":0"#, ""), "skinning"),
            (
                variant("", "", "", r#","skins":[{"joints":[0]},{"joints":[0]}]"#),
                "skinning",
            ),
            (
                variant("", r#","targets":[{"POSITION":99}]"#, "", ""),
                "accessor",
            ),
            (variant(r#","weights":[0,1]"#, "", "", ""), "morph_targets"),
            (
                variant(
                    "",
                    "",
                    "",
                    r#","animations":[{"channels":[],"samplers":[]}]"#,
                ),
                "gltf_animation",
            ),
            (variant("", r#","mode":1"#, "", ""), "mode"),
            (variant("", "", r#","COLOR_0":0"#, ""), "color_and_texture"),
            (
                variant(r#","extras":{"knorke.anim":"ripple"}"#, "", "", ""),
                "anim",
            ),
            (
                variant(
                    r#","extras":{"knorke.anim":"uv_scroll","speed":[1]}"#,
                    "",
                    "",
                    "",
                ),
                "anim",
            ),
            (variant(r#","children":[0]"#, "", "", ""), "nodes"),
        ];
        for (bytes, want) in cases {
            assert_eq!(reason(&bytes), want, "{}", decode(&bytes, "t").unwrap_err());
        }
        // Replacements inside the JSON chunk of a valid file; the container is rebuilt.
        let edit = |from: &str, to: &str| {
            let good = variant("", "", "", "");
            let len = u32::from_le_bytes([good[12], good[13], good[14], good[15]]) as usize;
            let json = String::from_utf8(good[20..20 + len].to_vec()).unwrap();
            assert!(json.contains(from), "{from}");
            let mut json = json.trim_end().replacen(from, to, 1).into_bytes();
            while !json.len().is_multiple_of(4) {
                json.push(b' ');
            }
            let bin = &good[20 + len..];
            let mut out = good[..8].to_vec();
            out.extend(((12 + 8 + json.len() + bin.len()) as u32).to_le_bytes());
            out.extend((json.len() as u32).to_le_bytes());
            out.extend(&good[16..20]);
            out.extend(json);
            out.extend(bin);
            out
        };
        assert_eq!(reason(&edit("image/png", "image/webp")), "webp");
        assert_eq!(reason(&edit("image/png", "image/gif")), "texture");
        assert_eq!(
            reason(&edit(
                "{\"byteLength\":",
                "{\"uri\":\"a.bin\",\"byteLength\":"
            )),
            "external_uri"
        );
    }

    #[test]
    fn shapes_are_read_whole_and_sparse() {
        let mut g = Glb::default();
        let pos = g.f32s(&TRI, "VEC3");
        let whole = g.f32s(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0], "VEC3");
        let at = g.acc(&[0, 2], 5121, "SCALAR", 2, "");
        let way = g.f32s(&[1.0, 0.0, 0.0, 0.0, 0.0, 3.0], "VEC3");
        let mut file = |first: usize| {
            g.accessors.push(format!(
                r#"{{"componentType":5126,"count":3,"type":"VEC3","sparse":{{"count":2,
                "indices":{{"bufferView":{first},"componentType":5121}},"values":{{"bufferView":{way}}}}}}}"#
            ));
            let sparse = g.accessors.len() - 1;
            g.build(&format!(
                r#""nodes":[{{"mesh":0,"scale":[2,2,2]}}],"meshes":[{{"extras":{{"targetNames":["smile"]}},
                "primitives":[{{"attributes":{{"POSITION":{pos}}},
                "targets":[{{"POSITION":{whole}}},{{"POSITION":{sparse}}},{{}}]}}],"weights":[0,0,0]}}]"#
            ))
        };
        let mesh = decode(&file(at), "t").unwrap();
        let shape = |name: &str, moves: &[(u32, [f32; 3])]| MeshShape {
            name: name.into(),
            moves: moves.to_vec(),
        };
        // Named as far as there are names, and as large as the node makes them.
        let want = [
            shape("smile", &[(1, [0.0, 2.0, 0.0])]),
            shape("shape1", &[(0, [2.0, 0.0, 0.0]), (2, [0.0, 0.0, 6.0])]),
            shape("shape2", &[]),
        ];
        assert_eq!(mesh.parts[0].shapes, want);
        // The bytes of a float are no ascending indices.
        assert_eq!(reason(&file(pos)), "accessor");
    }

    #[test]
    fn more_decode_reasons() {
        let mut g = Glb::default();
        let pos = g.f32s(&TRI, "VEC3");
        let sparse = g.acc(&[0; 36], 5126, "VEC3", 3, r#""sparse":{"count":1}"#);
        let bad_idx = g.acc(&[0, 1, 7], 5121, "SCALAR", 3, "");
        let ints = g.acc(&[0; 9], 5121, "VEC3", 3, "");
        let build = |g: &Glb, attrs: String, more: &str| {
            g.build(&format!(
                r#""nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{{attrs}}}{more}}}]}}],"materials":[{{}},{{}}]"#
            ))
        };
        assert_eq!(
            reason(&build(&g, format!(r#""POSITION":{sparse}"#), "")),
            "sparse"
        );
        assert_eq!(
            reason(&build(
                &g,
                format!(r#""POSITION":{pos}"#),
                &format!(r#","indices":{bad_idx}"#)
            )),
            "accessor"
        );
        assert_eq!(
            reason(&build(
                &g,
                format!(r#""POSITION":{pos},"COLOR_0":{ints}"#),
                ""
            )),
            "accessor"
        );
        assert_eq!(
            reason(&build(&g, format!(r#""POSITION":{ints}"#), "")),
            "accessor"
        );
        assert_eq!(
            reason(&build(
                &g,
                format!(r#""POSITION":{pos}"#),
                &format!(r#","material":0}},{{"attributes":{{"POSITION":{pos}}},"material":1"#)
            )),
            "multiple_materials"
        );
        // A base texture without TEXCOORD_0.
        let t = g.build(&format!(
            r#""nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":{pos}}},"material":0}}]}}],
            "materials":[{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":0}}}}}}],"textures":[{{"source":0}}],"images":[{{"bufferView":0,"mimeType":"image/png"}}]"#
        ));
        assert_eq!(reason(&t), "texture");
        assert_eq!(
            reason(&g.build(r#""images":[{"uri":"tex.png"}]"#)),
            "external_uri"
        );
        // Container and JSON.
        assert_eq!(reason(b"glTF\x01\0\0\0"), "not_glb");
        assert_eq!(reason(b"PK\x03\x04 a zip"), "not_glb");
        let mut broken = g.build("");
        let at = broken.iter().position(|&b| b == b'{').unwrap();
        broken[at] = b'[';
        assert_eq!(reason(&broken), "json");
        let full = g.build("");
        assert_eq!(reason(&full[..full.len() - 5]), "not_glb");
    }
}
