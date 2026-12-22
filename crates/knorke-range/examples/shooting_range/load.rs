//! What the window programs read from the asset folder.

use std::path::{Path, PathBuf};

use knorke_assets::{Folder, MISSING};
use knorke_gpu::kpak::{dir_source_checksum, repo_source_dirs};
use knorke_host::ShaderPackSpec;
use knorke_range::view::{Model, SHADER_PACKS};
use knorke_types::Diagnostic;

use crate::steer::Steer;
use crate::{dress, model, motions, wardrobe};

/// The bit of the cloak in `View::laid_off`: the second loose piece of `models/guard`.
pub(crate) const CLOAK: u32 = 2;

fn assets() -> Folder {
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

/// The guard from the asset folder, or the built-in one if the folder has none.
pub(crate) fn figure() -> Result<Model, String> {
    let assets = assets();
    match assets.mesh("models/guard") {
        Ok(mesh) => {
            for note in &mesh.notes {
                eprintln!("{}: {}", note.code, note.message);
            }
            let model = || {
                let mut model = model::model(&mesh)?;
                match assets.bytes("models/guard", "json") {
                    Ok(notes) => dress::wear(&mut model, &mesh, &dress::Notes::read(&notes)?)?,
                    Err(d) if d.code == MISSING => {}
                    Err(d) => return Err(shown(d)),
                }
                match assets.rig("models/motions") {
                    Ok(library) => motions::Library::new(&library, &mesh)?.teach(&mut model),
                    Err(d) if d.code == MISSING => {}
                    Err(d) => return Err(shown(d)),
                }
                Ok(model)
            };
            model().map_err(|e| format!("models/guard: {e}"))
        }
        Err(d) if d.code == MISSING => Ok(Model::guard()),
        Err(d) => Err(shown(d)),
    }
}

/// The figures to steer: the guard, then the figure in parts in each of its outfits.
pub(crate) fn outfits() -> usize {
    let parts = wardrobe::has_parts(&assets());
    1 + if parts { wardrobe::OUTFITS.len() } else { 0 }
}

/// Figure `n` of [`outfits`] with the motions to steer it.
pub(crate) fn stroller(n: usize) -> Result<(Model, Steer), String> {
    let assets = assets();
    let (mesh, notes) = if n == 0 {
        let notes = match assets.bytes("models/guard", "json") {
            Ok(notes) => Some(dress::Notes::read(&notes)?),
            Err(d) if d.code == MISSING => None,
            Err(d) => return Err(shown(d)),
        };
        (assets.mesh("models/guard").map_err(shown)?, notes)
    } else {
        let (mesh, notes) = wardrobe::clothed(&assets, wardrobe::OUTFITS[n - 1])?;
        (mesh, Some(notes))
    };
    let mut figure = model::model(&mesh)?;
    if let Some(notes) = &notes {
        dress::wear(&mut figure, &mesh, notes)?;
    }
    let rigs = [
        assets.rig("models/motions").map_err(shown)?,
        assets.rig("models/motions-2").map_err(shown)?,
    ];
    let [first, second] = &rigs;
    let first = motions::Library::new(first, &mesh)?;
    let second = motions::Library::new(second, &mesh)?;
    let steer = Steer::new(&mut figure, [&first, &second])?;
    Ok((figure, steer))
}
