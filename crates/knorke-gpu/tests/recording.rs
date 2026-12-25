//! The safe recording API (P1b) against a real SDL_GPU device, with the committed test
//! packs. Every test skips when no GPU device can be created. No `unsafe`: the host side
//! runs on `CommandBuffer`, `Texture`, `UploadBuffer` and `DownloadBuffer` as well.
#![cfg(feature = "sdl")]

use std::path::PathBuf;

use knorke_gpu::sys::gpu::{
    SDL_GPU_COMPAREOP_GREATER, SDL_GPU_COMPAREOP_LESS, SDL_GPU_TEXTUREFORMAT_D32_FLOAT,
    SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
    SDL_GPU_TEXTUREUSAGE_COLOR_TARGET, SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUBufferUsageFlags,
    SDL_GPUTextureUsageFlags,
};
use knorke_gpu::test_support::{any_device, read_texture, upload_pixels};
use knorke_gpu::{
    BINDING_MISMATCH, Bindings, Blend, ColorTarget, CommandBuffer, Cull, DepthState, DepthTarget,
    DownloadBuffer, Filter, Gpu, LiveCounter, Load, PipelineCache, ProgramDesc, RECORD_NOT_BOUND,
    RECORD_OUT_OF_RANGE, RECORD_TARGET_MISMATCH, RECORD_USAGE, SamplerBinding, Samplers,
    ShaderLibrary, StageBindings, Texture, TextureDesc, TextureRegion, UploadBuffer,
    device_formats, preferred_format,
};

const RGBA8: knorke_gpu::sys::gpu::SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM;

#[test]
fn upload_and_download_round_trip() {
    let Some(device) = any_device() else { return };
    let counter = LiveCounter::new();
    {
        let gpu = Gpu::new(&device, &counter);
        let desc = TextureDesc::new(4, 2, RGBA8, SDL_GPU_TEXTUREUSAGE_SAMPLER);
        let texture = Texture::new(gpu, desc).unwrap();
        assert_eq!(desc.bytes(), 32);
        let pixels: Vec<u8> = (0..32).collect();
        upload_pixels(gpu, &texture, &pixels);
        assert_eq!(read_texture(gpu, texture.texture_ref()), pixels);

        // Too small a download buffer is refused before anything is recorded.
        let small = DownloadBuffer::new(gpu, 16).unwrap();
        let mut cmd = CommandBuffer::acquire(&device).unwrap();
        let e = cmd
            .copy_pass()
            .unwrap()
            .download_texture(texture.texture_ref(), &small)
            .unwrap_err();
        assert_eq!(e.code, RECORD_OUT_OF_RANGE);
        // Dropped without submit: cancelled.
    }
    assert_eq!(counter.live(), 0);
}

#[test]
fn partial_texture_upload_writes_only_its_region() {
    let Some(device) = any_device() else { return };
    let counter = LiveCounter::new();
    {
        let gpu = Gpu::new(&device, &counter);
        let desc = TextureDesc::new(4, 4, RGBA8, SDL_GPU_TEXTUREUSAGE_SAMPLER);
        let texture = Texture::new(gpu, desc).unwrap();
        upload_pixels(gpu, &texture, &[7; 64]);

        // 2x2 texels staged at byte offset 512 (the alignment D3D12 wants), into (1, 2).
        let mut up = UploadBuffer::new(gpu, SDL_GPUBufferUsageFlags(0), 1024, "cells");
        up.reserve(1024).unwrap();
        let patch: Vec<u8> = (100..116).collect();
        up.map().unwrap().bytes()[512..528].copy_from_slice(&patch);
        let region = TextureRegion {
            x: 1,
            y: 2,
            width: 2,
            height: 2,
        };
        let mut cmd = CommandBuffer::acquire(&device).unwrap();
        {
            let mut copy = cmd.copy_pass().unwrap();
            // Outside the texture, or beyond the staged bytes: refused, nothing recorded.
            let outside = TextureRegion { x: 3, ..region };
            let e = copy
                .upload_to_texture_region(&up, 512, texture.texture_ref(), outside, false)
                .unwrap_err();
            assert_eq!(e.code, RECORD_OUT_OF_RANGE);
            let e = copy
                .upload_to_texture_region(&up, 1020, texture.texture_ref(), region, false)
                .unwrap_err();
            assert_eq!(e.code, RECORD_OUT_OF_RANGE);
            copy.upload_to_texture_region(&up, 512, texture.texture_ref(), region, false)
                .unwrap();
        }
        cmd.submit_and_wait().unwrap();

        let got = read_texture(gpu, texture.texture_ref());
        let mut want = vec![7u8; 64];
        for row in 0..2usize {
            let dst = ((2 + row) * 4 + 1) * 4;
            want[dst..dst + 8].copy_from_slice(&patch[row * 8..row * 8 + 8]);
        }
        assert_eq!(got, want);
    }
    assert_eq!(counter.live(), 0);
}

#[test]
fn a_blit_to_half_the_size_takes_the_mean_of_four() {
    let Some(device) = any_device() else { return };
    let counter = LiveCounter::new();
    {
        let gpu = Gpu::new(&device, &counter);
        let usage = SDL_GPUTextureUsageFlags(
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
        );
        let new =
            |size, usage| Texture::new(gpu, TextureDesc::new(size, size, RGBA8, usage)).unwrap();
        let (large, small) = (new(4, usage), new(2, usage));
        let only_read = new(2, SDL_GPU_TEXTUREUSAGE_SAMPLER);
        // the four texels of each block: 0, 40, 80 and 120, plus 10 per block
        let value = |x: usize, y: usize| 40 * (x % 2) + 80 * (y % 2) + 10 * (x / 2) + 20 * (y / 2);
        let pixels: Vec<u8> = (0..16)
            .flat_map(|i| [value(i % 4, i / 4) as u8; 4])
            .collect();
        upload_pixels(gpu, &large, &pixels);
        let mut cmd = CommandBuffer::acquire(&device).unwrap();
        for (from, to) in [(&large, &only_read), (&small, &small)] {
            let e = cmd.blit(from.texture_ref(), to.texture_ref()).unwrap_err();
            assert_eq!(e.code, RECORD_USAGE);
        }
        cmd.blit(large.texture_ref(), small.texture_ref()).unwrap();
        cmd.submit_and_wait().unwrap();
        let got = read_texture(gpu, small.texture_ref());
        for (texel, want) in got.as_chunks::<4>().0.iter().zip([60u8, 70, 80, 90]) {
            assert!(texel.iter().all(|c| c.abs_diff(want) <= 1), "{got:?}");
        }

        // over one corner of the large one, and no further
        let mut cmd = CommandBuffer::acquire(&device).unwrap();
        let (from, to) = (small.texture_ref(), large.texture_ref());
        assert_eq!(
            cmd.blit_at(from, to, [3, 0]).unwrap_err().code,
            RECORD_USAGE
        );
        cmd.blit_at(from, to, [2, 1]).unwrap();
        cmd.submit_and_wait().unwrap();
        let after = read_texture(gpu, to);
        for (i, texel) in after.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 4, i / 4);
            let part = x >= 2 && (1..3).contains(&y);
            let want = if part {
                got[4 * (2 * (y - 1) + x - 2)]
            } else {
                value(x, y) as u8
            };
            assert!(texel[0].abs_diff(want) <= 1, "{x} {y}: {after:?}");
        }
    }
    assert_eq!(counter.live(), 0);
}

#[test]
fn texture_to_texture_copy_moves_a_region_between_textures() {
    let Some(device) = any_device() else { return };
    let counter = LiveCounter::new();
    {
        let gpu = Gpu::new(&device, &counter);
        let desc = TextureDesc::new(4, 4, RGBA8, SDL_GPU_TEXTUREUSAGE_SAMPLER);
        let src = Texture::new(gpu, desc).unwrap();
        let dst = Texture::new(gpu, desc).unwrap();
        let pixels: Vec<u8> = (0..64).collect();
        upload_pixels(gpu, &src, &pixels);
        upload_pixels(gpu, &dst, &[9; 64]);
        let other = Texture::new(
            gpu,
            TextureDesc::new(4, 4, SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, desc.usage),
        )
        .unwrap();

        let mut cmd = CommandBuffer::acquire(&device).unwrap();
        {
            let mut copy = cmd.copy_pass().unwrap();
            // Leaving either texture, or another format: refused, nothing recorded.
            let e = copy
                .copy_texture_region(
                    src.texture_ref(),
                    [2, 0],
                    dst.texture_ref(),
                    [0, 0],
                    [3, 1],
                    false,
                )
                .unwrap_err();
            assert_eq!(e.code, RECORD_OUT_OF_RANGE);
            let e = copy
                .copy_texture_region(
                    src.texture_ref(),
                    [0, 0],
                    dst.texture_ref(),
                    [0, 3],
                    [1, 2],
                    false,
                )
                .unwrap_err();
            assert_eq!(e.code, RECORD_OUT_OF_RANGE);
            let e = copy
                .copy_texture_region(
                    src.texture_ref(),
                    [0, 0],
                    other.texture_ref(),
                    [0, 0],
                    [1, 1],
                    false,
                )
                .unwrap_err();
            assert_eq!(e.code, RECORD_USAGE);
            // Texels (0..3, 1..3) of src to (1, 0) of dst.
            copy.copy_texture_region(
                src.texture_ref(),
                [0, 1],
                dst.texture_ref(),
                [1, 0],
                [3, 2],
                false,
            )
            .unwrap();
        }
        cmd.submit_and_wait().unwrap();

        let got = read_texture(gpu, dst.texture_ref());
        let mut want = vec![9u8; 64];
        for row in 0..2usize {
            for col in 0..3usize {
                let s = ((row + 1) * 4 + col) * 4;
                let d = (row * 4 + col + 1) * 4;
                want[d..d + 4].copy_from_slice(&pixels[s..s + 4]);
            }
        }
        assert_eq!(got, want);
    }
    assert_eq!(counter.live(), 0);
}

#[test]
fn render_pass_checks_pipeline_bindings_and_usage() {
    let Some(device) = any_device() else { return };
    let counter = LiveCounter::new();
    {
        let gpu = Gpu::new(&device, &counter);
        let format = preferred_format(device_formats(gpu)).unwrap();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(format.pack_file_name("test"));
        let mut lib = ShaderLibrary::load(gpu, &path).unwrap();
        // bloom_down.frag: one sampler, one uniform block of 16 bytes.
        let programs = [ProgramDesc::new(
            "fullscreen.vert",
            "bloom_down.frag",
            Blend::Opaque,
        )];
        let mut cache = PipelineCache::new(&lib, &programs).unwrap();
        cache.get(&mut lib, 0, RGBA8).unwrap();
        cache
            .get(&mut lib, 0, SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT)
            .unwrap();
        assert!(cache.pipeline(0, RGBA8).is_some());
        assert!(cache.pipeline(1, RGBA8).is_none());
        let samplers = Samplers::new(gpu).unwrap();

        let both = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET | SDL_GPU_TEXTUREUSAGE_SAMPLER;
        let target = Texture::new(gpu, TextureDesc::new(4, 4, RGBA8, both)).unwrap();
        let input = Texture::new(
            gpu,
            TextureDesc::new(4, 4, RGBA8, SDL_GPU_TEXTUREUSAGE_SAMPLER),
        )
        .unwrap();
        let target_only = Texture::new(
            gpu,
            TextureDesc::new(4, 4, RGBA8, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET),
        )
        .unwrap();
        upload_pixels(gpu, &input, &[0; 64]);

        let mut cmd = CommandBuffer::acquire(&device).unwrap();
        // A color target needs COLOR_TARGET usage.
        let e = cmd
            .render_pass(&[ColorTarget::new(input.texture_ref(), Load::DontCare)])
            .unwrap_err();
        assert_eq!(e.code, RECORD_USAGE);
        {
            let t = [ColorTarget::new(
                target.texture_ref(),
                Load::Clear([0.0; 4]),
            )];
            let mut pass = cmd.render_pass(&t).unwrap();
            assert_eq!(pass.draw_fullscreen().unwrap_err().code, RECORD_NOT_BOUND);
            let wrong = cache
                .pipeline(0, SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT)
                .unwrap();
            assert_eq!(
                pass.bind_pipeline(wrong).unwrap_err().code,
                RECORD_TARGET_MISMATCH
            );
            let pipeline = cache.pipeline(0, RGBA8).unwrap();
            let e = pass
                .bind_program(pipeline, &Bindings::default())
                .unwrap_err();
            assert_eq!(e.code, BINDING_MISMATCH);
            // Pipeline alone: the draw still lacks the sampler and the uniform.
            pass.bind_pipeline(pipeline).unwrap();
            assert_eq!(pass.draw_fullscreen().unwrap_err().code, RECORD_NOT_BOUND);
            let nearest = samplers.sampler(Filter::Nearest);
            let bad = [SamplerBinding::new(target_only.texture_ref(), nearest)];
            assert_eq!(
                pass.bind_fragment_samplers(0, &bad).unwrap_err().code,
                RECORD_USAGE
            );

            let good = [SamplerBinding::new(input.texture_ref(), nearest)];
            let params = [0u8; 16];
            let uniforms: [&[u8]; 1] = [&params];
            let b = Bindings {
                vertex: StageBindings::default(),
                fragment: StageBindings {
                    samplers: &good,
                    uniforms: &uniforms,
                    ..Default::default()
                },
            };
            pass.bind_program(pipeline, &b).unwrap();
            pass.draw_fullscreen().unwrap();
            // Typed uniform push: any Pod value.
            pass.push_fragment_uniform(0, &[0f32; 4]).unwrap();
            pass.draw_instanced(3, 1).unwrap();
        }
        cmd.submit_and_wait().unwrap();
    }
    assert_eq!(counter.live(), 0);
}

/// Depth test and culling decide what a draw leaves in the target. The fullscreen triangle
/// sits at depth 0 and is clockwise on screen (a back face); `bloom_down` over a white texture
/// writes alpha 1 where it draws, the target is cleared to alpha 0.
#[test]
fn depth_test_and_cull_decide_what_is_drawn() {
    let Some(device) = any_device() else { return };
    let counter = LiveCounter::new();
    {
        let gpu = Gpu::new(&device, &counter);
        let format = preferred_format(device_formats(gpu)).unwrap();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(format.pack_file_name("test"));
        let mut lib = ShaderLibrary::load(gpu, &path).unwrap();
        let d32 = SDL_GPU_TEXTUREFORMAT_D32_FLOAT;
        let depth = |compare, write| ProgramDesc {
            depth: Some(DepthState {
                format: d32,
                compare,
                write,
            }),
            ..ProgramDesc::new("fullscreen.vert", "bloom_down.frag", Blend::Opaque)
        };
        let cull = |cull| ProgramDesc {
            cull,
            ..ProgramDesc::new("fullscreen.vert", "bloom_down.frag", Blend::Opaque)
        };
        let programs = [
            depth(SDL_GPU_COMPAREOP_LESS, true),
            depth(SDL_GPU_COMPAREOP_GREATER, false),
            cull(Cull::None),
            cull(Cull::Back),
            cull(Cull::Front),
        ];
        let mut cache = PipelineCache::new(&lib, &programs).unwrap();
        for p in 0..programs.len() {
            cache.get(&mut lib, p, RGBA8).unwrap();
        }
        let samplers = Samplers::new(gpu).unwrap();
        let input = Texture::new(
            gpu,
            TextureDesc::new(4, 4, RGBA8, SDL_GPU_TEXTUREUSAGE_SAMPLER),
        )
        .unwrap();
        upload_pixels(gpu, &input, &[255; 64]);
        let both = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET | SDL_GPU_TEXTUREUSAGE_SAMPLER;
        let target = Texture::new(gpu, TextureDesc::new(4, 4, RGBA8, both)).unwrap();
        let zbuf = Texture::depth_target(gpu, 4, 4, d32).unwrap();
        // a colour format is no depth target
        let e = Texture::depth_target(gpu, 4, 4, RGBA8).unwrap_err();
        assert_eq!(e.code, knorke_gpu::TEXTURE_UNSUPPORTED);

        // Draws program `p` into a cleared target (with a depth target cleared to 0.5 when
        // `with_depth`) and returns whether any pixel was written.
        let drawn = |p: usize, with_depth: bool| -> Result<bool, knorke_types::Diagnostic> {
            let mut cmd = CommandBuffer::acquire(&device).unwrap();
            {
                let t = [ColorTarget::new(
                    target.texture_ref(),
                    Load::Clear([0.0; 4]),
                )];
                let mut pass = if with_depth {
                    let z = DepthTarget {
                        texture: zbuf.texture_ref(),
                        clear: Some(0.5),
                        store: false,
                    };
                    cmd.render_pass_with_depth(&t, z).unwrap()
                } else {
                    cmd.render_pass(&t).unwrap()
                };
                let good = [SamplerBinding::new(
                    input.texture_ref(),
                    samplers.sampler(Filter::Nearest),
                )];
                let params = [0u8; 16];
                let uniforms: [&[u8]; 1] = [&params];
                let b = Bindings {
                    vertex: StageBindings::default(),
                    fragment: StageBindings {
                        samplers: &good,
                        uniforms: &uniforms,
                        ..Default::default()
                    },
                };
                pass.bind_program(cache.pipeline(p, RGBA8).unwrap(), &b)?;
                pass.draw_fullscreen().unwrap();
            }
            cmd.submit_and_wait().unwrap();
            let px = read_texture(gpu, target.texture_ref());
            Ok(px.chunks(4).any(|c| c[3] != 0))
        };
        // depth 0 < 0.5 passes LESS, fails GREATER
        assert!(drawn(0, true).unwrap());
        assert!(!drawn(1, true).unwrap());
        // depth programs need a depth pass and plain programs a pass without depth
        assert_eq!(drawn(0, false).unwrap_err().code, RECORD_TARGET_MISMATCH);
        assert_eq!(drawn(2, true).unwrap_err().code, RECORD_TARGET_MISMATCH);
        // the clockwise triangle is a back face
        assert!(drawn(2, false).unwrap());
        assert!(!drawn(3, false).unwrap());
        assert!(drawn(4, false).unwrap());
    }
    assert_eq!(counter.live(), 0);
}
