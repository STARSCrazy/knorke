//! GPU foundation of the Knorke Engine: a safe wrapper around the SDL3 GPU API
//! (ADR 0014). Used by 2D light, post-processing and a later 3D renderer.
//!
//! Without features the crate holds only GPU-free logic: [`LiveCounter`] (leak checks),
//! the staging size arithmetic in [`staging`] and the shader pack format in [`kpak`]
//! (reader and writer). Feature `sdl` adds the SDL3 wrappers: [`Device`], [`GpuHandle`],
//! [`RenderTarget`], [`Texture`], [`Samplers`], [`UploadBuffer`], [`DownloadBuffer`],
//! [`ShaderLibrary`], [`PipelineCache`], the safe recording API ([`CommandBuffer`],
//! [`RenderPass`], [`CopyPass`] on borrowed views [`TextureRef`], [`SamplerRef`],
//! [`BufferRef`], [`PipelineRef`]) and the texture format tables in [`formats`]. Feature
//! `sdl-build-static` builds SDL3 from source and links it statically.
//!
//! **Shaders (ADR 0014 §3):** shaders are not compiled into any library. Each crate with
//! shaders ships one pack per backend format (`knorke-light2d.spirv.kpak`, `….msl.kpak`,
//! `….dxil.kpak`), built by `cargo xtask shaders`. The host picks the pack for its device
//! ([`preferred_format`]) and hands the packs of the crates it uses to [`ShaderLibrary`] as
//! [`ShaderPacks`] (one format, program names unique across packs). knorke-gpu ships the
//! programs and includes shared across crates (`fullscreen.vert`, `common.hlsli`), so the 2D
//! light alone needs the packs `knorke-gpu` and `knorke-light2d`. A crate's optional
//! `embed-shaders` feature passes `include_bytes!` of a pack to [`ShaderPacks::add`]
//! (zero copy, `&'static`).
//!
//! **Where packs live:** `cargo xtask shaders` writes to `target/shaders/` (not committed;
//! ~7 MB over three formats) from the blobs each crate commits under its `shaders/` directory.
//! The crate's GPU tests use tiny committed packs in
//! `crates/knorke-gpu/tests/data/test.{spirv,msl,dxil}.kpak` (four programs, ~28 KB together),
//! built with
//! `cargo xtask shaders --src crates/knorke-gpu/shaders/chiaro/compiled --src crates/knorke-light2d/shaders/chiaro/compiled --src crates/knorke-post/shaders/chiaro/compiled --name test --out crates/knorke-gpu/tests/data --only fullscreen.vert,clear_height.frag,bloom_up.frag,bloom_down.frag`.
//! Tests against the built packs skip when `target/shaders/` has none.
//!
//! **Ownership (ADR 0002):** the host owns device, swapchain, command buffers and the frame
//! clock. Objects here borrow a [`Device`] for a lifetime `'d`, record into command buffers
//! and copy passes the host lends them, and never submit, present or read back.
//!
//! **Recording (P1b):** the host acquires a [`CommandBuffer`] and lends it to modules as
//! `&mut CommandBuffer`; a module opens [`RenderPass`]es and [`CopyPass`]es on it, binds
//! programs with [`RenderPass::bind_program`] (checked against the shaders' reflection) and
//! draws, all without `unsafe`. Passes borrow the command buffer mutably and end on drop;
//! only the owner can submit. See [`CommandBuffer`] for the lifetime rules.
//!
//! **`unsafe` (ADR 0005):** this crate is the only place with `unsafe` for the GPU. The
//! crate denies `unsafe_code`; the SDL modules allow it locally and justify each block with
//! a `// SAFETY:` comment. Domain crates record through the safe API and keep
//! `unsafe_code = "forbid"`.

pub mod kpak;
pub use kpak::ShaderPacks;
mod live;
pub mod staging;
// Test helpers, not library API: only present when a test build asks for them (see the
// feature `test-support` in Cargo.toml), never in a normal build with `sdl`.
#[cfg(all(feature = "sdl", feature = "test-support"))]
pub mod test_support;

pub use live::{LiveCounter, global_live_gpu_objects};

// FFI boundary to SDL3: the only modules allowed to use `unsafe` (ADR 0005).
#[cfg(feature = "sdl")]
mod binding;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod compute;
#[cfg(feature = "sdl")]
pub use compute::{Compute64, ComputeInput, Storage};
#[cfg(feature = "sdl")]
pub mod formats;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod handle;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod pipeline_cache;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod record;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod render_target;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod resource;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod samplers;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod shader_library;
#[cfg(feature = "sdl")]
#[allow(unsafe_code)]
mod upload;

#[cfg(feature = "sdl")]
pub use handle::{
    AdapterInfo, DEVICE_CREATE_FAILED, Device, Gpu, GpuHandle, GpuObject, init_video,
};
#[cfg(feature = "sdl")]
pub use record::{
    ColorTarget, CommandBuffer, CopyPass, DepthTarget, Load, MAX_COLOR_TARGETS, MAX_SAMPLERS,
    MAX_STORAGE_BUFFERS, MAX_STORAGE_TEXTURES, MAX_UNIFORMS, PipelineRef, RECORD_FAILED,
    RECORD_NOT_BOUND, RECORD_OUT_OF_RANGE, RECORD_TARGET_MISMATCH, RECORD_USAGE,
    RECORD_WRONG_DEVICE, RenderPass, TextureRegion,
};
#[cfg(feature = "sdl")]
pub use render_target::{RENDER_TARGET_CREATE_FAILED, RENDER_TARGET_ZERO_SIZE, RenderTarget};
#[cfg(feature = "sdl")]
pub use resource::{
    BufferRef, DOWNLOAD_FAILED, DownloadBuffer, SamplerRef, TEXTURE_CREATE_FAILED,
    TEXTURE_UNSUPPORTED, Texture, TextureDesc, TextureRef, half_to_f32,
};
#[cfg(feature = "sdl")]
pub use samplers::{Filter, SAMPLER_CREATE_FAILED, Sampler, Samplers};
#[cfg(feature = "sdl")]
pub use upload::{
    Mapped, UPLOAD_CREATE_FAILED, UPLOAD_LIMIT, UPLOAD_MAP_FAILED, UPLOAD_NOT_RESERVED,
    UploadBuffer, upload_pixels,
};

#[cfg(feature = "sdl")]
pub use binding::{BINDING_MISMATCH, Bindings, SamplerBinding, StageBindings, check_bindings};
#[cfg(feature = "sdl")]
pub use pipeline_cache::{
    Blend, Cull, DepthState, PIPELINE_CREATE_FAILED, PIPELINE_LIMIT, PIPELINE_STAGE_MISMATCH,
    PipelineCache, ProgramDesc, ProgramIndex, SecondTarget, blend_state,
};
#[cfg(feature = "sdl")]
pub use shader_library::{
    SHADER_CREATE_FAILED, ShaderId, ShaderLibrary, device_formats, preferred_format,
    sdl_shader_format,
};

/// The raw SDL3 bindings this crate is built on (`sdl3-sys`), for the host's own calls.
#[cfg(feature = "sdl")]
pub use sdl3_sys as sys;
