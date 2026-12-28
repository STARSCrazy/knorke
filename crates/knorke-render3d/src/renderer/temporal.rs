//! One picture out of many frames ([`Options3d::temporal`]). The scene, with all that lies over it
//! but the chain of `after.rs`, is drawn smaller and shifted by a part of a pixel. Then
//! `scene3d_temporal.frag` adds its samples to what the frame before left behind, in the target's
//! full size, and `scene3d_sharpen.frag` takes back what the gathering softened. What follows reads
//! that picture, the host's own view and a depth of the same size.
use super::*;
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT;
use knorke_math::BAYER4;

use crate::look::{MotionUniform, motion_uniform};
use crate::still::shift;
use crate::view::{shifted, shrunk};

/// `Kept::deep` of the program.
const DEEP_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT;
pub(super) const DEEP_TARGET: Option<SecondTarget> = Some(SecondTarget {
    format: DEEP_FORMAT,
    blend: Blend::Opaque,
});
/// The smallest share of the width and height.
const LEAST: f32 = 0.5;
/// Shifts of one round for every sample a pixel of the target gets by a frame.
const ROUND: f32 = 8.0;
/// Of the sharpening, 0..1.
const SHARPEN_BY: f32 = 0.25;

#[derive(Debug, Default)]
pub(super) struct Temporal<'d> {
    /// Not in a picture of the probe or for `Options3d::inspect` in between.
    pub(super) on: bool,
    /// Counts from the last picture that found nothing of the one before.
    frame: u32,
    share: f32,
    /// The way since the last frame, over any length; 0 = nothing of it is to be found.
    pub(super) uniform: MotionUniform,
    /// What the scene draws into, and the ways of what moves by itself in the same size.
    picture: Option<Texture<'d>>,
    ways: Option<Texture<'d>>,
    /// Gathered light and depth: this frame's and the last one's, in turn.
    light: [Option<Texture<'d>>; 2],
    deep: [Option<Texture<'d>>; 2],
    now: usize,
}

impl<'d> Temporal<'d> {
    pub(super) fn picture(&self) -> Result<TextureRef<'_>, Diagnostic> {
        map_ref(&self.picture, "the picture of the samples")
    }

    pub(super) fn ways(&self) -> Result<TextureRef<'_>, Diagnostic> {
        map_ref(&self.ways, "the ways of the samples")
    }

    /// The map for what moves by itself in this frame.
    pub(super) fn prepare_ways(
        &mut self,
        gpu: Gpu<'d>,
        size: (u32, u32),
    ) -> Result<(), Diagnostic> {
        self.uniform[6][3] = 1.0;
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        cover::fit(&mut self.ways, gpu, size, motion::WAYS_FORMAT, read)?;
        Ok(())
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("samples of the picture", &self.picture);
        held.texture("ways of the samples", &self.ways);
        for (light, deep) in self.light.iter().zip(&self.deep) {
            held.texture("gathered picture", light);
            held.texture("gathered depth", deep);
        }
    }
}

impl<'d> Renderer3d<'d> {
    /// The frame's view and size as the scene is drawn, and the maps for them.
    pub(super) fn plan_temporal(
        &mut self,
        frame: &Frame3d<'_>,
        full: (u32, u32),
    ) -> Result<(View, (u32, u32)), Diagnostic> {
        let o = &frame.options;
        let hard = o.outlines.is_some() || o.quantize && frame.palette.is_some();
        let Some(share) = o.temporal.filter(|_| !hard) else {
            if let Some(t) = &mut self.temporal {
                t.on = false;
            }
            if o.inspect.is_none() && !self.probing {
                self.temporal = None;
            }
            return Ok((frame.view, full));
        };
        // not a number is the smallest as well
        let share = if share > LEAST { share.min(1.0) } else { LEAST };
        let size = |n: u32| ((n as f32 * share).ceil() as u32).max(1);
        let small = (size(full.0), size(full.1));
        let gpu = self.gpu;
        let t = self.temporal.get_or_insert_default();
        t.on = true;
        t.share = share;
        t.now ^= 1;
        let mut new = false;
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        cover::fit(&mut t.picture, gpu, small, PICTURE_FORMAT, read)?;
        for (maps, format) in [(&mut t.light, PICTURE_FORMAT), (&mut t.deep, DEEP_FORMAT)] {
            for map in maps {
                new |= cover::fit(map, gpu, full, format, read)?;
            }
        }
        let round = (ROUND / (share * share)).round() as u32;
        let last = self.motion.last_view().filter(|_| !new);
        let way = last.and_then(|last| motion_uniform(last, &self.shown, 1.0));
        t.frame = way.map_or(0, |_| t.frame.wrapping_add(1));
        // corners lie on sixteenths of a pixel: so all of them move by the same
        let [x, y] = shift(t.frame % round).map(|v| (16.0 * v).round() / 16.0);
        t.uniform = way.unwrap_or_default();
        t.uniform[5][0] = f32::MAX;
        t.uniform[6] = [x, y, share, 0.0];
        Ok((shifted(&shrunk(&frame.view, share), x, y), small))
    }

    /// The frame's gathering, if it does.
    pub(super) fn gathers(&self) -> Option<&Temporal<'d>> {
        self.temporal.as_ref().filter(|t| t.on)
    }

    /// The pipelines. After the chain has set the scene's format, which the gathered picture takes over.
    pub(super) fn prepare_temporal(&mut self) -> Result<(), Diagnostic> {
        if self.gathers().is_none() {
            return Ok(());
        }
        let into = std::mem::replace(&mut self.scene_format, PICTURE_FORMAT);
        for (program, format) in [
            (TEMPORAL, PICTURE_FORMAT),
            (SHARPEN, into),
            // as with the blur: not only once something moves by itself
            (WAYS, motion::WAYS_FORMAT),
            (TEMPORAL_WAYS, motion::WAYS_FORMAT),
        ] {
            self.pipelines.get(&mut self.shaders, program, format)?;
        }
        Ok(())
    }

    /// What is added to `Options3d::lod_bias`: the textures as fine as in a picture of full size.
    pub(super) fn finer(&self) -> f32 {
        self.gathers().map_or(0.0, |t| t.share.log2())
    }

    /// `DitherTurn` of `scene3d_look.hlsli`: where the pattern of thresholds has the one that is next for
    /// the first pixel. All sixteen in turn, one after the other far apart.
    pub(super) fn dither_turn(&self) -> u32 {
        let Some(t) = self.gathers() else {
            return 0;
        };
        let next = (t.frame as u8 % 16).reverse_bits() >> 4;
        let at = BAYER4.as_flattened().iter().position(|&v| v == next);
        // row by row
        at.unwrap_or_default() as u32
    }

    /// The depth of the finished picture, near / view depth.
    pub(super) fn shown_depth(&self) -> Result<knorke_gpu::SamplerBinding<'_>, Diagnostic> {
        match self.gathers() {
            Some(t) => Ok(self.nearest(map_ref(&t.deep[t.now], "the gathered depth")?)),
            None => self.depth_read(),
        }
    }

    /// Records the passes from the scene's picture into `into`, if the frame has them.
    pub(super) fn record_temporal(
        &self,
        cmd: &mut CommandBuffer<'d>,
        into: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let Some(t) = self.gathers() else {
            return Ok(());
        };
        let depth = self.depth_read()?;
        let mut ways = depth;
        if self.motion.own {
            self.record_ways(cmd, t.ways()?, &t.uniform)?;
            ways = self.nearest(t.ways()?);
        }
        let (now, last) = (t.now, t.now ^ 1);
        let light = |k: usize| map_ref(&t.light[k], "the gathered picture");
        let deep = |k: usize| map_ref(&t.deep[k], "the gathered depth");
        let gather = Bindings {
            fragment: StageBindings {
                samplers: &[
                    self.nearest(t.picture()?),
                    depth,
                    ways,
                    self.linear(light(last)?),
                    self.nearest(deep(last)?),
                ],
                uniforms: &[bytemuck::cast_slice(&t.uniform)],
                ..Default::default()
            },
            ..Default::default()
        };
        let targets = [light(now)?, deep(now)?].map(|t| ColorTarget::new(t, Load::DontCare));
        let mut pass = cmd.render_pass(&targets)?;
        pass.bind_program(self.pipeline(TEMPORAL, PICTURE_FORMAT)?, &gather)?;
        pass.draw(3, 1, 0, 0)?;
        drop(pass);
        // `Upscale` of scene3d_upscale.hlsli
        let [w, h, ..] = self.shown[5];
        let how = [[w, h, w, h], [SHARPEN_BY, 0.0, 0.0, 0.0]];
        let sharpen = StageBindings {
            samplers: &[self.nearest(light(now)?)],
            uniforms: &[bytemuck::cast_slice(&how)],
            ..Default::default()
        };
        self.cover(cmd, SHARPEN, into, Load::DontCare, sharpen)
    }
}
