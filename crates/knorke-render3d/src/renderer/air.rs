//! The air over the scene (`Air` of `knorke_scene3d::air`): the sky it makes and what it lays over
//! distant things.
//!
//! The tables of [`AirTables`] come from the CPU when the air changes. `scene3d_air_table.frag`
//! draws the whole sky into a small table, again only when sun, air or height change;
//! `scene3d_air.frag` lays that over the background, and the sea mirrors it. `scene3d_haze.frag`
//! walks the rays to what is drawn, sea included.
use super::*;

use crate::air::{AirUniform, air_uniform, half_texels};
use knorke_scene3d::air::{AGAIN, Air, AirLight, AirTables, THROUGH};

/// The table of the sky (`kSkySize` of `scene3d_air.hlsli`).
const SKY_SIZE: (u32, u32) = (192, 128);
/// The eye's height counts in steps of so many metres, so that a walk does not draw the sky anew.
const STEP: f32 = 10.0;

pub(super) struct AirMaps<'d> {
    tables: AirTables,
    /// Of the tables, written when they are new.
    upload: [UploadBuffer<'d>; 2],
    through: Texture<'d>,
    again: Texture<'d>,
    sky: Texture<'d>,
    /// What tables and sky hold; `None` = to be drawn.
    drawn: std::cell::Cell<(bool, Option<AirUniform>)>,
    /// The light under the sky, for clouds and water.
    light: AirLight,
    uniform: AirUniform,
}

impl<'d> AirMaps<'d> {
    fn new(gpu: Gpu<'d>, air: &Air) -> Result<Self, Diagnostic> {
        let texture = |(w, h), usage: SDL_GPUTextureUsageFlags| {
            let usage = SDL_GPUTextureUsageFlags(SDL_GPU_TEXTUREUSAGE_SAMPLER.0 | usage.0);
            Texture::new(gpu, TextureDesc::new(w, h, PICTURE_FORMAT, usage))
        };
        let table = |[w, h]: [usize; 2]| texture((w as u32, h as u32), SDL_GPUTextureUsageFlags(0));
        let staging = || UploadBuffer::new(gpu, SDL_GPUBufferUsageFlags(0), 4096, "the air");
        let mut maps = Self {
            tables: AirTables::new(air),
            upload: [staging(), staging()],
            through: table(THROUGH)?,
            again: table(AGAIN)?,
            sky: texture(SKY_SIZE, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET)?,
            drawn: Default::default(),
            light: AirLight::default(),
            uniform: AirUniform::default(),
        };
        maps.write()?;
        Ok(maps)
    }

    fn write(&mut self) -> Result<(), Diagnostic> {
        let tables = [&self.tables.through, &self.tables.again];
        for (upload, table) in self.upload.iter_mut().zip(tables) {
            upload.reserve(8 * table.len() as u64)?;
            half_texels(table, upload.map()?.bytes());
        }
        self.drawn = Default::default();
        Ok(())
    }

    pub(super) fn memory(&self, held: &mut memory::Held) {
        self.upload.iter().for_each(|b| held.upload(b));
        for map in [&self.through, &self.again, &self.sky] {
            held.texture("the air", map);
        }
    }

    pub(super) fn light(&self) -> &AirLight {
        &self.light
    }

    /// Towards the sun, and what of its light gets `y` metres high.
    pub(super) fn sun(&self, y: f32) -> (Vec3, [f32; 3]) {
        let [x, up, z, _] = self.uniform[0];
        let to = Vec3::new(x, up, z);
        (to, self.tables.sun(y, to))
    }

    pub(super) fn uniform(&self) -> &AirUniform {
        &self.uniform
    }

    /// The table of the sky.
    pub(super) fn sky(&self) -> TextureRef<'_> {
        self.sky.texture_ref()
    }

    /// The tables the shader walks a ray with.
    pub(super) fn tables(&self) -> [TextureRef<'_>; 2] {
        [self.through.texture_ref(), self.again.texture_ref()]
    }
}

impl<'d> Renderer3d<'d> {
    /// The air of a frame, if it has one. After the frame's view uniform and scene format are set.
    pub(super) fn prepare_air(&mut self, frame: &Frame3d<'_>) -> Result<(), Diagnostic> {
        self.air = false;
        let o = &frame.options;
        let Some((sky, air)) = o.sky.and_then(|s| Some((s, s.air?))).filter(|_| o.lighting) else {
            return Ok(());
        };
        self.air = true;
        let shines = frame.scene.lights.sun.map(|s| -s.dir);
        // without any sun it is night
        let to_sun = air.to_sun.or(shines).unwrap_or(Vec3::new(0.0, -1.0, 0.0));
        let eye = (frame.view.eye.y / STEP).round() * STEP;
        let maps = match &mut self.air_maps {
            Some(maps) => {
                if !maps.tables.is_of(&air) {
                    maps.tables.set(&air);
                    maps.write()?;
                }
                maps
            }
            none => none.insert(Box::new(AirMaps::new(self.gpu, &air)?)),
        };
        maps.tables.set(&air);
        let uniform = air_uniform(&air, eye, to_sun.normalized(), sky.sun);
        if maps.uniform[..3] != uniform[..3] {
            maps.light = maps.tables.light(eye, to_sun);
            let [r, g, b] = maps.light.zenith;
            maps.uniform = uniform;
            maps.uniform[3] = [r, g, b, 0.0];
        }
        self.pipelines
            .get(&mut self.shaders, AIR_TABLE, PICTURE_FORMAT)?;
        for p in [AIR, HAZE] {
            self.pipelines
                .get(&mut self.shaders, p, self.scene_format)?;
        }
        Ok(())
    }

    /// The air of the frame, if it has one.
    pub(super) fn aired(&self) -> Option<&AirMaps<'d>> {
        self.air_maps.as_deref().filter(|_| self.air)
    }

    /// Brings tables and sky up to date, before anything reads them.
    pub(super) fn record_air(&self, cmd: &mut CommandBuffer<'d>) -> Result<(), Diagnostic> {
        let Some(maps) = self.aired() else {
            return Ok(());
        };
        let (written, sky) = maps.drawn.get();
        if !written {
            let mut copy = cmd.copy_pass()?;
            for (upload, table) in maps.upload.iter().zip(maps.tables()) {
                copy.upload_to_texture(upload, table, false)?;
            }
        }
        if sky != Some(maps.uniform) {
            let fragment = StageBindings {
                samplers: &maps.tables().map(|t| self.linear(t)),
                uniforms: &[bytemuck::cast_slice(&maps.uniform[..])],
                ..Default::default()
            };
            self.cover(cmd, AIR_TABLE, maps.sky(), Load::DontCare, fragment)?;
        }
        maps.drawn.set((true, Some(maps.uniform)));
        Ok(())
    }

    /// The air between the eye and all that `picture` shows.
    pub(super) fn record_haze(
        &self,
        cmd: &mut CommandBuffer<'d>,
        picture: TextureRef<'_>,
        maps: &AirMaps<'d>,
    ) -> Result<(), Diagnostic> {
        let [through, again] = maps.tables();
        let fragment = StageBindings {
            samplers: &[self.depth_read()?, self.linear(through), self.linear(again)],
            uniforms: &[
                bytemuck::cast_slice(&maps.uniform[..]),
                bytemuck::cast_slice(&self.light[..]),
                bytemuck::cast_slice(&self.look[..]),
            ],
            ..Default::default()
        };
        self.cover(cmd, HAZE, picture, Load::Load, fragment)
    }
}
