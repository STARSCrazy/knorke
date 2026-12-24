//! A figure put together from files of its own for body, clothes and hair
//! (`docs/3d/figurenformat.md`): one [`Mesh`] on one skeleton, for `model` and `dress`.

use std::collections::BTreeMap;

use knorke_assets::{Folder, Mesh, MeshPart, Relief, Surface};
use knorke_math::{LinearRgba, Srgba8, Vec3, Vec3Ext, det};
use knorke_types::Diagnostic;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::dress::{self, Notes};
use crate::gait::Shoes;
use crate::{FIGURE, wrong};

const BODY: &str = "figur/figur";
/// How far tight clothes stand off what is below them at most: wide trouser legs.
const LOOSE: f32 = 0.12;
/// How far below its belt the briefs under a skirt end.
const BRIEFS: f32 = 0.24;

/// How bright the brows are beside the hair.
const BROWS: f32 = 0.45;

/// What the figure can put on, below `figur/`.
const OUTFITS: [&[&str]; 4] = [
    &[
        "kleidung/t_shirt",
        "kleidung/rock_lose",
        "kleidung/umhang",
        "kleidung/turnschuhe_weiss",
        "haare/schulterlange_wellen",
    ],
    &[
        "kleidung/t_shirt",
        "kleidung/cargohose",
        "kleidung/turnschuhe_weiss",
        "haare/schulterlange_wellen",
    ],
    &[
        "kleidung/zopfpullover",
        "kleidung/cargohose",
        "kleidung/stiletto_stiefeletten",
        "haare/schulterlange_wellen",
    ],
    &[
        "kleidung/t_shirt",
        "kleidung/enge_hose",
        "kleidung/bikerstiefel",
        "haare/schulterlange_wellen",
    ],
];

/// The body a piece was made for.
#[derive(Deserialize)]
struct Body {
    points: usize,
    triangles: usize,
    form: String,
}

#[derive(Deserialize)]
struct Figure {
    format: String,
    figure: Body,
    #[serde(rename = "skinDetail")]
    detail: Option<Detail>,
}

/// Pores and fine wrinkles: a normal map that goes over the skin many times.
#[derive(Deserialize)]
struct Detail {
    /// A PNG beside the figure's own notes.
    file: String,
    repeat: u16,
    strength: f32,
}

#[derive(Deserialize)]
struct Piece {
    format: String,
    figure: Body,
    slot: String,
    layer: f32,
    #[serde(default)]
    hides: Vec<[usize; 2]>,
    parts: BTreeMap<String, Part>,
    #[serde(default)]
    chains: Vec<Vec<String>>,
    #[serde(flatten)]
    shoes: Shoes,
    #[serde(default)]
    support: f32,
}

#[derive(Deserialize)]
struct Part {
    kind: String,
    #[serde(default)]
    pinned: Vec<u32>,
}

fn notes<T: DeserializeOwned>(assets: &Folder, id: &str) -> Result<T, String> {
    let bytes = assets.bytes(id, "json").map_err(|d| d.message)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{id}: {e}"))
}

fn expect(id: &str, format: &str, known: &str) -> Result<(), String> {
    let same = format == known;
    same.then_some(())
        .ok_or_else(|| format!("{id}: format `{format}`, expected `{known}`"))
}

/// The outfits the asset folder has every piece of; none without a figure in parts.
pub fn outfits(assets: &Folder) -> Vec<&'static [&'static str]> {
    let there = |id: &str| assets.bytes(id, "json").is_ok();
    let whole = |o: &&[&str]| o.iter().all(|piece| there(&format!("figur/{piece}")));
    let outfits = OUTFITS.into_iter().filter(whole);
    outfits.filter(|_| there(BODY)).collect()
}

/// Gives the brows a dark shade of the hair's colour: black ones over red hair look glued on.
fn dye_brows(parts: &mut [MeshPart]) {
    fn image(part: &MeshPart) -> Option<&[[u8; 4]]> {
        match &part.surface {
            Surface::Texture { image, .. } => Some(image.rgba.as_chunks().0),
            _ => None,
        }
    }
    let linear = |[r, g, b, _]: [u8; 4]| Srgba8::new(r, g, b, 255).to_linear();
    let hair = parts.iter().find(|p| p.name == "Haare").and_then(image);
    let strands = hair.into_iter().flatten().filter(|t| t[3] >= 128);
    let (sum, n) = strands.fold(([0.0_f32; 3], 0.0), |(s, n), &t| {
        let c = linear(t);
        ([s[0] + c.r, s[1] + c.g, s[2] + c.b], n + 1.0)
    });
    if n == 0.0 {
        return;
    }
    let brows = parts.iter_mut().filter(|p| p.name.starts_with("Brauen"));
    for part in brows {
        let Surface::Texture { image, .. } = &mut part.surface else {
            continue;
        };
        for texel in image.rgba.as_chunks_mut::<4>().0 {
            let c = linear(*texel);
            let dyed = |own: f32, hair: f32| 0.4 * own + 0.6 * (BROWS * hair / n);
            let c = LinearRgba::new(dyed(c.r, sum[0]), dyed(c.g, sum[1]), dyed(c.b, sum[2]), 1.0);
            let c = c.to_srgba8();
            texel[..3].copy_from_slice(&[c.r, c.g, c.b]);
        }
    }
}

/// The triangles of `part`.
fn corners(part: &MeshPart) -> Vec<[Vec3; 3]> {
    let triangles = part.indices.as_chunks::<3>().0.iter();
    triangles
        .map(|t| t.map(|i| part.positions[i as usize].into()))
        .collect()
}

/// Whether `cover` lies over the whole triangle `t`, also as seen from obliquely above and
/// below: a hem leaves what one sees by looking into it. Its corners count too, or a tip that
/// looks out under the hem is missing and leaves a hole.
fn covered(t: [Vec3; 3], cover: &[[Vec3; 3]]) -> bool {
    let middle = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
    let out = (t[1] - t[0]).cross(t[2] - t[0]).normalized();
    let up = Vec3::new(0.0, 1.0, 0.0);
    let ways = [out, out + up, out - up].map(Vec3::normalized);
    [middle, t[0], t[1], t[2]].iter().all(|&from| {
        ways.iter()
            .all(|&way| cover.iter().any(|c| hits(from, way, c)))
    })
}

/// Whether the ray meets the triangle within [`LOOSE`] (Möller and Trumbore 1997).
fn hits(from: Vec3, way: Vec3, [a, b, c]: &[Vec3; 3]) -> bool {
    let (ab, ac, to) = (*b - *a, *c - *a, from - *a);
    let p = way.cross(ac);
    let q = to.cross(ab);
    let per = 1.0 / ab.dot(p);
    let (u, v, far) = (to.dot(p) * per, way.dot(q) * per, ac.dot(q) * per);
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..LOOSE).contains(&far)
}

/// The figure in `pieces`.
pub fn clothed(assets: &Folder, pieces: &[&str]) -> Result<(Mesh, Notes), Diagnostic> {
    put_on(assets, pieces).map_err(wrong)
}

fn put_on(assets: &Folder, pieces: &[&str]) -> Result<(Mesh, Notes), String> {
    let mut whole = assets.mesh(BODY).map_err(|d| d.message)?;
    let figure: Figure = notes(assets, BODY)?;
    expect(BODY, &figure.format, "knorke-figur/1")?;
    // Measured before anything is hidden. The file's own `colliders` lie on the bones and are
    // thinner than the thighs: they came through the skirt (2026-12-22).
    let mut out = Notes {
        capsules: dress::measured(&whole).map_err(|d| d.message)?,
        ..Notes::default()
    };
    let mut rig = whole.rig.take().ok_or("the figure has no skin")?;
    let mut hidden = vec![false; figure.figure.triangles];
    let mut taken: Vec<String> = Vec::new();
    // the layers of the parts after the body, and a skirt's with the height of its belt
    let bare = whole.parts.len();
    let (mut layers, mut skirt) = (Vec::new(), None);
    // the tight pieces with their layer
    let mut tight: Vec<(f32, usize)> = Vec::new();
    for name in pieces {
        let id = format!("figur/{name}");
        let piece: Piece = notes(assets, &id)?;
        expect(&id, &piece.format, "knorke-stueck/1")?;
        let (made, body) = (&piece.figure, &figure.figure);
        if (made.points, made.triangles) != (body.points, body.triangles) {
            return Err(format!("{id}: made for another figure"));
        }
        if made.form != body.form {
            let why = format!("{id}: made for another shape of this figure");
            whole.notes.push(Diagnostic::warning(FIGURE, why));
        }
        let slots = match piece.slot.as_str() {
            "ganz" => vec!["oben", "unten"],
            slot => vec![slot],
        };
        for slot in slots {
            if taken.iter().any(|t| t == slot) {
                return Err(format!("{id}: slot `{slot}` is taken"));
            }
            taken.push(slot.to_owned());
        }
        for [first, count] in piece.hides {
            let range = hidden.get_mut(first..first.saturating_add(count));
            range
                .ok_or_else(|| format!("{id}: hides more than there is"))?
                .fill(true);
        }

        let mesh = assets.mesh(&id).map_err(|d| d.message)?;
        let own = mesh.rig.ok_or_else(|| format!("{id}: no skin"))?;
        // the piece's joints among the figure's; parents come first
        let mut joints: Vec<u16> = Vec::with_capacity(own.joints.len());
        for mut joint in own.joints {
            let known = rig.joints.iter().position(|j| j.name == joint.name);
            joints.push(match (known, joint.parent) {
                (Some(known), _) => known as u16,
                (None, None) => return Err(format!("{id}: `{}` hangs on nothing", joint.name)),
                (None, Some(parent)) => {
                    joint.parent = Some(joints[usize::from(parent)]);
                    rig.joints.push(joint);
                    rig.joints.len() as u16 - 1
                }
            });
        }
        for mut part in mesh.parts {
            if let Some(skin) = &mut part.skin {
                for joint in skin.joints.iter_mut().flatten() {
                    *joint = joints[usize::from(*joint)];
                }
            }
            // `dress` and `model` know cloth and hair by these names
            let loose = piece.parts.get(&part.name).filter(|p| p.kind == "lose");
            let known = match piece.slot.as_str() {
                "haare" => Some("Haare"),
                "umhang" if loose.is_some() => Some("Umhang"),
                "unten" | "ganz" if loose.is_some() => Some("Rock"),
                _ if loose.is_some() => {
                    return Err(format!("{id}: no loose cloth in slot `{}` yet", piece.slot));
                }
                _ => None,
            };
            if let Some(known) = known {
                known.clone_into(&mut part.name);
            }
            if let Some(loose) = loose {
                let pinned = loose.pinned.clone();
                if part.name == "Rock" {
                    let ys = part.positions.iter().map(|p| p[1]);
                    skirt = Some((piece.layer, ys.fold(f32::MIN, det::max)));
                }
                out.pinned.insert(part.name.clone(), pinned);
            }
            if known.is_none() {
                tight.push((piece.layer, whole.parts.len()));
            }
            layers.push(piece.layer);
            whole.parts.push(part);
        }
        out.support = det::max(out.support, piece.support);
        if piece.slot == "fuesse" {
            out.shoes = piece.shoes;
        }
        if piece.slot == "haare" {
            out.chains.insert("Haare".to_owned(), piece.chains);
        }
    }

    // A sock under trousers comes through as soon as the knee bends, so it is not drawn.
    for &(layer, under) in &tight {
        let above = tight.iter().filter(|(l, _)| *l > layer);
        let cover: Vec<[Vec3; 3]> = above.flat_map(|&(_, i)| corners(&whole.parts[i])).collect();
        let hidden: Vec<bool> = (corners(&whole.parts[under]).iter())
            .map(|t| covered(*t, &cover))
            .collect();
        let part = &mut whole.parts[under];
        let triangles = part.indices.as_chunks::<3>().0.iter().zip(&hidden);
        part.indices = (triangles.filter(|(_, h)| !**h))
            .flat_map(|(t, _)| *t)
            .collect();
    }

    // What is tucked into a skirt would come through at the belt, for cloth feels no other cloth.
    if let Some((above, belt)) = skirt {
        for (part, _) in (whole.parts[bare..].iter_mut().zip(layers)).filter(|(_, l)| *l < above) {
            let shows = |&&t: &&[u32; 3]| {
                (t.iter())
                    .any(|&i| !(belt - 0.3..belt - 0.02).contains(&part.positions[i as usize][1]))
            };
            let triangles = part.indices.as_chunks::<3>().0.iter();
            part.indices = triangles.filter(shows).flatten().copied().collect();
        }
    }

    let body = whole.parts.iter_mut().find(|p| p.name == "Koerper");
    let body = body.ok_or("the figure has no part `Koerper`")?;
    if let Some(detail) = &figure.detail {
        let name = detail.file.strip_suffix(".png").unwrap_or(&detail.file);
        let image = (assets.image(&format!("figur/{name}"))).map_err(|d| d.message)?;
        body.relief = Some(Relief {
            image,
            strength: detail.strength,
            repeat: detail.repeat,
        });
    }
    let found = (body.positions.len(), body.indices.len() / 3);
    if found != (figure.figure.points, figure.figure.triangles) {
        return Err(format!(
            "{BODY}: {found:?} points and triangles, its notes say otherwise"
        ));
    }
    let shown = body.indices.as_chunks::<3>().0.iter().zip(&hidden);
    let shown = shown.filter(|(_, h)| !**h).map(|(t, _)| *t);
    // below a skirt that flies up it wears briefs
    let mut briefs = None;
    if let (Some((_, belt)), Some(skin)) = (skirt, &body.skin) {
        let on = ["pelvis", "thigh", "spine"];
        let covers = |&i: &u32| {
            let i = i as usize;
            let name = &rig.joints[usize::from(skin.joints[i][0])].name;
            let y = body.positions[i][1];
            on.iter().any(|on| name.starts_with(on)) && (belt - BRIEFS..belt + 0.02).contains(&y)
        };
        let (cloth, bare): (Vec<_>, Vec<_>) = shown.partition(|t| t.iter().all(covers));
        briefs = Some(MeshPart {
            name: "Unterhose".into(),
            indices: cloth.concat(),
            surface: Surface::Plain,
            relief: None,
            base_color: [0.02, 0.02, 0.025, 1.0],
            shapes: Vec::new(),
            ..body.clone()
        });
        body.indices = bare.concat();
    } else {
        body.indices = shown.flatten().collect();
    }
    whole.parts.extend(briefs);
    dye_brows(&mut whole.parts);
    whole.rig = Some(rig);
    Ok((whole, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_assets::Image;

    #[test]
    fn brows_take_a_dark_shade_of_the_hair() {
        let part = |name: &str, texel: [u8; 4]| MeshPart {
            name: name.into(),
            positions: Vec::new(),
            normals: None,
            indices: Vec::new(),
            surface: Surface::Texture {
                uv: Vec::new(),
                image: Image {
                    width: 1,
                    height: 1,
                    rgba: texel.to_vec(),
                },
            },
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            skin: None,
            shapes: Vec::new(),
        };
        let brow = [20, 20, 20, 90];
        let colour = |parts: &[MeshPart]| match &parts[0].surface {
            Surface::Texture { image, .. } => <[u8; 4]>::try_from(&image.rgba[..]).unwrap(),
            _ => unreachable!(),
        };
        let mut parts = vec![part("Brauen hoher Bogen", brow)];
        dye_brows(&mut parts);
        assert_eq!(colour(&parts), brow, "no hair, no change");
        parts.push(part("Haare", [180, 90, 50, 255]));
        dye_brows(&mut parts);
        let [r, g, b, a] = colour(&parts);
        assert!(r > g && g > b && r < 120 && a == 90, "{r} {g} {b} {a}");
    }
}
