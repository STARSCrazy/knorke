//! Clouds with a body (`Clouds` of `knorke_scene3d::air`), over the picture and the air before it.
//!
//! `scene3d_cloud_noise.frag` draws the pattern they are cut from once. `scene3d_clouds.frag` walks
//! the rays of one pixel in 4 x 4 through their layer, and the mist's `scene3d_smooth_lay.frag`
//! spreads that over the picture.
use super::*;

use crate::air::{AirUniform, CloudUniform, cloud_uniform};
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM;
use knorke_scene3d::color_scaled;

/// Pixels a side of a texel of the map (`kCoarse` of `scene3d_mist.hlsli`).
const COARSE: u32 = 4;
/// Texels a side of the texture that holds the slices of the cube of noise
/// (`scene3d_clouds.hlsli`).
const NOISE: u32 = 8 * 66;

#[derive(Default)]
pub(super) struct Cloudy<'d> {
    /// Of the frame, `None` = no clouds.
    pub(super) uniform: Option<CloudUniform>,
    noise: Option<Texture<'d>>,
    /// The noise is drawn.
    drawn: std::cell::Cell<bool>,
    map: Option<Texture<'d>>,
}

impl Cloudy<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("cloud pattern", &self.noise);
        held.texture("clouds", &self.map);
    }
}

impl<'d> Renderer3d<'d> {
    /// The clouds of a frame of `w` x `h`. After its light, its look and its air.
    pub(super) fn prepare_clouds(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        self.clouds.uniform = None;
        let o = &frame.options;
        let Some((sky, clouds)) = o
            .sky
            .filter(|_| o.lighting)
            .and_then(|s| Some((s, s.thick?)))
        else {
            return Ok(());
        };
        if !(clouds.cover > 0.0 && clouds.density > 0.0) {
            return Ok(());
        }
        let sun = frame
            .scene
            .lights
            .sun
            .map_or((Vec3::new(0.0, 1.0, 0.0), [0.0; 3]), |s| {
                (-s.dir.normalized(), color_scaled(s.color, s.strength))
            });
        let [x, y, z, _] = self.look[3];
        let tint = self.look[4];
        let bg = o.background.to_linear();
        let light = match self.aired() {
            Some(air) => {
                let own = air.sun(0.5 * (clouds.from + clouds.to));
                // in the night the scene's light is the moon
                let (to, color) = if own.1[0] > 1e-3 { own } else { sun };
                (to, color, air.light().zenith, air.light().horizon)
            }
            None => {
                let around = [bg.r * tint[0], bg.g * tint[1], bg.b * tint[2]];
                let zenith = [x * tint[0], y * tint[1], z * tint[2]];
                let above = if o.look.sky.is_some() { zenith } else { around };
                (sun.0, sun.1, above, around)
            }
        };
        let uniform = cloud_uniform(&clouds, sky.drift, &self.view, frame.time, light);
        self.clouds.uniform = Some(uniform);
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        let noise = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM;
        cover::fit(
            &mut self.clouds.noise,
            self.gpu,
            (NOISE, NOISE),
            noise,
            read,
        )?;
        let size = (w.div_ceil(COARSE), h.div_ceil(COARSE));
        cover::fit(&mut self.clouds.map, self.gpu, size, PICTURE_FORMAT, read)?;
        for (program, format) in [
            (CLOUD_NOISE, noise),
            (CLOUDS, PICTURE_FORMAT),
            (SMOOTH_LAY, self.scene_format),
        ] {
            self.pipelines.get(&mut self.shaders, program, format)?;
        }
        Ok(())
    }

    /// Records the air before distant things and the clouds, if the frame has them.
    pub(super) fn record_far(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        if let Some(maps) = self.aired() {
            self.record_haze(cmd, picture, maps)?;
        }
        if let Some(uniform) = &self.clouds.uniform {
            self.record_clouds(cmd, picture, uniform)?;
        }
        Ok(())
    }

    /// Records the clouds' passes; `picture` is the target the opaque draws went into.
    fn record_clouds(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        uniform: &CloudUniform,
    ) -> Result<(), Diagnostic> {
        let noise = map_ref(&self.clouds.noise, "the clouds' noise")?;
        if !self.clouds.drawn.replace(true) {
            self.cover(cmd, CLOUD_NOISE, noise, Load::DontCare, Default::default())?;
        }
        let map = map_ref(&self.clouds.map, "the clouds")?;
        let none = AirUniform::default();
        let air = self.aired().map_or(&none, |a| a.uniform());
        // without air any texture does for its tables
        let [through, again] = self.aired().map_or([noise; 2], |a| a.tables());
        let depth = self.depth_read()?;
        let uniforms: [&[u8]; 4] = [
            bytemuck::cast_slice(&uniform[..]),
            bytemuck::cast_slice(&self.light[..]),
            bytemuck::cast_slice(&self.look[..]),
            bytemuck::cast_slice(&air[..]),
        ];
        let walk = StageBindings {
            samplers: &[
                depth,
                self.linear(through),
                self.linear(again),
                self.linear(noise),
            ],
            uniforms: &uniforms,
            ..Default::default()
        };
        self.cover(cmd, CLOUDS, map, Load::DontCare, walk)?;
        // the rows it reads are the mist's
        let lay = StageBindings {
            samplers: &[self.depth_read()?, self.nearest(map)],
            uniforms: &[bytemuck::cast_slice(&uniform[..6])],
            ..Default::default()
        };
        self.cover(cmd, SMOOTH_LAY, picture, Load::Load, lay)
    }
}
