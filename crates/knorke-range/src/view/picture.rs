//! One picture of a [`View`], put together step by step: the place, its lights, the figures, what
//! flies about and the marks for the player.

use knorke_scene3d::sea::Moment as Sea;

use super::*;

/// What the steps of one picture share.
struct Shot<'a> {
    world: &'a World,
    /// In ticks, and in seconds.
    now: f32,
    time: f64,
    /// Since the last picture.
    seconds: f32,
    camera: Camera,
    view: Projection,
    /// How far the nearest head is from the eye.
    nearest: f32,
    /// Where the player's gun would be: low on the right.
    muzzle: Vec3,
    dread: f32,
}

impl Shot<'_> {
    /// A face fills the picture.
    fn close(&self) -> bool {
        self.nearest < 1.5
    }

    /// Ticks since `tick`, which counts from 1; 0 was never.
    fn since(&self, tick: u32) -> f32 {
        match tick {
            0 => f32::MAX,
            tick => self.now - (tick - 1) as f32,
        }
    }
}

/// A mesh with a `texture` in full light.
fn solid(texture: i32) -> MeshDraw {
    MeshDraw::new(texture, 1.0, false)
}

/// Something that shines and takes no light.
fn shining(position: Vec3, size: f32, color: Srgba8, alpha: f32, texture: i32) -> DrawItem {
    DrawItem::Particle(Particle {
        position,
        size,
        color,
        texture,
        flags: PARTICLE_EMISSIVE,
        alpha,
    })
}

/// The same, added to what is behind it.
fn glowing(position: Vec3, size: f32, color: Srgba8, alpha: f32, texture: i32) -> DrawItem {
    DrawItem::Particle(Particle {
        position,
        size,
        color,
        texture,
        flags: PARTICLE_EMISSIVE | PARTICLE_ADDITIVE,
        alpha,
    })
}

/// A mark for the player.
fn dot(position: Vec3, size: f32, color: u32) -> DrawItem {
    shining(position, size, Srgba8::from_rgb_u32(color), 1.0, -1)
}

impl Puppet {
    /// Goes to `pos`; returns whether it walks. Positions change once per tick, pictures come more
    /// often.
    fn walks(&mut self, pos: Vec2, now: f32) -> bool {
        if pos != self.pos {
            let ticks = now - self.moved;
            if (0.5..2.5).contains(&ticks) {
                let way = (pos - self.pos).length();
                self.speed = way / ticks * TICKS_PER_SECOND as f32;
            }
            self.pos = pos;
            self.moved = now;
        }
        (0.0..2.5).contains(&(now - self.moved))
    }
}

/// The motion of a guard: which clip, how long it fades into it and how much faster than made it
/// plays.
fn motion(
    shot: &Shot<'_>,
    g: &Guard,
    figure: &body::Figure,
    walks: Option<f32>,
) -> (u32, f32, f32) {
    if g.health <= 0 {
        (body::DEAD, 0.05, 1.0)
    } else if shot.since(g.fired) < 0.3 * TICKS_PER_SECOND as f32 {
        (body::FIRE, 0.04, 1.0)
    } else if let Some(speed) = walks {
        let (gait, faster) = figure.gait(speed);
        (gait, 0.2, faster)
    } else if g.awake {
        (body::AIM, 0.25, 1.0)
    } else {
        (body::IDLE, 0.3, 1.0)
    }
}

/// What the face of a guard shows; `asked` is what [`View::feel`] asked for.
fn mood(shot: &Shot<'_>, g: &Guard, asked: Option<Mood>, led: Option<&Led>) -> Mood {
    if let Some(mood) = led.and_then(|l| l.mood) {
        mood
    } else if g.health <= 0 {
        Mood::Dead
    } else if shot.since(g.hit) < 0.8 * TICKS_PER_SECOND as f32
        || led.is_some_and(|l| l.limp.is_some())
    {
        Mood::Pain
    } else if let Some(mood) = asked {
        mood
    } else if g.awake {
        Mood::Angry
    } else if shot.dread > 0.5 {
        Mood::Fear
    } else {
        Mood::Neutral
    }
}

/// The ground below a figure at `at` on the beach, and the water it stands in.
fn flood(sea: &Sea, at: Vec2) -> (f32, Option<Flood>) {
    let (ground, water) = (crate::beach::height(at), sea.at(at));
    let flood = (water.level > ground + 0.1).then(|| Flood {
        level: water.level,
        flow: Vec3::new(water.flow.x, 0.0, water.flow.y),
    });
    (ground, flood)
}

impl<'d> View<'d> {
    /// [`View::draw_into`] at the size of `target`; `shrunk` = it is made smaller afterwards.
    #[allow(clippy::too_many_arguments)] // those of `draw_into` and one more
    pub(super) fn draw(
        &mut self,
        pool: &impl Parallel,
        cmd: &mut CommandBuffer<'d>,
        target: TextureRef<'_>,
        shrunk: bool,
        world: &World,
        eye: &Player,
        now: f32,
    ) -> Result<(), Diagnostic> {
        self.build_boards(world, now);
        let shot = self.shot(target, world, eye, now);
        let mut options = self.options(&shot, shrunk);
        self.list.clear();
        self.draw_place(&mut options);
        // the light of the yard's walls; a beach has none
        let yard = self.mode != WorldMode::Beach;
        if yard {
            self.take_yard_light(cmd, &shot, &options)?;
        }
        dread::darken(shot.dread, &mut options, &mut self.scene);
        self.draw_lamps(&shot);
        let blast = self.draw_props(&shot);
        self.draw_portals(shot.time);
        self.light_player(&shot, blast);
        self.draw_guards(pool, &shot);
        self.draw_shots(&shot);
        self.draw_marks(&shot);

        let frame = Frame3d {
            scene: &self.scene,
            list: &self.list,
            view: shot.view,
            time: shot.time,
            options,
            palette: None,
        };
        self.held = self.hold_detail.then(|| self.held.unwrap_or(shot.view));
        self.renderer.freeze_selection(self.held);
        if yard {
            self.renderer.prefetch_geometry_lit(self.yard, &frame)?;
        }
        self.renderer.prepare(&frame, target)?;
        self.renderer.record(cmd, target)
    }

    /// Brings boards and bullet marks up to date.
    fn build_boards(&mut self, world: &World, now: f32) {
        let fall = fall(world, now);
        // Shots and resets change the impacts; both show in `shots` and `fired`.
        let key = (fall, world.shots ^ world.fired.rotate_left(16));
        if self.built != Some(key) {
            boards(world, &fall, &mut self.scratch);
            let mesh = self.scene.meshes.get_mut(self.boards).expect("boards");
            mesh.set_vertices(&self.scratch);
            marks(world, &mut self.scene.stains);
            self.built = Some(key);
        }
    }

    /// Where the picture is taken from and when.
    fn shot<'a>(
        &mut self,
        target: TextureRef<'_>,
        world: &'a World,
        eye: &Player,
        now: f32,
    ) -> Shot<'a> {
        let camera = self.led.map_or(
            Camera {
                position: eye.eye(),
                yaw: eye.yaw,
                pitch: eye.pitch,
                fov_y: 65.0,
                ..Camera::default()
            },
            |l| l.camera,
        );
        let (w, h) = (target.width() as usize, target.height() as usize);
        let view = Projection::new(&camera, w, h, 0.0);
        let heads = self.guards.iter().filter_map(|p| p.head);
        let seconds = ((now - self.drawn) / TICKS_PER_SECOND as f32).clamp(0.0, 0.1);
        self.drawn = now;
        Shot {
            world,
            now,
            time: f64::from(now) / TICKS_PER_SECOND as f64,
            seconds,
            camera,
            nearest: heads
                .map(|h| (h - view.eye).length())
                .fold(f32::MAX, det::min),
            muzzle: view.eye + view.forward * 0.6 + view.right * 0.14 - view.up * 0.11,
            view,
            dread: self.dread.clamp(0.0, 1.0),
        }
    }

    /// The renderer's options for the yard.
    fn options(&self, shot: &Shot<'_>, shrunk: bool) -> Options3d {
        let (night, close, nearest) = (self.night, shot.close(), shot.nearest);
        let mut options = Options3d {
            background: Srgba8::from_rgb_u32(if night { NIGHT_SKY } else { SKY }),
            texture_lod: true,
            lighting: true,
            // The yard is open: blue from the sky, a warm bounce from the sunlit floor. This
            // lights the probe's pictures; the frame takes its light from them.
            environment: Some(Environment {
                zenith: Srgba8::from_rgb_u32(0x80_a8_dc),
                horizon: Srgba8::from_rgb_u32(0xc0_d8_ec),
                ground: Srgba8::from_rgb_u32(0x9a_90_80),
                strength: if night { 0.045 } else { 0.6 },
            }),
            probe: Some(Probe {
                // The walls and the floor; no lid, the sky is far away.
                room: Some((Vec3::new(-HALF, 0.0, -HALF), Vec3::new(HALF, 1.0e4, HALF))),
                strength: 1.0,
            }),
            soft_cutouts: shrunk,
            ambient_occlusion: self.ambient_occlusion,
            // by day it is no more than a haze over the far wall
            mist: self.mist.map(|m| Mist {
                density: m.density * if night { 1.0 } else { 0.1 },
                ..m
            }),
            exposure: self.exposure,
            reflections: self.reflections,
            // comes in softly from two metres on
            focus: (self.focus && nearest < 2.0).then(|| Focus {
                distance: nearest + 0.25,
                blur: 0.02 * det::min(2.0 - nearest, 1.0),
            }),
            inspect: self.inspect,
            shadow_res: 2048,
            shadow_half: 32.0,
            // on a face that fills the picture the shadow of a strand is finer than anywhere else
            shadow_near: self.near_shadows * if close { 0.4 } else { 1.0 },
            shadow_soft: 0.035,
            // Only the flashlight's: one map, it sees the whole yard.
            point_shadow_res: 1024,
            // near by the taps of a wide edge would show as copies of each strand
            point_shadow_soft: if close { 0.008 } else { 0.03 },
            ..Options3d::default()
        };
        options.look.set_sky_gradient(
            Srgba8::from_rgb_u32(if night { 0x02_03_08 } else { 0x3c_6c_b4 }),
            60.0,
        );
        options
    }

    /// The beach or the yard, in the light of its sky.
    fn draw_place(&mut self, options: &mut Options3d) {
        let (sun, ambient) = Self::sky_light(self.night);
        (self.scene.lights.sun, self.scene.lights.ambient) = (Some(sun), ambient);
        if self.mode == WorldMode::Beach
            && let Some(beach) = &self.beach
        {
            beach.draw(&mut self.list);
            beach::Beach::light(options, &mut self.scene);
        } else {
            let [masonry, slab, ..] = self.textures;
            self.list.push(DrawItem::Mesh(self.yard, solid(masonry)));
            self.list.push(DrawItem::Mesh(self.floor, solid(slab)));
        }
    }

    /// Takes the light of what never moves, once by day and once by night: the walls, the pillars
    /// and the floor under the sky, without the player's lights.
    fn take_yard_light(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        shot: &Shot<'_>,
        options: &Options3d,
    ) -> Result<(), Diagnostic> {
        let anew = self.probed != Some(self.night);
        if !anew && (!self.places || self.placed) {
            return Ok(());
        }
        let dark = Self::flash_light(shot.muzzle, 0.0);
        let lights = &mut self.scene.lights;
        lights.set(self.flash, dark);
        lights.set(self.torch, Self::torch_light(&shot.view, false, 0.0));
        lights.set(self.halo, dark);
        self.lamps.light(&mut self.scene, 0.0, 0.0).for_each(drop);
        let middle = Camera {
            position: PROBE_AT,
            ..Camera::default()
        };
        let frame = Frame3d {
            scene: &self.scene,
            list: &self.list,
            view: Projection::new(&middle, 1, 1, 0.0),
            time: shot.time,
            options: *options,
            palette: None,
        };
        if anew {
            self.renderer.take_probe(cmd, &frame, PROBE_SIZE)?;
            self.probed = Some(self.night);
        }
        self.placed = self.places
            && self
                .renderer
                .take_light(cmd, &frame, &PLACES, PLACES_AT_ONCE)?;
        Ok(())
    }

    /// The lamps of dread and their glow.
    fn draw_lamps(&mut self, shot: &Shot<'_>) {
        let soft = self.textures[3];
        for (at, color, bright) in self.lamps.light(&mut self.scene, shot.dread, shot.time) {
            if bright > 0.0 {
                self.list.push(glowing(at, 0.9, color, bright, soft));
            }
        }
    }

    /// Boards, crates and what stands in the playground; returns the light of a blast there.
    fn draw_props(&mut self, shot: &Shot<'_>) -> Option<PointLight> {
        let [_, _, rings, _, planks] = self.textures;
        // nobody shoots in a playground or hub
        if self.mode == WorldMode::Range {
            self.list.push(DrawItem::Mesh(self.boards, solid(rings)));
        }
        if self.crates_drawn {
            self.list.push(DrawItem::Mesh(self.crates, solid(planks)));
        }
        let stations = self.stations.as_mut();
        let stations = stations.filter(|_| self.mode == WorldMode::Play)?;
        stations.draw(&mut self.list, shot.view.eye, shot.now);
        let (at, far) = stations.blast()?;
        Some(PointLight {
            radius: 14.0,
            ..Self::flash_light(at + UP * 0.5, 9.0 * (1.0 - far))
        })
    }

    fn draw_portals(&mut self, time: f64) {
        let [masonry, _, _, soft, _] = self.textures;
        for portal in &self.portals {
            self.list.push(DrawItem::Mesh(portal.frame, solid(masonry)));
            self.list
                .push(DrawItem::Mesh(portal.sign, solid(portal.sign_tex)));
            let field = MeshDraw {
                alpha: 0.42,
                blend: BLEND_ADD,
                cast: false,
                ..MeshDraw::new(portal.field_tex, 2.2, false)
            };
            self.list.push(DrawItem::Mesh(portal.field, field));
            let turn = Quat::from_axis_angle(UP, portal.yaw);
            for k in 0..8_u32 {
                let phase = (time as f32 * 0.6 + k as f32 * 0.125).fract();
                let side = (hash01(k, 1, 0) * 2.0 - 1.0) * 0.9;
                let at = portal.at + turn.rotate(Vec3::new(side, 0.2 + 2.3 * phase, 0.0));
                let alpha = (phase * (1.0 - phase) * 4.0) * 0.7;
                self.list.push(glowing(at, 0.14, portal.color, alpha, soft));
            }
        }
    }

    /// How bright the player's shot still is, 0 to 1.
    fn shot_glow(shot: &Shot<'_>) -> f32 {
        (1.0 - shot.since(shot.world.fired) / 4.0).clamp(0.0, 1.0)
    }

    /// The lights the player brings: the flash of a shot, or in its place a `blast`, what the
    /// clothes throw and the flashlight.
    fn light_player(&mut self, shot: &Shot<'_>, blast: Option<PointLight>) {
        let flash = || Self::flash_light(shot.muzzle, 2.5 * Self::shot_glow(shot));
        let lights = &mut self.scene.lights;
        lights.set(self.flash, blast.unwrap_or_else(flash));
        let head = self.guards[0].head;
        // from inside the chest: it lights the arms, the floor and the mist, not the shirt itself
        let halo = self.worn.glow.zip(head).map_or(
            Self::flash_light(shot.muzzle, 0.0),
            |(color, head)| PointLight {
                color,
                radius: 2.5,
                ..Self::flash_light(head - UP * 0.4, 0.06)
            },
        );
        lights.set(self.halo, halo);
        // a led figure holds it itself, so its beam shows from behind; in its face it is the camera's
        let mut torch = match self.led.zip(head) {
            Some((l, head)) if !shot.close() => {
                let to = |x, y, z| l.place.rotation.rotate(Vec3::new(x, y, z));
                Self::torch_at(
                    head - UP * 0.4 + to(-0.2, 0.0, 0.4),
                    to(0.0, -0.12, 1.0),
                    self.flashlight,
                )
            }
            _ => {
                // held straight it would miss a face near by
                let turned = det::max(0.1, 1.0 / det::max(shot.nearest, 0.3) - 0.4);
                Self::torch_light(&shot.view, self.flashlight, turned)
            }
        };
        // the only light one has, but its battery is no better than the lamps
        torch.strength *= 1.0 + shot.dread * (1.7 * dread::loose(shot.time, 99) - 1.0);
        lights.set(self.torch, torch);
    }

    /// The guards: each picks its motion from the game and fades into it.
    fn draw_guards(&mut self, pool: &impl Parallel, shot: &Shot<'_>) {
        let beach = self.beach.as_ref();
        let beach = beach.filter(|_| self.mode == WorldMode::Beach);
        let sea = beach.map(|b| b.sea(shot.time));
        let shown = if self.led.is_some() {
            1
        } else {
            self.guards.len()
        };
        for own in 0..shown {
            self.draw_guard(pool, shot, own, sea.as_ref());
        }
    }

    fn draw_guard(&mut self, pool: &impl Parallel, shot: &Shot<'_>, own: usize, sea: Option<&Sea>) {
        let led = self.led.as_ref();
        let g = &shot.world.guards[own];
        let puppet = &mut self.guards[own];
        let actor = &mut self.worn.actors[own];
        let walks = puppet.walks(g.pos, shot.now).then_some(puppet.speed);
        let (clip, fade, rate) = led.map_or_else(
            || motion(shot, g, &self.worn.figure, walks),
            |l| (l.clip, l.fade, l.rate),
        );
        actor.animator.play(clip, fade);
        actor.animator.advance(shot.seconds, rate);
        if g.awake && g.health > 0 {
            let to = shot.world.player.pos - g.pos;
            puppet.yaw = det::atan2(to.x, to.y);
        }
        let place = led.map_or(puppet.place(), |l| l.place);
        self.interests.clear();
        if led.is_some() {
            self.interests.push(Interest {
                id: 0,
                at: shot.camera.position,
                pull: 1.0,
            });
        } else {
            interests(shot.world, own, shot.now, &mut self.interests);
        }
        let at = place.translation;
        let near = |b: &&Block| {
            let off = |at: f32, low: f32, high: f32| at - at.clamp(low, high);
            let (x, z) = (off(at.x, b.low.x, b.high.x), off(at.z, b.low.z, b.high.z));
            x * x + z * z < NEAR * NEAR
        };
        self.near.clear();
        self.near.extend(self.blocks.iter().filter(near));
        let (floor, water) = sea.map_or((0.0, None), |sea| flood(sea, Vec2::new(at.x, at.z)));
        let away = (at - shot.camera.position).length();
        let moment = body::Moment {
            place,
            seconds: shot.seconds,
            wind: self.wind,
            floor,
            water,
            blocks: &self.near,
            balls: &self.balls,
            poke: self.poke.filter(|_| own == 0),
            far: away > CLOTH_REACH,
            stiff: away > FACE_REACH,
            bra: self.bra,
            mood: mood(shot, g, puppet.mood, led),
            stance: led.and_then(|l| l.stance),
            reach: led.and_then(|l| l.reach),
            limp: led.and_then(|l| l.limp),
            blow: led.and_then(|l| l.blow),
            interests: &self.interests,
        };
        let muzzle = self.worn.figure.pose(pool, actor, &moment);
        puppet.muzzle = muzzle.unwrap_or_else(|| place.apply(guard::MUZZLE));
        puppet.head = self.worn.figure.head();
        if own == 0 {
            for (at, way, much, slime) in self.water.0.drain(..) {
                if let Some([_, rest]) = self.worn.figure.struck(at, way) {
                    actor.soaked.hit(rest, much, slime);
                }
            }
        }
        actor.soaked.step(shot.seconds);
        if let Some(ball) = actor.poke {
            let mesh = self.scene.meshes.get_mut(self.pearl.0).expect("pearl");
            mesh.set_round(play::globe(ball.at[1], ball.radius));
            self.list
                .push(DrawItem::Mesh(self.pearl.0, solid(self.pearl.1)));
        }
        if let Some(sea) = sea {
            self.draw_traces(shot, own, sea, place);
        }
        // Bright for a moment when hit.
        let light = if shot.since(g.hit) < 5.0 { 3.0 } else { 1.0 };
        let near = ((HAIR_REACH[1] - away) / (HAIR_REACH[1] - HAIR_REACH[0])).clamp(0.0, 1.0);
        let hairs = (near * self.hairs, self.hair_shadows);
        let how = (away > FACE_REACH, light, self.laid_off, hairs);
        let actor = &self.worn.actors[own];
        (self.worn.figure).draw(actor, how, &mut self.scene, &mut self.list);
    }

    /// What the figure posed last leaves on the beach: prints, drops and bubbles.
    fn draw_traces(&mut self, shot: &Shot<'_>, own: usize, sea: &Sea, place: Xform) {
        let (Some(beach), Some(soles)) = (&self.beach, self.worn.figure.soles()) else {
            return;
        };
        let (traces, list) = (&mut self.traces, &mut self.list);
        let (view, seconds, time) = (&shot.view, shot.seconds, shot.time);
        traces.follow(soles, seconds, time, beach::Beach::floor(sea));
        self.worn.actors[own].wet = traces.wet();
        self.scene.stains.clear();
        self.scene.stains.extend(traces.prints());
        if let Some(head) = self.worn.figure.head() {
            let ahead = place.rotation.rotate(Vec3::new(0.0, -0.04, 0.1));
            traces.breathe(head + ahead, seconds, time, beach::Beach::floor(sea));
        }
        let mut put = |(at, size, alpha), color, texture| {
            list.push(shining(at, size, color, alpha, texture));
        };
        let air = Srgba8::rgb(190, 232, 240);
        // through the surface one sees neither
        if view.eye.y < sea.at(Vec2::new(view.eye.x, view.eye.z)).level {
            traces.bubbles(time).for_each(|b| put(b, air, beach.bubble));
        } else {
            let (white, soft) = (Srgba8::rgb(236, 244, 250), self.textures[3]);
            traces.drops(time).for_each(|d| put(d, white, soft));
            traces.spray(time).for_each(|d| put(d, white, beach.spray));
        }
        // a row of bubbles shows how much air is left
        let left = self.led.map_or(1.0, |l| l.air) * AIR as f32;
        if left < AIR as f32 - 0.05 {
            let size = |k: usize| (left - k as f32).clamp(0.0, 1.0).sqrt();
            for k in (0..AIR).filter(|&k| size(k) > 0.0) {
                let x = (k as f32 - 0.5 * (AIR - 1) as f32) * 0.0095;
                // nearer than any wave, or one before the lens would cover it
                let at = view.eye + (view.forward * HUD + view.right * x - view.up * 0.09) * CLOSE;
                put((at, CLOSE * 0.008 * size(k), 0.95), air, beach.bubble);
            }
        }
    }

    /// Sparks where shots hit and the flashes of the guns.
    fn draw_shots(&mut self, shot: &Shot<'_>) {
        let (world, soft) = (shot.world, self.textures[3]);
        let rgb = Srgba8::from_rgb_u32;
        for i in &world.impacts {
            let age = (shot.now - i.tick as f32) / TICKS_PER_SECOND as f32;
            if !(0.0..SPARK_LIFE).contains(&age) {
                continue;
            }
            let (a, b) = across(i.normal);
            for k in 0..SPARKS {
                let r = |channel| hash01(i.tick, k, channel);
                let speed =
                    i.normal * (1.0 + 2.5 * r(0)) + (a * (r(1) - 0.5) + b * (r(2) - 0.5)) * 4.0;
                let at = i.pos + i.normal * 0.02 + speed * age - UP * (4.9 * age * age);
                let left = 1.0 - age / SPARK_LIFE;
                self.list
                    .push(glowing(at, 0.04 * left, rgb(0xff_c8_60), left, -1));
            }
        }
        let glow = Self::shot_glow(shot);
        if glow > 0.0 {
            let color = rgb(0xff_e0_a0);
            self.list
                .push(glowing(shot.muzzle, 0.3 * glow, color, glow, soft));
        }
        // A guard's shot flashes at the mouth of its gun.
        for (g, puppet) in world.guards.iter().zip(&self.guards) {
            let fade = 1.0 - shot.since(g.fired) / 6.0;
            if fade > 0.0 {
                let color = rgb(0xff_d0_80);
                self.list
                    .push(glowing(puppet.muzzle, 0.8 * fade, color, fade, soft));
            }
        }
    }

    /// The marks for the player.
    fn draw_marks(&mut self, shot: &Shot<'_>) {
        let (world, view) = (shot.world, &shot.view);
        let middle = view.eye + view.forward * HUD;
        // Red over the picture when the player is hit; it stays while the player is dead.
        let pain = match world.hurt {
            0 => 0.0,
            _ if world.health <= 0 => 0.45,
            hurt => 0.45 * (1.0 - shot.since(hurt) / 20.0).clamp(0.0, 1.0),
        };
        if pain > 0.0 {
            // One plain square, larger than the picture at this distance.
            let red = Srgba8::from_rgb_u32(0xff_10_08);
            self.list.push(glowing(middle, 1.0, red, pain, -1));
        }
        if self.led.is_none_or(|l| l.aims) {
            self.list.push(dot(middle, 0.002, 0xff_ff_ff));
        }
        if self.led.is_some() {
            return;
        }
        // `i` of a row of `n` dots, `up` from the middle
        let place = |i: usize, n: usize, up: f32| {
            let x = (i as f32 - 0.5 * (n - 1) as f32) * 0.009;
            middle + view.right * x + view.up * up
        };
        // Along the lower edge one dot per board: red standing, green down.
        for (i, &down) in world.down.iter().enumerate() {
            let color = if down == 0 { 0xd0_30_28 } else { 0x40_d0_50 };
            let at = place(i, BOARDS.len(), -0.105);
            self.list.push(dot(at, 0.005, color));
        }
        // Along the upper edge: one dot per hit the player still takes.
        for i in 0..PLAYER_HEALTH {
            let color = if i < world.health {
                0xf0_f0_f0
            } else {
                0x30_30_30
            };
            let at = place(i as usize, PLAYER_HEALTH as usize, 0.105);
            self.list.push(dot(at, 0.005, color));
        }
    }
}
