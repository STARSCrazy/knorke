//! The committed shader blobs of this crate were built from the committed sources
//! (ADR 0014 §3, `cargo xtask shaders --compile crates/knorke-integration/shaders`). Chiaro's programs
//! (`shaders/chiaro/`) are Chiaro's shadercross blobs; recompiling them with DXC changes some
//! SPIR-V and drops their MSL, so a change there is a deliberate step.

use std::path::Path;

#[test]
fn compiled_shaders_are_up_to_date() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if let Err(d) = knorke_gpu::kpak::check_compiled_sources(&workspace, env!("CARGO_PKG_NAME")) {
        panic!("{}: {}", d.path.unwrap_or_default(), d.message);
    }
}
