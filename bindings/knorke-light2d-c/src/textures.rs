//! Textures of a frame: `CHI_Texture` to [`TextureRef`] (GPU textures and, from `FromRenderer`,
//! renderer textures), the flush of offscreen renderers, and the streaming textures.
//!
//! Origin: chiaro @ e8a149a, `src/integration/RendererTexture.cpp` (`GetRendererTexture`) and
//! `src/render/Context.cpp` (`FlushOffscreenRenderers`); zlib license, notice in the header
//! copy. Altered: written in Rust; the usage of a texture handed in raw is assumed (below).

use core::ffi::c_int;
use core::ptr::{NonNull, null_mut};

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM, SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM_SRGB,
    SDL_GPU_TEXTUREFORMAT_INVALID, SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
    SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUBufferUsageFlags, SDL_GPUCommandBuffer, SDL_GPUTexture,
    SDL_GetGPUTextureFormatFromPixelFormat,
};
use knorke_gpu::sys::pixels::{SDL_COLORSPACE_SRGB_LINEAR, SDL_PixelFormat};
use knorke_gpu::sys::properties::{SDL_GetNumberProperty, SDL_GetPointerProperty};
use knorke_gpu::sys::render::{
    SDL_GetRenderWindow, SDL_GetRendererFromTexture, SDL_GetRendererProperties,
    SDL_GetTextureProperties, SDL_GetTextureSize, SDL_PROP_RENDERER_GPU_DEVICE_POINTER,
    SDL_PROP_RENDERER_OUTPUT_COLORSPACE_NUMBER, SDL_PROP_TEXTURE_ACCESS_NUMBER,
    SDL_PROP_TEXTURE_FORMAT_NUMBER, SDL_PROP_TEXTURE_GPU_TEXTURE_POINTER, SDL_RenderPresent,
    SDL_Renderer, SDL_TEXTUREACCESS_TARGET,
};
use knorke_gpu::{CommandBuffer, Device, Texture, TextureDesc, TextureRef, UploadBuffer};
use knorke_types::{Diagnostic, DiagnosticCode};

use crate::context::{ChiContext, context};
use crate::ffi::ChiTexture;
use crate::{fail, fail_with, guard};

/// A `CHI_Texture` that cannot be used: both or no pointer where one is needed, a renderer
/// texture of another device or renderer kind, zero size.
pub(crate) const BAD_TEXTURE: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.texture");
/// A streaming texture whose context is gone, or an upload with a bad pitch or command buffer.
pub(crate) const BAD_STREAM: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.stream");

/// What a frame texture is for; decides the usage assumed for a raw GPU texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// Sampled (scene, buffers).
    Input,
    /// Drawn into.
    Target,
}

fn bad(name: &str, what: &str) -> Diagnostic {
    Diagnostic::error(BAD_TEXTURE, format!("{name}: {what}"))
}

/// `t` as a view, `None` if it is empty.
///
/// A raw GPU texture carries no usage, so it is assumed to have what its role needs (the
/// contract of `Chiaro.h`: scene and buffers SAMPLER, the target COLOR_TARGET); a renderer
/// texture's usage is read from SDL.
pub(crate) fn resolve<'a>(
    device: &'a Device,
    t: &ChiTexture,
    role: Role,
    name: &str,
) -> Result<Option<TextureRef<'a>>, Diagnostic> {
    if t.is_empty() {
        return Ok(None);
    }
    if !t.texture.is_null() && !t.renderer_texture.is_null() {
        return Err(bad(name, "has both texture and renderer_texture; set one"));
    }
    let (raw, desc) = if t.renderer_texture.is_null() {
        let usage = match role {
            Role::Input => SDL_GPU_TEXTUREUSAGE_SAMPLER,
            Role::Target => SDL_GPU_TEXTUREUSAGE_COLOR_TARGET | SDL_GPU_TEXTUREUSAGE_SAMPLER,
        };
        let desc = TextureDesc::new(t.width, t.height, t.format, usage);
        (t.texture, desc)
    } else {
        renderer_texture(device, t.renderer_texture, name)?
    };
    let raw = NonNull::new(raw).ok_or_else(|| bad(name, "has no GPU texture"))?;
    if desc.width == 0 || desc.height == 0 || desc.format == SDL_GPU_TEXTUREFORMAT_INVALID {
        return Err(bad(name, "has zero size or no format"));
    }
    // SAFETY: a live texture of the context's device for the call (contract point 4; a
    // renderer texture's device was compared above), described by what it was created with
    // as far as SDL tells (renderer textures) or the caller says (raw ones).
    Ok(Some(unsafe { TextureRef::from_raw(device, raw, desc) }))
}

/// The GPU texture of a GPU renderer's texture (`GetRendererTexture` of Chiaro).
fn renderer_texture(
    device: &Device,
    rt: *mut knorke_gpu::sys::render::SDL_Texture,
    name: &str,
) -> Result<(*mut SDL_GPUTexture, TextureDesc), Diagnostic> {
    // SAFETY: a live renderer texture (contract point 4); the property calls only read.
    unsafe {
        let props = SDL_GetTextureProperties(rt);
        let gpu = SDL_GetPointerProperty(props, SDL_PROP_TEXTURE_GPU_TEXTURE_POINTER, null_mut())
            .cast::<SDL_GPUTexture>();
        if gpu.is_null() {
            return Err(bad(
                name,
                "the renderer texture does not belong to a GPU renderer (SDL_CreateGPURenderer)",
            ));
        }
        let renderer_props = SDL_GetRendererProperties(SDL_GetRendererFromTexture(rt));
        let renderer_device = SDL_GetPointerProperty(
            renderer_props,
            SDL_PROP_RENDERER_GPU_DEVICE_POINTER,
            null_mut(),
        );
        if renderer_device.cast() != device.as_ptr() {
            return Err(bad(
                name,
                "the renderer texture belongs to a GPU renderer on another device",
            ));
        }
        let pixel = SDL_PixelFormat(
            SDL_GetNumberProperty(props, SDL_PROP_TEXTURE_FORMAT_NUMBER, 0) as c_int,
        );
        let mut format = SDL_GetGPUTextureFormatFromPixelFormat(pixel);
        // A GPU renderer with a linear output creates 8-bit RGBA/BGRA textures in the *_SRGB
        // variant (SDL_render_gpu.c, GPU_CreateTexture).
        let linear = SDL_GetNumberProperty(
            renderer_props,
            SDL_PROP_RENDERER_OUTPUT_COLORSPACE_NUMBER,
            0,
        ) == i64::from(SDL_COLORSPACE_SRGB_LINEAR.0);
        if linear {
            if format == SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM {
                format = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB;
            } else if format == SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM {
                format = SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM_SRGB;
            }
        }
        let target = SDL_GetNumberProperty(props, SDL_PROP_TEXTURE_ACCESS_NUMBER, 0)
            == i64::from(SDL_TEXTUREACCESS_TARGET.0);
        let usage = if target {
            SDL_GPU_TEXTUREUSAGE_SAMPLER | SDL_GPU_TEXTUREUSAGE_COLOR_TARGET
        } else {
            SDL_GPU_TEXTUREUSAGE_SAMPLER
        };
        let (mut w, mut h) = (0.0f32, 0.0f32);
        SDL_GetTextureSize(rt, &mut w, &mut h);
        Ok((gpu, TextureDesc::new(w as u32, h as u32, format, usage)))
    }
}

/// Submits what offscreen GPU renderers drew into the frame's renderer textures
/// (`SDL_RenderPresent`, once per renderer), before the host submits the light's command
/// buffer, so the textures hold this frame. Renderers on a window are left alone: presenting
/// them would show the window.
pub(crate) fn flush_offscreen(textures: &[&ChiTexture; 8]) -> Result<(), Diagnostic> {
    let mut flushed: [*mut SDL_Renderer; 8] = [null_mut(); 8];
    let mut n = 0;
    for t in textures {
        if t.renderer_texture.is_null() {
            continue;
        }
        // SAFETY: a live renderer texture (contract point 4).
        let r = unsafe { SDL_GetRendererFromTexture(t.renderer_texture) };
        // SAFETY: `r` is NULL-checked; a live renderer.
        if r.is_null() || flushed[..n].contains(&r) || !unsafe { SDL_GetRenderWindow(r) }.is_null()
        {
            continue;
        }
        flushed[n] = r;
        n += 1;
        // SAFETY: a live renderer of this thread (contract point 5).
        if !unsafe { SDL_RenderPresent(r) } {
            return Err(Diagnostic::error(
                BAD_TEXTURE,
                format!(
                    "submitting the renderer's drawing (SDL_RenderPresent) failed: {}",
                    sdl_error()
                ),
            ));
        }
    }
    Ok(())
}

fn sdl_error() -> String {
    // SAFETY: SDL_GetError returns a NUL-terminated string valid until the next SDL call.
    unsafe { core::ffi::CStr::from_ptr(knorke_gpu::sys::error::SDL_GetError()) }
        .to_string_lossy()
        .into_owned()
}

/// `CHI_StreamingTexture`: an `R8G8B8A8_UNORM` texture filled from CPU pixels, with a cycled
/// upload buffer. Owned by the application; loses its GPU objects with its context.
#[derive(Debug)]
pub struct ChiStreamingTexture {
    context: *mut ChiContext,
    gpu: Option<(Texture<'static>, UploadBuffer<'static>)>,
    width: u32,
    height: u32,
}

impl ChiStreamingTexture {
    /// Drops the GPU objects (the context goes).
    pub(crate) fn release(&mut self) {
        self.gpu = None;
        self.context = null_mut();
    }

    fn upload(
        &mut self,
        cmd: NonNull<SDL_GPUCommandBuffer>,
        pixels: *const u8,
        pitch: c_int,
    ) -> Result<(), Diagnostic> {
        let (Some((texture, upload)), false) = (self.gpu.as_mut(), self.context.is_null()) else {
            return Err(Diagnostic::error(BAD_STREAM, "the context is gone"));
        };
        let row = self.width as usize * 4;
        let pitch = usize::try_from(pitch)
            .ok()
            .filter(|&p| p >= row)
            .ok_or_else(|| {
                Diagnostic::error(
                    BAD_STREAM,
                    format!("pitch {pitch} is below width * 4 = {row}"),
                )
            })?;
        {
            let mut mapped = upload.map()?;
            let dst = mapped.bytes();
            for y in 0..self.height as usize {
                // SAFETY: `height` rows of `pitch` bytes, each with `row` pixels bytes
                // (contract point 2, pitch checked above).
                let src = unsafe { core::slice::from_raw_parts(pixels.add(y * pitch), row) };
                dst[y * row..(y + 1) * row].copy_from_slice(src);
            }
        }
        // SAFETY: `context` is non-null while the texture has GPU objects (cleared together).
        let device = unsafe { &*(*self.context).device };
        // SAFETY: a live command buffer of the context's device outside any pass (contract
        // point 4); the wrapper neither submits nor cancels it.
        let mut cmd = unsafe { CommandBuffer::from_raw(device, cmd) };
        let mut pass = cmd.copy_pass()?;
        // Cycling: an earlier frame still reading the texture keeps its contents.
        pass.upload_to_texture(upload, texture.texture_ref(), true)
    }
}

pub(crate) unsafe extern "C" fn create_streaming_texture(
    context: *mut ChiContext,
    width: u32,
    height: u32,
) -> *mut ChiStreamingTexture {
    // SAFETY: contract point 1.
    let Some(c) = (unsafe { self::context(context, "CHI_CreateStreamingTexture") }) else {
        return null_mut();
    };
    guard(null_mut(), || {
        let made = (|| {
            let gpu = c.gpu();
            let desc = TextureDesc::new(
                width,
                height,
                SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
                SDL_GPU_TEXTUREUSAGE_SAMPLER,
            );
            let texture = Texture::new(gpu, desc)?;
            let bytes = u64::from(width) * u64::from(height) * 4;
            let mut upload = UploadBuffer::new(
                gpu,
                SDL_GPUBufferUsageFlags(0),
                u32::try_from(bytes).unwrap_or(u32::MAX),
                "streaming texture",
            );
            upload.reserve(bytes)?;
            Ok::<_, Diagnostic>((texture, upload))
        })();
        match made {
            Ok(gpu) => {
                let s = Box::into_raw(Box::new(ChiStreamingTexture {
                    context,
                    gpu: Some(gpu),
                    width,
                    height,
                }));
                c.streams.push(s);
                s
            }
            Err(d) => {
                fail_with(&d);
                null_mut()
            }
        }
    })
}

pub(crate) unsafe extern "C" fn upload_streaming_texture(
    texture: *mut ChiStreamingTexture,
    cmd: *mut SDL_GPUCommandBuffer,
    pixels: *const core::ffi::c_void,
    pitch: c_int,
) -> bool {
    let (false, Some(cmd), false) = (texture.is_null(), NonNull::new(cmd), pixels.is_null()) else {
        return fail("CHI_UploadStreamingTexture: texture, cmdbuf and pixels must not be NULL");
    };
    // SAFETY: a live streaming texture, used by this call only (contract points 1, 5).
    let t = unsafe { &mut *texture };
    guard(false, || crate::ok(t.upload(cmd, pixels.cast(), pitch)))
}

pub(crate) unsafe extern "C" fn from_stream(texture: *const ChiStreamingTexture) -> ChiTexture {
    if texture.is_null() {
        fail("CHI_FromStream: texture is NULL");
        return ChiTexture::default();
    }
    // SAFETY: a live streaming texture (contract point 1).
    let t = unsafe { &*texture };
    match &t.gpu {
        Some((texture, _)) => ChiTexture {
            texture: texture.texture_ref().as_ptr(),
            format: SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
            width: t.width,
            height: t.height,
            ..ChiTexture::default()
        },
        None => {
            fail("CHI_FromStream: the context of the texture is gone");
            ChiTexture::default()
        }
    }
}

pub(crate) unsafe extern "C" fn destroy_streaming_texture(texture: *mut ChiStreamingTexture) {
    if texture.is_null() {
        return;
    }
    guard((), || {
        // SAFETY: from `Box::into_raw` in `create_streaming_texture`, destroyed once
        // (contract point 1).
        let t = unsafe { Box::from_raw(texture) };
        if !t.context.is_null() {
            // SAFETY: a texture with a context is in that live context's list (contract 5).
            unsafe { (*t.context).streams.retain(|&s| s != texture) };
        }
    });
}

pub(crate) unsafe extern "C" fn from_renderer(
    texture: *mut knorke_gpu::sys::render::SDL_Texture,
) -> ChiTexture {
    ChiTexture {
        renderer_texture: texture,
        ..ChiTexture::default()
    }
}

pub(crate) unsafe extern "C" fn from_gpu(
    texture: *mut SDL_GPUTexture,
    format: knorke_gpu::sys::gpu::SDL_GPUTextureFormat,
    width: u32,
    height: u32,
) -> ChiTexture {
    ChiTexture {
        texture,
        format,
        width,
        height,
        ..ChiTexture::default()
    }
}
