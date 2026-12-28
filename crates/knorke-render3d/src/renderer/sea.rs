//! The sea and the sky over it (`sea.rs`), over the opaque picture and its ambient occlusion and
//! before mist and transparent draws. The sea writes depth, so both lie over it.
//!
//! `scene3d_sea_waves.frag` draws the waves of the moment into tiles, `scene3d_sea_ground.frag`
//! keeps the picture that shows through the water, `scene3d_sky.frag` draws sun and clouds, then
//! `scene3d_sea.vert` and `.frag` the surface: a fan of [`RINGS`] x [`SPOKES`] squares without a
//! vertex buffer. For an eye under water `scene3d_sea_under.frag` first lays the water before what
//! stands in it.
use super::*;

use crate::air::AirUniform;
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
    /// As large as the picture, from the first sea on.
    ground: Option<Texture<'d>>,
    swell: Swell,
}

impl SeaMaps<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("sea waves", &self.tiles);
        held.texture("sea foam", &self.foam);
        held.texture("sea ground", &self.ground);
    }
}

/// What a frame shows: the uniform, and the waves if there is a sea.
pub(super) struct SeaDraw {
    uniform: SeaUniform,
    waves: Option<Box<Waves>>,
    sky: bool,
    /// Of `scene3d_sky_picture.frag`: texture id and 1 = with a common exponent (bits), then turn
    /// and brightness.
    picture: Option<[[f32; 4]; 2]>,
    /// Some of the lens is under water.
    under: bool,
    /// Some of it is not.
    dry: bool,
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
        if self.sea_maps.is_none() {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            let texture =
                |w, h| Texture::new(self.gpu, TextureDesc::new(w, h, PICTURE_FORMAT, usage));
            self.sea_maps = Some(Box::new(SeaMaps {
                tiles: texture(TILES as u32 * CELL, 2 * CELL)?,
                foam: texture(FOAM, FOAM)?,
                foamed: false.into(),
                ground: None,
                swell: Swell::new(sea.wind, sea.to),
            }));
        }
        let maps = (self.sea_maps.as_mut()).ok_or_else(|| not_prepared("the sea"))?;
        if o.sea.is_some() {
            let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
            cover::fit(&mut maps.ground, self.gpu, (w, h), PICTURE_FORMAT, read)?;
        }
        if !maps.swell.is_of(&sea) {
            maps.swell = Swell::new(sea.wind, sea.to);
        }
        let bg = o.background.to_linear();
        let tint = frame.scene.lights.sky_tint();
        let background = [bg.r * tint[0], bg.g * tint[1], bg.b * tint[2]];
        // the horizon, which the air makes if there is any
        let air = self.air_maps.as_ref().filter(|_| self.air);
        let background = air.map_or(background, |maps| maps.light().horizon);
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
        let bits = f32::from_bits;
        // a texture that is gone is no picture
        let picture = sky.picture.and_then(|p| {
            let radiance = frame.scene.textures.get(p.texture)?.radiance;
            let turn = p.turn / std::f32::consts::TAU;
            Some([
                [bits(p.texture as u32), bits(radiance.into()), 0.0, 0.0],
                [turn, p.brightness, 0.0, 0.0],
            ])
        });
        self.sea = Some(SeaDraw {
            uniform,
            waves,
            sky: o.sky.is_some(),
            picture,
            under: under.is_some(),
            dry: under.is_none_or(|level| eye.y + lens > level),
        });
        for p in [SEA_WAVES, SEA_FOAM, SEA_GROUND] {
            self.pipelines.get(&mut self.shaders, p, PICTURE_FORMAT)?;
        }
        for p in [SEA, SKY, SEA_UNDER, SKY_PICTURE] {
            self.pipelines
                .get(&mut self.shaders, p, self.scene_format)?;
        }
        Ok(())
    }

    /// Whether some of the frame's lens is under water, and whether some is not.
    pub(super) fn lens_in_water(&self) -> (bool, bool) {
        (self.sea.as_ref()).map_or((false, true), |s| (s.under, s.dry))
    }

    /// Records the sky into `picture`, the target the opaque draws went into.
    pub(super) fn record_sky(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        draw: &SeaDraw,
    ) -> Result<(), Diagnostic> {
        let depth = self.depth_read()?;
        let sea: &[u8] = bytemuck::cast_slice(&draw.uniform[..]);
        let light: &[u8] = bytemuck::cast_slice(&self.light[..]);
        let look: &[u8] = bytemuck::cast_slice(&self.look[..]);
        if let Some(at) = &draw.picture {
            let fragment = StageBindings {
                samplers: &[depth],
                storage_buffers: &[
                    self.infos.buffer()?,
                    self.texels.buffer()?,
                    self.srgb.buffer()?,
                ],
                uniforms: &[sea, light, look, bytemuck::cast_slice(&at[..])],
                ..Default::default()
            };
            self.cover(cmd, SKY_PICTURE, picture, Load::Load, fragment)
        } else if let Some(maps) = self.aired() {
            let [through, again] = maps.tables().map(|t| self.linear(t));
            let fragment = StageBindings {
                samplers: &[depth, self.linear(maps.sky()), through, again],
                uniforms: &[sea, light, look, bytemuck::cast_slice(maps.uniform())],
                ..Default::default()
            };
            self.cover(cmd, AIR, picture, Load::Load, fragment)
        } else if draw.sky {
            let fragment = StageBindings {
                samplers: &[depth],
                uniforms: &[sea, light, look],
                ..Default::default()
            };
            self.cover(cmd, SKY, picture, Load::Load, fragment)
        } else {
            Ok(())
        }
    }

    /// Records the water over `picture` and its sky; `shadows` are the sun's map and the lamps'.
    pub(super) fn record_sea(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        shadows: &[TextureRef<'_>],
        draw: &SeaDraw,
    ) -> Result<(), Diagnostic> {
        let Some(waves) = &draw.waves else {
            return Ok(());
        };
        let maps = (self.sea_maps.as_ref()).ok_or_else(|| not_prepared("the sea"))?;
        let depth = map_ref(&self.depth, "the depth target")?;
        let (tiles, foam) = (maps.tiles.texture_ref(), maps.foam.texture_ref());
        let sea: &[u8] = bytemuck::cast_slice(&draw.uniform[..]);
        let light: &[u8] = bytemuck::cast_slice(&self.light[..]);
        let look: &[u8] = bytemuck::cast_slice(&self.look[..]);
        let mut fill = |program, into, load, samplers: &[_], uniforms: &[&[u8]]| {
            let fragment = StageBindings {
                samplers,
                uniforms,
                ..Default::default()
            };
            self.cover(cmd, program, into, load, fragment)
        };
        let none = AirUniform::default();
        let air: &[u8] = bytemuck::cast_slice(self.aired().map_or(&none, |a| a.uniform()));
        // the surface reads the sky's table wherever it is one; without air any texture does
        let table = self.linear(self.aired().map_or(foam, |maps| maps.sky()));
        let anew = Load::DontCare;
        if !maps.foamed.replace(true) {
            fill(SEA_FOAM, foam, anew, &[], &[])?;
        }
        let uniforms = [sea, bytemuck::cast_slice(&waves[..])];
        fill(SEA_WAVES, tiles, anew, &[], &uniforms)?;
        let ground = map_ref(&maps.ground, "the ground under the sea")?;
        let read = [self.nearest(picture), self.nearest(depth)];
        let size = [self.view[5][0], self.view[5][1], self.view[4][3], 0.0];
        fill(
            SEA_GROUND,
            ground,
            anew,
            &read,
            &[bytemuck::cast_slice(&size)],
        )?;
        if draw.under {
            let read = [self.linear(foam), self.nearest(ground)];
            fill(
                SEA_UNDER,
                picture,
                Load::Load,
                &read,
                &[sea, light, look, air],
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
                samplers: &[self.linear(tiles)],
                uniforms: &[bytemuck::bytes_of(&self.view), sea],
                ..Default::default()
            },
            fragment: StageBindings {
                samplers: &[
                    self.linear(tiles),
                    self.linear(foam),
                    self.nearest(ground),
                    table,
                ],
                storage_textures: shadows,
                // the sun's mask
                storage_buffers: &[self.infos.buffer()?, self.texels.buffer()?],
                uniforms: &[sea, light, look, air],
            },
        };
        pass.bind_program(self.pipeline(SEA, self.scene_format)?, &bindings)?;
        pass.draw(6 * RINGS * SPOKES, 1, 0, 0)
    }
}
