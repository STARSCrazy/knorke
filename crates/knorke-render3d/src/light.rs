//! The frame's light (3D-3 C1, sun shadow C2, point light shadows C3, soft shadows C4): the light table the surface programs read and
//! the light of particles, both from the scene's [`Lights`] as the CPU light computes them.
//!
//! Point lights are picked by `Lights::frame_lights` (the CPU's pick and flicker). The CPU picks
//! among the lights that reach its drawn samples; the GPU does not know them before drawing and
//! takes every light, nearest to the eye first. The same lights reach the picture unless more
//! than [`MAX_LIGHTS`] are in range: a light the CPU leaves out reaches no drawn sample.

use knorke_math::{Srgba8, Vec3, Vec3Ext};
use knorke_scene3d::light::{
    ConeShape, LightMask, Lights, MAX_LIGHTS, PointLight, SunBox, color_scaled, falloff,
    frame_color, light_point, point_base, soft_width, step_light,
};
use knorke_scene3d::particles::{PARTICLE_EMISSIVE, Particle};
use knorke_scene3d::textures::Textures;

use crate::many::ManyLights;
use crate::shadow::sun_rows;
use crate::view::{ViewUniform, stand};

/// Rows of [`LightUniform`] before the point lights.
const HEAD: usize = 23;
/// Row of the first point light's cone, three rows each.
const CONES: usize = HEAD + 2 * MAX_LIGHTS;
/// Row of the eye of the picture smooth surfaces mirror; its axes, size and projection follow.
const MIRROR: usize = CONES + 3 * MAX_LIGHTS;
/// Row of the first of the [`Places`]; what lies between them and how many there are follow.
const PLACES: usize = MIRROR + 5;
/// Row of the first [`Room`], three rows each.
const ROOMS: usize = PLACES + 3;
/// Most rooms with pictures of their own.
pub(crate) const MAX_ROOMS: usize = 8;
/// Row of the sun's mask, two rows.
const SUN_MASK: usize = ROOMS + 3 * MAX_ROOMS;
/// Row of the first point light's extras, one row each.
const EXTRAS: usize = SUN_MASK + 2;
/// Row of the first point light's panel, two rows each.
const PANELS: usize = EXTRAS + MAX_LIGHTS;
/// Row of the grid of the lamps beyond these, two rows.
const MANY: usize = PANELS + 2 * MAX_LIGHTS;
/// Row of the light's own size, for the edges of its shadows.
const EDGES: usize = MANY + 2;
/// Row of the first of the sun's kept boxes, after the row of their middle; where their maps start follows, four to a row.
const LEVELS: usize = EDGES + 2;
/// Most kept boxes of the sun.
pub(crate) const MOST_LEVELS: usize = 8;
/// Rows of [`LightUniform`].
const ROWS: usize = LEVELS + MOST_LEVELS + 2;
/// Row of the environment's zenith; horizon and ground follow.
const ENVIRONMENT: usize = 14;
/// Row of the probe's place; the corners of its room follow.
const PROBE: usize = 17;
/// Row of the first of the finer sun shadow boxes.
const NEAR: usize = 20;
/// Most finer sun shadow boxes beside the wide one.
pub(crate) const NEAR_BOXES: usize = HEAD - NEAR;

/// Fragment uniform of the lit surface programs (`scene3d_light.hlsli`), `float4` rows: eye,
/// right, up, forward, projection (as [`ViewUniform`], for the world position of a pixel);
/// ambient (rgb, w = 1 lighting on, 2 = and light goes beyond white); sun direction (normalized, w = 1 sun on); sun colour times
/// strength; (point light count, light levels as bits, point light soft width, first surface
/// entry of the texel pool as bits); the sun shadow
/// map's box (origin, half), (right, near), (up, far) and (1 = shadow on, bias, map size in
/// texels, 0), its depth axis is the sun direction; (the sun direction
/// normalized once more, the axis of the soft pattern as the CPU's `soft_shadow` takes it, sun
/// soft width); the environment's zenith (colour times strength, w = 1 environment on),
/// horizon and ground; where the probe's pictures were taken (w = its strength, 0 = no probe),
/// the lower corner of its room (w = texels a side of a picture) and the upper (w = levels of
/// its table); three finer sun shadow boxes, the finest first (origin, half; 0 = none); per point light (position, radius) and (colour times flickered strength, the top
/// of its maps in the cube atlas + 1 or 0 = no shadow); then per point light its cone (`ConeShape`): (axis, scale,
/// 0 = no cone), (map x axis, offset) and (map y axis, their left edge there); then the view of the last
/// frame's picture in its pixels (eye, 1 = there is one), (right, width), (up, height), forward and
/// projection; then the places of the probe's light (first, its entry in the table), 1 / (their
/// distance; how many rooms there are) and (how many each way, how much they count, 0..1); then per
/// [`Room`] (where its pictures were taken, their first entry in the table), (lower corner, 1 / soft)
/// and upper corner; then the sun's mask
/// (`SunMask::rows`; its texture's id + 1 lies in the bits of the sun colour's w, with its light channels,
/// `unlit`); then per point light its mask (the same, `ConeShape::slide_scale` or 0 = a profile, texels a side
/// of a face of its shadow); then per point light its panel
/// (`Panel::sides`; first w = 1 there is one, second w = the square of a bulb's size, 0 = none); then where the lamps beyond these are found (`ManyUniform`); then half the sun's width one
/// unit away (how many kept boxes the sun has; w = 1 the edges of shadows are as wide as they are by nature);
/// then (the middle of the kept boxes, the share of each around it that is sure to be in its map), per box (middle of
/// its map, half its side) and per box, as bits, the texel its map starts at (x | y << 16).
pub type LightUniform = [[f32; 4]; ROWS];

/// Light from the surroundings in place of the flat ambient light: the sky above, the horizon
/// around and the ground below, each lit as the host sees fit (the ground colour is what
/// bounces back from it). Surfaces take a soft mix of the three by the way they face, so the
/// underside of a thing is lit by the ground and its top by the sky. A texture with a
/// `Surface` mirrors them: sharp when smooth, washed out when rough.
///
/// Only the GPU renderer knows it and only for surfaces; particles keep the ambient light.
/// The colours do not depend on the place: a room mirrors the sky as the yard does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    /// Straight up.
    pub zenith: Srgba8,
    /// Level with the eye.
    pub horizon: Srgba8,
    /// Below the horizon.
    pub ground: Srgba8,
    /// Factor on all three.
    pub strength: f32,
}

/// Light from the scene itself in place of the ambient light and the [`Environment`]: what
/// `Renderer3d::take_probe` saw all around one place. Matte surfaces are lit by the mean colour
/// of the scene on each side of them, and a texture with a `Surface` mirrors the pictures:
/// sharp when smooth, blurred when rough.
///
/// Only the GPU renderer knows it and only for surfaces; particles keep the ambient light.
/// Before pictures are taken it changes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    /// Lower and upper corner of the box the pictures lie on, usually the walls, floor and
    /// ceiling around the place they were taken at: a mirror anywhere inside shows a wall where
    /// the wall is, and one outside mirrors as the nearest point of the box. `None`: the scene
    /// is far away, which is right only near that place.
    pub room: Option<(Vec3, Vec3)>,
    /// Factor on the probe's light; not above 0 = no probe.
    pub strength: f32,
}

/// A box of the scene with pictures of its own (`Renderer3d::take_room`): surfaces in it are lit by
/// them and mirror them, in place of those of the [`Probe`], which stay for all that is in no room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// Lower corner, on the room's walls and floor as in [`Probe::room`].
    pub lo: Vec3,
    /// Upper corner.
    pub hi: Vec3,
    /// How far beyond the box its pictures still count, less and less: the width of the soft
    /// change in a doorway to the next room. Thinner than the room is high.
    pub soft: f32,
}

/// A grid of places in the world whose light `Renderer3d::take_light` takes one by one: matte
/// surfaces are then lit by what is around the places next to them and no longer by the light
/// of the probe's one place, so a figure beside a red wall is red on that side.
///
/// Keep the places clear of walls and out of things. A surface takes no light from a place that a wall hides from it;
/// where it sees none of those around it, it takes from all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Places {
    /// The first place.
    pub lo: Vec3,
    /// The last place, not below the first.
    pub hi: Vec3,
    /// How many each way, at least one.
    pub count: [u8; 3],
}

impl Places {
    /// All of them.
    pub fn len(&self) -> u32 {
        self.count.iter().map(|&n| u32::from(n)).product()
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How far away things matter that hide a surface from a place: twice as far as the places around the surface are
    /// from each other. `ProbeAround` of scene3d_light.hlsli.
    pub(crate) fn reach(&self) -> f32 {
        let size = self.hi - self.lo;
        let apart = |n: u8, size: f32| if n > 1 { size / f32::from(n - 1) } else { 0.0 };
        let [x, y, z] = self.count;
        let apart = Vec3::new(apart(x, size.x), apart(y, size.y), apart(z, size.z)).length();
        if apart > 0.0 { 2.0 * apart } else { 1000.0 }
    }

    /// Place `k`, along x first, then y.
    pub(crate) fn at(&self, k: u32) -> Vec3 {
        let [x, y, _] = self.count.map(u32::from);
        let along = |k: u32, n: u8, lo: f32, hi: f32| {
            lo + (hi - lo) * k as f32 / f32::from(n.saturating_sub(1).max(1))
        };
        Vec3::new(
            along(k % x, self.count[0], self.lo.x, self.hi.x),
            along(k / x % y, self.count[1], self.lo.y, self.hi.y),
            along(k / x / y, self.count[2], self.lo.z, self.hi.z),
        )
    }
}

/// The light `channels` that something does not have, in the bits above a texture id: 0 for all of them.
pub(crate) fn unlit(channels: u8, texture: u32) -> f32 {
    f32::from_bits(texture | u32::from(!channels) << 23)
}

/// Rows of a lamp in the programs (`Lamp` of scene3d_light.hlsli): (place, radius), (colour, 0 = no shadow), its
/// cone, its mask and its panel, as [`LightUniform`] tells them.
pub(crate) const LAMP_ROWS: usize = 8;

/// The rows of `l`, whose light has the colour `c` and whose mask the texture `mask` - 1.
fn lamp_rows(l: &PointLight, c: [f32; 3], mask: u32) -> [[f32; 4]; LAMP_ROWS] {
    let row = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
    let mut rows = [[0.0; 4]; LAMP_ROWS];
    rows[0] = row(l.pos, l.radius);
    rows[1] = [c[0], c[1], c[2], 0.0];
    let shape = l.cone.map(|cone| cone.shape());
    // a profile turns with the cone; without one the lamp hangs, and scale 0 lets all light by
    let hangs = matches!(l.mask, Some(LightMask::Profile(_)));
    if let Some(s) = shape.or_else(|| hangs.then(ConeShape::hanging)) {
        rows[2] = row(s.axis, s.scale);
        rows[3] = row(s.right, s.offset);
        rows[4] = row(s.up, 0.0);
    }
    let slide = shape.filter(|_| !hangs).map_or(0.0, |s| s.slide_scale());
    rows[5] = [unlit(l.channels, mask), slide, 0.0, 0.0];
    if let Some([wide, high]) = l.panel.and_then(|p| p.sides()) {
        rows[6] = row(wide, 1.0);
        rows[7] = row(high, 0.0);
    } else if let Some(size) = l.bulb {
        rows[7][3] = (size * size).max(1e-4);
    }
    rows
}

/// What a light's mask of `texture` shows at `time`: its texture id + 1.
fn mask_entry(textures: &Textures, texture: i32, time: f64) -> Option<u32> {
    let (id, _) = textures.resolve(texture, time);
    textures.get(id).map(|_| id as u32 + 1)
}

/// The same of a lamp, 0 = no mask.
fn lamp_mask(textures: &Textures, l: &PointLight, time: f64) -> u32 {
    let texture = match (l.mask, l.cone) {
        (Some(LightMask::Slide(t)), Some(_)) | (Some(LightMask::Profile(t)), _) => Some(t),
        _ => None,
    };
    texture
        .and_then(|t| mask_entry(textures, t, time))
        .unwrap_or(0)
}

/// The table before the first frame.
pub(crate) const NO_LIGHT: LightUniform = [[0.0; 4]; ROWS];

/// The light of one frame.
#[derive(Clone, Debug)]
pub struct FrameLight {
    /// What the surface programs read.
    pub uniform: LightUniform,
    picked: [(u32, [f32; 3]); MAX_LIGHTS],
    count: usize,
    /// Ambient and sun for points lit as a whole.
    base: [f32; 3],
    levels: u32,
    on: bool,
}

impl FrameLight {
    /// The light of a frame seen through `view` at `time`; `lighting` false = the unlit picture
    /// (light levels still step the draw light, as on the CPU).
    pub fn new(
        lights: &Lights,
        view: &ViewUniform,
        time: f64,
        lighting: bool,
        levels: u32,
    ) -> Self {
        let mut uniform = NO_LIGHT;
        uniform[..5].copy_from_slice(&view[..5]);
        let mut picked = [(0, [0.0; 3]); MAX_LIGHTS];
        let mut count = 0;
        if lighting {
            let eye = stand(view);
            let (lo, hi) = (Vec3::splat(f32::NEG_INFINITY), Vec3::splat(f32::INFINITY));
            count = lights.frame_lights(lo, hi, eye, time, &mut picked);
            let a = color_scaled(lights.ambient.0, lights.ambient.1);
            uniform[5] = [a[0], a[1], a[2], 1.0];
            if let Some(sun) = lights.sun.filter(|s| s.strength > 0.0) {
                let d = sun.dir.normalized();
                let c = color_scaled(sun.color, sun.strength);
                uniform[6] = [d.x, d.y, d.z, 1.0];
                uniform[7] = [c[0], c[1], c[2], unlit(sun.channels, 0)];
                let f = d.normalized();
                uniform[13] = [f.x, f.y, f.z, 0.0];
            }
            for (k, (id, c)) in picked[..count].iter().enumerate() {
                if let Some(l) = lights.get(*id) {
                    let rows = lamp_rows(l, *c, 0);
                    uniform[HEAD + 2 * k..][..2].copy_from_slice(&rows[..2]);
                    uniform[CONES + 3 * k..][..3].copy_from_slice(&rows[2..5]);
                    uniform[EXTRAS + k] = rows[5];
                    uniform[PANELS + 2 * k..][..2].copy_from_slice(&rows[6..]);
                }
            }
        }
        let bits = |v: u32| f32::from_bits(v);
        uniform[8] = [bits(count as u32), bits(levels), 0.0, 0.0];
        Self {
            uniform,
            picked,
            count,
            base: point_base(lights.ambient, lights.sun),
            levels,
            on: lighting,
        }
    }

    /// Lets light go beyond white (`Options3d::open_light`).
    pub fn set_open(&mut self) {
        if self.on {
            self.uniform[5][3] = 2.0;
        }
    }

    /// Shadows the sun by the map of `sun` (`res` texels a side, `bias` as the CPU's
    /// `shadow_bias`, sloped by `slope_bias`), read by the surface programs.
    pub fn set_sun_shadow(&mut self, sun: &SunBox, res: u32, bias: f32) {
        let rows = sun_rows(sun);
        self.uniform[9..12].copy_from_slice(&rows[..3]);
        self.uniform[12][..3].copy_from_slice(&[1.0, bias, res as f32]);
    }

    /// Shadows the sun by the finer map `k` (0 the finest, up to 2) of `near` where it reaches,
    /// `k + 1` maps right of the wide one in the same texture.
    pub fn set_near_sun_shadow(&mut self, k: usize, near: &SunBox) {
        self.uniform[NEAR..HEAD][k] = sun_rows(near)[0];
    }

    /// Smooth surfaces mirror the picture of `width` x `height` pixels taken with `view`, whose
    /// target had twice as many each way.
    pub fn set_mirror(&mut self, view: &ViewUniform, width: u32, height: u32) {
        let rows = &mut self.uniform[MIRROR..PLACES];
        rows.copy_from_slice(&view[..5]);
        for (row, w) in rows.iter_mut().zip([1.0, width as f32, height as f32]) {
            row[3] = w;
        }
        for v in &mut rows[4][..3] {
            *v *= 0.5;
        }
    }

    /// Softens the shadows as the CPU's `shadow_soft` (sun) and `point_shadow_soft` (point
    /// lights) do: the stepped 3x3 pattern of `soft_shadow` over this width; 0 = hard.
    pub fn set_soft(&mut self, sun: f32, point: f32) {
        self.uniform[13][3] = soft_width(sun);
        self.uniform[8][2] = soft_width(point);
    }

    /// Softens the shadows of a sun `degrees` wide and of the lamps with a bulb by how far away what casts them
    /// stands.
    pub fn set_penumbra(&mut self, degrees: f32) {
        // half a circle is no sun any more
        let half = (0.5 * degrees.clamp(0.0, 90.0)).to_radians();
        self.uniform[EDGES][0] = half.tan();
        self.uniform[EDGES][3] = 1.0;
    }

    /// Shadows the sun by the kept `boxes` around `eye`, the finest first: (middle, half its side) and the texel its map
    /// starts at, x | y << 16. In each the share `sure` of the way from the eye to its edge holds.
    pub(crate) fn set_levels(&mut self, eye: Vec3, sure: f32, boxes: &[([f32; 4], u32)]) {
        let u = &mut self.uniform;
        u[EDGES][1] = boxes.len() as f32;
        u[EDGES + 1] = [eye.x, eye.y, eye.z, sure];
        for (k, &(row, turn)) in boxes.iter().enumerate() {
            u[LEVELS + k] = row;
            u[LEVELS + MOST_LEVELS + k / 4][k % 4] = f32::from_bits(turn);
        }
    }

    /// Lights the surfaces by `environment` in place of the ambient light.
    pub fn set_environment(&mut self, environment: &Environment) {
        let e = environment;
        for (k, color) in [e.zenith, e.horizon, e.ground].into_iter().enumerate() {
            let c = color_scaled(color, e.strength);
            self.uniform[ENVIRONMENT + k] = [c[0], c[1], c[2], 1.0];
        }
    }

    /// Lights the surfaces by `probe` in place of ambient light and environment: its pictures
    /// were taken at `at`, `size` texels a side (a power of two; the table holds every halved
    /// size down to one texel).
    pub fn set_probe(&mut self, probe: &Probe, at: Vec3, size: u32) {
        if probe.strength.is_nan() || probe.strength <= 0.0 {
            return;
        }
        let (lo, hi) = probe.room.unwrap_or_default();
        let levels = size.trailing_zeros() + 1;
        self.uniform[PROBE] = [at.x, at.y, at.z, probe.strength];
        self.uniform[PROBE + 1] = [lo.x, lo.y, lo.z, size as f32];
        self.uniform[PROBE + 2] = [hi.x, hi.y, hi.z, levels as f32];
    }

    /// Takes the matte light from the `places`, whose entries in the probe's table start at `first`,
    /// as far as `share` (0..1) says.
    pub(crate) fn set_places(&mut self, places: &Places, first: u32, share: f32) {
        let (lo, size) = (places.lo, places.hi - places.lo);
        let [x, y, z] = places.count.map(f32::from);
        let per = |n: f32, size: f32| if size > 0.0 { (n - 1.0) / size } else { 0.0 };
        self.uniform[PLACES] = [lo.x, lo.y, lo.z, first as f32];
        self.uniform[PLACES + 1] = [
            per(x, size.x),
            per(y, size.y),
            per(z, size.z),
            self.uniform[PLACES + 1][3],
        ];
        self.uniform[PLACES + 2] = [x, y, z, share];
    }

    /// Adds a room whose pictures were taken at `at` and start at entry `first` of the probe's
    /// table; at most [`MAX_ROOMS`].
    pub(crate) fn add_room(&mut self, room: &Room, at: Vec3, first: u32) {
        let row = ROOMS + 3 * self.uniform[PLACES + 1][3] as usize;
        let (lo, hi) = (room.lo, room.hi);
        // a hard edge is one of a tenth of a millimetre
        let soft = room.soft.max(1e-4);
        self.uniform[row] = [at.x, at.y, at.z, first as f32];
        self.uniform[row + 1] = [lo.x, lo.y, lo.z, 1.0 / soft];
        self.uniform[row + 2] = [hi.x, hi.y, hi.z, 0.0];
        self.uniform[PLACES + 1][3] += 1.0;
    }

    /// Puts the masks of the sun and of the picked point lights before them, as their textures show at
    /// `time`; one without a texture masks nothing.
    pub fn set_masks(&mut self, lights: &Lights, textures: &Textures, time: f64) {
        if let Some((sun, mask)) = lights.sun.and_then(|s| Some((s, s.mask?)))
            && let Some(id) = mask_entry(textures, mask.texture, time)
            && self.on
            && mask.size > 0.0
        {
            let rows = mask.rows(sun.dir.normalized(), time);
            self.uniform[SUN_MASK..EXTRAS].copy_from_slice(&rows);
            self.uniform[7][3] = unlit(sun.channels, id);
        }
        for (k, (id, c)) in self.picked[..self.count].iter().enumerate() {
            if let Some(l) = lights.get(*id) {
                self.uniform[EXTRAS + k] = lamp_rows(l, *c, lamp_mask(textures, l, time))[5];
            }
        }
    }

    /// Lets the surface programs take the lamps beyond the picked ones from the table that `many` fills.
    pub(crate) fn set_many(
        &mut self,
        many: &mut ManyLights,
        view: &ViewUniform,
        lights: &Lights,
        textures: &Textures,
        time: f64,
    ) -> bool {
        let picked = &self.picked[..self.count];
        // with room among the picked no lamp is left over
        if self.count < MAX_LIGHTS {
            return false;
        }
        let others = lights
            .iter()
            .filter(|(id, _)| picked.iter().all(|p| p.0 != *id));
        let lamps = others.filter_map(|(_, l)| {
            let c = frame_color(l, time)?;
            Some((
                l.pos,
                l.radius,
                lamp_rows(l, c, lamp_mask(textures, l, time)),
            ))
        });
        let Some(rows) = many.build(view, lamps) else {
            return false;
        };
        self.uniform[MANY..EDGES].copy_from_slice(&rows);
        true
    }

    /// Whether anything shines that only the programs from `RICH` of the renderer on know: a mask, a panel, a bulb, a lamp
    /// beyond the picked ones, natural edges of shadows.
    pub(crate) fn needs_lamps(&self) -> bool {
        let u = &self.uniform;
        let masked = |row: &[f32; 4], w: usize| row[w].to_bits() & 0x7f_ffff != 0;
        masked(&u[7], 3)
            || u[EXTRAS..PANELS].iter().any(|r| masked(r, 0))
            || u[PANELS..MANY].iter().any(|r| r[3] != 0.0)
            || u[MANY + 1][2].to_bits() != 0
            || u[EDGES][3] != 0.0
    }

    /// Lets the surface programs read the textures' surfaces from entry `first` of the texel
    /// pool's table (`TexelPool::surfaces`; 0 = every texture is matte).
    pub fn set_surfaces(&mut self, first: u32) {
        self.uniform[8][3] = f32::from_bits(first);
    }

    /// The picked point lights: (id, colour times flickered strength), nearest to the eye first
    /// up to [`MAX_LIGHTS`], in id order; table entry `k` is light `k` here.
    pub fn picked(&self) -> &[(u32, [f32; 3])] {
        &self.picked[..self.count]
    }

    /// Shadows picked light `k` by the atlas: its cube of faces of `res` texels a side, or the one
    /// map of its cone, lies at texel (`x`, `y`). `bias` as for the sun.
    pub fn set_point_shadow(&mut self, k: usize, (x, y): (u32, u32), res: u32, bias: f32) {
        self.uniform[CONES + 3 * k + 2][3] = x as f32;
        self.uniform[HEAD + 2 * k + 1][3] = (y + 1) as f32;
        self.uniform[EXTRAS + k][2] = res as f32;
        self.uniform[12][1] = bias;
    }

    /// The linear tint of particle `p` with its colour `tint`: lit ones (lighting on, not
    /// emissive) times their light (`LightScene::light_points`, and its cone), stepped and clamped as the CPU
    /// renderer's `light_particles`; the others keep their colour.
    pub fn particle(&self, lights: &Lights, p: &Particle, tint: [f32; 3]) -> [f32; 3] {
        if !self.on || p.flags & PARTICLE_EMISSIVE != 0 {
            return tint;
        }
        let picked = self.picked[..self.count].iter().filter_map(|&(id, c)| {
            let l = lights.get(id)?;
            let to = l.pos - p.position;
            let cone = l.cone.map_or(1.0, |c| c.shape().factor(to, to.length()));
            // `light_point` takes the gentle falloff, which this turns into the lamp's own
            let d = to.length();
            let own = if l.panel.is_some() || l.bulb.is_some() {
                let gentle = falloff(d, l.radius).max(f32::MIN_POSITIVE);
                l.reach(d) / gentle * l.panel.map_or(1.0, |p| p.share(to))
            } else {
                1.0
            };
            Some((l, c.map(|c| c * cone * own)))
        });
        let l = step_light(light_point(self.base, picked, p.position), self.levels);
        std::array::from_fn(|k| tint[k] * l[k].clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_math::Srgba8;
    use knorke_scene3d::light::{Cone, Sun};

    #[test]
    fn table_holds_ambient_sun_and_flickered_lights() {
        let mut lights = Lights::new();
        lights.ambient = (Srgba8::WHITE, 0.25);
        lights.sun = Some(Sun {
            dir: Vec3::new(0.0, -2.0, 0.0),
            color: Srgba8::WHITE,
            strength: 0.5,
            shadows: false,
            ..Default::default()
        });
        let torch = PointLight {
            pos: Vec3::new(1.0, 1.0, 1.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius: 3.0,
            flicker: 0.5,
            seed: 4,
            shadows: false,
            ..Default::default()
        };
        lights.create(torch);
        let view = [[0.0; 4]; 6];
        let off = FrameLight::new(&lights, &view, 0.7, false, 3);
        assert_eq!(off.uniform[5][3], 0.0, "lighting off");
        assert_eq!(
            off.uniform[8][1].to_bits(),
            3,
            "levels step the unlit light too"
        );
        let f = FrameLight::new(&lights, &view, 0.7, true, 0);
        assert_eq!(f.uniform[5], [0.25, 0.25, 0.25, 1.0]);
        assert_eq!(f.uniform[6], [0.0, -1.0, 0.0, 1.0]);
        assert_eq!(f.uniform[8][0].to_bits(), 1);
        let c = knorke_scene3d::light::frame_color(&torch, 0.7).unwrap();
        assert_eq!(f.uniform[HEAD + 1], [c[0], c[1], c[2], 0.0]);
        // a particle at the light: ambient + sun from above + the full light, clamped to 1
        let p = Particle {
            position: torch.pos,
            size: 0.1,
            color: Srgba8::WHITE,
            texture: -1,
            flags: 0,
            alpha: 1.0,
        };
        let lit = f.particle(&lights, &p, [0.5, 0.5, 0.5]);
        let want = (0.25 + 0.5 + c[0]).clamp(0.0, 1.0) * 0.5;
        assert!((lit[0] - want).abs() < 1e-6, "{lit:?} {want}");
        assert_eq!(f.uniform[ENVIRONMENT], [0.0; 4], "no environment");
        let mut g = f.clone();
        g.set_environment(&Environment {
            zenith: Srgba8::WHITE,
            horizon: Srgba8::new(0, 0, 0, 255),
            ground: Srgba8::WHITE,
            strength: 0.5,
        });
        assert_eq!(g.uniform[ENVIRONMENT], [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(g.uniform[ENVIRONMENT + 1], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(g.uniform[ENVIRONMENT + 2], [0.5, 0.5, 0.5, 1.0]);
        assert_eq!(g.uniform[HEAD + 1], f.uniform[HEAD + 1]);
        assert_eq!(f.uniform[PROBE], [0.0; 4], "no probe");
        let room = Some((Vec3::new(-1.0, 0.0, -2.0), Vec3::new(1.0, 3.0, 2.0)));
        let at = Vec3::new(0.0, 1.0, 0.5);
        g.set_probe(
            &Probe {
                room,
                strength: 0.0,
            },
            at,
            64,
        );
        assert_eq!(g.uniform[PROBE], [0.0; 4], "no strength, no probe");
        g.set_probe(
            &Probe {
                room,
                strength: 0.5,
            },
            at,
            64,
        );
        assert_eq!(g.uniform[PROBE], [0.0, 1.0, 0.5, 0.5]);
        assert_eq!(g.uniform[PROBE + 1], [-1.0, 0.0, -2.0, 64.0]);
        assert_eq!(g.uniform[PROBE + 2], [1.0, 3.0, 2.0, 7.0], "64 down to 1");
        assert_eq!(g.uniform[HEAD + 1], f.uniform[HEAD + 1]);
        // a cone lights the particles inside it
        let mut below = |dir| {
            let cone = Cone {
                dir,
                inner: 10.0,
                outer: 20.0,
            };
            assert!(lights.set(
                0,
                PointLight {
                    cone: Some(cone),
                    ..torch
                }
            ));
            let p = Particle {
                position: torch.pos - Vec3::new(0.0, 1.0, 0.0),
                ..p
            };
            FrameLight::new(&lights, &view, 0.7, true, 0).particle(&lights, &p, [0.5; 3])[0]
        };
        let down = below(Vec3::new(0.0, -1.0, 0.0));
        assert!(down > below(Vec3::new(0.0, 1.0, 0.0)) + 0.05, "{down}");
        // a panel lights one before it as a wall that faces it, by its own falloff
        lights.ambient.1 = 0.0;
        lights.sun = None;
        let panel = knorke_scene3d::light::Panel {
            facing: Vec3::new(0.0, -1.0, 0.0),
            half_width: 0.5,
            half_height: 0.5,
        };
        let lamp = PointLight {
            panel: Some(panel),
            flicker: 0.0,
            ..torch
        };
        assert!(lights.set(0, lamp));
        let frame = FrameLight::new(&lights, &view, 0.7, true, 0);
        let at = |y: f32| {
            let position = torch.pos - Vec3::new(0.0, y, 0.0);
            frame.particle(&lights, &Particle { position, ..p }, [1.0; 3])[0]
        };
        let end = |q: f32| (1.0 - q.powi(4)).powi(2);
        for y in [0.5f32, 1.5, 2.0] {
            let want = end(y / 3.0) / (1.0 + std::f32::consts::PI * y * y);
            assert!((at(y) - want).abs() < 1e-5, "{y}: {} {want}", at(y));
        }
        assert_eq!(at(-0.5), 0.0, "behind it");
        let glow = Particle {
            flags: PARTICLE_EMISSIVE,
            ..p
        };
        assert_eq!(f.particle(&lights, &glow, [0.5; 3]), [0.5; 3]);
    }
}
