//! The GPU 3D renderer (`knorke-render3d`) in the image tests: one frame into a linear HDR
//! target, read back and encoded to sRGB on the CPU, so a comparison with the CPU picture
//! measures the raster alone. Used by `gpu_scene3d_parity.rs` and the golden check in
//! `images.rs`.

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture};
use knorke_gpu::{CommandBuffer, Gpu, Texture};
use knorke_integration::pixel::LitRenderer;
use knorke_math::linear_to_srgb;
use knorke_render::renderer::Options;
use knorke_render3d::{Fog, Frame3d, Options3d, Outlines, Renderer3d};

/// The GPU settings of the CPU's `options`.
pub(crate) fn options3d(o: &Options) -> Options3d {
    Options3d {
        lighting: o.lighting,
        light_levels: o.light_levels,
        background: o.background,
        draw_distance: o.draw_distance,
        texture_lod: o.texture_lod,
        lod_bias: o.lod_bias,
        lod_dither: o.lod_dither,
        face_lod: o.face_lod,
        fog: Fog {
            start: o.fog_start,
            end: o.fog_end,
            min: o.fog_min,
            color: o.fog_color,
        },
        sun_dir: o.sun_dir,
        sun_strength: o.sun_strength,
        quantize: o.quantize,
        dither: o.dither,
        dither_strength: o.dither_strength,
        outlines: o.outlines.then_some(Outlines {
            depth: o.outline_depth,
            normal: o.outline_normal,
            color: o.outline_color,
            mix: o.outline_mix,
        }),
        ..Options3d::default()
    }
}

/// The GPU settings of a lit renderer: its renderer's with its sky gradient and grade, and the
/// sun shadow box as the light pass gets it (`light_frame` sets `shadow_half` from the renderer).
pub(crate) fn lit_options3d(r: &LitRenderer) -> Options3d {
    let o = &r.options;
    Options3d {
        shadow_res: o.shadow_res as u32,
        shadow_half: r.shadow_half(),
        shadow_bias: o.shadow_bias,
        point_shadow_res: o.point_shadow_res as u32,
        shadow_soft: o.shadow_soft,
        point_shadow_soft: o.point_shadow_soft,
        shadow_stipple: o.shadow_stipple,
        look: r.look(),
        ..options3d(&o.render())
    }
}

/// A `w` x `h` RGBA16F target the renderer draws into and the post pass can sample.
pub(crate) fn hdr_target(gpu: Gpu<'_>, w: usize, h: usize) -> Texture<'_> {
    let usage = SDL_GPUTextureUsageFlags(
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
    );
    texture(
        gpu,
        (w as u32, h as u32),
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        usage,
        None,
    )
}

/// RGBA16F linear to RGBA8 sRGB, alpha 255 (the CPU picture has no alpha).
pub(crate) fn encode(hdr: &[u8]) -> Vec<u8> {
    hdr.as_chunks::<8>()
        .0
        .iter()
        .flat_map(|px| {
            let c = |i: usize| {
                let v = half_to_f32(u16::from_le_bytes([px[2 * i], px[2 * i + 1]]));
                (linear_to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u8
            };
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

/// Draws `frame` into `target` (prepare, record, submit and wait); the picture stays there.
pub(crate) fn draw_hdr<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    frame: &Frame3d,
    target: &Texture<'d>,
) {
    r.prepare(frame, target.texture_ref()).expect("prepare");
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    r.record(&mut cmd, target.texture_ref()).expect("record");
    cmd.submit_and_wait().unwrap();
}

/// [`draw_hdr`], then the picture read back and [`encode`]d.
pub(crate) fn draw<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    frame: &Frame3d,
    target: &Texture<'d>,
) -> Vec<u8> {
    draw_hdr(gpu, r, frame, target);
    encode(&read_texture(gpu, target.texture_ref()))
}
