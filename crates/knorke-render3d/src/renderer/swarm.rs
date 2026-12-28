//! Swarms and ribbons (`Scene3d::swarms`, `Scene3d::ribbons`): particles the vertex program places by the time alone
//! (`scene3d_swarm.vert`) and bands through points, both over the opaque picture. They fade out before what is solid,
//! which they read from a copy of the depth: the depth target itself tests them meanwhile.
use super::*;
use core::f64::consts::PI;
pub(super) use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREFORMAT_R32_FLOAT as COPY_FORMAT;
use knorke_scene3d::blend::BLEND_ADD;
use knorke_scene3d::swarm::{Births, Ribbon, SWARM_MAX, Swarm};

/// `SwarmDraw` of `scene3d_swarm.vert`.
pub(super) type SwarmUniform = [[f32; 4]; 12];

/// One draw of a swarm or a ribbon.
#[derive(Clone, Copy, Debug)]
pub(super) enum Flight {
    /// In `Flights::swarms`, how many particles.
    Swarm(u32, u32),
    /// `RibbonDraw` of `scene3d_ribbon.vert`: its first point, how many, texture (0xffffffff = none) and 1 = additive;
    /// distance it fades over before a surface.
    Ribbon([u32; 4], f32),
}

/// What the frame's swarms and ribbons need.
#[derive(Debug)]
pub(super) struct Flights<'d> {
    /// Of the swarms.
    uniforms: Vec<SwarmUniform>,
    /// Of the ribbons: place and width, colour.
    points: Vec<[[f32; 4]; 2]>,
    buffer: Buffer<'d>,
    /// The depth of the opaque picture.
    depth: Option<Texture<'d>>,
    light: LightUniform,
}

fn color(c: Srgba8) -> [f32; 4] {
    let l = c.to_linear();
    [l.r, l.g, l.b, l.a]
}

fn swarm_uniform(s: &Swarm, texture: u32, wind: Vec3, time: f64) -> SwarmUniform {
    let row = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
    let flag = |on: bool, bit: u32| u32::from(on) << bit;
    let long = f64::from(s.life.max(1e-3));
    let (births, span) = match s.births {
        Births::Between(from, to) => {
            let spans = time / long;
            let whole = spans.floor();
            let ages = [time - from, time - to].map(|a| a as f32);
            (
                [0.0, (spans - whole) as f32, ages[0], ages[1]],
                whole as i64,
            )
        }
        Births::Once(at, within) => ([1.0, (time - at) as f32, within, 0.0], 0),
    };
    let [columns, rows] = s.pictures.map(|n| u32::from(n.max(1)));
    let looks = columns | rows << 8 | flag(s.lit, 16) | flag(s.blend == BLEND_ADD, 17);
    let spread = s.spread.clamp(0.0, 180.0).to_radians().cos();
    let (far, large) = s.eddies;
    // a whole number of turns of every wave of `Eddy`
    let drift = (0.3 * time).rem_euclid(20.0 * PI) as f32;
    let [first, middle, last] = s.colors.map(color);
    [
        row(s.at, long as f32),
        row(s.half, f32::from(u8::from(s.round))),
        row(s.velocity, spread),
        row(s.gravity, s.drag.max(0.0)),
        row(wind, s.streak.max(0.0)),
        [far, 1.0 / large.max(1e-6), drift, s.uneven.clamp(0.0, 1.0)],
        [s.size.0, s.size.1, s.spin, s.soft.max(0.0)],
        first,
        middle,
        last,
        births,
        [s.seed, span as u32, texture, looks].map(f32::from_bits),
    ]
}

impl<'d> Renderer3d<'d> {
    /// The views of `Inspect` leave them out, but where layers are counted they are what counts.
    /// The probe's pictures are of what never moves.
    fn shows_flights(&self, o: &Options3d) -> bool {
        !self.probing && o.inspect.is_none_or(|i| i == Inspect::Overdraw)
    }

    /// Whether the frame may draw swarms or ribbons.
    pub(super) fn flies(&self, frame: &Frame3d<'_>) -> bool {
        let scene = frame.scene;
        self.shows_flights(&frame.options) && !(scene.swarms.is_empty() && scene.ribbons.is_empty())
    }

    /// Before the draw list: `w` x `h` is the size of the picture.
    pub(super) fn prepare_flights(
        &mut self,
        frame: &Frame3d<'_>,
        (w, h): (u32, u32),
    ) -> Result<(), Diagnostic> {
        if let Some(f) = &mut self.flights {
            f.uniforms.clear();
            f.points.clear();
        }
        if !self.flies(frame) {
            return Ok(());
        }
        let gpu = self.gpu;
        let flights = self.flights.get_or_insert_with(|| Flights {
            uniforms: Vec::new(),
            points: Vec::new(),
            buffer: Buffer::new(gpu, "ribbons"),
            depth: None,
            light: NO_LIGHT,
        });
        let read = SDL_GPU_TEXTUREUSAGE_SAMPLER;
        cover::fit(&mut flights.depth, gpu, (w, h), COPY_FORMAT, read)?;
        self.pipelines
            .get(&mut self.shaders, DEPTH_COPY, COPY_FORMAT)?;
        for p in SWARM..SWARM + 4 {
            self.pipelines
                .get(&mut self.shaders, p, self.scene_format)?;
        }
        Ok(())
    }

    /// The texture `id` shows now, 0xffffffff for none.
    fn flight_texture(frame: &Frame3d<'_>, id: i32) -> u32 {
        let (tex, _) = frame.scene.textures.resolve(id, frame.time);
        let known = id >= 0 && frame.scene.textures.get(tex).is_some();
        if known { tex as u32 } else { u32::MAX }
    }

    pub(super) fn push_swarm(&mut self, frame: &Frame3d<'_>, swarm: &Swarm) {
        let count = swarm.count.min(SWARM_MAX);
        if count == 0 || swarm.over(frame.time) || !self.shows_flights(&frame.options) {
            return;
        }
        let Some(flights) = &mut self.flights else {
            return;
        };
        let k = flights.uniforms.len() as u32;
        let texture = Self::flight_texture(frame, swarm.texture);
        let wind = frame.scene.wind.velocity;
        flights
            .uniforms
            .push(swarm_uniform(swarm, texture, wind, frame.time));
        let what = GlassKind::Flight(Flight::Swarm(k, count), swarm.blend == BLEND_ADD);
        push_glass(&mut self.glass, frame.view.to_view(swarm.at).z, what);
    }

    pub(super) fn push_ribbon(&mut self, frame: &Frame3d<'_>, ribbon: &Ribbon) {
        let n = ribbon.points.len();
        if n < 2 || !self.shows_flights(&frame.options) {
            return;
        }
        let Some(flights) = &mut self.flights else {
            return;
        };
        let first = flights.points.len() as u32;
        let points = ribbon.points.iter();
        flights
            .points
            .extend(points.map(|p| [[p.at.x, p.at.y, p.at.z, p.width], color(p.color)]));
        let add = ribbon.blend == BLEND_ADD;
        let texture = Self::flight_texture(frame, ribbon.texture);
        let band = [first, n as u32, texture, u32::from(add)];
        let what = GlassKind::Flight(Flight::Ribbon(band, ribbon.soft.max(0.0)), add);
        let middle = ribbon.points[n / 2].at;
        push_glass(&mut self.glass, frame.view.to_view(middle).z, what);
    }

    /// After the draw list, with the finished light table.
    pub(super) fn write_flights(&mut self) -> Result<(), Diagnostic> {
        let Some(flights) = &mut self.flights else {
            return Ok(());
        };
        flights.light = self.light;
        if flights.points.is_empty() {
            return Ok(());
        }
        flights.buffer.write(bytemuck::cast_slice(&flights.points))
    }

    /// The swarms and ribbons of the frame, if it has any.
    pub(super) fn flown(&self) -> Option<&Flights<'d>> {
        self.flights
            .as_ref()
            .filter(|f| !(f.uniforms.is_empty() && f.points.is_empty()))
    }

    /// Copies the depth of the opaque picture.
    pub(super) fn record_depth_copy(
        &self,
        cmd: &mut CommandBuffer<'d>,
        flights: &Flights<'d>,
    ) -> Result<(), Diagnostic> {
        let fragment = StageBindings {
            samplers: &[self.depth_read()?],
            ..Default::default()
        };
        let into = map_ref(&flights.depth, "the copy of the depth")?;
        self.cover(cmd, DEPTH_COPY, into, Load::DontCare, fragment)
    }

    pub(super) fn draw_flight(
        &self,
        pass: &mut RenderPass<'_>,
        flight: Flight,
        add: bool,
    ) -> Result<(), Diagnostic> {
        let flights = self.flown().ok_or_else(|| not_prepared("a swarm"))?;
        let view = bytemuck::bytes_of(&self.view);
        let points;
        let ribbon;
        let (program, uniform, buffers, vertices): (_, &[u8], &[BufferRef<'_>], _) = match flight {
            Flight::Swarm(k, count) => {
                let uniform = &flights.uniforms[k as usize];
                (SWARM, bytemuck::bytes_of(uniform), &[], 6 * count)
            }
            Flight::Ribbon(band, soft) => {
                points = [flights.buffer.buffer()?];
                ribbon = [band.map(f32::from_bits), [soft, 0.0, 0.0, 0.0]];
                (
                    RIBBON,
                    bytemuck::bytes_of(&ribbon),
                    &points,
                    6 * (band[1] - 1),
                )
            }
        };
        let uniforms = [view, uniform, bytemuck::cast_slice(&flights.light[..])];
        let depth = map_ref(&flights.depth, "the copy of the depth")?;
        pass.bind_program(
            self.pipeline(program + usize::from(add), self.scene_format)?,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: buffers,
                    uniforms: &uniforms[..if program == SWARM { 3 } else { 2 }],
                    ..Default::default()
                },
                fragment: StageBindings {
                    samplers: &[self.nearest(depth)],
                    storage_buffers: &[
                        self.infos.buffer()?,
                        self.texels.buffer()?,
                        self.srgb.buffer()?,
                    ],
                    uniforms: &[bytemuck::cast_slice(&self.look[..])],
                    ..Default::default()
                },
            },
        )?;
        pass.draw(vertices, 1, 0, 0)
    }
}

impl Flights<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.buffer(&self.buffer);
        held.texture("depth behind swarms", &self.depth);
    }

    pub(super) fn upload(&self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        if self.points.is_empty() {
            return Ok(());
        }
        self.buffer.upload(copy)
    }
}
