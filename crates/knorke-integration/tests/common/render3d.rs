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
use knorke_math::linear_to_srgb;
use knorke_render3d::{Frame3d, Renderer3d};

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

/// With `KNORKE_LOOK` set, writes `picture` (RGBA8, `w` wide) to `target/look/<name>.png`, to be looked at.
#[allow(dead_code, reason = "not every test has a picture to show")]
pub(crate) fn look(name: &str, picture: &[u8], w: usize) {
    if std::env::var_os("KNORKE_LOOK").is_some() {
        let dir = knorke_gpu::test_support::workspace_root().join("target/look");
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (w as u32, (picture.len() / 4 / w) as u32);
        let path = dir.join(format!("{name}.png"));
        knorke_contract_tests::parity::save_png_rgba8(&path, picture, w, h);
    }
}
