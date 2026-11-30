//! 2D lighting of the Knorke Engine, ported from Chiaro (ADR 0014): the GPU-free part.
//!
//! This is the CPU logic that does not need a graphics device and can be tested headless:
//!
//! | Module | Content | Chiaro package |
//! |---|---|---|
//! | [`support::projection`] | world to scene-pixel projection (ortho, isometric) | P5 |
//! | [`support::triangulate`] | ear-clipping triangulation of simple polygons | P5 |
//! | [`support::codec`] | byte layout of the surface, material and medium buffers, normal-map conversion | P6 |
//! | [`support::material`] | material shader math as CPU model (tangent frame, specular lobes) | P6 |
//! | [`support::light_math`] | attenuation, spot cone, flicker, light-quad culling | P7 |
//! | [`scene::light`], [`scene::light_store`] | light description, validation, handle-based store, snapshots | P7 |
//! | [`scene::obstacle`] | obstacle descriptions, handle-based store, dirty tracking for the shadow cache, snapshots | P13 |
//! | [`scene::animation`], [`scene::area_light`], [`culling::light_culling`], [`stages::gpu_light`] | animation curves and store, area-light model, per-frame light lists | P8 |
//! | [`scene::mask`], [`scene::mask_store`], [`support::light_mask`], [`scene::resources`] | masks (gobo, window): shapes, store, placement; stores as light resources | P10 |
//! | [`scene::medium_table`], [`culling::medium_culling`] | media table with presets; the lights and suns of the medium stage | P12 |
//! | [`stages::medium_map`] | medium world map: uniform blocks, grid, medium program layouts; `MediumMapStage` with `gpu` | P29 |
//! | [`scene::pattern_store`] | obstacle patterns: store with shelf-packed atlas places, sampling | P15 |
//! | [`stages::shadow`] | occlusion domain and anchor, dirty rectangles, incremental mask update plan | P16 |
//! | [`stages::occluder_raster`] | obstacles into the occlusion mask: triangle buffers, tile cell textures | P22 |
//! | [`stages::occlusion`] | occlusion mask cache (GPU stage with `gpu`) | P23 |
//! | [`scene::settings`] | settings and quality presets of the light (replace `CullSettings`) | P19 |
//! | [`support::frame_warnings`] | debug-check findings of a frame as stable diagnostics | P18 |
//! | [`stages::binding_layout`] | names and slots of the resources the medium and composite programs bind | P24 |
//! | [`stages::lighting`] | light pass: uniform blocks; `LightingStage` with `gpu` | P25 |
//! | [`stages::composite`] | composite pass: programs, binding layouts, uniform block; `CompositeStage` with `gpu` | P27 |
//! | [`stages::pass_plan`] | the fixed stage order of a frame; `PassPlan` with `gpu` | P31 |
//! | [`stages::ring_light`] | ring light of shockwaves: input and uniform blocks; `RingLightPass` with `gpu` | P21 |
//! | [`stages::rows`] | light rows (ADR 0019): every light's shadow from a row per lamp, every sun's from a map, their caches; `RowLights` with `gpu` | – |
//! | [`stages::surface_geometry`] | surface helpers (box, wall, floor, quad as triangles) and surface sprite encoding | P35 |
//!
//! GPU stages come behind the `gpu` feature and take `knorke-gpu` as their only graphics
//! dependency: the occluder raster (P22), the occlusion mask (P23), the atlases and the zone
//! pass (P26), the light pass with the rows (P25, ADR 0019), the composite pass (P27) and the
//! pass plan that runs them in order (P31). The output (tonemap, bloom, target) is
//! `knorke-post`; `knorke-integration` joins both.
//! This crate does not know `knorke-post`, `knorke-lighting`, `knorke-render` or
//! the AI crates (`cargo xtask deps`).
//!
//! What changed against the C++ library is stated in the module docs: the C ABI and its flag
//! bits, raw pointers and SDL error strings are gone; coordinate spaces, handles from
//! [`knorke_types::Slots`], `Column` inputs, typed errors with stable `knorke.light2d.*`
//! diagnostic codes and snapshots take their place. Maths that influences results uses
//! [`knorke_math::det`], so results are identical on every platform.
//!
//! Origin: chiaro @ 9bc5b9b (zlib license, `LICENSE-CHIARO-ZLIB.txt`); every ported file names its
//! source path.

// `!(x > 0.0)` rejects NaN on purpose, as in the C++ original.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod culling;
pub mod scene;
pub mod stages;
pub mod support;

pub use scene::animation::{AnimationDesc, AnimationError, AnimationId, AnimationStore};
pub use scene::light::{LightError, LightResources, NoResources};
pub use scene::light_store::LightStore;
pub use scene::mask::MaskError;
pub use scene::mask_store::{MaskId, MaskStore};
pub use scene::obstacle::{ObstacleError, ObstacleId, ObstacleStore};
pub use scene::pattern_store::{PatternError, PatternId, PatternStore};
pub use scene::resources::StoreResources;
pub use support::projection::{Projection, ProjectionError};
pub use support::triangulate::{TriangulateError, Triangulator, circle_triangles};

/// The error of a GPU stage whose `record` lacks something its `prepare` makes.
#[cfg(feature = "gpu")]
pub(crate) fn missing_after_prepare(
    code: knorke_types::DiagnosticCode,
    what: &str,
) -> knorke_types::Diagnostic {
    knorke_types::Diagnostic::error(code, format!("{what} is missing after prepare"))
}

/// `Snapshot::restore` of a section that reads only its current `VERSION`.
pub(crate) fn check_version<S: knorke_types::Snapshot>(
    version: u16,
) -> Result<(), knorke_types::SnapshotError> {
    if version == S::VERSION {
        Ok(())
    } else {
        Err(knorke_types::SnapshotError::UnsupportedVersion { id: S::ID, version })
    }
}

/// Index of the first handle of `ids` equal to an earlier one, `None` without repeats. `sorted`
/// is reused scratch: a sorted copy of the bits tells cheaply whether there is a repeat at all.
pub(crate) fn first_repeat<T>(
    ids: &impl knorke_types::Column<knorke_types::Handle<T>>,
    sorted: &mut Vec<u64>,
) -> Option<usize> {
    sorted.clear();
    sorted.extend(ids.iter().map(|id| id.to_bits()));
    sorted.sort_unstable();
    if !sorted.windows(2).any(|w| w[0] == w[1]) {
        return None;
    }
    Some(
        (0..ids.len())
            .find(|&i| (0..i).any(|j| ids.get(j) == ids.get(i)))
            .unwrap_or(0),
    )
}
