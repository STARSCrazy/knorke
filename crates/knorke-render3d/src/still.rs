//! Pictures of the highest quality (Unreal: Movie Render Queue): the same moment drawn many times,
//! each time a little different, and their mean. For stills and films, not for play: a picture
//! costs as many frames as it has samples.
//!
//! ```ignore
//! let mut stills = Stills::new(gpu, packs)?;
//! stills.begin(width, height)?;
//! for k in 0..still.samples {
//!     let mut cmd = CommandBuffer::acquire(gpu.device())?;
//!     // move the scene to `time + still.time(k)` here, if it moves
//!     let frame = Frame3d { view: still.view(k, &view), time: time + still.time(k), ..frame };
//!     renderer.prepare(&frame, stills.picture()?)?;
//!     renderer.record(&mut cmd, stills.picture()?)?;
//!     stills.add(&mut cmd)?;
//!     cmd.submit()?; // a renderer keeps every frame's uploads until its commands are submitted
//! }
//! stills.mean(&mut cmd, target)?;
//! ```

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT,
    SDL_GPU_TEXTUREUSAGE_COLOR_TARGET, SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ,
    SDL_GPUTextureFormat, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::{
    Bindings, Blend, ColorTarget, CommandBuffer, Gpu, Load, PipelineCache, ProgramDesc,
    ProgramIndex, ShaderLibrary, ShaderPacks, StageBindings, Texture, TextureDesc, TextureRef,
};
use knorke_math::{Vec2, bytemuck};
use knorke_scene3d::view::View;
use knorke_types::Diagnostic;

use crate::renderer::not_prepared;

/// How the samples of a picture differ. The first is the frame itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Still {
    /// Pictures drawn for one. They shift by parts of a pixel, so edges and textures are smooth; the
    /// renderer places corners on sixteenths of a pixel, so more than 256 gain edges nothing.
    pub samples: u32,
    /// Radius of the lens in world units: what is not at `focus` blurs, and things out of focus
    /// show what stands behind their edge. 0 = all sharp. In place of `Options3d::focus`.
    pub aperture: f32,
    /// Distance along the view at which things are sharp.
    pub focus: f32,
    /// Seconds the shutter is open: what moves in them blurs, if the host moves the scene.
    pub shutter: f64,
}

impl Default for Still {
    /// Smooth edges, no blur.
    fn default() -> Self {
        Self {
            samples: 64,
            aperture: 0.0,
            focus: 1.0,
            shutter: 0.0,
        }
    }
}

/// `k` mirrored at the point in base `base`, 0..1 (van der Corput): any run of them is spread evenly.
fn spread(mut k: u32, base: u32) -> f32 {
    let (mut v, mut part) = (0.0, 1.0);
    while k > 0 {
        part /= base as f32;
        v += part * (k % base) as f32;
        k /= base;
    }
    v
}

impl Still {
    /// The view of sample `k`: `view` shifted by a part of a pixel and seen from another point of the lens.
    pub fn view(&self, k: u32, view: &View) -> View {
        // around the middle of the pixel, the first on it
        let shift = [2, 3].map(|base| {
            let v = spread(k, base);
            if v < 0.5 { v } else { v - 1.0 }
        });
        // a sunflower's seeds fill a disc evenly
        let r = self.aperture * (k as f32 / self.samples.max(1) as f32).sqrt();
        let (sin, cos) = (k as f32 * 2.399_963).sin_cos();
        let lens = Vec2::new(r * cos, r * sin);
        // what lies at the focus stays where it is in the picture
        let hold = view.focal / self.focus.max(view.near);
        let (x, y) = (shift[0] + lens.x * hold, shift[1] - lens.y * hold);
        View {
            eye: view.eye + view.right * lens.x + view.up * lens.y,
            cx: view.cx + x,
            cy: view.cy + y,
            tan_l: view.tan_l + x / view.focal,
            tan_r: view.tan_r - x / view.focal,
            tan_t: view.tan_t + y / view.focal,
            tan_b: view.tan_b - y / view.focal,
            ..*view
        }
    }

    /// Seconds after the shutter opens at which sample `k` is taken, below `shutter`; not in order.
    pub fn time(&self, k: u32) -> f64 {
        self.shutter * (f64::from(k) * 0.618_033_988_749_895).fract()
    }
}

const ADD: ProgramIndex = 0;
const MEAN: ProgramIndex = 1;
const PROGRAMS: [ProgramDesc; 2] = [
    ProgramDesc::new(
        "scene3d_backdrop.vert",
        "scene3d_still.frag",
        Blend::Additive,
    ),
    ProgramDesc::new("scene3d_backdrop.vert", "scene3d_still.frag", Blend::Opaque),
];

const PICTURE: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT;
const SUM: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT;

/// Takes the samples of a [`Still`] and gives their mean, summed up in 32-bit floats on the GPU. It
/// submits nothing and reads nothing back.
pub struct Stills<'d> {
    gpu: Gpu<'d>,
    shaders: ShaderLibrary<'d>,
    pipelines: PipelineCache<'d>,
    /// The sample being drawn and the sum of those before.
    maps: Option<[Texture<'d>; 2]>,
    count: u32,
}

impl<'d> Stills<'d> {
    /// Takes the packs a [`Renderer3d`](crate::Renderer3d) takes.
    pub fn new(gpu: Gpu<'d>, packs: ShaderPacks) -> Result<Self, Diagnostic> {
        let shaders = ShaderLibrary::from_packs(gpu, packs)?;
        Ok(Self {
            gpu,
            pipelines: PipelineCache::new(&shaders, &PROGRAMS)?,
            shaders,
            maps: None,
            count: 0,
        })
    }

    /// Starts a picture of `width` x `height`.
    pub fn begin(&mut self, width: u32, height: u32) -> Result<(), Diagnostic> {
        self.count = 0;
        self.pipelines.get(&mut self.shaders, ADD, SUM)?;
        let size = |m: &[Texture<'_>; 2]| (m[0].desc().width, m[0].desc().height);
        if self.maps.as_ref().map(size) == Some((width, height)) {
            return Ok(());
        }
        // the old ones go before the new ones come
        self.maps = None;
        let usage = SDL_GPUTextureUsageFlags(
            SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ.0,
        );
        let map = |format| Texture::new(self.gpu, TextureDesc::new(width, height, format, usage));
        self.maps = Some([map(PICTURE)?, map(SUM)?]);
        Ok(())
    }

    fn maps(&self) -> Result<&[Texture<'d>; 2], Diagnostic> {
        self.maps.as_ref().ok_or_else(|| not_prepared("a still"))
    }

    /// The target every sample is drawn into (linear HDR).
    pub fn picture(&self) -> Result<TextureRef<'_>, Diagnostic> {
        Ok(self.maps()?[0].texture_ref())
    }

    /// Adds what was drawn into [`picture`](Self::picture).
    pub fn add(&mut self, cmd: &mut CommandBuffer<'d>) -> Result<(), Diagnostic> {
        let [picture, sum] = self.maps()?;
        let load = if self.count == 0 {
            Load::Clear([0.0; 4])
        } else {
            Load::Load
        };
        self.cover(cmd, ADD, picture, 1, (sum.texture_ref(), load))?;
        self.count += 1;
        Ok(())
    }

    /// Writes the mean of the samples added since [`begin`](Self::begin) into `target`, of the same size. More can
    /// follow, so a picture can be watched as it gets better.
    pub fn mean(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        target: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        if self.count == 0 {
            return Err(not_prepared("a sample"));
        }
        self.pipelines
            .get(&mut self.shaders, MEAN, target.format())?;
        let [_, sum] = self.maps()?;
        self.cover(cmd, MEAN, sum, self.count, (target, Load::DontCare))
    }

    fn cover(
        &self,
        cmd: &mut CommandBuffer<'d>,
        program: ProgramIndex,
        from: &Texture<'d>,
        count: u32,
        (into, load): (TextureRef<'_>, Load),
    ) -> Result<(), Diagnostic> {
        let pipeline = self.pipelines.pipeline(program, into.format());
        let count = [count as f32, 0.0, 0.0, 0.0];
        let bindings = Bindings {
            fragment: StageBindings {
                storage_textures: &[from.texture_ref()],
                uniforms: &[bytemuck::bytes_of(&count)],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pass = cmd.render_pass(&[ColorTarget::new(into, load)])?;
        pass.bind_program(
            pipeline.ok_or_else(|| not_prepared("a pipeline"))?,
            &bindings,
        )?;
        pass.draw(3, 1, 0, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_math::Vec3;
    use knorke_scene3d::camera::Camera;

    #[test]
    fn samples_spread_over_pixel_lens_and_shutter() {
        let still = Still {
            samples: 64,
            aperture: 0.1,
            focus: 5.0,
            shutter: 0.02,
        };
        let view = View::new(&Camera::default(), 320, 200, 0.0);
        let at = |v: &View, p: Vec3| {
            let p = v.to_view(p);
            [v.cx + p.x / p.z * v.focal, v.cy - p.y / p.z * v.focal]
        };
        let focused = view.eye + view.forward * 5.0 + view.right * 0.7;
        let behind = view.eye + view.forward * 50.0;
        let (mut shift, mut lens) = (Vec2::default(), 0.0_f32);
        for k in 0..64 {
            let v = still.view(k, &view);
            let (a, b) = (at(&view, focused), at(&v, focused));
            let d = Vec2::new(b[0] - a[0], b[1] - a[1]);
            assert!(d.x.abs() < 0.51 && d.y.abs() < 0.51, "{k}: {d:?}");
            shift += d;
            lens = lens.max((at(&v, behind)[0] - view.cx).abs());
            assert!((0.0..0.02).contains(&still.time(k)));
        }
        // the mean stays in the middle of the pixel; far behind the blur is aperture * focal / focus wide
        assert!(shift.x.abs() < 1.0 && shift.y.abs() < 1.0, "{shift:?}");
        let blur = 0.1 * view.focal * (1.0 / 5.0 - 1.0 / 50.0);
        assert!((lens - blur).abs() < 0.8, "{lens} {blur}");
        let first = still.view(0, &view);
        assert_eq!(
            (first.cx, first.cy, first.eye),
            (view.cx, view.cy, view.eye)
        );
    }
}
