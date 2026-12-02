//! The shader packs inside the library (`build.rs`): SPIR-V for Vulkan and DXIL for D3D12, one
//! pack per crate of `knorke_integration::light2d::SHADER_PACKS`, so the DLL needs no files
//! beside it. `ShaderPacks::add` borrows the bytes (no copy).

use knorke_gpu::ShaderPacks;
use knorke_gpu::kpak::ShaderFormat;
use knorke_types::{Diagnostic, DiagnosticCode};

/// The device takes neither SPIR-V nor DXIL (e.g. Metal), so no embedded pack fits.
pub const NO_PACK: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.shaders.no_pack");

/// The crates of the packs, in the order of `SHADER_PACKS`.
pub const PACKS: [&str; 3] = ["knorke-gpu", "knorke-light2d", "knorke-post"];

macro_rules! packs {
    ($format:literal) => {
        [
            include_bytes!(concat!(env!("OUT_DIR"), "/knorke-gpu.", $format, ".kpak")).as_slice(),
            include_bytes!(concat!(
                env!("OUT_DIR"),
                "/knorke-light2d.",
                $format,
                ".kpak"
            ))
            .as_slice(),
            include_bytes!(concat!(env!("OUT_DIR"), "/knorke-post.", $format, ".kpak")).as_slice(),
        ]
    };
}

static SPIRV: [&[u8]; 3] = packs!("spirv");
static DXIL: [&[u8]; 3] = packs!("dxil");

/// The embedded packs of `format`.
///
/// # Errors
/// [`NO_PACK`] for MSL; a damaged pack (cannot happen for packs `build.rs` wrote).
pub fn packs(format: ShaderFormat) -> Result<ShaderPacks, Diagnostic> {
    let bytes = match format {
        ShaderFormat::Spirv => &SPIRV,
        ShaderFormat::Dxil => &DXIL,
        ShaderFormat::Msl => {
            return Err(Diagnostic::error(
                NO_PACK,
                "the library carries SPIR-V and DXIL shaders only",
            ));
        }
    };
    let mut packs = ShaderPacks::new();
    for b in bytes {
        packs.add(*b)?;
    }
    Ok(packs)
}
