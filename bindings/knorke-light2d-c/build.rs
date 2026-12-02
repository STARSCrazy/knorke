//! Packs the committed shader blobs of the crates the light needs (`SHADER_PACKS` of
//! knorke-integration) into `OUT_DIR/<crate>.<spirv|dxil>.kpak`, which `src/shaders.rs`
//! embeds: the DLL must run without files beside it (ADR 0036). Same input and checksum as
//! `cargo xtask shaders`, so an embedded pack equals the one in `target/shaders`.
//! MSL is left out: Syndicate runs on Windows (Vulkan or D3D12).

use std::path::{Path, PathBuf};

use knorke_gpu::kpak::{
    ProgramSource, Reflection, ShaderFormat, Stage, dir_source_checksum, repo_source_dirs,
    write_pack,
};

/// Must equal `knorke_integration::light2d::SHADER_PACKS` (checked by a test).
const PACKS: [&str; 3] = ["knorke-gpu", "knorke-light2d", "knorke-post"];
const FORMATS: [ShaderFormat; 2] = [ShaderFormat::Spirv, ShaderFormat::Dxil];

fn main() {
    // Without `sdl` the library is empty and needs no packs.
    if std::env::var_os("CARGO_FEATURE_SDL").is_none() {
        return;
    }
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let workspace = manifest.join("../..");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it"));
    for krate in PACKS {
        let shaders = workspace.join("crates").join(krate).join("shaders");
        let dirs: Vec<PathBuf> = [shaders.join("compiled"), shaders.join("chiaro/compiled")]
            .into_iter()
            .filter(|d| d.is_dir())
            .collect();
        for dir in &dirs {
            println!("cargo:rerun-if-changed={}", dir.display());
        }
        let sources = repo_source_dirs(&workspace, krate);
        for dir in &sources {
            println!("cargo:rerun-if-changed={}", dir.display());
        }
        let checksum = dir_source_checksum(&sources).unwrap_or_else(|d| panic!("{}", d.message));
        for format in FORMATS {
            let programs = programs(&dirs, format);
            let bytes =
                write_pack(format, checksum, &programs).unwrap_or_else(|d| panic!("{}", d.message));
            std::fs::write(out.join(format.pack_file_name(krate)), bytes).expect("write pack");
        }
    }
}

/// Every program of `dirs` that has a blob of `format`, with the reflection of its JSON.
fn programs(dirs: &[PathBuf], format: ShaderFormat) -> Vec<ProgramSource> {
    let mut list = Vec::new();
    for dir in dirs {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .expect("read shader dir")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .collect();
        files.sort();
        for json in files {
            let Some(name) = json
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".json"))
            else {
                continue; // blobs, sources.sum
            };
            let blob = dir.join(format!("{name}.{}", format.blob_extension()));
            if !blob.is_file() {
                continue;
            }
            let stage = if name.ends_with(".vert") {
                Stage::Vertex
            } else {
                Stage::Fragment
            };
            list.push(ProgramSource {
                name: name.to_owned(),
                stage,
                entry_point: format.default_entry_point().to_owned(),
                reflection: reflection(&json),
                code: std::fs::read(&blob).expect("read blob"),
            });
        }
    }
    list
}

/// The four counts of a reflection file (`{"samplers": 1, ...}`); a missing key is an error.
fn reflection(path: &Path) -> Reflection {
    let text = std::fs::read_to_string(path).expect("read reflection");
    let field = |key: &str| -> u16 {
        let at = text
            .find(&format!("\"{key}\""))
            .unwrap_or_else(|| panic!("{}: no '{key}'", path.display()));
        let rest = &text[at + key.len() + 2..];
        let digits: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .collect();
        digits
            .parse()
            .unwrap_or_else(|_| panic!("{}: bad '{key}'", path.display()))
    };
    Reflection {
        samplers: field("samplers"),
        storage_textures: field("storage_textures"),
        storage_buffers: field("storage_buffers"),
        uniform_buffers: field("uniform_buffers"),
    }
}
