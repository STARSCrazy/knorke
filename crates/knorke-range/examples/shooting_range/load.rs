//! What the window programs read from the asset folder.

#[path = "portrait.rs"]
mod portrait;
pub(crate) use portrait::finish_face;

use std::path::{Path, PathBuf};

use knorke_assets::{Folder, MISSING, Mesh};
use knorke_figure::dress::{self, Notes};
use knorke_figure::gait::Shoes;
use knorke_figure::model::Model;
use knorke_figure::steer::Steer;
use knorke_figure::{motions, wardrobe};
use knorke_gpu::kpak::{dir_source_checksum, repo_source_dirs};
use knorke_host::ShaderPackSpec;
use knorke_range::view::SHADER_PACKS;
use knorke_types::Diagnostic;

/// The bit of the cloak in `View::laid_off`: the second loose piece of `models/guard`.
pub(crate) const CLOAK: u32 = 2;

pub(crate) fn assets() -> Folder {
    Folder::new(std::env::var_os("KNORKE_RANGE_ASSETS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("assets"),
        PathBuf::from,
    ))
}

/// The packs the view needs, each checked against the shader sources of this checkout as
/// `cargo xtask shaders` sums them. A shipped game would bake the numbers in at build time.
pub(crate) fn pack_specs() -> Result<Vec<ShaderPackSpec>, String> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    SHADER_PACKS
        .iter()
        .map(|&name| {
            let sum =
                dir_source_checksum(&repo_source_dirs(&workspace, name)).map_err(|d| d.message)?;
            Ok(ShaderPackSpec {
                name,
                source_checksum: sum,
            })
        })
        .collect()
}

pub(crate) fn shown(d: Diagnostic) -> String {
    format!("{}: {}", d.code, d.message)
}

/// The guard from the asset folder and what its file cannot say, or the standard puppet if the
/// folder has none.
fn guard(assets: &Folder) -> Result<(Mesh, Option<Notes>), Diagnostic> {
    let mut mesh = match assets.mesh("models/guard") {
        Ok(mesh) => mesh,
        Err(d) if d.code == MISSING => return Ok((motions::mannequin()?, None)),
        Err(d) => return Err(d),
    };
    for note in &mesh.notes {
        eprintln!("{}: {}", note.code, note.message);
    }
    let notes = match assets.bytes("models/guard", "json") {
        Ok(notes) => Some(Notes::read(&notes)?),
        Err(d) if d.code == MISSING => None,
        Err(d) => return Err(d),
    };
    finish_face(&mut mesh);
    Ok((mesh, notes))
}

fn model(mesh: &Mesh, notes: Option<&Notes>) -> Result<Model, Diagnostic> {
    let mut model = Model::from_mesh(mesh)?;
    if let Some(notes) = notes {
        dress::wear(&mut model, mesh, notes)?;
    }
    Ok(model)
}

/// The guards of the shooting range.
pub(crate) fn figure() -> Result<Model, Diagnostic> {
    let (mesh, notes) = guard(&assets())?;
    let mut model = model(&mesh, notes.as_ref())?;
    motions::Library::new(&motions::standard()?, &mesh)?.teach(&mut model);
    Ok(model)
}

/// The outfits of the figure in parts that are none of the wardrobe, by name.
pub(crate) fn outfits() -> Vec<(String, Vec<String>)> {
    let all = wardrobe::outfits(&assets()).into_iter();
    let old = all.filter(|o| !o.1.iter().any(|p| p.starts_with("personen/")));
    let owned = |p: &&str| String::from(*p);
    old.map(|(name, pieces)| (name.to_owned(), pieces.iter().map(owned).collect()))
        .collect()
}

/// The figure in these pieces ([`wardrobe::clothed`]), with the motions to steer it.
pub(crate) fn dressed(pieces: &[String]) -> Result<(Model, Steer), Diagnostic> {
    let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
    let (mut mesh, notes) = wardrobe::clothed(&assets(), &pieces)?;
    finish_face(&mut mesh);
    let (figure, steer, _) = to_steer(&mesh, Some(&notes))?;
    Ok((figure, steer))
}

/// The guard as a figure to steer, and the names of its gestures.
pub(crate) fn stroller() -> Result<(Model, Steer, Vec<String>), Diagnostic> {
    let (mesh, notes) = guard(&assets())?;
    to_steer(&mesh, notes.as_ref())
}

fn to_steer(mesh: &Mesh, notes: Option<&Notes>) -> Result<(Model, Steer, Vec<String>), Diagnostic> {
    let mut figure = model(mesh, notes)?;
    let rig = motions::standard()?;
    let shoes = notes.map_or(Shoes::default(), |n| n.shoes);
    let library = motions::Library::new(&rig, mesh)?.in_shoes(shoes);
    let made = motions::made()?;
    let made = motions::Library::new(&made, mesh)?.in_shoes(shoes).mended();
    let gestures: Vec<&str> = library.names().collect();
    let steer = Steer::new(&mut figure, &[library, made], &gestures)?;
    let gestures = gestures.into_iter().map(str::to_owned).collect();
    Ok((figure, steer, gestures))
}
