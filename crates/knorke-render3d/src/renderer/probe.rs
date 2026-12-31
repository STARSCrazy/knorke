//! The probe (3D-3 C9): six pictures of the scene all around one place, kept as a table the lit
//! surface programs read in place of ambient light and environment (`Probe` of `light.rs`,
//! `ProbeAround` and `ProbeAlong` of `scene3d_light.hlsli`).
//!
//! `knorke-gpu` has neither cube textures nor mip levels, and the surface programs sample
//! nothing: they read storage buffers. So the pictures become one more buffer. Each is drawn as
//! any frame, copied into a strip of all six, and one compute pass (`scene3d_probe.comp`) packs
//! the strip into the table, with every halved size down to one texel a picture, the blur of a
//! rough surface, and at the end the light of a matte surface facing each side.
use super::*;
use crate::light::{MAX_ROOMS, Places, Probe, Room};
use knorke_gpu::sys::gpu::SDL_GPU_TEXTUREUSAGE_SAMPLER;
use knorke_gpu::{Compute64, ComputeInput, Filter, Samplers, Storage};

/// Largest picture size: one compute pass reaches 65535 groups of 64 entries, and the table
/// has about `8 * size * size` of them.
const MAX_SIZE: u32 = 512;
/// Texels a side of a picture of one of the [`Places`]: enough for the light of a matte surface.
const PLACE: u32 = 16;
/// Entries of a place in the table: the light of its six sides and how far away things are in 9 x 9 directions of each.
/// `Block` of `scene3d_probe.comp.hlsl`, `kPlaceBlock` of `scene3d_light.hlsli`.
const PLACE_ENTRIES: u32 = 6 + 6 * 9 * 9;
/// How often the places are taken: from the second time on their pictures show the light of the time before, so it goes
/// from surface to surface once more. After four a white room lacks little.
const ROUNDS: u32 = 4;
/// Seconds until the light of the places counts in full, so that it does not jump.
const FADE: f32 = 1.0;

/// Forward and up of the six views (right is forward x up, as a camera's), in the order of the
/// table: +x -x +y -y +z -z. `ProbeForward` and `ProbeUp` of `scene3d_light.hlsli`.
const FACES: [([f32; 3], [f32; 3]); 6] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, -1.0]),
    ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
    ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
];

/// The view of picture `face` from `eye`: a quarter turn wide and high, `size` pixels a side.
fn face_view(eye: Vec3, near: f32, face: usize, size: u32) -> View {
    let (f, u) = FACES[face];
    let forward = Vec3::new(f[0], f[1], f[2]);
    let up = Vec3::new(u[0], u[1], u[2]);
    let right = forward.cross(up);
    // the picture's edge is as far from its centre as the picture plane from the eye
    let half = size as f32 * 0.5;
    // one pixel of margin, as `View::new`
    let slope = (half + 1.0) / half;
    View {
        eye,
        forward,
        right,
        up,
        flat_right: right,
        near,
        focal: half,
        cx: half,
        cy: half,
        tan_l: slope,
        tan_r: slope,
        tan_t: slope,
        tan_b: slope,
        away: 0.0,
    }
}

/// What the probe is made of on the GPU.
#[derive(Debug)]
pub(super) struct ProbeMaps<'d> {
    /// Texels a side of a picture.
    size: u32,
    /// The picture being drawn and its depth target: the renderer's own while it is drawn, so
    /// the frame's depth target keeps its size.
    face: Texture<'d>,
    depth: Option<Texture<'d>>,
    /// `None` while they are drawn into, which leaves the table to the frames that light them.
    shots: Option<Shots<'d>>,
    kernel: Compute64<'d>,
    samplers: Samplers<'d>,
    table: Storage<'d>,
    /// Where the table's pictures were taken; `None` before the first.
    at: Option<Vec3>,
    /// The places being taken, how many are, counted on from round to round, and when the first round was over.
    places: Option<(Places, u32, f64)>,
    rooms: Option<Rooms<'d>>,
}

/// What the pictures of the places are drawn into, and all of them.
#[derive(Debug)]
struct Shots<'d> {
    /// `face` and `depth` of [`ProbeMaps`] for a picture of one of the places.
    small: Texture<'d>,
    small_depth: Option<Texture<'d>>,
    /// That depth as colour, which can be copied into the strip.
    small_deep: Texture<'d>,
    /// All six pictures side by side, as the compute program samples them, below them the
    /// small ones of the places and below those their depth.
    strip: Texture<'d>,
}

/// The pictures of the [`Room`]s.
#[derive(Debug)]
struct Rooms<'d> {
    /// `strip` and `table` of [`ProbeMaps`] for the room being taken.
    strip: Texture<'d>,
    table: Storage<'d>,
    /// What the surface programs read: the table of the probe, then one of each room.
    all: Storage<'d>,
    /// The rooms and where their pictures were taken.
    taken: [Option<(Room, Vec3)>; MAX_ROOMS],
}

impl<'d> ProbeMaps<'d> {
    fn new(gpu: Gpu<'d>, shaders: &ShaderLibrary<'d>, size: u32) -> Result<Self, Diagnostic> {
        let picture = |width, height, usage| {
            Texture::new(gpu, TextureDesc::new(width, height, PICTURE_FORMAT, usage))
        };
        Ok(Self {
            size,
            face: picture(size, size, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET)?,
            depth: None,
            shots: Some(Shots {
                small: picture(PLACE, PLACE, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET)?,
                small_depth: None,
                small_deep: picture(PLACE, PLACE, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET)?,
                strip: picture(6 * size, 3 * size, SDL_GPU_TEXTUREUSAGE_SAMPLER)?,
            }),
            kernel: Compute64::new(shaders, "scene3d_probe.comp")?,
            samplers: Samplers::new(gpu)?,
            // four bytes an entry; storage comes in multiples of 16
            table: Storage::computed(
                gpu,
                ((entries(size) + PLACE_ENTRIES * most(size)) * 4).next_multiple_of(16),
            )?,
            at: None,
            places: None,
            rooms: None,
        })
    }

    /// Where the pictures were taken and their size, once there are any.
    pub(super) fn taken(&self) -> Option<(Vec3, u32)> {
        Some((self.at?, self.size))
    }

    /// The places, once the table holds the light of all, and how much it counts at `time`: in full in the pictures of
    /// the next round, `probing`.
    pub(super) fn lit(&self, time: f64, probing: bool) -> Option<(&Places, f32)> {
        let (places, taken, since) = self.places.as_ref()?;
        let share = ((time - since) as f32 / FADE).clamp(0.0, 1.0);
        (*taken >= places.len()).then_some((places, if probing { 1.0 } else { share }))
    }

    /// The rooms, where their pictures were taken and their first entry in the table.
    pub(super) fn rooms(&self) -> impl Iterator<Item = (&Room, Vec3, u32)> {
        let taken = self.rooms.iter().flat_map(|r| r.taken.iter().enumerate());
        taken.filter_map(|(slot, t)| {
            let (room, at) = t.as_ref()?;
            Some((room, *at, self.first_of(slot)))
        })
    }

    /// The first entry of the pictures of room `slot`.
    fn first_of(&self, slot: usize) -> u32 {
        self.table.buffer().size() / 4 + slot as u32 * entries(self.size)
    }

    fn add_rooms(&mut self, gpu: Gpu<'d>) -> Result<(), Diagnostic> {
        let (w, h) = (6 * self.size, 2 * self.size);
        let desc = TextureDesc::new(w, h, PICTURE_FORMAT, SDL_GPU_TEXTUREUSAGE_SAMPLER);
        self.rooms = Some(Rooms {
            strip: Texture::new(gpu, desc)?,
            table: Storage::computed(gpu, 4 * entries(self.size))?,
            all: Storage::graphics(gpu, 4 * self.first_of(MAX_ROOMS))?,
            taken: [None; MAX_ROOMS],
        });
        Ok(())
    }

    /// Makes the probe's table of its `strip`, with the light of the `places` as taken with this near plane, `open` = also
    /// what is brighter than white.
    fn tabulate(
        &self,
        cmd: &mut CommandBuffer<'d>,
        strip: &Texture<'d>,
        places: Option<(&Places, f32)>,
        open: bool,
    ) -> Result<(), Diagnostic> {
        self.tabulate_into(cmd, strip, &self.table, places, open)?;
        self.gather(cmd)
    }

    /// Puts the probe's table before those of the rooms, if there are any.
    fn gather(&self, cmd: &mut CommandBuffer<'d>) -> Result<(), Diagnostic> {
        let Some(rooms) = &self.rooms else {
            return Ok(());
        };
        let table = self.table.buffer();
        cmd.copy_pass()?
            .copy_buffer(table, 0, rooms.all.buffer(), 0, table.size())
    }

    /// Records the pass that makes `table` of `strip`.
    fn tabulate_into(
        &self,
        cmd: &mut CommandBuffer<'d>,
        strip: &Texture<'d>,
        table: &Storage<'d>,
        places: Option<(&Places, f32)>,
        open: bool,
    ) -> Result<(), Diagnostic> {
        // `Size` of scene3d_probe.comp.hlsl
        let levels = self.size.trailing_zeros() + 1;
        let (many, near, reach) =
            places.map_or((0, 0.0, 0.0), |(p, near)| (p.len(), near, p.reach()));
        let tall = strip.desc().height;
        let uniform = [
            [self.size, levels, PLACE, many],
            [u32::from(open), tall, near.to_bits(), reach.to_bits()],
        ];
        self.kernel.run(
            cmd,
            ComputeInput::Sampled(strip.texture_ref(), self.samplers.sampler(Filter::Linear)),
            table.buffer(),
            bytemuck::bytes_of(&uniform),
            (entries(self.size) + PLACE_ENTRIES * many).div_ceil(64),
        )
    }

    /// The table, once it holds pictures.
    pub(super) fn table(&self) -> Option<BufferRef<'_>> {
        let table = self.rooms.as_ref().map_or(&self.table, |r| &r.all);
        self.at.map(|_| table.buffer())
    }
}

impl ProbeMaps<'_> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("probe picture", &self.face);
        held.texture("probe depth", &self.depth);
        if let Some(shots) = &self.shots {
            held.texture("probe picture of a place", &shots.small);
            held.texture("probe depth of a place", &shots.small_depth);
            held.texture("probe depth of a place as colour", &shots.small_deep);
            held.texture("probe pictures", &shots.strip);
        }
        held.storage("probe table", &self.table);
        if let Some(rooms) = &self.rooms {
            held.texture("room pictures", &rooms.strip);
            held.storage("room table", &rooms.table);
            held.storage("tables of probe and rooms", &rooms.all);
        }
    }
}

/// Entries of the table for pictures of `size` a side: six pictures of every halved size down
/// to one texel, then the light of each side.
pub(super) fn entries(size: u32) -> u32 {
    8 * size * size - 2 + 6
}

/// Most places beside pictures of `size` a side: as many as fit below them in the strip.
fn most(size: u32) -> u32 {
    (size / PLACE) * (size / PLACE)
}

impl<'d> Renderer3d<'d> {
    /// Takes the probe's pictures: the scene and list of `frame` six times, all around its eye
    /// (where its view looks does not matter), `size` texels a side (a power of two up to 512;
    /// the larger, the sharper a smooth surface mirrors). From then on `Options3d::probe`
    /// lights the surfaces by them, until the next call replaces them.
    ///
    /// The pictures are drawn with the frame's options, but without probe, colour grade and table,
    /// palette, outlines and ambient occlusion: the frame that mirrors them applies those itself. Swarms, ribbons
    /// and banks of fog are not in them. Leave out of the list what else moves, a mirror image does not follow it. Billboards and backdrop layers are
    /// drawn for each view apart and may break where two pictures meet; a sky gradient does not.
    /// Virtual geometry shows the detail that is loaded at the call, nothing is fetched for the
    /// six views.
    ///
    /// Records into `cmd` and never submits (ADR 0002); a frame that uses the probe must come
    /// later in `cmd` or in a command buffer submitted after it. A frame prepared before the
    /// call is gone: `prepare` again. Each call draws the sun's shadow map once more, as the
    /// next frame from another eye does. Fails with [`RENDER3D_PROBE_SIZE`] for another size,
    /// else as `prepare` and `record`; the pictures taken before stay in use then.
    pub fn take_probe(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        size: u32,
    ) -> Result<(), Diagnostic> {
        if !size.is_power_of_two() || size > MAX_SIZE {
            return Err(Diagnostic::error(
                RENDER3D_PROBE_SIZE,
                format!(
                    "a probe picture is a power of two up to {MAX_SIZE} texels a side, not {size}"
                ),
            ));
        }
        if self.probe.as_ref().is_none_or(|maps| maps.size != size) {
            // the old pictures go before the new ones come
            self.probe = None;
            self.probe = Some(Box::new(ProbeMaps::new(self.gpu, &self.shaders, size)?));
        }
        // out of the renderer while the pictures are drawn: they are frames without a probe
        let mut maps = self.probe.take().ok_or_else(|| not_prepared("the probe"))?;
        std::mem::swap(&mut self.depth, &mut maps.depth);
        let taken = match &maps.shots {
            Some(Shots { strip, .. }) => self
                .record_faces(cmd, frame, &maps.face, None, size, |face| {
                    (strip.texture_ref(), [face * size, 0], face == 0)
                })
                .and_then(|()| maps.tabulate(cmd, strip, None, frame.options.open_light)),
            None => Err(not_prepared("the probe's pictures")),
        };
        std::mem::swap(&mut self.depth, &mut maps.depth);
        self.target = None;
        if taken.is_ok() {
            maps.at = Some(frame.view.eye);
            maps.places = None;
        }
        self.probe = Some(maps);
        taken
    }

    /// Takes the light of the next `many` of the [`Places`], as [`take_probe`](Self::take_probe)
    /// takes its pictures: of the scene and list of `frame`, wherever its view looks. A few with
    /// every frame spread the work. Once all are taken matte surfaces are lit by them, more and more for a second of
    /// [`Frame3d::time`]. The calls after that take them three times more, now with the light the surfaces send on
    /// themselves, as it goes from one to the next; then nothing is left to do (`true`). Other places or new pictures
    /// of the probe start over.
    ///
    /// The probe's pictures come first, and there is room for (size / 16)² places beside pictures
    /// of `size`. Fails with [`RENDER3D_PROBE_SIZE`] otherwise.
    pub fn take_light(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        places: &Places,
        many: u32,
    ) -> Result<bool, Diagnostic> {
        let known = self.probe.as_mut().filter(|maps| maps.at.is_some());
        let room = known.as_ref().map_or(0, |maps| most(maps.size));
        let Some(maps) = known.filter(|_| (1..=room).contains(&places.len())) else {
            return Err(Diagnostic::error(
                RENDER3D_PROBE_SIZE,
                format!("{} places where {room} have room", places.len()),
            ));
        };
        let from = match maps.places {
            Some((p, taken, _)) if p == *places => taken,
            _ => 0,
        };
        let all = ROUNDS * places.len();
        if from == all {
            return Ok(true);
        }
        let mut shots = maps.shots.take().ok_or_else(|| not_prepared("the probe"))?;
        std::mem::swap(&mut self.depth, &mut shots.small_depth);
        // a depth target that can be read stays one
        let mut taken = self.ensure_depth(PLACE, PLACE, true);
        let mut to = from;
        while taken.is_ok() && to < (from + many).min(all) {
            taken = self.take_place(cmd, frame, places, to, &shots);
            to += 1;
        }
        std::mem::swap(&mut self.depth, &mut shots.small_depth);
        self.target = None;
        if let Some(maps) = &mut self.probe {
            maps.shots = Some(shots);
        }
        taken.map(|()| to == all)
    }

    /// Takes the pictures of place `k`, counted on from round to round, and the light of all after the last of a round.
    fn take_place(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        places: &Places,
        k: u32,
        shots: &Shots<'d>,
    ) -> Result<(), Diagnostic> {
        let unknown = || not_prepared("the probe");
        let size = self.probe.as_ref().ok_or_else(unknown)?.size;
        let (n, row) = (k % places.len(), size / PLACE);
        let mut at = *frame;
        at.view.eye = places.at(n);
        let probe = frame.options.probe.unwrap_or(Probe {
            room: None,
            strength: 1.0,
        });
        at.options.probe = (k >= places.len()).then_some(probe);
        let corner = [n % row * 6 * PLACE, size + n / row * PLACE];
        let deep = Some((&shots.small_deep, size));
        self.record_faces(cmd, &at, &shots.small, deep, PLACE, |face| {
            let at = [corner[0] + face * PLACE, corner[1]];
            (shots.strip.texture_ref(), at, false)
        })?;
        let maps = self.probe.as_mut().ok_or_else(unknown)?;
        if n + 1 == places.len() {
            let all = Some((places, frame.view.near));
            maps.tabulate(cmd, &shots.strip, all, frame.options.open_light)?;
        }
        let since = maps.places.filter(|_| k >= places.len());
        let since = since.map_or(frame.time, |(.., since)| since);
        maps.places = Some((*places, k + 1, since));
        Ok(())
    }

    /// Takes pictures of a room of its own as [`take_probe`](Self::take_probe) takes the probe's, in
    /// their size: the scene and list of `frame` all around its eye. From then on, with
    /// `Options3d::probe`, what lies in the box of `room` is lit by them and mirrors them; in two
    /// rooms at once it takes from both, in none from the probe. `slot`, 0 to 7, is the room's
    /// number, and its last pictures go. Where the light of [`Places`] is taken, matte surfaces
    /// keep to that.
    ///
    /// The probe's pictures come first; of another size they end all rooms. Fails with
    /// [`RENDER3D_PROBE_SIZE`] without them or for another slot.
    pub fn take_room(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        slot: usize,
        room: Room,
    ) -> Result<(), Diagnostic> {
        let known = self.probe.take_if(|m| m.at.is_some() && slot < MAX_ROOMS);
        let Some(mut maps) = known else {
            return Err(Diagnostic::error(
                RENDER3D_PROBE_SIZE,
                format!("a room is one of {MAX_ROOMS} beside the pictures of the probe"),
            ));
        };
        let taken = self.take_room_into(cmd, frame, slot, &mut maps);
        self.target = None;
        if let (Ok(()), Some(rooms)) = (&taken, &mut maps.rooms) {
            rooms.taken[slot] = Some((room, frame.view.eye));
        }
        self.probe = Some(maps);
        taken
    }

    fn take_room_into(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        slot: usize,
        maps: &mut ProbeMaps<'d>,
    ) -> Result<(), Diagnostic> {
        if maps.rooms.is_none() {
            maps.add_rooms(self.gpu)?;
            maps.gather(cmd)?;
        }
        std::mem::swap(&mut self.depth, &mut maps.depth);
        let size = maps.size;
        let drawn = match &maps.rooms {
            Some(rooms) => self
                .record_faces(cmd, frame, &maps.face, None, size, |face| {
                    (rooms.strip.texture_ref(), [face * size, 0], face == 0)
                })
                .and_then(|()| {
                    maps.tabulate_into(
                        cmd,
                        &rooms.strip,
                        &rooms.table,
                        None,
                        frame.options.open_light,
                    )?;
                    let (from, first) = (rooms.table.buffer(), 4 * maps.first_of(slot));
                    cmd.copy_pass()?
                        .copy_buffer(from, 0, rooms.all.buffer(), first, from.size())
                }),
            None => Ok(()),
        };
        std::mem::swap(&mut self.depth, &mut maps.depth);
        drawn
    }

    /// Drops the pictures of all rooms. A frame prepared before is gone: `prepare` again.
    pub fn clear_rooms(&mut self) {
        if let Some(maps) = &mut self.probe {
            maps.rooms = None;
            self.target = None;
        }
    }

    /// Draws the six pictures around the eye of `frame` into `target`, `size` texels a side, and
    /// copies each to where `to` says; `deep`: their depth too, by way of a target, so many texels below.
    fn record_faces<'t>(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        frame: &Frame3d<'_>,
        target: &Texture<'d>,
        deep: Option<(&Texture<'d>, u32)>,
        size: u32,
        to: impl Fn(u32) -> (TextureRef<'t>, [u32; 2], bool),
    ) -> Result<(), Diagnostic> {
        let o = frame.options;
        let options = Options3d {
            look: Look {
                grade: None,
                ..o.look
            },
            ..o.bare()
        };
        let target = target.texture_ref();
        // what the frames mirror and send on outlasts the pictures; colour table and effects are not for them
        let (mirror, bounce, lut) = (self.mirror.take(), self.bounce.take(), self.lut.take());
        let effects = std::mem::take(&mut self.effects);
        self.probing = true;
        // a place in a wall or below the floor does not look out through it
        self.both_sides = deep.is_some();
        let drawn = (0..FACES.len()).try_for_each(|face| {
            let shot = Frame3d {
                view: face_view(frame.view.eye, frame.view.near, face, size),
                options,
                ..*frame
            };
            self.prepare(&shot, target)?;
            self.record(cmd, target)?;
            let (strip, at, anew) = to(face as u32);
            cmd.copy_pass()?
                .copy_texture_region(target, [0, 0], strip, at, [size, size], anew)?;
            let Some((deep, below)) = deep else {
                return Ok(());
            };
            let deep = deep.texture_ref();
            self.pipelines
                .get(&mut self.shaders, DEPTH_COPY, deep.format())?;
            let depth = StageBindings {
                samplers: &[self.depth_read()?],
                ..Default::default()
            };
            self.cover(cmd, DEPTH_COPY, deep, Load::DontCare, depth)?;
            let at = [at[0], at[1] + below];
            cmd.copy_pass()?
                .copy_texture_region(deep, [0, 0], strip, at, [size, size], false)
        });
        self.probing = false;
        self.both_sides = false;
        (self.mirror, self.bounce, self.lut, self.effects) = (mirror, bounce, lut, effects);
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_views_look_along_the_axes_as_a_camera() {
        let eye = Vec3::new(1.0, 2.0, 3.0);
        for face in 0..6 {
            let v = face_view(eye, 0.1, face, 64);
            let mut axis = [0.0; 3];
            axis[face / 2] = if face % 2 == 0 { 1.0 } else { -1.0 };
            assert_eq!([v.forward.x, v.forward.y, v.forward.z], axis, "{face}");
            // a camera's up is right x forward (`View::new`)
            let up = v.right.cross(v.forward);
            assert_eq!([up.x, up.y, up.z], [v.up.x, v.up.y, v.up.z], "{face}");
            assert_eq!(v.flat_right.y, 0.0, "{face}");
            // the pixel centres at the edges are half a pixel short of a quarter turn
            let edge = v.ray(0, 32);
            let side = edge.dot(v.right) / edge.dot(v.forward);
            assert!((side + 63.0 / 64.0).abs() < 1e-6, "{face}: {side}");
            assert_eq!(v.to_view(eye + v.forward).z, 1.0, "{face}");
        }
        // as a level camera looking along -z
        let cam = knorke_scene3d::camera::Camera {
            position: eye,
            fov_y: 90.0,
            ..Default::default()
        };
        let (a, b) = (
            View::new(&cam, 64, 64, 0.0),
            face_view(eye, cam.near, 5, 64),
        );
        for (x, y) in [(a.forward, b.forward), (a.right, b.right), (a.up, b.up)] {
            assert!((x - y).length() < 1e-6);
        }
        assert!((a.focal - b.focal).abs() < 1e-4 && (a.tan_l - b.tan_l).abs() < 1e-5);
    }

    #[test]
    fn the_table_holds_every_halved_size_and_the_sides() {
        assert_eq!(entries(1), 6 + 6);
        assert_eq!(entries(4), 6 * (16 + 4 + 1) + 6);
        // the largest size fits one compute pass
        assert!((entries(MAX_SIZE) + PLACE_ENTRIES * most(MAX_SIZE)).div_ceil(64) <= 65535);
    }
}
