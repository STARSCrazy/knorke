//! A figure put together from files of its own for body, clothes and hair
//! (`docs/3d/figurenformat.md`): one [`Mesh`] on one skeleton, for `model` and `dress`.

use std::collections::BTreeMap;

use knorke_animation::Xform;
use knorke_assets::{Folder, Mesh, MeshPart, Relief, Rig, Surface};
use knorke_math::{LUMA_709, LinearRgba, Srgba8, Vec2, Vec3, Vec3Ext, det};
use knorke_scene3d::Hairs;
use knorke_scene3d::textures::{Finish, Surface as Finished};
use knorke_types::Diagnostic;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::cling::{clung, flat};
use crate::closet::GLASSES;
use crate::cut::{PATTERNS, Pattern};
use crate::dress::{self, Notes};
use crate::gait::Shoes;
use crate::hang::{Fit, Joints, drape, hang, moved, normals_of, smooth, welded};
use crate::hat::Shell;
use crate::over::{Worn, hair_over};
use crate::seat::{How, Seat, Skin, Surface as Below, sum_of};
use crate::{FIGURE, haar, wrong};

mod dressing;

/// The part of a figure that is its skin.
const SKIN: &str = "Koerper";
const NO_SKIN: &str = "the figure has no part `Koerper`";
/// How far tight clothes stand off what is below them at most: wide trouser legs.
const LOOSE: f32 = 0.12;
/// How far below its belt the briefs under a skirt end.
const BRIEFS: f32 = 0.24;

/// How bright brows and lashes are beside the hair, by the start of the part's name.
const BROWS: [(&str, f32); 2] = [("Brauen", 0.45), ("Wimpern", 0.2)];

/// What it is called for the player, and its pieces.
pub type Outfit = (&'static str, &'static [&'static str]);

/// What the figure can put on, below `figur/`; after a `#` one of [`STYLES`] or a colour as
/// `rrggbb`. `schnitt/` is cut out of the body ([`crate::cut`]). One that begins with
/// `personen/` is worn by that body of the wardrobe, all below `schrank/`.
const OUTFITS: [Outfit; 15] = [
    (
        "T-Shirt, Rock und Umhang",
        &[
            "kleidung/t_shirt",
            "kleidung/rock_lose",
            "kleidung/umhang",
            "kleidung/turnschuhe_weiss",
            "haare/schulterlange_wellen",
        ],
    ),
    (
        "Cargohose",
        &[
            "kleidung/t_shirt",
            "kleidung/cargohose",
            "kleidung/turnschuhe_weiss",
            "haare/glatter_bob",
        ],
    ),
    (
        "Pullover und Stiefeletten",
        &[
            "kleidung/zopfpullover",
            "kleidung/cargohose",
            "kleidung/stiletto_stiefeletten",
            "haare/lang_und_glatt",
        ],
    ),
    (
        "Bikerstiefel",
        &[
            "kleidung/t_shirt",
            "kleidung/enge_hose",
            "kleidung/bikerstiefel",
            "haare/pferdeschwanz_seitlich",
        ],
    ),
    (
        "Warnweste",
        &[
            "kleidung/t_shirt#warnweste",
            "kleidung/cargohose#reflexstreifen",
            "kleidung/turnschuhe_weiss",
            "haare/kurz_mit_pony",
        ],
    ),
    (
        "Leuchtlinien",
        &[
            "kleidung/t_shirt#leuchtlinien",
            "kleidung/enge_hose#glanz",
            "kleidung/bikerstiefel",
            "haare/welliger_bob",
        ],
    ),
    (
        "Leggings",
        &[
            "kleidung/t_shirt",
            "schnitt/leggings",
            "kleidung/turnschuhe_weiss",
            "haare/pferdeschwanz_seitlich",
        ],
    ),
    (
        "Yogahose",
        &[
            "kleidung/zopfpullover",
            "schnitt/yogahose",
            "kleidung/turnschuhe_weiss",
            "haare/glatter_bob",
        ],
    ),
    (
        "Badeanzug",
        &["schnitt/badeanzug", "haare/schulterlange_wellen"],
    ),
    (
        "Olga in Norwegerjacke",
        &[
            "personen/olga/figur",
            "kleidung/bh_schlicht",
            "kleidung/t_shirt#3f7f8c",
            "kleidung/skinny_jeans",
            "kleidung/norwegerjacke",
            "kleidung/turnschuhe_weiss",
            "haare/lange_wellen#e4bc83",
        ],
    ),
    (
        "Mia in Norwegerjacke",
        &[
            "personen/mia/figur",
            "kleidung/bh_schlicht",
            "kleidung/t_shirt",
            "kleidung/skinny_jeans",
            "kleidung/norwegerjacke",
            "kleidung/turnschuhe_weiss",
            "haare/glatter_bob#78422e",
        ],
    ),
    (
        "Priya in Norwegerjacke",
        &[
            "personen/priya/figur",
            "kleidung/bh_schlicht",
            "kleidung/t_shirt#b0405a",
            "kleidung/skinny_jeans",
            "kleidung/norwegerjacke",
            "kleidung/stiletto_stiefeletten",
            "haare/lange_wellen#241f22",
        ],
    ),
    (
        "Olga in Rock und Umhang",
        &[
            "personen/olga/figur",
            "kleidung/bh_schlicht",
            "kleidung/t_shirt",
            "kleidung/weiter_rock",
            "kleidung/umhang",
            "kleidung/turnschuhe_weiss",
            "haare/glatter_bob#e4bc83",
        ],
    ),
    (
        "Mia im Bademantel",
        &[
            "personen/mia/figur",
            "kleidung/bh_schlicht",
            "kleidung/bademantel",
            "haare/lange_wellen#78422e",
        ],
    ),
    (
        "Priya mit Hut",
        &[
            "personen/priya/figur",
            "kleidung/bh_schlicht",
            "kleidung/t_shirt",
            "kleidung/weiter_rock#7a2f3a",
            "kleidung/fedora",
            "kleidung/stiletto_stiefeletten",
            "haare/glatter_bob#241f22",
        ],
    ),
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

/// Gives `part` the colour `wish`. Hair has the colour `own` in its picture; of cloth the
/// brightness counts, beside the `mean` of its picture.
fn colour(part: &mut MeshPart, wish: Srgba8, own: Option<Srgba8>, mean: Option<f32>) {
    let Surface::Texture { image, .. } = &mut part.surface else {
        return;
    };
    let wish = wish.to_linear();
    let own = own.map(Srgba8::to_linear);
    for texel in image.rgba.as_chunks_mut::<4>().0 {
        let c = Srgba8::rgb(texel[0], texel[1], texel[2]).to_linear();
        let [r, g, b] = if let Some(own) = own {
            [(c.r, own.r), (c.g, own.g), (c.b, own.b)].map(|(c, own)| c / det::max(own, 1e-4))
        } else {
            let light = LUMA_709[0] * c.r + LUMA_709[1] * c.g + LUMA_709[2] * c.b;
            let beside = light / det::max(mean.unwrap_or(1.0), 1e-4);
            [0.15 + 0.85 * det::min(beside, 2.2); 3]
        };
        let one = |c: f32, wish: f32| det::min(c * wish, 1.0);
        let c = LinearRgba::new(one(r, wish.r), one(g, wish.g), one(b, wish.b), 1.0).to_srgba8();
        texel[..3].copy_from_slice(&[c.r, c.g, c.b]);
    }
}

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
    /// How large it is beside the others of the wardrobe.
    #[serde(default = "one")]
    size: f32,
    #[serde(rename = "skinDetail")]
    detail: Option<Detail>,
}

fn one() -> f32 {
    1.0
}

/// Pores and fine wrinkles: a normal map that goes over the skin many times.
#[derive(Deserialize)]
struct Detail {
    /// A PNG, seen from the figure's own notes.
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
    /// Hair: the colour in its picture, `#rrggbb`.
    color: Option<String>,
    /// Cloth: how bright its picture is in the mean.
    mean: Option<f32>,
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
    /// The file that fits it to each body; without one it is as made.
    seat: Option<String>,
    /// Hangs around both legs as one.
    #[serde(default)]
    tube: bool,
}

/// How a tight piece in `slot` fits: a jersey top for women lies on again below the bust and is
/// cut to the waist, trousers lie closer, and a swimsuit the closest. A jacket falls straight from
/// the chest.
fn fit(slot: &str, cloth: &Cloth, belt: Option<f32>) -> Option<Fit> {
    let (usual, edge) = match slot {
        "oben" => (0.7, 0.07),
        "unten" => (0.85, 0.02),
        "ganz" => (0.95, 0.03),
        "jacke" => (0.1, 0.07),
        _ => return None,
    };
    // what is worn below is not tucked into itself
    let belt = belt.filter(|_| !matches!(slot, "unten" | "jacke"));
    Some(Fit {
        stretch: cloth.stretch.unwrap_or(usual),
        soft: cloth.soft.unwrap_or(0.5),
        edge,
        belt,
        tube: cloth.tube,
    })
}

/// What a tight piece says of its cloth.
#[derive(Clone, Copy, Default)]
struct Cloth {
    stretch: Option<f32>,
    soft: Option<f32>,
    tube: bool,
}

pub(crate) fn notes<T: DeserializeOwned>(assets: &Folder, id: &str) -> Result<T, String> {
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
    let bytes = assets.bytes(&beside(id, &single.file, ".haar")?, "haar");
    let hairs = haar::read(&bytes.map_err(|d| d.message)?, indices);
    let colour = single.color.strip_prefix('#').and_then(rgb);
    Ok((
        hairs.map_err(|e| format!("{id}: {e}"))?,
        colour.ok_or_else(|| format!("{id}: colour `{}`", single.color))?,
    ))
}

/// The colour `rrggbb`.
pub(crate) fn rgb(hex: &str) -> Option<Srgba8> {
    let colour = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6);
    colour.map(Srgba8::from_rgb_u32)
}

/// The id of `file`, which `id` names as seen from itself; `../` goes one folder up.
fn beside(id: &str, file: &str, ending: &str) -> Result<String, String> {
    let bare = file.strip_suffix(ending);
    let mut bare = bare.ok_or_else(|| format!("{id}: `{file}` is no {ending} file"))?;
    let up = |id: &str| id.rsplit_once('/').map(|(folder, _)| folder.to_owned());
    let mut folder = up(id);
    while let Some(rest) = bare.strip_prefix("../") {
        bare = rest;
        folder = folder.as_deref().and_then(up);
    }
    let folder = folder.ok_or_else(|| format!("{id}: `{file}` is outside of the assets"))?;
    Ok(format!("{folder}/{bare}"))
}

/// Where the pieces of an outfit are, its body there, and the rest of its pieces.
fn body_of<'a, 'b>(pieces: &'a [&'b str]) -> (&'static str, &'b str, &'a [&'b str]) {
    match pieces.split_first() {
        Some((body, pieces)) if body.starts_with("personen/") => ("schrank", body, pieces),
        _ => ("figur", "figur", pieces),
    }
}

/// The outfits the asset folder has every piece of; none without a figure in parts.
pub fn outfits(assets: &Folder) -> Vec<Outfit> {
    let whole = |outfit: &Outfit| {
        let (folder, body, pieces) = body_of(outfit.1);
        let there = |piece: &str| {
            let file = piece.split('#').next().unwrap_or(piece);
            PATTERNS.iter().any(|p| p.name == file)
                || assets.bytes(&format!("{folder}/{file}"), "json").is_ok()
        };
        there(body) && pieces.iter().all(|p| there(p))
    };
    OUTFITS.into_iter().filter(whole).collect()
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

/// Triangles by the cells they touch.
struct Cover {
    triangles: Vec<[Vec3; 3]>,
    cells: BTreeMap<[i32; 3], Vec<u32>>,
}

impl Cover {
    fn new(triangles: Vec<[Vec3; 3]>) -> Self {
        let mut cells = BTreeMap::<_, Vec<u32>>::new();
        for (t, i) in triangles.iter().zip(0..) {
            for cell in Self::touched(t) {
                cells.entry(cell).or_default().push(i);
            }
        }
        Self { triangles, cells }
    }

    /// The cells the box around `points` touches.
    fn touched(points: &[Vec3]) -> impl Iterator<Item = [i32; 3]> + use<> {
        const CELL: f32 = 0.03;
        let low = points.iter().copied().reduce(Vec3::min).unwrap_or_default() * (1.0 / CELL);
        let high = points.iter().copied().reduce(Vec3::max).unwrap_or_default() * (1.0 / CELL);
        let along = |low: f32, high: f32| low.floor() as i32..=high.floor() as i32;
        let (y, z) = (along(low.y, high.y), along(low.z, high.z));
        along(low.x, high.x).flat_map(move |x| {
            let z = z.clone();
            (y.clone()).flat_map(move |y| z.clone().map(move |z| [x, y, z]))
        })
    }

    /// Whether it lies over the whole triangle `t`, also as seen from obliquely above and below:
    /// a hem leaves what one sees by looking into it. Its corners count too, or a tip that looks
    /// out under the hem is missing and leaves a hole.
    fn hides(&self, t: [Vec3; 3]) -> bool {
        let middle = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
        let out = (t[1] - t[0]).cross(t[2] - t[0]).normalized();
        let up = Vec3::new(0.0, 1.0, 0.0);
        let ways = [out, out + up, out - up].map(Vec3::normalized);
        [middle, t[0], t[1], t[2]].iter().all(|&from| {
            let hit = |way| {
                let cells = Self::touched(&[from, from + way * LOOSE]);
                let mut near = cells.filter_map(|cell| self.cells.get(&cell)).flatten();
                near.any(|&i| hits(from, way, &self.triangles[i as usize]))
            };
            ways.into_iter().all(hit)
        })
    }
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
    dressing::put_on(assets, pieces).map_err(wrong)
}

/// Presses the hair below the part `hat`.
fn below_hat(parts: &mut [MeshPart], rig: &Rig, hat: usize) {
    let head = rig.joints.iter().position(|j| j.name == "head");
    let body = parts.iter().find(|p| p.name == SKIN);
    let Some((body, skin)) = body.and_then(|b| Some((b, b.skin.as_ref()?))) else {
        return;
    };
    let points = body.positions.iter().zip(&skin.joints);
    let head = points.filter(|(_, j)| Some(usize::from(j[0])) == head);
    let shell = Shell::new(&corners(&parts[hat]), head.map(|(&p, _)| p.into()));
    for part in parts.iter_mut().filter(|p| p.name == "Haare") {
        let mut points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
        shell.press(&mut points);
        moved(part, &points);
    }
}

/// Where joint `i` of `rig` is in the rest pose.
fn global(rig: &Rig, i: usize) -> Xform {
    let joint = &rig.joints[i];
    let own = Xform::from_parts(joint.translation, joint.rotation);
    let parent = joint.parent.map(|p| global(rig, usize::from(p)));
    parent.map_or(own, |p| p.then(own))
}

/// Pieces with a seat, from the skin outwards, and what they are.
struct Sits<'a> {
    seated: &'a [(usize, Seat, Vec<String>)],
    hangs: &'a [(usize, String, Cloth)],
    joints: &'a Joints,
    size: f32,
}

impl Sits<'_> {
    /// Fits each to the body, over what is below it as that will hang. `skirt` is the part whose
    /// belt holds what is tucked in.
    fn put_on(
        &self,
        parts: &mut [MeshPart],
        rig: &mut Rig,
        skirt: Option<usize>,
    ) -> Result<(), String> {
        if self.seated.is_empty() {
            return Ok(());
        }
        let body = parts.iter().find(|p| p.name == SKIN);
        let body = body.ok_or(NO_SKIN)?;
        let points: Vec<Vec3> = body.positions.iter().map(|&p| p.into()).collect();
        let normals: Vec<Vec3> = match &body.normals {
            Some(own) => own.iter().map(|&n| n.into()).collect(),
            None => normals_of(&points, &body.indices, &welded(&points)),
        };
        let sum = sum_of(&body.indices);
        let mut under = vec![Below::new(&points, normals.clone())];
        let mut covers = Vec::new();
        let skin = Skin {
            points: &points,
            size: self.size,
        };
        let belt = self.seated.iter().find(|s| Some(s.0) == skirt);
        let belt = belt.map(|(_, seat, _)| {
            let ys = seat.fit(&skin, &under).into_iter().map(|p| p.y);
            ys.fold(f32::MIN, det::max)
        });
        // hair last, over all the rest
        let hair = |s: &&(usize, Seat, Vec<String>)| parts[s.0].name == "Haare";
        let (hair, rest): (Vec<_>, Vec<_>) = self.seated.iter().partition(hair);
        for (part, seat, own) in rest.into_iter().chain(hair) {
            let part = *part;
            if seat.skin != sum {
                return Err(format!("`{}` sits on another body", parts[part].name));
            }
            let hair = parts[part].name == "Haare";
            let mut cloth = seat.fit(&skin, &under);
            // its roots stay on the head
            if hair && seat.how == How::Cloth {
                hair_over(&mut cloth, &seat.near(), (&points, &normals), &covers);
            }
            let spread = |cloth: &[Vec3]| -> Vec<Vec3> {
                seat.group.iter().map(|&g| cloth[g as usize]).collect()
            };
            moved(&mut parts[part], &spread(&cloth));
            for (name, at) in own.iter().zip(seat.joints(&cloth, &skin)) {
                let joint = rig.joints.iter().position(|j| j.name == *name);
                let joint = joint.ok_or_else(|| format!("no joint `{name}`"))?;
                let parent = rig.joints[joint].parent.map(usize::from);
                let parent = parent.map_or(Xform::IDENTITY, |p| global(rig, p));
                let at = parent.inverse().apply(at);
                rig.joints[joint].translation = [at.x, at.y, at.z];
            }
            if seat.how != How::Cloth || hair {
                continue;
            }
            let hung = self.hangs.iter().find(|h| h.0 == part);
            if let Some(fit) = hung.and_then(|(_, slot, cloth)| fit(slot, cloth, belt)) {
                let draped = drape(&parts[part], self.joints, &fit);
                for (&g, p) in seat.group.iter().zip(draped) {
                    cloth[g as usize] = p;
                }
            }
            under.push(Below::worn(&cloth, &seat.tris));
            if !hung.is_some_and(|h| matches!(&*h.1, "fuesse" | "haende" | "kopf" | "brille")) {
                covers.push(Worn {
                    points: cloth,
                    tris: seat.tris.clone(),
                    near: seat.near(),
                });
            }
        }
        Ok(())
    }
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

    #[test]
    fn a_file_is_found_from_where_it_is_named() {
        let at = |file: &str| beside("schrank/personen/olga/figur", file, ".png");
        assert_eq!(at("haut.png").unwrap(), "schrank/personen/olga/haut");
        assert_eq!(at("../../haut_fein.png").unwrap(), "schrank/haut_fein");
        assert!(at("../../../../haut.png").is_err() && at("haut.jpg").is_err());
    }

    #[test]
    fn cloth_takes_a_colour_and_keeps_light_and_dark() {
        let image = Image {
            width: 2,
            height: 1,
            rgba: vec![90, 90, 90, 255, 30, 30, 30, 7],
        };
        let mut part = MeshPart {
            name: String::new(),
            positions: Vec::new(),
            normals: None,
            strands: None,
            indices: Vec::new(),
            surface: Surface::Texture {
                uv: Vec::new(),
                image,
            },
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            skin: None,
            shapes: Vec::new(),
        };
        let mean = Srgba8::rgb(90, 90, 90).to_linear().r;
        colour(&mut part, Srgba8::rgb(200, 40, 10), None, Some(mean));
        let Surface::Texture { image, .. } = &part.surface else {
            unreachable!()
        };
        let [mid, dark] = [&image.rgba[..4], &image.rgba[4..]];
        assert_eq!(mid, [200, 40, 10, 255], "of the mean brightness: as wished");
        assert!((60..120).contains(&dark[0]) && dark[3] == 7, "{dark:?}");
    }
}
