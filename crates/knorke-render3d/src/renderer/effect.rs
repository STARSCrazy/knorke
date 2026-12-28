//! Passes over the picture that a game brings along (Unreal: post process materials): heat haze,
//! a wounded eye, a night vision device.
use super::*;

/// A program that cannot be an effect, or a uniform of a wrong size.
pub const RENDER3D_EFFECT: DiagnosticCode = DiagnosticCode::new("knorke.render3d.effect.invalid");

/// The most bytes of an effect's uniform.
const MOST: usize = 256;

/// An effect of one renderer, from [`Renderer3d::add_effect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectId(usize);

#[derive(Debug)]
pub(super) struct Effect<'d> {
    /// Only this program.
    pipeline: PipelineCache<'d>,
    uniform: [u8; MOST],
    /// Bytes of the uniform in use, 0 = off.
    bytes: usize,
}

impl<'d> Effect<'d> {
    pub(super) fn is_on(&self) -> bool {
        self.bytes > 0
    }

    pub(super) fn prepare(
        &mut self,
        shaders: &mut ShaderLibrary<'d>,
        into: SDL_GPUTextureFormat,
    ) -> Result<(), Diagnostic> {
        self.pipeline.get(shaders, 0, into).map(|_| ())
    }
}

impl<'d> Renderer3d<'d> {
    /// Adds a pass of the host's own over the finished picture: `fragment` is the name of a
    /// fragment program in one of the packs [`new`](Self::new) got, as `night_vision.frag`. Effects
    /// run in the order they were added, after the lens and before smooth edges, palette and
    /// outlines, not on the pictures of the probe or `Options3d::inspect`. An effect is off until
    /// [`set_effect`](Self::set_effect).
    ///
    /// The program reads in `space2` the picture (`t0`, `s0`: linear light, mixed between texels)
    /// and the depth (`t1`, `s1`: near / view depth, 0 = nothing drawn), in `space3` its uniform
    /// (`b0`), and writes linear light with alpha 1. Fails with [`RENDER3D_EFFECT`] if it asks for
    /// something else.
    pub fn add_effect(&mut self, fragment: &'static str) -> Result<EffectId, Diagnostic> {
        let program = ProgramDesc::new("scene3d_backdrop.vert", fragment, Blend::Opaque);
        let pipeline = PipelineCache::new(&self.shaders, &[program])?;
        let reads = pipeline.reflection(0).map(|(_, fragment)| fragment);
        let fits = reads.is_some_and(|r| {
            (
                r.samplers,
                r.uniform_buffers,
                r.storage_buffers + r.storage_textures,
            ) == (2, 1, 0)
        });
        if !fits {
            return Err(Diagnostic::error(
                RENDER3D_EFFECT,
                format!("'{fragment}' must read picture, depth and one uniform, it has {reads:?}"),
            ));
        }
        self.effects.push(Effect {
            pipeline,
            uniform: [0; MOST],
            bytes: 0,
        });
        Ok(EffectId(self.effects.len() - 1))
    }

    /// Draws `effect` from the next `prepare` on with `uniform`, 1 to 256 bytes laid out as its
    /// `b0`; `None` = off, which costs nothing.
    pub fn set_effect(
        &mut self,
        effect: EffectId,
        uniform: Option<&[u8]>,
    ) -> Result<(), Diagnostic> {
        let wrong = |why: String| Err(Diagnostic::error(RENDER3D_EFFECT, why));
        let Some(e) = self.effects.get_mut(effect.0) else {
            return wrong(format!("{effect:?} is of another renderer"));
        };
        let bytes = uniform.unwrap_or_default();
        if uniform.is_some() && !(1..=MOST).contains(&bytes.len()) {
            return wrong(format!(
                "a uniform of {} bytes, not 1 to {MOST}",
                bytes.len()
            ));
        }
        e.uniform[..bytes.len()].copy_from_slice(bytes);
        e.bytes = bytes.len();
        Ok(())
    }

    /// Records the pass of `effect` from `picture` into `into`.
    pub(super) fn record_effect(
        &self,
        cmd: &mut CommandBuffer<'d>,
        effect: &Effect<'d>,
        picture: TextureRef<'_>,
        into: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let fragment = StageBindings {
            samplers: &[self.linear(picture), self.shown_depth()?],
            uniforms: &[&effect.uniform[..effect.bytes]],
            ..Default::default()
        };
        let pipeline = effect.pipeline.pipeline(0, into.format());
        let pipeline = pipeline.ok_or_else(|| not_prepared("an effect"))?;
        cover::cover_with(cmd, pipeline, into, Load::DontCare, fragment)
    }
}
