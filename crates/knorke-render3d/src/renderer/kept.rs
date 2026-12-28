//! Shadow maps that are kept from frame to frame (`Options3d::shadow_levels`; Unreal: Virtual Shadow Maps). What has
//! looked the same for a while stands: it is drawn into the kept maps once. What moves goes on top of a copy of them
//! every frame.
//!
//! The sun's boxes lie around the eye like the rings of a target, each twice as wide as the last (Losasso and Hoppe,
//! "Geometry Clipmaps", 2004). A place in the world always falls on the same texel of a box's map, counted around its
//! edges, so when the eye moves only the strips that come into the box are drawn. Everything is drawn with the lowest
//! depth kept by the blending, not by a depth test: then neither the order nor what was drawn before shows.
use super::*;
use knorke_gpu::sys::rect::SDL_Rect;

/// After so many frames in which it looks the same a thing counts as standing.
const SETTLE: u8 = 8;
/// The boxes move in steps of so many of a map's width: a wider strip less often costs about as much as a thin one.
const STEPS: u32 = 32;
/// Most places that are drawn anew one by one in a box.
const PLACES: usize = 8;
/// The boxes of the sun lie side by side in so many columns of the texture.
const COLUMNS: u32 = 4;

/// One draw that casts this frame.
#[derive(Clone, Copy, Debug)]
struct Caster {
    key: u64,
    bounds: Bounds,
    stands: bool,
}

/// What casts, sorted into what stands and what moves.
#[derive(Default)]
pub(super) struct Casters {
    /// By the place in `shadow_draws`.
    now: Vec<Caster>,
    standing: Vec<(u64, Bounds)>,
    /// What does not stand yet, and for how many frames it has looked the same.
    young: Vec<(u64, u8)>,
    /// The same of the frame before, for their memory.
    old: Vec<(u64, Bounds)>,
    old_young: Vec<(u64, u8)>,
    /// Where something came to stand or stands no longer.
    changed: Vec<Bounds>,
}

impl Casters {
    /// After `now` is filled.
    fn sort_out(&mut self) {
        std::mem::swap(&mut self.standing, &mut self.old);
        std::mem::swap(&mut self.young, &mut self.old_young);
        self.standing.clear();
        self.young.clear();
        self.changed.clear();
        let first = self.old.is_empty() && self.old_young.is_empty();
        for c in &mut self.now {
            let find = |k: u64| self.old.binary_search_by_key(&k, |s| s.0).is_ok();
            c.stands = first || find(c.key);
            if !c.stands {
                let known = self.old_young.binary_search_by_key(&c.key, |s| s.0);
                let age = known.map_or(0, |k| self.old_young[k].1 + 1);
                c.stands = age >= SETTLE;
                if c.stands {
                    self.changed.push(c.bounds);
                } else {
                    self.young.push((c.key, age));
                }
            }
            if c.stands {
                self.standing.push((c.key, c.bounds));
            }
        }
        self.standing.sort_unstable_by_key(|s| s.0);
        self.young.sort_unstable_by_key(|s| s.0);
        for s in &self.old {
            if self.standing.binary_search_by_key(&s.0, |s| s.0).is_err() {
                self.changed.push(s.1);
            }
        }
    }
}

/// A rectangle of texels: from, up to but not with. In a box they are counted from the middle of the world, right and
/// down as the map shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    from: [i64; 2],
    to: [i64; 2],
}

impl Area {
    fn cut(self, o: Area) -> Option<Area> {
        let from = [0, 1].map(|i| self.from[i].max(o.from[i]));
        let to = [0, 1].map(|i| self.to[i].min(o.to[i]));
        (from[0] < to[0] && from[1] < to[1]).then_some(Area { from, to })
    }

    fn join(self, o: Area) -> Area {
        Area {
            from: [0, 1].map(|i| self.from[i].min(o.from[i])),
            to: [0, 1].map(|i| self.to[i].max(o.to[i])),
        }
    }

    /// Adds itself to `all`, as one with what it overlaps.
    fn add_to(self, all: &mut Vec<Area>) {
        if let Some(a) = all.iter_mut().find(|a| a.cut(self).is_some()) {
            *a = a.join(self);
        } else if all.len() < PLACES {
            all.push(self);
        } else if let Some(a) = all.last_mut() {
            *a = a.join(self);
        }
    }

    /// The parts of it that lie on one copy each of a map of `res` texels, with the number of that copy.
    fn parts(self, res: i64) -> impl Iterator<Item = ([i64; 2], Area)> {
        let first = self.from.map(|v| v.div_euclid(res));
        let last = self.to.map(|v| (v - 1).div_euclid(res));
        (first[1]..=last[1]).flat_map(move |y| {
            (first[0]..=last[0]).filter_map(move |x| {
                let from = [x * res, y * res];
                let whole = Area {
                    from,
                    to: from.map(|v| v + res),
                };
                Some(([x, y], self.cut(whole)?))
            })
        })
    }
}

/// One box of the sun.
#[derive(Clone, Debug, Default)]
struct Level {
    half: f32,
    /// Its first texel.
    from: [i64; 2],
    /// Where something moved in the last frame, and in this one.
    moved: Vec<Area>,
    moves: Vec<Area>,
    /// Where the kept map is drawn anew.
    anew: Vec<Area>,
}

/// A part of a map to draw.
#[derive(Clone, Copy, Debug)]
struct Job {
    /// Upper left corner of the map in the texture, and the part of the texture that is drawn: corner, size.
    map: [u32; 2],
    part: [u32; 4],
    rows: SunRows,
    anchor: [i32; 4],
    /// Its draws: `draws[draws.0..draws.1]` index `shadow_draws`.
    draws: (u32, u32),
    /// Single hairs too.
    hairs: bool,
}

/// The sun's kept boxes.
#[derive(Default)]
pub(super) struct Levels<'d> {
    /// The maps of what stands, and the same with what moves on top, from the first thing that moves on.
    kept: Option<Texture<'d>>,
    over: Option<Texture<'d>>,
    /// What the maps were drawn for (`None` = they hold nothing), and what they are after the next `record`.
    pub(super) of: Option<u64>,
    pub(super) pending: Option<u64>,
    /// The finest first.
    levels: Vec<Level>,
    /// Texels a side of a map.
    res: u32,
    /// What stands, then what moves.
    jobs: Vec<Job>,
    moving: Vec<Job>,
    draws: Vec<u32>,
    /// Parts of `kept` that `over` takes: corner, size.
    copies: Vec<[u32; 4]>,
    /// This frame's maps are drawn or were right already.
    on: bool,
}

impl Options3d {
    /// How many kept boxes the sun has, 0 = the old ones.
    pub(super) fn levels(&self) -> u32 {
        match self.shadow_levels {
            0 => 0,
            n => u32::from(n).clamp(2, MOST_LEVELS as u32),
        }
    }

    /// Half the side of the finest box single hairs cast into, if there is one.
    pub(super) fn finest(&self) -> Option<f32> {
        match self.levels() {
            0 => (self.shadow_near > 0.0).then_some(self.shadow_near),
            n => Some(self.shadow_half * 0.5_f32.powi(n as i32 - 1)),
        }
    }
}

impl<'d> Levels<'d> {
    pub(super) fn memory(&self, held: &mut memory::Held) {
        held.texture("kept sun shadow maps", &self.kept);
        held.texture("sun shadow maps with what moves", &self.over);
    }

    /// The maps of this frame, if it has kept ones.
    pub(super) fn map(&self) -> Option<&Texture<'d>> {
        self.over
            .as_ref()
            .or(self.kept.as_ref())
            .filter(|_| self.on)
    }

    pub(super) fn begin(&mut self) {
        self.jobs.clear();
        self.moving.clear();
        self.draws.clear();
        self.copies.clear();
        self.pending = None;
        // what changed in a frame without them is lost
        self.of = self.of.filter(|_| self.on);
        self.on = false;
    }

    /// Maps drawn and draw calls into them.
    pub(super) fn count(&self, hairs: u32) -> (u32, u32) {
        let drawn = |jobs: &[Job]| {
            let new = |(i, j): (usize, &Job)| jobs[..i].iter().all(|o| o.map != j.map);
            let maps = jobs.iter().enumerate().filter(|&j| new(j)).count() as u32;
            let hairs = |j: &Job| if j.hairs { hairs } else { 0 };
            let calls = jobs.iter().map(|j| j.draws.1 - j.draws.0 + hairs(j));
            (maps, calls.sum::<u32>())
        };
        let (stands, moves) = (drawn(&self.jobs), drawn(&self.moving));
        (stands.0 + moves.0, stands.1 + moves.1)
    }
}

/// The texels of a box with such a `texel` that `b` may cover, seen along the axes `right` and `down`; everything for a
/// thing without bounds.
fn area_of(b: &Bounds, right: Vec3, down: Vec3, texel: f32) -> Area {
    let (centre, reach) = ((b.0 + b.1) * 0.5, (b.1 - b.0) * 0.5);
    let along = |axis: Vec3| {
        let far = (axis.x * reach.x).abs() + (axis.y * reach.y).abs() + (axis.z * reach.z).abs();
        let at = centre.dot(axis);
        if at.is_finite() && far.is_finite() {
            // a texel more for what is rounded, single hairs are as wide as one
            let ends = [(at - far) / texel - 2.0, (at + far) / texel + 3.0];
            ends.map(|v| v.floor() as i64)
        } else {
            [i64::MIN / 4, i64::MAX / 4]
        }
    };
    let (x, y) = (along(right), along(down));
    Area {
        from: [x[0], y[0]],
        to: [x[1], y[1]],
    }
}

/// The part of a box that is new when it moves from `old` to `new`: at most a strip on one side and one above or below.
fn strips(old: Area, new: Area) -> [Option<Area>; 2] {
    let Some(both) = old.cut(new) else {
        return [Some(new), None];
    };
    let beside = |from: [i64; 2], to: [i64; 2]| Area { from, to }.cut(new);
    let side = if both.from[0] > new.from[0] {
        beside(new.from, [both.from[0], new.to[1]])
    } else {
        beside([both.to[0], new.from[1]], new.to)
    };
    let other = if both.from[1] > new.from[1] {
        beside(new.from, [new.to[0], both.from[1]])
    } else {
        beside([new.from[0], both.to[1]], new.to)
    };
    [side, other]
}

impl<'d> Renderer3d<'d> {
    /// Sorts the frame's `shadow_draws` into what stands and what moves.
    pub(super) fn sort_casters(&mut self, frame: &Frame3d<'_>) {
        let mut casters = std::mem::take(&mut self.standing);
        let eye = frame.view.stand();
        let textures = self.texture_key(frame.scene);
        casters.now.clear();
        for d in &self.shadow_draws {
            let mut h = StableHasher::default();
            h.write_u64(frame.scene.textures.revision().0);
            // meshes and crowds say themselves which texture they show
            if matches!(d, ShadowDraw::Chunk { .. } | ShadowDraw::Casters { .. }) {
                h.write_u64(textures);
            }
            self.hash_draw(frame.scene, d, &mut h);
            let bounds = self.caster_bounds(frame.scene, d, eye, &mut h);
            casters.now.push(Caster {
                key: h.finish(),
                bounds,
                stands: false,
            });
        }
        casters.sort_out();
        self.standing = casters;
    }

    /// The programs that draw into kept maps.
    pub(super) fn prepare_kept(&mut self) -> Result<(), Diagnostic> {
        for p in KEPT..=KEPT_CLEAR {
            self.pipelines.get(&mut self.shaders, p, SHADOW_FORMAT)?;
        }
        Ok(())
    }

    /// Around what `d` casts. Where the eye picks the columns that cast, its place goes into the key `h`.
    fn caster_bounds(
        &self,
        scene: &Scene3d,
        d: &ShadowDraw,
        eye: Vec3,
        h: &mut StableHasher,
    ) -> Bounds {
        let everywhere = (Vec3::splat(f32::NEG_INFINITY), Vec3::splat(f32::INFINITY));
        match *d {
            ShadowDraw::Chunk {
                grid,
                chunk,
                shadow_only,
                farthest,
                ..
            } => {
                let (Some(sg), Some(g)) = (scene.grids.get(grid), self.grids.get(grid)) else {
                    return everywhere;
                };
                let heights = if shadow_only {
                    &g.shadow_heights
                } else {
                    &g.heights
                };
                let heights = heights[chunk as usize];
                if !chunk_reach(&sg.map, chunk, heights, eye, eye, farthest).1 {
                    h.write_u32(eye.x.to_bits());
                    h.write_u32(eye.z.to_bits());
                }
                chunk_box(&sg.map, chunk, heights)
            }
            ShadowDraw::Casters {
                first, vertices, ..
            } => {
                let quads = &self.caster_quads[first as usize..(first + vertices / 6) as usize];
                bounds(corners(quads.iter()))
            }
            ShadowDraw::Mesh {
                mesh,
                #[cfg(feature = "virtual-geometry")]
                virtual_pages,
                ..
            } => {
                #[cfg(feature = "virtual-geometry")]
                if virtual_pages {
                    return self.streams.get(mesh).map_or(everywhere, |s| s.bounds());
                }
                self.meshes.get(mesh).map_or(everywhere, |m| m.bounds)
            }
            ShadowDraw::Crowd(ref d) => self.crowds.get(d.crowd).map_or(everywhere, |c| c.bounds()),
        }
    }

    /// Plans the sun's kept boxes around the eye; `wide`: the widest of them as `sun_box` tells it.
    pub(super) fn prepare_levels(
        &mut self,
        frame: &Frame3d<'_>,
        wide: &SunBox,
        light: &mut FrameLight,
    ) -> Result<(), Diagnostic> {
        let mut sun = std::mem::take(&mut self.levels);
        let done = self.plan_levels(&mut sun, frame, wide, light);
        self.levels = sun;
        done
    }

    fn plan_levels(
        &mut self,
        sun: &mut Levels<'d>,
        frame: &Frame3d<'_>,
        wide: &SunBox,
        light: &mut FrameLight,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        let (count, res) = (o.levels(), o.shadow_res.max(1));
        let read = SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ;
        let size = (count.min(COLUMNS) * res, count.div_ceil(COLUMNS) * res);
        let new = cover::fit(&mut sun.kept, self.gpu, size, SHADOW_FORMAT, read)?;
        let mut h = StableHasher::default();
        for v in [wide.right, wide.up, wide.fwd] {
            [v.x, v.y, v.z]
                .iter()
                .for_each(|v| h.write_u32(v.to_bits()));
        }
        h.write_u32(wide.half.to_bits());
        h.write_u32(count);
        let key = h.finish();
        let all_anew = sun.of.take() != Some(key) || new;
        sun.pending = Some(key);
        sun.res = res;
        sun.levels.resize_with(count as usize, Level::default);

        let n = i64::from(res);
        let step = i64::from((res / STEPS).max(1));
        let eye = frame.view.stand();
        let (right, down) = (wide.right, -wide.up);
        let casters = &self.standing;
        let hairs = !self.hair_casts.is_empty();
        let mut boxes = [([0.0; 4], 0); MOST_LEVELS];
        for (k, level) in sun.levels.iter_mut().enumerate() {
            let half = wide.half * 0.5_f32.powi(count as i32 - 1 - k as i32);
            let texel = 2.0 * half / res as f32;
            let corner = |axis: Vec3| {
                let middle = (eye.dot(axis) / texel).round() as i64;
                (middle - n / 2 + step / 2).div_euclid(step) * step
            };
            let from = [corner(right), corner(down)];
            let window = |from: [i64; 2]| Area {
                from,
                to: from.map(|v| v + n),
            };
            let (old, now) = (window(level.from), window(from));
            (level.half, level.from) = (half, from);
            let place = |b: &Bounds| area_of(b, right, down, texel).cut(now);
            level.anew.clear();
            if all_anew {
                level.anew.push(now);
            } else {
                level.anew.extend(strips(old, now).into_iter().flatten());
                let changed = casters.changed.iter().filter_map(place);
                changed.for_each(|a| a.add_to(&mut level.anew));
            }
            std::mem::swap(&mut level.moved, &mut level.moves);
            level.moves.clear();
            let moving = casters.now.iter().filter(|c| !c.stands);
            let moving = moving.filter_map(|c| place(&c.bounds));
            moving.for_each(|a| a.add_to(&mut level.moves));
            let heads = self.hair_casts.iter().filter(|_| k == 0);
            let heads = heads.filter_map(|(cast, _)| {
                let reach = Vec3::splat(HAIR_REACH);
                place(&(cast.centre - reach, cast.centre + reach))
            });
            heads.for_each(|a| a.add_to(&mut level.moves));

            let map = [k as u32 % COLUMNS * res, k as u32 / COLUMNS * res];
            let middle = |v: i64| (v + n / 2) as f32 * texel;
            let origin = right * middle(from[0]) + down * middle(from[1]);
            let turn = from.map(|v| v.rem_euclid(n) as u32);
            boxes[k] = (
                [origin.x, origin.y, origin.z, half],
                turn[0] | turn[1] << 16,
            );

            let on_map = |([x, y], a): ([i64; 2], Area)| {
                let at = |i: usize, c: i64| map[i] + (a.from[i] - c * n) as u32;
                let part = [at(0, x), at(1, y)];
                let size = [0, 1].map(|i| (a.to[i] - a.from[i]) as u32);
                [part[0], part[1], size[0], size[1]]
            };
            if !all_anew {
                let gone = level.moved.iter().filter_map(|a| a.cut(now));
                let copied = level.anew.iter().copied().chain(gone);
                sun.copies
                    .extend(copied.flat_map(|a| a.parts(n)).map(on_map));
            }
            for (areas, stands) in [(&level.anew, true), (&level.moves, false)] {
                for (copy, a) in areas.iter().flat_map(|a| a.parts(n)) {
                    let first = sun.draws.len() as u32;
                    for (i, c) in casters.now.iter().enumerate() {
                        if c.stands == stands && place(&c.bounds).and_then(|p| p.cut(a)).is_some() {
                            sun.draws.push(i as u32);
                        }
                    }
                    let middle = copy.map(|c| (c as f32 + 0.5) * 2.0 * half);
                    let b = SunBox {
                        origin: right * middle[0] + down * middle[1],
                        half,
                        // no depth test: nothing is cut off
                        near: -1e6,
                        far: 1e6,
                        ..*wide
                    };
                    let jobs = if stands {
                        &mut sun.jobs
                    } else {
                        &mut sun.moving
                    };
                    jobs.push(Job {
                        map,
                        part: on_map((copy, a)),
                        rows: sun_rows(&b),
                        anchor: sun_anchor_at(&b, res, map),
                        draws: (first, sun.draws.len() as u32),
                        hairs: !stands && hairs && k == 0,
                    });
                }
            }
        }
        light.set_levels(
            eye,
            1.0 - (step + 8) as f32 / res as f32,
            &boxes[..count as usize],
        );

        if sun.over.is_some() || !sun.moving.is_empty() {
            let new = cover::fit(&mut sun.over, self.gpu, size, SHADOW_FORMAT, read)?;
            if new || all_anew {
                sun.copies.clear();
                sun.copies.push([0, 0, size.0, size.1]);
            }
        }
        if !sun.jobs.is_empty() || !sun.moving.is_empty() {
            self.prepare_kept()?;
        }
        sun.on = true;
        Ok(())
    }

    /// Draws what is new into the sun's kept maps, then what moves over a copy of them.
    pub(super) fn record_levels(&self, cmd: &mut CommandBuffer<'d>) -> Result<(), Diagnostic> {
        let sun = &self.levels;
        let kept = map_ref(&sun.kept, "the kept shadow maps")?;
        if !sun.jobs.is_empty() {
            self.record_jobs(cmd, kept, &sun.jobs, true)?;
        }
        if let Some(over) = &sun.over {
            if !sun.copies.is_empty() {
                let mut copy = cmd.copy_pass()?;
                for &[x, y, w, h] in &sun.copies {
                    let at = [x, y];
                    copy.copy_texture_region(kept, at, over.texture_ref(), at, [w, h], false)?;
                }
            }
            if !sun.moving.is_empty() {
                self.record_jobs(cmd, over.texture_ref(), &sun.moving, false)?;
            }
        }
        Ok(())
    }

    fn record_jobs(
        &self,
        cmd: &mut CommandBuffer<'d>,
        into: TextureRef<'_>,
        jobs: &[Job],
        clear: bool,
    ) -> Result<(), Diagnostic> {
        let mut pass = cmd.render_pass(&[ColorTarget::new(into, Load::Load)])?;
        let res = self.levels.res;
        for j in jobs {
            pass.set_viewport(&viewport(j.map[0], j.map[1], res, res));
            let [x, y, w, h] = j.part.map(|v| v as i32);
            pass.set_scissor(&SDL_Rect { x, y, w, h });
            if clear {
                pass.bind_program(
                    self.pipeline(KEPT_CLEAR, SHADOW_FORMAT)?,
                    &Bindings::default(),
                )?;
                pass.draw(3, 1, 0, 0)?;
            }
            for &i in &self.levels.draws[j.draws.0 as usize..j.draws.1 as usize] {
                let d = &self.shadow_draws[i as usize];
                self.draw_shadow(&mut pass, d, (&j.rows, res), j.anchor, true)?;
            }
            for (cast, vertices) in self.hair_casts.iter().filter(|_| j.hairs) {
                self.draw_hair_shadow(&mut pass, cast, *vertices, (&j.rows, res), j.anchor, true)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn area(x: i64, y: i64, w: i64, h: i64) -> Area {
        Area {
            from: [x, y],
            to: [x + w, y + h],
        }
    }

    #[test]
    fn strips_and_what_stays_are_the_box() {
        let old = area(-64, 128, 256, 256);
        for (x, y) in [
            (0, 0),
            (64, 0),
            (-64, 0),
            (0, 32),
            (32, -64),
            (-32, 64),
            (300, 0),
        ] {
            let new = area(-64 + x, 128 + y, 256, 256);
            let strips = strips(old, new);
            let inside = |a: &Area, p: [i64; 2]| a.cut(area(p[0], p[1], 1, 1)).is_some();
            for py in (new.from[1]..new.to[1]).step_by(16) {
                for px in (new.from[0]..new.to[0]).step_by(16) {
                    let drawn = strips.iter().flatten().any(|a| inside(a, [px, py]));
                    assert_ne!(drawn, inside(&old, [px, py]), "{x} {y}: {px} {py}");
                }
            }
        }
    }

    #[test]
    fn parts_lie_on_one_copy_of_the_map() {
        let a = area(-10, 250, 256, 256);
        let parts: Vec<_> = a.parts(256).collect();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0], ([-1, 0], area(-10, 250, 10, 6)));
        assert_eq!(parts[3], ([0, 1], area(0, 256, 246, 250)));
    }

    #[test]
    fn a_thing_stands_after_a_while_and_no_longer_once_it_moves() {
        let mut c = Casters::default();
        let mut frame = |keys: &[u64]| {
            let b = (Vec3::default(), Vec3::default());
            c.now.clear();
            c.now.extend(keys.iter().map(|&key| Caster {
                key,
                bounds: b,
                stands: false,
            }));
            c.sort_out();
            let stands = c.now.iter().filter(|c| c.stands).count();
            (stands, c.changed.len())
        };
        assert_eq!(frame(&[5, 3]), (2, 0), "the first frame takes all");
        assert_eq!(frame(&[6, 3]), (1, 1), "5 is gone, 6 is new");
        for _ in 1..SETTLE {
            assert_eq!(frame(&[6, 3]), (1, 0));
        }
        frame(&[6, 3]);
        assert_eq!(frame(&[6, 3]), (2, 0));
    }
}
