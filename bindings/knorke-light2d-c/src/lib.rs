//! C interface of the 2D GPU light: the `CHI_*` function table of Chiaro 0.5.3
//! (`include/Chiaro/Chiaro.h`, `Chiaro_dynload.h`) on [`knorke_integration::light2d`], so
//! Syndicate swaps only the include path and the DLL (ADR 0036). Only the subset Syndicate
//! uses is implemented; every other entry of `CHI_Api` is a stub that fails (false, NULL, 0
//! or a zeroed struct) and sets the SDL error. The table keeps Chiaro's size and order.
//!
//! The library exports `CHI_GetApi` (what `CHI_LoadLibrary` looks up), `CHI_GetVersion` and
//! `CHI_SetSaturation` (Syndicate checks for it with `SDL_LoadFunction`). It links the host's
//! SDL3 dynamically and carries its shaders inside (SPIR-V and DXIL, `build.rs`).
//!
//! Without the feature `sdl` the crate is empty.
//!
//! # Safety
//!
//! Every function of the table relies on the contract of `Chiaro.h`; the `// SAFETY:`
//! comments refer to its points:
//!
//! 1. a `CHI_Context *` is NULL or came from `CreateContext` and was not destroyed; a
//!    `CHI_StreamingTexture *` likewise from `CreateStreamingTexture`;
//! 2. a pointer to an input struct is NULL or points to an initialised value of that type;
//!    the arrays of a `CHI_TileGridDesc` hold `columns * rows` bytes, a polygon's
//!    `vertex_count` pairs, `SetFrameLights` gets `count` descs, `UploadStreamingTexture`
//!    `height` rows of `pitch` bytes;
//! 3. an output pointer is NULL or valid for writing one value (`EncodeNormal`: two bytes);
//! 4. the device, command buffers and textures handed in are live objects of SDL3 for the
//!    call (the device: for the life of the context), and a command buffer is not inside a
//!    pass;
//! 5. one thread: a context, its streaming textures and the device are used from one thread
//!    at a time (the GPU wrappers are not `Send`), and no call is re-entered.
//!
//! The bodies check NULL, counts and values and otherwise only turn pointers into references
//! or slices of the documented length. No panic crosses the boundary: each body runs under
//! `catch_unwind` and answers like a failure.
//!
//! Origin of the form: chiaro @ e8a149a (`include/Chiaro/*.h`, `src/capi/CApi.cpp`,
//! `src/integration/RendererTexture.cpp`; zlib license, notice in the header copies).
// FFI boundary (ADR 0005): unsafe code is allowed in this crate only; every unsafe operation
// sits in its own `unsafe` block with a `// SAFETY:` comment (enforced by the lint table).
#![allow(unsafe_code)]
// The table's functions share one contract (crate docs above) instead of a `# Safety`
// section each; their names and argument lists are fixed by `Chiaro.h`.
#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

#[cfg(feature = "sdl")]
mod api;
#[cfg(feature = "sdl")]
mod context;
#[cfg(feature = "sdl")]
pub mod ffi;
#[cfg(feature = "sdl")]
mod ids;
#[cfg(feature = "sdl")]
mod scene;
#[cfg(feature = "sdl")]
mod settings;
#[cfg(feature = "sdl")]
pub mod shaders;
#[cfg(feature = "sdl")]
mod textures;

#[cfg(feature = "sdl")]
pub use api::{CHI_GetApi, CHI_GetVersion, CHI_SetSaturation, ChiApi};
#[cfg(feature = "sdl")]
pub use context::ChiContext;
#[cfg(feature = "sdl")]
pub use textures::ChiStreamingTexture;

/// Sets the SDL error to `message` (prefixed like Chiaro's) and returns `false`, the answer
/// of a failed `bool` function.
#[cfg(feature = "sdl")]
fn fail(message: &str) -> bool {
    let text = format!("knorke_light2d: {message}");
    // An interior NUL would cut the message; it cannot come from our own texts.
    let c = std::ffi::CString::new(text.replace('\0', " ")).unwrap_or_default();
    // SAFETY: "%s" with one NUL-terminated string argument, both live for the call.
    unsafe { sdl3_sys::error::SDL_SetError(c"%s".as_ptr(), c.as_ptr()) };
    false
}

/// [`fail`] with a diagnostic: its stable code and message.
#[cfg(feature = "sdl")]
fn fail_with(d: &knorke_types::Diagnostic) -> bool {
    fail(&format!("{}: {}", d.code.as_str(), d.message))
}

/// Runs `f`; a panic becomes `on_panic` after setting the SDL error.
#[cfg(feature = "sdl")]
fn guard<T>(on_panic: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| {
        fail("internal error (a panic was caught)");
        on_panic
    })
}

/// `Result` to the `bool` of C, setting the SDL error on failure.
#[cfg(feature = "sdl")]
fn ok(result: Result<(), knorke_types::Diagnostic>) -> bool {
    match result {
        Ok(()) => true,
        Err(d) => fail_with(&d),
    }
}
