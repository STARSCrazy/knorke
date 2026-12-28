//! GPU 3D renderer of the Knorke Engine (3D-2, ADR 0021): draws the same `knorke-scene3d`
//! scene as the CPU renderer `knorke-render`, on `knorke-gpu`.
//!
//! The CPU side the shaders mirror: the view uniform with the projection both rasterizers share
//! ([`ViewUniform`]), the texel pool that carries every texture to the GPU in one buffer, sampled
//! exactly like `Texture::sample`, far levels included ([`TexelPool`]), grid rooms in chunks that
//! are uploaded again only when their columns change ([`GridChunks`]) and the per-frame material
//! table ([`materials`]). Feature `gpu` adds the passes on `knorke-gpu` (`Renderer3d`): grids,
//! meshes, sprites and particles, opaque and transparent, the backdrop behind them
//! ([`back_layers`]), with the CPU's texture LOD (3D-2 C3 to C7). Lit by the scene's lights
//! (3D-3 C1): the frame's light table ([`FrameLight`]), the sun with its shadow map (C2,
//! [`sun_rows`]), point lights with their cube faces (C3, [`face_rows`]); fog, sky and grade
//! (C5, [`look_uniform`]); palette, dither and outlines in a look pass (C6, [`pixel_uniform`],
//! [`palette_table`]). Textures with a [`Surface`] (C7) mirror the lights: metallic-roughness
//! shading that only this renderer has, the CPU picture stays matte. They take their light from
//! sky, horizon and ground ([`Environment`], C8) or from pictures of the scene itself
//! ([`Probe`], C9). Creases, corners and the ground under things are shaded from the frame's
//! depth ([`AmbientOcclusion`], C10). [`Inspect`] shows depth, normals, light or texture levels in
//! place of the picture (C11).
//!
//! Feature `virtual-geometry` adds a static mesh cooker and page reader. With `gpu`,
//! `Renderer3d::insert_geometry` returns a regular scene mesh handle backed by
//! GPU selection and a bounded cache. See `tests/contracts/benches/geometry.rs`
//! for asynchronous loading, capture and a comparison with the full mesh.
//!
//! Coordinate space: world space of `knorke-scene3d` (x east, y up, z south); the view uniform
//! carries the camera basis, the shader maps world to view space itself.

#[cfg_attr(not(feature = "gpu"), allow(dead_code, reason = "for the renderer"))]
mod air;
mod backdrop;
#[cfg(feature = "virtual-geometry")]
pub mod geometry;
mod grid_chunks;
mod inspect;
#[cfg_attr(not(feature = "gpu"), allow(dead_code, reason = "for the renderer"))]
mod light;
mod look;
mod lut;
#[cfg_attr(not(feature = "gpu"), allow(dead_code, reason = "for the renderer"))]
mod many;
mod material;
mod pool;
#[cfg(feature = "gpu")]
mod renderer;
mod resolution;
#[cfg_attr(not(feature = "gpu"), allow(dead_code, reason = "for the renderer"))]
mod sea;
mod shadow;
#[cfg(feature = "gpu")]
mod still;
mod view;

/// The surface of a texture (3D-3 C7), set with `Textures::set_surface`, and the light it gives off.
pub use knorke_scene3d::textures::{Glow, Surface};

pub use air::{AirUniform, CloudUniform};
pub use backdrop::{BackLayer, back_layers};
pub use grid_chunks::{
    CHUNK, GridChunks, GridQuad, NO_CAST, REPEAT, SOLID, SUN_ONLY, build_shadow, grid_quad,
};
pub use inspect::{Inspect, Map};
pub use knorke_scene3d::air::{Air, AirLight, AirTables, Clouds};
pub use knorke_scene3d::{Sea, Shore, Sky, SkyPicture};
pub use light::{Environment, FrameLight, LightUniform, Places, Probe, Room};
pub use look::{
    AmbientOcclusion, Bounce, Exposure, Film, Flare, FlareUniform, Focus, Fog, FogUniform,
    LensUniform, LookUniform, Mist, MistUniform, MotionUniform, OcclusionUniform, Outlines,
    PixelUniform, flare_uniform, fog_uniform, lens_uniform, look_uniform, mist_uniform,
    motion_uniform, occlusion_uniform, palette_table, pixel_uniform,
};
pub use lut::{Lut, RENDER3D_LUT};
pub use material::{Material, materials};
pub use pool::{TexInfo, TexelPool};
#[cfg(all(feature = "gpu", feature = "virtual-geometry"))]
pub use renderer::stream::{
    GeometryBudget, GeometryDetail, GeometryInstance, GeometryLoader, Residency,
};
#[cfg(feature = "gpu")]
pub use renderer::{
    DEPTH_FORMAT, EffectId, Frame3d, Memory3d, Options3d, Photos, RENDER3D_EFFECT, RENDER3D_HAIR,
    RENDER3D_INVALID_TARGET, RENDER3D_NOT_PREPARED, RENDER3D_POSE, RENDER3D_PROBE_SIZE,
    RENDER3D_STALE_GRID, Renderer3d, SHADER_PACKS, SHADOW_FORMAT, Stats3d, Upscaler,
};
pub use resolution::DynamicResolution;
pub use sea::SeaUniform;
pub use shadow::{
    SunRows, billboard_caster, cone_rows, face_anchor, face_rows, sun_anchor, sun_rows,
};
#[cfg(feature = "gpu")]
pub use still::{Still, Stills};
pub use view::{ViewUniform, screen_sub, view_uniform};
