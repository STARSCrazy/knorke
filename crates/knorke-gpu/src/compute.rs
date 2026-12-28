//! A one-dimensional compute kernel. Read-only inputs, one cycled output and one uniform.
//! The caller owns the buffers and chooses when to submit the command buffer.

use crate::{
    BufferRef, CommandBuffer, Gpu, GpuHandle, RECORD_FAILED, RECORD_USAGE, RECORD_WRONG_DEVICE,
    ShaderLibrary, handle::sdl_error, kpak::Stage, sdl_shader_format,
};
use knorke_types::Diagnostic;
use sdl3_sys::gpu::*;
use std::ffi::CString;
use std::rc::Rc;

/// Device-only storage. Unlike an upload buffer it has no equally large staging allocation.
#[derive(Debug)]
pub struct Storage<'d> {
    handle: GpuHandle<'d, SDL_GPUBuffer>,
    usage: SDL_GPUBufferUsageFlags,
    bytes: u32,
}

impl<'d> Storage<'d> {
    /// A graphics storage buffer populated by partial copies.
    pub fn graphics(gpu: Gpu<'d>, bytes: u32) -> Result<Self, Diagnostic> {
        Self::new(gpu, bytes, SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ)
    }
    /// Intermediate data written and read by separate compute passes.
    pub fn compute(gpu: Gpu<'d>, bytes: u32) -> Result<Self, Diagnostic> {
        Self::new(
            gpu,
            bytes,
            SDL_GPUBufferUsageFlags(
                SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ.0
                    | SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE.0,
            ),
        )
    }
    /// A table a compute pass writes whole; graphics programs and later compute passes read it.
    pub fn computed(gpu: Gpu<'d>, bytes: u32) -> Result<Self, Diagnostic> {
        Self::new(
            gpu,
            bytes,
            SDL_GPUBufferUsageFlags(
                SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE.0
                    | SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ.0
                    | SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ.0,
            ),
        )
    }
    /// Tightly packed, compute-generated indexed draw commands.
    pub fn indirect(gpu: Gpu<'d>, count: u32) -> Result<Self, Diagnostic> {
        Self::new(
            gpu,
            count
                .checked_mul(20)
                .and_then(|b| b.checked_next_multiple_of(16))
                .unwrap_or(0),
            SDL_GPUBufferUsageFlags(
                SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE.0 | SDL_GPU_BUFFERUSAGE_INDIRECT.0,
            ),
        )
    }
    fn new(gpu: Gpu<'d>, bytes: u32, usage: SDL_GPUBufferUsageFlags) -> Result<Self, Diagnostic> {
        if bytes == 0 || !bytes.is_multiple_of(16) {
            return Err(Diagnostic::error(
                RECORD_USAGE,
                "storage needs a positive multiple of 16 bytes",
            ));
        }
        let info = SDL_GPUBufferCreateInfo {
            usage,
            size: bytes,
            ..Default::default()
        };
        // SAFETY: device is live, info initialized, new buffer transferred once to the handle.
        let handle =
            unsafe { GpuHandle::from_raw(gpu, SDL_CreateGPUBuffer(gpu.device().as_ptr(), &info)) }
                .ok_or_else(|| Diagnostic::error(RECORD_FAILED, sdl_error()))?;
        Ok(Self {
            handle,
            usage,
            bytes,
        })
    }
    /// Borrow for a copy, compute or render pass.
    pub fn buffer(&self) -> BufferRef<'_> {
        BufferRef::of_handle(&self.handle, self.usage, self.bytes)
    }
}

/// Read-only resources of a 64-thread compute pass.
#[derive(Clone, Copy, Debug)]
pub enum ComputeInput<'a> {
    /// One or two buffers in shader order.
    Buffers(&'a [BufferRef<'a>]),
    /// One sampled texture.
    Sampled(crate::TextureRef<'a>, crate::SamplerRef<'a>),
}

/// A compute shader with one output and uniform, 64 threads per group. A clone is the same program.
#[derive(Clone, Debug)]
pub struct Compute64<'d>(Rc<GpuHandle<'d, SDL_GPUComputePipeline>>, u16, u16);

impl<'d> Compute64<'d> {
    /// Load from the same shader packs as the graphics pipeline. The library builds it on the first
    /// call and hands out the same one from then on.
    pub fn new(shaders: &ShaderLibrary<'d>, name: &str) -> Result<Self, Diagnostic> {
        let mut built = shaders.kernels.borrow_mut();
        if let Some((_, kernel)) = built.iter().find(|(n, _)| n == name) {
            return Ok(kernel.clone());
        }
        let kernel = Self::build(shaders, name)?;
        built.push((name.to_owned(), kernel.clone()));
        Ok(kernel)
    }

    fn build(shaders: &ShaderLibrary<'d>, name: &str) -> Result<Self, Diagnostic> {
        let p = shaders.packs().get(name)?;
        let r = p.reflection;
        if p.stage != Stage::Compute
            || r.storage_textures != 0
            || r.uniform_buffers != 1
            || !matches!((r.samplers, r.storage_buffers), (1, 0) | (0, 1..=2))
        {
            return Err(Diagnostic::error(
                RECORD_USAGE,
                "expected a sampled texture or one or two buffers and one uniform",
            ));
        }
        let entry = CString::new(p.entry_point)
            .map_err(|_| Diagnostic::error(RECORD_USAGE, "invalid compute entry point"))?;
        let info = SDL_GPUComputePipelineCreateInfo {
            code_size: p.code.len(),
            code: p.code.as_ptr(),
            entrypoint: entry.as_ptr(),
            format: sdl_shader_format(shaders.format()),
            num_samplers: r.samplers.into(),
            num_readonly_storage_buffers: r.storage_buffers.into(),
            num_readwrite_storage_buffers: 1,
            num_uniform_buffers: 1,
            threadcount_x: 64,
            threadcount_y: 1,
            threadcount_z: 1,
            ..Default::default()
        };
        let gpu = shaders.gpu();
        // SAFETY: shader bytes and entry live through creation; handle owns the new object.
        unsafe {
            GpuHandle::from_raw(
                gpu,
                SDL_CreateGPUComputePipeline(gpu.device().as_ptr(), &info),
            )
        }
        .map(|h| Self(Rc::new(h), r.samplers, r.storage_buffers))
        .ok_or_else(|| Diagnostic::error(RECORD_FAILED, sdl_error()))
    }

    /// The shader must guard the last group and write one 20-byte command per item.
    pub fn dispatch(
        &self,
        cmd: &mut CommandBuffer<'d>,
        input: BufferRef<'_>,
        output: BufferRef<'_>,
        uniform: &[u8],
        items: u32,
    ) -> Result<(), Diagnostic> {
        if items > output.size() / 20 {
            return Err(Diagnostic::error(RECORD_USAGE, "indirect output too small"));
        }
        self.run(
            cmd,
            ComputeInput::Buffers(&[input]),
            output,
            uniform,
            items.div_ceil(64),
        )
    }

    /// Dispatch whole groups. The caller must match the shader's buffer sizes,
    /// group count and uniform layout, including bounds checks in the kernel.
    pub fn run(
        &self,
        cmd: &mut CommandBuffer<'d>,
        input: ComputeInput<'_>,
        output: BufferRef<'_>,
        uniform: &[u8],
        groups: u32,
    ) -> Result<(), Diagnostic> {
        let device = cmd.device().as_ptr();
        let mut buffers = [std::ptr::null_mut(); 2];
        let mut binding = SDL_GPUTextureSamplerBinding::default();
        let valid = match input {
            ComputeInput::Buffers(b) if self.1 == 0 && b.len() == usize::from(self.2) => {
                for (slot, v) in buffers.iter_mut().zip(b) {
                    *slot = v.as_ptr();
                }
                b.iter().all(|v| {
                    v.device_ptr() == device
                        && v.usage().0 & SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ.0 != 0
                        && v.as_ptr() != output.as_ptr()
                })
            }
            ComputeInput::Sampled(t, s) if self.1 == 1 => {
                binding.texture = t.as_ptr();
                binding.sampler = s.as_ptr();
                t.device_ptr() == device
                    && s.device_ptr() == device
                    && t.desc().usage.0 & SDL_GPU_TEXTUREUSAGE_SAMPLER.0 != 0
            }
            _ => false,
        };
        if self.0.gpu().device().as_ptr() != device || output.device_ptr() != device {
            return Err(Diagnostic::error(
                RECORD_WRONG_DEVICE,
                "compute resources belong to another device",
            ));
        }

        if !(1..=65535).contains(&groups)
            || !valid
            || uniform.is_empty()
            || uniform.len() > 16384
            || !uniform.len().is_multiple_of(16)
            || output.usage().0 & SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE.0 == 0
        {
            return Err(Diagnostic::error(
                RECORD_USAGE,
                "invalid compute buffers, uniform or dispatch size",
            ));
        }
        let write = SDL_GPUStorageBufferReadWriteBinding {
            buffer: output.as_ptr(),
            cycle: true,
            ..Default::default()
        };
        // SAFETY: unique command buffer borrow, checked device, buffer usages and counts.
        // No other pass is open and this pass ends before returning.
        unsafe {
            let pass = SDL_BeginGPUComputePass(cmd.as_ptr(), std::ptr::null(), 0, &write, 1);
            if pass.is_null() {
                return Err(Diagnostic::error(RECORD_FAILED, sdl_error()));
            }
            SDL_BindGPUComputePipeline(pass, self.0.as_ptr());
            if self.1 == 1 {
                SDL_BindGPUComputeSamplers(pass, 0, &binding, 1);
            } else {
                SDL_BindGPUComputeStorageBuffers(pass, 0, buffers.as_ptr(), self.2.into());
            }
            SDL_PushGPUComputeUniformData(
                cmd.as_ptr(),
                0,
                uniform.as_ptr().cast(),
                uniform.len() as u32,
            );
            SDL_DispatchGPUCompute(pass, groups, 1, 1);
            SDL_EndGPUComputePass(pass);
        }
        Ok(())
    }
}
