//! The sea and the sky over it (`sea.rs`), over the opaque picture and its ambient occlusion and
//! before mist and transparent draws. The sea writes depth, so both lie over it.
//!
//! `scene3d_sea_waves.frag` draws the waves of the moment into tiles, `scene3d_sea_ground.frag`
//! keeps the picture that shows through the water, `scene3d_sky.frag` draws sun and clouds, then
//! `scene3d_sea.vert` and `.frag` the surface: a fan of [`RINGS`] x [`SPOKES`] squares without a
//! vertex buffer. For an eye under water `scene3d_sea_under.frag` first lays the water before what
//! stands in it.
use super::*;
use knorke_gpu::{Filter, SamplerBinding, Samplers};

use crate::sea::{SeaUniform, sea_uniform};
use knorke_math::Vec2;
use knorke_scene3d::sea::{Moment, Shore, Swell, TILES, Waves};

/// `kRings` and `kSpokes` of `scene3d_sea.vert.hlsl`.
const RINGS: u32 = 1000;
const SPOKES: u32 = 320;
/// Texels a side of a tile with its rim (`kCell` of `scene3d_sea.hlsli`), and of the foam's
/// pattern (`kSize` of `scene3d_sea_foam.frag.hlsl`).
const CELL: u32 = 258;
const FOAM: u32 = 512;

pub(super) struct SeaMaps<'d> {
    tiles: Texture<'d>,
    foam: Texture<'d>,
    /// The foam's pattern is drawn.
    foamed: std::cell::Cell<bool>,
    ground: Texture<'d>,
    samplers: Samplers<'d>,
    swell: Swell,
}

/// What a frame shows: the uniform, and the waves if there is a sea.
pub(super) struct SeaDraw {
    uniform: SeaUniform,
    waves: Option<Box<Waves>>,
    sky: bool,
    /// Some of the lens is under water.
    under: bool,
}

impl<'d> Renderer3d<'d> {
    /// Sea and sky of a frame of `w` x `h` (`None` = neither). After the frame's view uniform and
    /// scene format are set.
    pub(super) fn prepare_sea(
        &mut self,
        frame: &Frame3d<'_>,
        w: u32,
        h: u32,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        // the box of the waves stays for the next frame
        let waves = self.sea.take().and_then(|s| s.waves);
        if !o.over_water() {
            return Ok(());
        }
        let sea = o.sea.unwrap_or_default();
        let size = |m: &SeaMaps<'_>| (m.ground.desc().width, m.ground.desc().height);
        if self.sea_maps.as_deref().map(size) != Some((w, h)) {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            let texture =
                |w, h| Texture::new(self.gpu, TextureDesc::new(w, h, PICTURE_FORMAT, usage));
            // the old maps go before the new ones come
            self.sea_maps = None;
            self.sea_maps = Some(Box::new(SeaMaps {
                tiles: texture(TILES as u32 * CELL, 2 * CELL)?,
                foam: texture(FOAM, FOAM)?,
                foamed: false.into(),
                ground: texture(w, h)?,
                samplers: Samplers::new(self.gpu)?,
                swell: Swell::new(sea.wind, sea.to),
            }));
        }
        let maps = (self.sea_maps.as_mut()).ok_or_else(|| not_prepared("the sea"))?;
        if !maps.swell.is_of(&sea) {
            maps.swell = Swell::new(sea.wind, sea.to);
        }
        let bg = o.background.to_linear();
        let tint = frame.scene.lights.sky_tint();
        let background = [bg.r * tint[0], bg.g * tint[1], bg.b * tint[2]];
        // without a sky of its own the sea mirrors a clear one without the sun's glow
        let sky = o.sky.unwrap_or(Sky {
            clouds: 0.0,
            sun: 0.0,
            ..Sky::default()
        });
        let steep = &maps.swell.steep;
        let now = o.sea.map(|_| maps.swell.at(frame.time));
        let eye = frame.view.eye;
        // to the corners of the picture its lens is wider than near
        let lens = 2.0 * self.view[4][3];
        let under = now.as_ref().and_then(|waves| {
            let spot = Moment::with(&sea, waves, frame.time).at(Vec2::new(eye.x, eye.z));
            let dry = |s: Shore| eye.y < s.ground(Vec2::new(eye.x, eye.z));
            (eye.y < spot.level + lens && !sea.shore.is_some_and(dry)).then_some(spot.level)
        });
        let uniform = sea_uniform(&sea, &sky, steep, &self.view, background, frame.time, under);
        let waves = now.map(|now| match waves {
            Some(mut kept) => {
                *kept = now;
                kept
            }
            None => Box::new(now),
        });
        self.sea = Some(SeaDraw {
            uniform,
            waves,
            sky: o.sky.is_some(),
            under: under.is_some(),
        });
        for p in [SEA_WAVES, SEA_FOAM, SEA_GROUND] {
            self.pipelines.get(&mut self.shaders, p, PICTURE_FORMAT)?;
        }
        for p in [SEA, SKY, SEA_UNDER] {
            self.pipelines
                .get(&mut self.shaders, p, self.scene_format)?;
        }
        Ok(())
    }

    /// Records the passes over `picture`, the target the opaque draws went into; `shadows` are
    /// the sun's map and the lamps'.
    pub(super) fn record_sea(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        shadows: &[TextureRef<'_>],
        draw: &SeaDraw,
    ) -> Result<(), Diagnostic> {
        let maps = (self.sea_maps.as_ref()).ok_or_else(|| not_prepared("the sea"))?;
        let pipeline = |p: ProgramIndex, format| {
            self.pipelines
                .pipeline(p, format)
                .ok_or_else(|| not_prepared("a pipeline"))
        };
        let depth = map_ref(&self.depth, "the depth target")?;
        let nearest = maps.samplers.sampler(Filter::Nearest);
        let linear = maps.samplers.sampler(Filter::Linear);
        let (tiles, foam) = (maps.tiles.texture_ref(), maps.foam.texture_ref());
        let sea: &[u8] = bytemuck::cast_slice(&draw.uniform[..]);
        let light: &[u8] = bytemuck::cast_slice(&self.light[..]);
        let look: &[u8] = bytemuck::cast_slice(&self.look[..]);
        let mut fill = |program, format, into, load, samplers: &[_], uniforms: &[&[u8]]| {
            let mut pass = cmd.render_pass(&[ColorTarget::new(into, load)])?;
            let bindings = Bindings {
                fragment: StageBindings {
                    samplers,
                    uniforms,
                    ..Default::default()
                },
                ..Default::default()
            };
            pass.bind_program(pipeline(program, format)?, &bindings)?;
            pass.draw(3, 1, 0, 0)
        };
        if draw.sky {
            let read = [SamplerBinding::new(depth, nearest)];
            let uniforms = [sea, light, look];
            let format = self.scene_format;
            fill(SKY, format, picture, Load::Load, &read, &uniforms)?;
        }
        let Some(waves) = &draw.waves else {
            return Ok(());
        };
        if !maps.foamed.replace(true) {
            fill(SEA_FOAM, PICTURE_FORMAT, foam, Load::DontCare, &[], &[])?;
        }
        let uniforms = [sea, bytemuck::cast_slice(&waves[..])];
        let anew = Load::DontCare;
        fill(SEA_WAVES, PICTURE_FORMAT, tiles, anew, &[], &uniforms)?;
        let ground = maps.ground.texture_ref();
        let read = [
            SamplerBinding::new(picture, nearest),
            SamplerBinding::new(depth, nearest),
        ];
        let size = [self.view[5][0], self.view[5][1], self.view[4][3], 0.0];
        let uniforms: [&[u8]; 1] = [bytemuck::cast_slice(&size)];
        fill(SEA_GROUND, PICTURE_FORMAT, ground, anew, &read, &uniforms)?;

        if draw.under {
            let read = [
                SamplerBinding::new(foam, linear),
                SamplerBinding::new(ground, nearest),
            ];
            let format = self.scene_format;
            fill(
                SEA_UNDER,
                format,
                picture,
                Load::Load,
                &read,
                &[sea, light, look],
            )?;
        }

        let mut pass = cmd.render_pass_with_depth(
            &[ColorTarget::new(picture, Load::Load)],
            DepthTarget {
                texture: depth,
                clear: None,
                store: true,
            },
        )?;
        let bindings = Bindings {
            vertex: StageBindings {
                samplers: &[SamplerBinding::new(tiles, linear)],
                uniforms: &[bytemuck::bytes_of(&self.view), sea],
                ..Default::default()
            },
            fragment: StageBindings {
                samplers: &[
                    SamplerBinding::new(tiles, linear),
                    SamplerBinding::new(foam, linear),
                    SamplerBinding::new(ground, nearest),
                ],
                storage_textures: shadows,
                uniforms: &[sea, light, look],
                ..Default::default()
            },
        };
        pass.bind_program(pipeline(SEA, self.scene_format)?, &bindings)?;
        pass.draw(6 * RINGS * SPOKES, 1, 0, 0)
    }
}
