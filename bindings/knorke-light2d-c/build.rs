//! Packs the committed shader blobs of the crates the light needs (`SHADER_PACKS` of
//! knorke-integration) into `OUT_DIR/<crate>.<spirv|dxil>.kpak`, which `src/shaders.rs`
//! embeds: the DLL must run without files beside it (ADR 0036). Same input and checksum as
//! `cargo xtask shaders`, so an embedded pack equals the one in `target/shaders`.
//! MSL is left out: Syndicate runs on Windows (Vulkan or D3D12).

use std::path::PathBuf;

use knorke_gpu::kpak::{ShaderFormat, repo_compiled_dirs, repo_pack, repo_source_dirs};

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
        let dirs = repo_compiled_dirs(&workspace, krate);
        for dir in dirs.iter().chain(&repo_source_dirs(&workspace, krate)) {
            println!("cargo:rerun-if-changed={}", dir.display());
        }
        for format in FORMATS {
            let bytes =
                repo_pack(&workspace, krate, format).unwrap_or_else(|d| panic!("{}", d.message));
            std::fs::write(out.join(format.pack_file_name(krate)), bytes).expect("write pack");
        }
    }
}
