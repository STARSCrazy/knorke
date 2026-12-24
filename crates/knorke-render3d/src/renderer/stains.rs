//! The scene's stains (`Scene3d::stains`), multiplied onto the opaque picture before anything
//! else is laid over it. `scene3d_stain.frag` finds the surface in the depth buffer.
use super::*;
use knorke_gpu::{Filter, SamplerBinding, Samplers};
use knorke_scene3d::Stain;

/// `GpuStain` of `scene3d_stain.hlsli`.
type GpuStain = [[f32; 4]; 5];

#[derive(Debug)]
pub(super) struct Stains<'d> {
    buffer: Buffer<'d>,
    samplers: Samplers<'d>,
    list: Vec<GpuStain>,
}

/// `sun` = the way to it, 0 long: there is none.
fn gpu_stain(s: &Stain, sun: Vec3) -> GpuStain {
    let c = s.color.to_linear();
    let flat = if s.normal == Vec3::default() {
        0.0
    } else {
        s.radius / s.depth.max(1e-4) - 1.0
    };
    [
        [s.at.x, s.at.y, s.at.z, s.radius],
        [s.normal.x, s.normal.y, s.normal.z, flat],
        [c.r, c.g, c.b, s.soft.clamp(1e-3, 1.0)],
        [s.ragged.clamp(0.0, 1.0), sun.x, sun.y, sun.z],
        [s.along.x, s.along.y, s.along.z, s.dent.clamp(0.0, 1.0)],
    ]
}

impl<'d> Renderer3d<'d> {
    /// Writes the stains of the frame; without any nothing is made.
    pub(super) fn prepare_stains(&mut self, frame: &Frame3d<'_>) -> Result<(), Diagnostic> {
        let shown = frame.options.inspect.is_none();
        let all = frame
            .scene
            .stains
            .iter()
            .filter(|s| shown && s.radius > 0.0);
        if let Some(stains) = &mut self.stains {
            stains.list.clear();
        } else if frame.scene.stains.is_empty() {
            return Ok(());
        }
        let stains = match &mut self.stains {
            Some(stains) => stains,
            none => none.insert(Stains {
                buffer: Buffer::new(self.gpu, "stains"),
                samplers: Samplers::new(self.gpu)?,
                list: Vec::new(),
            }),
        };
        let sun = frame.scene.lights.sun.filter(|_| frame.options.lighting);
        let sun = sun.map_or(Vec3::default(), |s| s.dir.normalized() * -1.0);
        stains.list.extend(all.map(|s| gpu_stain(s, sun)));
        if !stains.list.is_empty() {
            stains.buffer.write(bytemuck::cast_slice(&stains.list))?;
            self.pipelines
                .get(&mut self.shaders, STAIN, self.scene_format)?;
        }
        Ok(())
    }

    /// The stains, if the frame has any.
    pub(super) fn stained(&self) -> Option<&Stains<'d>> {
        self.stains.as_ref().filter(|s| !s.list.is_empty())
    }

    pub(super) fn record_stains(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        stains: &Stains<'d>,
    ) -> Result<(), Diagnostic> {
        let pipeline = self
            .pipelines
            .pipeline(STAIN, self.scene_format)
            .ok_or_else(|| not_prepared("a pipeline"))?;
        let buffers = [stains.buffer.buffer()?];
        let uniforms = [bytemuck::bytes_of(&self.view)];
        let nearest = stains.samplers.sampler(Filter::Nearest);
        let depth = map_ref(&self.depth, "the depth target")?;
        let mut pass = cmd.render_pass(&[ColorTarget::new(picture, Load::Load)])?;
        pass.bind_program(
            pipeline,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: &buffers,
                    uniforms: &uniforms,
                    ..Default::default()
                },
                fragment: StageBindings {
                    samplers: &[SamplerBinding::new(depth, nearest)],
                    storage_buffers: &buffers,
                    uniforms: &uniforms,
                    ..Default::default()
                },
            },
        )?;
        pass.draw(6 * stains.list.len() as u32, 1, 0, 0)
    }
}

impl Stains<'_> {
    pub(super) fn upload(&self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        self.buffer.upload(copy)
    }
}
