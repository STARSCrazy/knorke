//! With feature `gpu`: packs the committed shader blobs of knorke-render3d into
//! `OUT_DIR/knorke-render3d.<spirv|dxil>.kpak`, which `src/gpu.rs` embeds, so a game linking
//! the static library needs no shader files beside it. Same bytes as `cargo xtask shaders`.

use std::path::PathBuf;

use knorke_gpu::kpak::{ShaderFormat, repo_compiled_dirs, repo_pack, repo_source_dirs};

fn main() {
    if std::env::var_os("CARGO_FEATURE_GPU").is_none() {
        return;
    }
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let workspace = manifest.join("../..");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it"));
    let krate = "knorke-render3d";
    let dirs = repo_compiled_dirs(&workspace, krate);
    for dir in dirs.iter().chain(&repo_source_dirs(&workspace, krate)) {
        println!("cargo:rerun-if-changed={}", dir.display());
    }
    for format in [ShaderFormat::Spirv, ShaderFormat::Dxil] {
        let bytes =
            repo_pack(&workspace, krate, format).unwrap_or_else(|d| panic!("{}", d.message));
        std::fs::write(out.join(format.pack_file_name(krate)), bytes).expect("write pack");
    }
}
