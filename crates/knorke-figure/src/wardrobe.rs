//! A figure put together from files of its own for body, clothes and hair
//! (`docs/3d/figurenformat.md`): one [`Mesh`] on one skeleton, for `model` and `dress`.

use std::collections::BTreeMap;

use knorke_assets::{Folder, Mesh, MeshPart, Relief, Surface};
use knorke_math::{LUMA_709, LinearRgba, Srgba8, Vec2, Vec3, Vec3Ext, det};
use knorke_scene3d::Hairs;
use knorke_scene3d::textures::{Finish, Surface as Finished};
use knorke_types::Diagnostic;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::cling::{clung, flat};
use crate::cut::PATTERNS;
use crate::dress::{self, Notes};
use crate::gait::Shoes;
use crate::hang::{Fit, Joints, hang, smooth};
use crate::{FIGURE, haar, wrong};

const BODY: &str = "figur/figur";
/// How far tight clothes stand off what is below them at most: wide trouser legs.
const LOOSE: f32 = 0.12;
/// How far below its belt the briefs under a skirt end.
const BRIEFS: f32 = 0.24;

/// How bright brows and lashes are beside the hair, by the start of the part's name.
const BROWS: [(&str, f32); 2] = [("Brauen", 0.45), ("Wimpern", 0.2)];

/// What the figure can put on, below `figur/`; after a `#` one of [`STYLES`]. `schnitt/` is cut
/// out of the body ([`crate::cut`]).
const OUTFITS: [&[&str]; 9] = [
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
        "haare/glatter_bob",
    ],
    &[
        "kleidung/zopfpullover",
        "kleidung/cargohose",
        "kleidung/stiletto_stiefeletten",
        "haare/lang_und_glatt",
    ],
    &[
        "kleidung/t_shirt",
        "kleidung/enge_hose",
        "kleidung/bikerstiefel",
        "haare/pferdeschwanz_seitlich",
    ],
    &[
        "kleidung/t_shirt#warnweste",
        "kleidung/cargohose#reflexstreifen",
        "kleidung/turnschuhe_weiss",
        "haare/kurz_mit_pony",
    ],
    &[
        "kleidung/t_shirt#leuchtlinien",
        "kleidung/enge_hose#glanz",
        "kleidung/bikerstiefel",
        "haare/welliger_bob",
    ],
    &[
        "kleidung/t_shirt",
        "schnitt/leggings",
        "kleidung/turnschuhe_weiss",
        "haare/pferdeschwanz_seitlich",
    ],
    &[
        "kleidung/zopfpullover",
        "schnitt/yogahose",
        "kleidung/turnschuhe_weiss",
        "haare/glatter_bob",
    ],
    &["schnitt/badeanzug", "haare/schulterlange_wellen"],
];

/// Another look for a piece: what is painted on it and how it takes the light.
struct Style {
    name: &'static str,
    /// Dyes the cloth: its brightness stays, with it the folds and seams.
    dye: Option<Srgba8>,
    /// Bands around the body: how far to the side they reach from and to, from which height to
    /// which.
    bands: &'static [[f32; 4]],
    band: Srgba8,
    finish: Finish,
    roughness: f32,
}

const CYAN: Srgba8 = Srgba8::rgb(0x20, 0xe0, 0xff);
const SILVER: Srgba8 = Srgba8::rgb(0xa8, 0xac, 0xb0);
/// Farther to the side than any part of the figure.
const ALL: f32 = 9.0;

const STYLES: [Style; 4] = [
    Style {
        name: "warnweste",
        dye: Some(Srgba8::rgb(0xd8, 0xf0, 0x10)),
        bands: &[
            [0.0, ALL, 1.08, 1.13],
            [0.0, ALL, 1.20, 1.25],
            [0.075, 0.115, 1.25, ALL],
        ],
        band: SILVER,
        finish: Finish::Reflector,
        roughness: 0.6,
    },
    Style {
        name: "reflexstreifen",
        dye: None,
        bands: &[[0.0, ALL, 0.27, 0.32], [0.0, ALL, 0.38, 0.43]],
        band: SILVER,
        finish: Finish::Reflector,
        roughness: 0.8,
    },
    Style {
        name: "leuchtlinien",
        dye: Some(Srgba8::rgb(0x18, 0x18, 0x20)),
        bands: &[
            [0.0, ALL, 1.06, 1.075],
            [0.085, 0.097, 1.06, ALL],
            [0.0, 0.085, 1.19, 1.20],
        ],
        band: CYAN,
        finish: Finish::Glow,
        roughness: 0.5,
    },
    Style {
        name: "glanz",
        dye: None,
        bands: &[],
        band: SILVER,
        finish: Finish::Plain,
        roughness: 0.18,
    },
];

/// Dyes and paints `part` as `style` says. With bands the alpha of what is no hole tells cloth
/// (one half) from band (1), as [`Finish::Reflector`] and [`Finish::Glow`] read it.
fn paint(part: &mut MeshPart, style: &Style) {
    let Surface::Texture { uv, image } = &mut part.surface else {
        return;
    };
    let texels = image.rgba.as_chunks_mut::<4>().0;
    for texel in texels.iter_mut() {
        let [r, g, b, a] = *texel;
        if let Some(dye) = style.dye {
            let (c, dye) = (Srgba8::rgb(r, g, b).to_linear(), dye.to_linear());
            let light = LUMA_709[0] * c.r + LUMA_709[1] * c.g + LUMA_709[2] * c.b;
            let c = LinearRgba::new(light * dye.r, light * dye.g, light * dye.b, 1.0).to_srgba8();
            texel[..3].copy_from_slice(&[c.r, c.g, c.b]);
        }
        if !style.bands.is_empty() && a >= 128 {
            texel[3] = 128;
        }
    }
    let (w, h) = (image.width as i32, image.height as i32);
    for t in part.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(|i| {
            let [u, v] = uv[i as usize];
            Vec2::new(u * w as f32 - 0.5, v * h as f32 - 0.5)
        });
        let at = t.map(|i| Vec3::from(part.positions[i as usize]));
        let (ab, ac) = (b - a, c - a);
        let area = ab.x * ac.y - ab.y * ac.x;
        if area == 0.0 {
            continue;
        }
        let span = |f: fn(Vec2) -> f32| {
            let (lo, hi) = (
                det::min(f(a), det::min(f(b), f(c))),
                det::max(f(a), det::max(f(b), f(c))),
            );
            lo.floor() as i32 - 1..=hi.ceil() as i32 + 1
        };
        // a texel beyond the edge too, or the seam shows as a gap
        let over =
            1.5 * det::max(ab.length(), det::max(ac.length(), (c - b).length())) / area.abs();
        for y in span(|p| p.y) {
            for x in span(|p| p.x) {
                let p = Vec2::new(x as f32, y as f32) - a;
                let v = (p.x * ac.y - p.y * ac.x) / area;
                let w2 = (ab.x * p.y - ab.y * p.x) / area;
                if v < -over || w2 < -over || v + w2 > 1.0 + over {
                    continue;
                }
                let on = at[0] + (at[1] - at[0]) * v + (at[2] - at[0]) * w2;
                let hit = |&[x0, x1, y0, y1]: &[f32; 4]| {
                    (x0..x1).contains(&on.x.abs()) && (y0..y1).contains(&on.y)
                };
                if style.bands.iter().any(hit) {
                    let k = y.rem_euclid(h) * w + x.rem_euclid(w);
                    let texel = &mut texels[k as usize];
                    if texel[3] >= 128 {
                        *texel = [style.band.r, style.band.g, style.band.b, 255];
                    }
                }
            }
        }
    }
}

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
    hairs: Option<Single>,
}

/// Single hairs beside the piece.
#[derive(Deserialize)]
struct Single {
    file: String,
    /// Which of its parts they lie on.
    part: String,
    /// `#rrggbb`
    color: String,
}

#[derive(Deserialize)]
struct Part {
    kind: String,
    #[serde(default)]
    pinned: Vec<u32>,
    /// How much the cloth pulls itself to the body: 0 hangs, 1 clings.
    stretch: Option<f32>,
    /// How it bends, for tight pieces; the fabric of a loose one says it itself.
    soft: Option<f32>,
}

/// How a tight piece in `slot` fits: a jersey top for women lies on again below the bust and is
/// cut to the waist, trousers lie closer, and a swimsuit the closest. A jacket falls straight from
/// the chest.
fn fit(slot: &str, [stretch, soft]: [Option<f32>; 2], belt: Option<f32>) -> Option<Fit> {
    let (usual, edge) = match slot {
        "oben" => (0.7, 0.07),
        "unten" => (0.85, 0.02),
        "ganz" => (0.95, 0.03),
        "jacke" => (0.1, 0.07),
        _ => return None,
    };
    let stretch = stretch.unwrap_or(usual);
    // what is worn below is not tucked into itself
    let belt = belt.filter(|_| !matches!(slot, "unten" | "jacke"));
    Some(Fit {
        stretch,
        soft: soft.unwrap_or(0.5),
        edge,
        belt,
    })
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

/// What the piece `id` says of its single hairs, for the triangles they lie on.
fn single_hairs(
    assets: &Folder,
    id: &str,
    single: &Single,
    indices: &[u32],
) -> Result<(Hairs, Srgba8), String> {
    let beside = id.rsplit_once('/').map_or("", |(folder, _)| folder);
    let file = single.file.strip_suffix(".haar");
    let file = file.ok_or_else(|| format!("{id}: `{}` is no .haar file", single.file))?;
    let bytes = assets.bytes(&format!("{beside}/{file}"), "haar");
    let hairs = haar::read(&bytes.map_err(|d| d.message)?, indices);
    let colour = single.color.strip_prefix('#');
    let colour = colour.and_then(|c| u32::from_str_radix(c, 16).ok());
    Ok((
        hairs.map_err(|e| format!("{id}: {e}"))?,
        Srgba8::from_rgb_u32(colour.ok_or_else(|| format!("{id}: colour `{}`", single.color))?),
    ))
}

/// The outfits the asset folder has every piece of; none without a figure in parts.
pub fn outfits(assets: &Folder) -> Vec<&'static [&'static str]> {
    let there = |id: &str| assets.bytes(id, "json").is_ok();
    let file = |piece: &str| piece.split('#').next().map(|p| format!("figur/{p}"));
    let cut = |piece: &str| PATTERNS.iter().any(|p| p.name == piece);
    let own = |piece: &&str| cut(piece) || file(piece).is_some_and(|f| there(&f));
    let whole = |o: &&[&str]| o.iter().all(own);
    let outfits = OUTFITS.into_iter().filter(whole);
    outfits.filter(|_| there(BODY)).collect()
}

/// Gives brows and lashes a dark shade of the hair's colour: black ones over red hair look glued
/// on.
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
    for part in parts {
        let shade = BROWS.iter().find(|(name, _)| part.name.starts_with(name));
        let Some(&(_, shade)) = shade else { continue };
        let Surface::Texture { image, .. } = &mut part.surface else {
            continue;
        };
        for texel in image.rgba.as_chunks_mut::<4>().0 {
            let c = linear(*texel);
            let dyed = |own: f32, hair: f32| 0.4 * own + 0.6 * (shade * hair / n);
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
    let mut take = |id: &str, slot: &str| {
        let slots = match slot {
            "ganz" => vec!["oben", "unten"],
            slot => vec![slot],
        };
        for slot in slots {
            if taken.iter().any(|t| t == slot) {
                return Err(format!("{id}: slot `{slot}` is taken"));
            }
            taken.push(slot.to_owned());
        }
        Ok(())
    };
    // the layers of the parts after the body, and a skirt's with the height of its belt
    let bare = whole.parts.len();
    let (mut layers, mut skirt) = (Vec::new(), None);
    // the tight pieces with their layer
    let mut tight: Vec<(f32, usize)> = Vec::new();
    let mut hangs = Vec::new();
    for name in pieces {
        let (name, style) = match name.split_once('#') {
            Some((name, style)) => {
                let known = STYLES.iter().find(|s| s.name == style);
                (
                    name,
                    Some(known.ok_or_else(|| format!("no style `{style}`"))?),
                )
            }
            None => (*name, None),
        };
        if let Some(pattern) = PATTERNS.iter().find(|p| p.name == name) {
            take(name, pattern.slot)?;
            let body = whole.parts.iter().find(|p| p.name == "Koerper");
            let body = body.ok_or("the figure has no part `Koerper`")?;
            let (part, under) = pattern.cut(body, &Joints::of(&rig));
            (hidden.iter_mut().zip(under)).for_each(|(h, under)| *h |= under);
            let cloth = Finished {
                roughness: pattern.roughness,
                metallic: 0.0,
                finish: Finish::Cloth,
            };
            out.finishes.insert(part.name.clone(), cloth);
            let own = (whole.parts.len(), pattern.slot.to_owned());
            hangs.push((own.0, own.1, [Some(pattern.stretch), None]));
            layers.push(1.0);
            whole.parts.push(part);
            continue;
        }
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
        take(&id, &piece.slot)?;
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
            if let Some(single) = piece.hairs.as_ref().filter(|h| h.part == part.name) {
                let hairs = single_hairs(assets, &id, single, &part.indices)?;
                out.hairs = Some((whole.parts.len(), hairs.0, hairs.1));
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
                let own = piece.parts.get(&part.name);
                let own = [own.and_then(|p| p.stretch), own.and_then(|p| p.soft)];
                hangs.push((whole.parts.len(), piece.slot.clone(), own));
            }
            if !matches!(&*piece.slot, "haare" | "fuesse" | "brille") {
                let cloth = Finished {
                    roughness: 0.85,
                    metallic: 0.0,
                    finish: Finish::Cloth,
                };
                out.finishes.insert(part.name.clone(), cloth);
            }
            if let Some(style) = style {
                paint(&mut part, style);
                let finish = Finished {
                    roughness: style.roughness,
                    metallic: 0.0,
                    finish: style.finish,
                };
                out.finishes.insert(part.name.clone(), finish);
                if style.finish == Finish::Glow {
                    out.glow = Some(style.band);
                }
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
        for (part, _) in (whole.parts[bare..].iter_mut().zip(&layers)).filter(|(_, l)| **l < above)
        {
            let shows = |&&t: &&[u32; 3]| {
                (t.iter())
                    .any(|&i| !(belt - 0.3..belt - 0.02).contains(&part.positions[i as usize][1]))
            };
            let triangles = part.indices.as_chunks::<3>().0.iter();
            part.indices = triangles.filter(shows).flatten().copied().collect();
        }
    }

    let joints = Joints::of(&rig);
    // from below: a top hangs over trousers, and lies on them when it is wet
    let layer = |part: usize| layers[part - bare];
    hangs.sort_by(|a, b| layer(a.0).total_cmp(&layer(b.0)));
    let mut worn: Vec<usize> = Vec::new();
    for (part, slot, cloth) in hangs {
        if let Some(fit) = fit(&slot, cloth, skirt.map(|(_, belt)| belt)) {
            hang(&mut whole.parts[part], &joints, fit);
            // what is cut from the skin already lies on it
            let own = &whole.parts[part];
            if !own.name.starts_with("schnitt/") {
                let sheer = if slot == "oben" { sheer(own) } else { 0.0 };
                let body = whole.parts.iter().filter(|p| p.name == "Koerper");
                let below = worn.iter().filter(|&&i| layer(i) < layer(part));
                let below: Vec<_> = body.chain(below.map(|&i| &whole.parts[i])).collect();
                out.wet.push((part, clung(own, &below), sheer));
            }
        }
        worn.push(part);
    }

    let body = whole.parts.iter().find(|p| p.name == "Koerper");
    let hair = (whole.parts.iter().enumerate()).filter(|(_, p)| p.name == "Haare");
    for ((i, hair), body) in hair.zip(body.into_iter().cycle()) {
        out.wet.push((i, flat(hair, body), 0.0));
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

/// How much of the skin shows through a top when it is wet: much through a light one.
fn sheer(part: &MeshPart) -> f32 {
    let [r, g, b, _] = part.base_color;
    let mut light: f32 = LUMA_709.iter().zip([r, g, b]).map(|(l, c)| l * c).sum();
    if let Surface::Texture { image, uv } = &part.surface {
        // only where the cloth uses it
        let texels = uv.iter().step_by(7).map(|uv| {
            let [x, y] = [(uv[0], image.width), (uv[1], image.height)]
                .map(|(at, size)| ((at - at.floor()) * size as f32) as usize % size as usize);
            image.rgba.as_chunks::<4>().0[y * image.width as usize + x]
        });
        let (sum, n) = texels.fold((0.0, 0.0_f32), |(sum, n), t| {
            let grey: f32 = (LUMA_709.iter().zip(t))
                .map(|(l, c)| l * f32::from(c))
                .sum();
            (sum + grey / 255.0, n + 1.0)
        });
        light *= sum / det::max(n, 1.0);
    }
    0.45 * smooth((light - 0.6) / 0.3)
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
            strands: None,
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

    /// A square upright in the figure's space, 1 wide and 2 high, dyed and with one band across.
    #[test]
    fn a_style_paints_bands_at_their_height_and_dyes_the_rest() {
        let (w, h) = (4, 16);
        let mut rgba = [200, 200, 200, 255].repeat(w * h);
        rgba[3] = 0; // a hole
        let mut part = MeshPart {
            name: "T-Shirt".into(),
            positions: vec![
                [-0.5, 2.0, 0.0],
                [0.5, 2.0, 0.0],
                [0.5, 0.0, 0.0],
                [-0.5, 0.0, 0.0],
            ],
            normals: None,
            strands: None,
            indices: vec![0, 1, 2, 0, 2, 3],
            surface: Surface::Texture {
                uv: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                image: Image {
                    width: w as u32,
                    height: h as u32,
                    rgba,
                },
            },
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            skin: None,
            shapes: Vec::new(),
        };
        let style = Style {
            name: "",
            dye: Some(Srgba8::rgb(255, 0, 0)),
            bands: &[[0.0, ALL, 1.0, 1.5]],
            band: CYAN,
            finish: Finish::Glow,
            roughness: 0.5,
        };
        paint(&mut part, &style);
        let Surface::Texture { image, .. } = &part.surface else {
            unreachable!()
        };
        let texels = image.rgba.as_chunks::<4>().0;
        assert_eq!(texels[0][3], 0, "a hole stays one");
        for (k, t) in texels.iter().enumerate().skip(1) {
            // the rows from the top: 2 - (row + 1/2) / 8 high
            let high = 2.0 - (k / w) as f32 / 8.0 - 1.0 / 16.0;
            if (1.0..1.5).contains(&high) {
                assert_eq!(*t, [CYAN.r, CYAN.g, CYAN.b, 255], "{high}");
            } else {
                assert!(
                    t[0].abs_diff(200) < 2 && t[1] == 0 && t[3] == 128,
                    "{high}: {t:?}"
                );
            }
        }
    }
}
