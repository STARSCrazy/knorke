//! The stealth yard as a picture (feature `view`): the host's side of a
//! frame (ADR 0009, phases 3 and 4).
//!
//! After the ticks of a frame the host takes a [`Pose`] from the actors, may blend it with
//! the pose before the last tick ([`Pose::blend`], weight `Frame::alpha`) and hands it to
//! [`View::draw`]: the yard is painted on the CPU (floor, walls, a disc per actor), the
//! walls also into the occlusion mask, and the 2D light adds every guard's lamp (component
//! `knorke.stealth.lamp/1`), which turns with the guard and stops at a wall.
//!
//! Two ways out: [`View::draw_into`] records the whole frame into a command buffer and target
//! the host lends (a window's swapchain texture); the host submits and presents, nothing is
//! read back (ADR 0002, ADR 0021). [`View::draw`] plays the host itself for tests and PNGs:
//! its own target, submit, read back. The simulation knows nothing of this module.

use knorke_gpu::sys::gpu::SDL_GPUBufferUsageFlags;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::{
    CommandBuffer, DownloadBuffer, Gpu, ShaderPacks, Texture, TextureDesc, TextureRef,
    UploadBuffer, upload_pixels,
};
use knorke_grid::Cell;
use knorke_light2d::scene::light::{Height, LightDesc, LightId, LightType};
use knorke_light2d::scene::settings::LightSettings;
use knorke_light2d::stages::pass_plan::SceneStores;
use knorke_light2d::support::projection::Projection;
use knorke_light2d::{LightStore, NoResources, ObstacleStore};
use knorke_math::{At, LinearRgba, Vec2, Vec3};
use knorke_scene::Scene;
use knorke_types::{Diagnostic, DiagnosticCode, Tick};

use knorke_integration::light2d::{Light2dFrame, Light2dRenderer, Light2dSettings};

use crate::{Actors, Guard, Heist, Lamp, Phase, Sentry, Sim, World, Yard};

mod blackout;

/// The scene is not a valid stealth scene, or a lamp the light store rejects.
pub const INVALID_SCENE: DiagnosticCode = DiagnosticCode::new("knorke.stealth.view.invalid_scene");
/// No Vulkan device for [`render_spirv`].
pub const NO_GPU: DiagnosticCode = DiagnosticCode::new("knorke.stealth.view.no_gpu");
/// A shader pack for [`render_spirv`] is missing or not valid.
pub const NO_SHADERS: DiagnosticCode = DiagnosticCode::new("knorke.stealth.view.no_shaders");

fn invalid(what: impl core::fmt::Debug) -> Diagnostic {
    Diagnostic::error(INVALID_SCENE, format!("{what:?}"))
}

fn rgba8<'d>(
    gpu: Gpu<'d>,
    (w, h): (u32, u32),
    usage: SDL_GPUTextureUsageFlags,
    pixels: Option<&[u8]>,
) -> Result<Texture<'d>, Diagnostic> {
    let desc = TextureDesc::new(w, h, SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM, usage);
    let texture = Texture::new(gpu, desc)?;
    if let Some(pixels) = pixels {
        upload_pixels(gpu, &texture, pixels)?;
    }
    Ok(texture)
}

/// Pixels per cell.
pub const PX: u32 = 16;

/// Bytes of one tile or sprite: `PX * PX` RGBA8 pixels.
pub const TILE_BYTES: usize = (PX * PX * 4) as usize;

/// What the yard looks like: one tile per cell kind and one sprite per actor kind, each
/// [`TILE_BYTES`] of RGBA8 (sRGB bytes). A sprite pixel draws where its alpha is above 0.
/// The game fills it from the files the scene names (`knorke.stealth.assets/1`); tools
/// without an asset folder use [`Look::plain`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    /// Floor tiles, alternating like a chessboard: `[light, dark]`.
    pub floor: [Vec<u8>; 2],
    /// Wall tile.
    pub wall: Vec<u8>,
    /// Guard sprite.
    pub guard: Vec<u8>,
    /// Intruder sprite.
    pub intruder: Vec<u8>,
}

impl Look {
    /// Plain colours: grey chessboard floor, dark walls, a blue disc per guard, a red one
    /// for the intruder. The yard's asset files were made from this.
    pub fn plain() -> Self {
        let fill = |c: [u8; 4]| c.repeat((PX * PX) as usize);
        let disc = |c: [u8; 4]| {
            let mut out = vec![0; TILE_BYTES];
            for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let dx = ((i as u32 % PX) as f32 + 0.5) / PX as f32 - 0.5;
                let dy = ((i as u32 / PX) as f32 + 0.5) / PX as f32 - 0.5;
                if dx * dx + dy * dy < 0.4 * 0.4 {
                    *px = c;
                }
            }
            out
        };
        Self {
            floor: [fill([150, 150, 140, 255]), fill([135, 135, 126, 255])],
            wall: fill([70, 62, 58, 255]),
            guard: disc([60, 110, 210, 255]),
            intruder: disc([200, 60, 50, 255]),
        }
    }

    fn check(&self) -> Result<(), Diagnostic> {
        let tiles = [
            &self.floor[0],
            &self.floor[1],
            &self.wall,
            &self.guard,
            &self.intruder,
        ];
        match tiles.iter().find(|t| t.len() != TILE_BYTES) {
            Some(t) => Err(invalid(format!(
                "look: a tile has {} bytes, needs {TILE_BYTES} ({PX} x {PX} RGBA8)",
                t.len()
            ))),
            None => Ok(()),
        }
    }
}

/// Where the actors are drawn, in cells (fractions between two ticks).
#[derive(Clone, Debug, PartialEq)]
pub struct Pose {
    /// The intruder's centre.
    pub intruder: Vec2,
    /// Every guard's spec index ([`crate::GuardState::spec`]), centre and heading
    /// (0..=255, 0 = +x, 64 = +y).
    pub guards: Vec<(u32, Vec2, u8)>,
}

fn centre(c: Cell) -> Vec2 {
    crate::world_centre(c)
}

impl Pose {
    /// The pose after the last tick.
    pub fn of(actors: &Actors) -> Self {
        Self {
            intruder: centre(actors.intruder),
            guards: actors
                .guards
                .iter()
                .map(|(_, g)| (g.spec, centre(g.cell), g.facing))
                .collect(),
        }
    }

    /// `alpha` of the way from `before` to `now` (`Frame::alpha`). Headings do not blend:
    /// a lamp turns with the tick. A guard only in `now` is drawn where it is now; one only
    /// in `before` is gone.
    pub fn blend(before: &Pose, now: &Pose, alpha: f32) -> Self {
        let mix = |a: Vec2, b: Vec2| a + (b - a) * alpha;
        Self {
            intruder: mix(before.intruder, now.intruder),
            guards: now
                .guards
                .iter()
                .map(|&(spec, at, facing)| {
                    let was = before.guards.iter().find(|g| g.0 == spec);
                    (spec, was.map_or(at, |g| mix(g.1, at)), facing)
                })
                .collect(),
        }
    }
}

/// The lamp's direction for a heading in steps of 45 degrees.
fn lamp_direction(facing: u8) -> Vec3 {
    const D: f32 = core::f32::consts::FRAC_1_SQRT_2;
    const DIRS: [(f32, f32); 8] = [
        (1.0, 0.0),
        (D, D),
        (0.0, 1.0),
        (-D, D),
        (-1.0, 0.0),
        (-D, -D),
        (0.0, -1.0),
        (D, -D),
    ];
    let (x, y) = DIRS[usize::from(facing / 32) % 8];
    Vec3::new(x, y, 0.0)
}

/// The host's GPU side: its textures, the lamps and the light renderer.
pub struct View<'d> {
    gpu: Gpu<'d>,
    renderer: Light2dRenderer<'d>,
    colour: Texture<'d>,
    occlusion: Texture<'d>,
    target: Texture<'d>,
    /// Stages the painted canvas for the copy into `colour` on the host's command buffer.
    upload: UploadBuffer<'d>,
    lights: LightStore,
    /// Per guard, in the order of the simulation: its lamp, if the scene gives it one.
    lamps: Vec<Option<(LightId, Lamp)>>,
    /// The yard without actors, and the canvas the actors are painted onto; reused.
    ground: Vec<u8>,
    canvas: Vec<u8>,
    look: Look,
    /// Unlit HUD over the lit picture (text, menus), premultiplied RGBA8 at picture size.
    /// Only uploaded and drawn while the game uses it ([`View::hud`]); unused it costs nothing.
    hud: Option<Hud<'d>>,
    raid: Option<RaidView>,
    /// Picture size in pixels.
    size: (u32, u32),
}

struct RaidView {
    effects: blackout::Effects,
    beacons: [LightId; 2],
    alarm: f32,
    stunned: Vec<bool>,
}

struct Hud<'d> {
    texture: Texture<'d>,
    upload: UploadBuffer<'d>,
    canvas: Vec<u8>,
}

impl<'d> View<'d> {
    /// [`View::with_look`] with [`Look::plain`].
    ///
    /// # Errors
    /// As [`View::with_look`].
    pub fn new(gpu: Gpu<'d>, packs: ShaderPacks, scene: &Scene) -> Result<Self, Diagnostic> {
        Self::with_look(gpu, packs, scene, Look::plain())
    }

    /// Sets up the textures and lamps for a valid `scene`. `packs` are the shader packs of
    /// [`Light2dRenderer::new`].
    ///
    /// # Errors
    /// [`INVALID_SCENE`] (also for a tile of the wrong size), or what the GPU reports.
    pub fn with_look(
        gpu: Gpu<'d>,
        packs: ShaderPacks,
        scene: &Scene,
        mut look: Look,
    ) -> Result<Self, Diagnostic> {
        look.check()?;
        let Some((_, yard)) = scene.each::<Yard>().next() else {
            return Err(invalid("no yard"));
        };
        let (w, h) = (yard.width as u32 * PX, yard.height as u32 * PX);
        let heist = scene.each::<Heist>().next().map(|(_, heist)| heist);
        if heist.is_some() {
            blackout::actors(&mut look);
        }
        let mut ground = vec![0u8; (w * h * 4) as usize];
        let mut mask = ground.clone();
        let pixels = ground.as_chunks_mut::<4>().0.iter_mut();
        for (i, (px, hole)) in pixels.zip(mask.as_chunks_mut::<4>().0).enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let wall = yard.walls.contains(&[(x / PX) as i32, (y / PX) as i32]);
            hole[3] = if wall { 255 } else { 0 };
            if heist.is_some() {
                *px = blackout::surface(wall, x, y);
                continue;
            }
            let tile = if wall {
                &look.wall
            } else {
                &look.floor[((x / PX + y / PX) % 2) as usize]
            };
            let at = ((y % PX * PX + x % PX) * 4) as usize;
            px.copy_from_slice(&tile[at..at + 4]);
        }
        let mut lights = LightStore::new();
        // Guards in name order, as the simulation numbers their specs.
        let mut lamps = Vec::new();
        for (name, guard) in scene.each::<Guard>() {
            lamps.push(match scene.get::<Lamp>(name) {
                Some(lamp) => {
                    let post = centre(Cell::new(guard.post[0], guard.post[1], 0));
                    let desc = Self::lamp(&lamp, post, guard.facing.facing());
                    Some((lights.create(&desc, &NoResources).map_err(invalid)?, lamp))
                }
                None => None,
            });
        }
        let raid = if let Some(heist) = heist {
            let core = Self::beacon(
                crate::cell(heist.core),
                LinearRgba::rgb(0.13, 1.0, 0.93),
                1.1,
            );
            let exit = Self::beacon(
                crate::cell(heist.exit),
                LinearRgba::rgb(0.4, 1.0, 0.39),
                0.55,
            );
            Some(RaidView {
                effects: blackout::Effects::new(),
                beacons: [
                    lights.create(&core, &NoResources).map_err(invalid)?,
                    lights.create(&exit, &NoResources).map_err(invalid)?,
                ],
                alarm: 0.0,
                stunned: vec![false; lamps.len()],
            })
        } else {
            None
        };
        let mut upload = UploadBuffer::new(gpu, SDL_GPUBufferUsageFlags(0), 0, "stealth canvas");
        upload.reserve(ground.len() as u64)?;
        Ok(Self {
            gpu,
            upload,
            renderer: Light2dRenderer::new(gpu, packs)?,
            colour: rgba8(gpu, (w, h), SDL_GPU_TEXTUREUSAGE_SAMPLER, Some(&ground))?,
            occlusion: rgba8(gpu, (w, h), SDL_GPU_TEXTUREUSAGE_SAMPLER, Some(&mask))?,
            target: rgba8(gpu, (w, h), SDL_GPU_TEXTUREUSAGE_COLOR_TARGET, None)?,
            lights,
            lamps,
            canvas: ground.clone(),
            ground,
            look,
            hud: None,
            raid,
            size: (w, h),
        })
    }

    /// The HUD canvas for the next frame, cleared to transparent: RGBA8 at picture size,
    /// premultiplied alpha. Drawing straight-alpha colour onto it with
    /// `knorke_text::draw_rgba8` or `ui::fill_rect_rgba8` yields premultiplied pixels, since
    /// they blend over transparent black. It is shown unlit over the lit yard. The first call
    /// creates the texture; [`View::hide_hud`] stops drawing it.
    ///
    /// # Errors
    /// What the GPU reports when creating the texture.
    pub fn hud(&mut self) -> Result<&mut [u8], Diagnostic> {
        if self.hud.is_none() {
            let (w, h) = self.size;
            let canvas = vec![0u8; (w * h * 4) as usize];
            let mut upload =
                UploadBuffer::new(self.gpu, SDL_GPUBufferUsageFlags(0), 0, "stealth hud");
            upload.reserve(canvas.len() as u64)?;
            self.hud = Some(Hud {
                texture: rgba8(self.gpu, (w, h), SDL_GPU_TEXTUREUSAGE_SAMPLER, None)?,
                upload,
                canvas,
            });
        }
        let hud = self
            .hud
            .as_mut()
            .map(|h| &mut h.canvas[..])
            .unwrap_or_default();
        hud.fill(0);
        Ok(hud)
    }

    /// Stops drawing the HUD (and uploading it) until the next [`View::hud`].
    pub fn hide_hud(&mut self) {
        self.hud = None;
    }

    /// Updates heist lighting, draws telegraphs and effects, then gives the host the same
    /// canvas for its HUD. Call it once before recording the frame.
    ///
    /// # Errors
    /// What the GPU or a beacon light update reports.
    pub fn heist_hud(
        &mut self,
        world: &World,
        pose: &Pose,
        tick: Tick,
        alpha: f32,
    ) -> Result<&mut [u8], Diagnostic> {
        self.hud()?;
        if let (Some(raid), Some(view), Some(hud)) = (&world.raid, &mut self.raid, &mut self.hud) {
            view.effects
                .draw(&mut hud.canvas, self.size, world, pose, (tick, alpha));
            let t = (tick.0 % 720) as f32 + alpha;
            let wave = 0.5 + 0.5 * (t * 0.42).sin();
            view.alarm = if raid.phase == Phase::Extract {
                0.025 + wave * 0.06
            } else {
                0.0
            };
            let core = if raid.phase == Phase::Infiltrate {
                Self::beacon(
                    raid.core,
                    LinearRgba::rgb(0.13, 1.0, 0.93),
                    1.05 + wave * 0.32,
                )
            } else {
                Self::beacon(raid.core, LinearRgba::rgb(1.0, 0.08, 0.13), wave * 1.3)
            };
            let exit = Self::beacon(
                raid.exit,
                LinearRgba::rgb(0.42, 1.0, 0.39),
                if raid.phase == Phase::Extract {
                    1.1 + wave * 0.25
                } else {
                    0.46
                },
            );
            for (id, light) in view.beacons.into_iter().zip([core, exit]) {
                self.lights
                    .update(id, &light, &NoResources)
                    .map_err(invalid)?;
            }
            view.stunned.fill(false);
            for (h, guard) in world.actors.guards.iter() {
                if let Some(stunned) = view.stunned.get_mut(guard.spec as usize) {
                    *stunned = matches!(raid.sentries.get(h), Some(Sentry::Stunned(_)));
                }
            }
        }
        Ok(&mut self.hud.as_mut().expect("HUD was prepared").canvas)
    }

    /// Width and height of the picture in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Paints the actors of `pose` over the ground.
    fn paint(&mut self, pose: &Pose) {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        self.canvas.copy_from_slice(&self.ground);
        let canvas = &mut self.canvas;
        let mut sprite = |at: Vec2, sprite: &[u8]| {
            // Top-left pixel of the cell-sized sprite centred on `at`; rows and columns
            // outside the picture are skipped.
            let x0 = ((at.x - 0.5) * PX as f32) as i32;
            let y0 = ((at.y - 0.5) * PX as f32) as i32;
            for (i, px) in sprite.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (x0 + (i as u32 % PX) as i32, y0 + (i as u32 / PX) as i32);
                if px[3] > 0 && (0..w).contains(&x) && (0..h).contains(&y) {
                    let at = ((y * w + x) * 4) as usize;
                    canvas[at..at + 4].copy_from_slice(px);
                }
            }
        };
        for &(_, at, _) in &pose.guards {
            sprite(at, &self.look.guard);
        }
        sprite(pose.intruder, &self.look.intruder);
    }

    /// A guard's lamp: a cone from the guard along its heading.
    fn lamp(lamp: &Lamp, at: Vec2, facing: u8) -> LightDesc {
        let mut d = LightDesc::new(LightType::Spot);
        d.position = At::new(at);
        d.height = Height::At(0.0);
        d.direction = lamp_direction(facing);
        d.radius = lamp.radius;
        d.inner_angle = lamp.inner_angle;
        d.outer_angle = lamp.outer_angle;
        d.color = LinearRgba::rgb(lamp.color[0], lamp.color[1], lamp.color[2]);
        d.intensity = lamp.intensity;
        d.source_radius = 0.15;
        d
    }

    fn beacon(at: Cell, color: LinearRgba, intensity: f32) -> LightDesc {
        let mut light = LightDesc::new(LightType::Point);
        light.position = At::new(centre(at));
        light.height = Height::At(0.0);
        light.radius = 5.0;
        light.color = color;
        light.intensity = intensity;
        light.source_radius = 0.22;
        light
    }

    /// Records one frame into `cmd`, ending in `target` (any size and colour format the
    /// post pass takes, e.g. the window's sRGB swapchain texture: the picture is scaled to
    /// it). Neither submits nor reads back: that is the host's (ADR 0002).
    ///
    /// # Errors
    /// What the GPU reports; nothing is recorded then.
    pub fn draw_into(
        &mut self,
        cmd: &mut CommandBuffer<'_>,
        target: TextureRef<'_>,
        pose: &Pose,
    ) -> Result<(), Diagnostic> {
        self.record(cmd, Some(target), pose)
    }

    /// Draws one frame into the view's own target and returns it as RGBA8
    /// ([`size`](Self::size)). Submits and reads back: this is the host (ADR 0002), for
    /// tests and pictures.
    ///
    /// # Errors
    /// What the GPU reports.
    pub fn draw(&mut self, pose: &Pose) -> Result<Vec<u8>, Diagnostic> {
        let mut cmd = CommandBuffer::acquire(self.gpu.device())?;
        self.record(&mut cmd, None, pose)?;
        let bytes = self.size.0 * self.size.1 * 4;
        let mut download = DownloadBuffer::new(self.gpu, bytes)?;
        cmd.copy_pass()?
            .download_texture(self.target.texture_ref(), &download)?;
        cmd.submit_and_wait()?;
        let mut pixels = vec![0u8; bytes as usize];
        download.read(&mut pixels)?;
        Ok(pixels)
    }

    /// The frame into `target`, or into the view's own target for `None`.
    fn record(
        &mut self,
        cmd: &mut CommandBuffer<'_>,
        target: Option<TextureRef<'_>>,
        pose: &Pose,
    ) -> Result<(), Diagnostic> {
        self.paint(pose);
        for (spec, lamp) in self.lamps.iter().enumerate() {
            if let Some((id, lamp)) = lamp {
                // The lamp of a removed guard goes dark where it was.
                let mut desc = match pose.guards.iter().find(|g| g.0 as usize == spec) {
                    Some(&(_, at, facing)) => Self::lamp(lamp, at, facing),
                    None => LightDesc {
                        intensity: 0.0,
                        ..self.lights.get(*id).map_err(invalid)?.clone()
                    },
                };
                if self.raid.as_ref().is_some_and(|raid| raid.stunned[spec]) {
                    desc.intensity = 0.0;
                }
                self.lights
                    .update(*id, &desc, &NoResources)
                    .map_err(invalid)?;
            }
        }
        // Staging only, nothing recorded yet: the copy into the texture follows the canvas.
        if let Some(hud) = &mut self.hud {
            hud.upload.map()?.bytes()[..hud.canvas.len()].copy_from_slice(&hud.canvas);
        }
        // One world unit is one cell.
        let scale = PX as f32;
        let projection = Projection {
            x_axis: Vec2::new(scale, 0.0),
            y_axis: Vec2::new(0.0, scale),
            ..Projection::default()
        };
        let frame = Light2dFrame {
            occlusion: Some(self.occlusion.texture_ref()),
            overlay: self.hud.as_ref().map(|h| h.texture.texture_ref()),
            ..Light2dFrame::new(
                self.colour.texture_ref(),
                target.unwrap_or_else(|| self.target.texture_ref()),
                &projection,
            )
        };
        let mut settings = Light2dSettings {
            light: LightSettings {
                ambient: LinearRgba::rgb(0.12, 0.13, 0.18),
                ..LightSettings::default()
            },
            ..Light2dSettings::default()
        };
        if let Some(raid) = &self.raid {
            settings.light.ambient = LinearRgba::rgb(0.22 + raid.alarm, 0.29, 0.44);
            settings.post.bloom.enabled = true;
            settings.post.bloom.threshold = 0.27;
            settings.post.bloom.intensity = 0.35;
            settings.post.bloom.radius = 9.0;
        }
        let obstacles = ObstacleStore::new();
        let stores = SceneStores::new(&self.lights, &obstacles);
        let prepared = self.renderer.prepare(&frame, &stores, &settings)?;
        // Everything that can fail has failed by now; record the canvas copy, then the light.
        self.upload.map()?.bytes()[..self.canvas.len()].copy_from_slice(&self.canvas);
        cmd.copy_pass()?
            .upload_to_texture(&self.upload, frame.scene, true)?;
        if let Some(hud) = &self.hud {
            cmd.copy_pass()?
                .upload_to_texture(&hud.upload, hud.texture.texture_ref(), true)?;
        }
        self.renderer.record(cmd, &frame, &settings, prepared)?;
        Ok(())
    }
}

/// The picture of `sim` after its last tick, on a Vulkan device with the SPIR-V shader packs
/// of [`knorke_integration::light2d::SHADER_PACKS`] from `shaders` ([`knorke_game::Profile::render`]).
///
/// # Errors
/// `knorke.stealth.view.no_gpu` without a Vulkan device, `knorke.stealth.view.no_shaders`
/// for a missing or bad pack, or what drawing reports.
pub fn render_spirv(
    sim: &Sim,
    scene: &Scene,
    shaders: &std::path::Path,
) -> Result<(Vec<u8>, u32, u32), Vec<Diagnostic>> {
    use knorke_gpu::kpak::ShaderFormat;
    use knorke_gpu::sys::gpu::SDL_GPU_SHADERFORMAT_SPIRV;
    use knorke_gpu::{Device, LiveCounter, init_video};
    use knorke_integration::light2d::SHADER_PACKS;

    let mut packs = ShaderPacks::new();
    for name in SHADER_PACKS {
        let path = shaders.join(ShaderFormat::Spirv.pack_file_name(name));
        let at = path.display().to_string();
        let bytes = std::fs::read(&path).map_err(|e| {
            let message =
                format!("no shader pack at {at} ({e}); build it with `cargo xtask shaders`");
            vec![Diagnostic::error(NO_SHADERS, message).at(at.clone())]
        })?;
        packs
            .add(bytes)
            .map_err(|d| vec![Diagnostic::error(NO_SHADERS, d.message).at(at.clone())])?;
    }
    // The packs are SPIR-V, so the device has to be Vulkan.
    if !init_video(Some(c"vulkan")) {
        return Err(vec![Diagnostic::error(NO_GPU, "SDL video did not start")]);
    }
    let device = Device::create(SDL_GPU_SHADERFORMAT_SPIRV, false)
        .map_err(|d| vec![Diagnostic::error(NO_GPU, d.message)])?;
    let counter = LiveCounter::new();
    let mut view = View::new(Gpu::new(&device, &counter), packs, scene).map_err(|d| vec![d])?;
    let pose = Pose::of(&sim.world.actors);
    if sim.world.raid.is_some() {
        view.heist_hud(&sim.world, &pose, Tick::ZERO, 0.0)
            .map_err(|d| vec![d])?;
    }
    let pixels = view.draw(&pose).map_err(|d| vec![d])?;
    let (width, height) = view.size();
    Ok((pixels, width, height))
}
