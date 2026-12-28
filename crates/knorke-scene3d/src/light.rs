//! Light model both 3D light paths share (3D-3 E1): sun, point lights, the falloff and flicker
//! formulas and the pick of the point lights a frame uses. The CPU light (`knorke-lighting`) and
//! the GPU light read the same definitions, so the same scene lights the same way.
//!
//! The scene's lights are [`Lights`] (`Scene3d::lights`, 3D-3 C1): sun, ambient light and point
//! lights by stable id. Both renderers read them: the CPU light mirrors them into its
//! `LightScene`, the GPU renderer builds its light table from them.
//!
//! Origin: moved out of `knorke-lighting` (`model.rs`, `LightScene::pick_lights`,
//! `LightScene::light_points`) and `knorke-render` (`step_light`), there from pixelraum
//! `src/light.rs` and `src/renderer/mod.rs` @ 81927d8 (same author, MIT OR Apache-2.0, ADR 0013).

use std::collections::BTreeMap;

use knorke_math::{Srgba8, Vec3, Vec3Ext};

/// Maximum number of point lights used in one frame (the nearest visible ones).
pub const MAX_LIGHTS: usize = 16;

/// Parallel light (sun or moon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// Direction the light travels (need not be normalized).
    pub dir: Vec3,
    /// Colour; alpha is ignored.
    pub color: Srgba8,
    /// Strength; 0 or less = no sun.
    pub strength: f32,
    /// Cast shadows (sun shadow map).
    pub shadows: bool,
    /// What lies before it, such as clouds; `None` = clear. Only the GPU renderer knows it, for surfaces and mist.
    pub mask: Option<SunMask>,
    /// Lights only the draws it shares a bit with ([`MeshDraw::channels`](crate::mesh::MeshDraw::channels)); all bits
    /// set = every draw. Only the GPU renderer knows it; what is not lit still casts its shadow.
    pub channels: u8,
}

impl Default for Sun {
    /// White, straight down, without shadows.
    fn default() -> Self {
        Self {
            dir: Vec3::new(0.0, -1.0, 0.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            shadows: false,
            mask: None,
            channels: u8::MAX,
        }
    }
}

/// A picture the sun shines through, over and over: the shadows of clouds, of leaves far above. Its colours, alpha
/// ignored, are what gets through; between its texels the light changes smoothly. It lies level at the height 0 and is
/// moved along the sun's rays from there, so on a wall and under a slanting sun it is drawn out as real shadows are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunMask {
    /// Texture id; an unknown one masks nothing.
    pub texture: i32,
    /// Side of one copy in world units, its u along x and its v along z; not above 0 = no mask.
    pub size: f32,
    /// How far it moves along x and z in a second.
    pub drift: [f32; 2],
}

impl SunMask {
    /// Where a place `p` lies on it at `time` under light along the unit vector `dir`: u and v, each as
    /// `p.dot(xyz) + w`.
    pub fn rows(&self, dir: Vec3, time: f64) -> [[f32; 4]; 2] {
        // a sun at the horizon would draw it out without end
        let down = knorke_math::det::max(-dir.y, 0.1);
        let per = 1.0 / self.size;
        // whole copies change nothing, and small numbers stay exact
        let moved = |drift: f32| {
            let copies = f64::from(drift) * time / f64::from(self.size);
            if copies.is_finite() {
                (copies.floor() - copies) as f32
            } else {
                0.0
            }
        };
        [
            [per, per * dir.x / down, 0.0, moved(self.drift[0])],
            [0.0, per * dir.z / down, per, moved(self.drift[1])],
        ]
    }
}

/// A point light (torch, lantern) with quadratic falloff to zero at `radius`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight {
    /// World position.
    pub pos: Vec3,
    /// Colour; alpha is ignored.
    pub color: Srgba8,
    /// Strength before flicker.
    pub strength: f32,
    /// Reach in world units; 0 or less = no light.
    pub radius: f32,
    /// Flicker amount 0..1.
    pub flicker: f32,
    /// Seed of the flicker noise.
    pub seed: u32,
    /// Cast shadows (six cube shadow maps, one map for a cone).
    pub shadows: bool,
    /// Texels a side of each of these maps in place of the renderer's `point_shadow_res`: more for a
    /// flashlight close by, fewer for many small lamps. Only the GPU renderer knows it.
    pub shadow_res: Option<u32>,
    /// Lights only inside this cone (flashlight, spotlight); `None` = all around. Only the GPU
    /// renderer knows it: the CPU light is frozen (ADR 0014) and shines all around.
    pub cone: Option<Cone>,
    /// What is held before it; `None` = nothing. Only the GPU renderer knows it, for surfaces and mist.
    pub mask: Option<LightMask>,
    /// Shines from a rectangle around `pos` instead of from a point; `None` = a point. Only the GPU renderer knows it.
    pub panel: Option<Panel>,
    /// Thins out as real light does, with the square of the distance: `strength` is what arrives one unit away, and
    /// it grows no further within this distance, the size of what glows. The `radius` only ends it, from half of the way on.
    /// `None` = the gentle fall of [`falloff`]. A `panel` thins out by its own size. The CPU light does not know it.
    pub bulb: Option<f32>,
    /// As [`Sun::channels`].
    pub channels: u8,
}

impl Default for PointLight {
    /// White and steady, without shadows, and no light before it gets a `radius`.
    fn default() -> Self {
        Self {
            pos: Vec3::default(),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius: 0.0,
            flicker: 0.0,
            seed: 0,
            shadows: false,
            shadow_res: None,
            cone: None,
            mask: None,
            panel: None,
            bulb: None,
            channels: u8::MAX,
        }
    }
}

/// What shapes the light of a [`PointLight`]: a texture id each, whose colours, alpha ignored, are what gets through.
/// Between the texels the light changes smoothly; an unknown texture masks nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightMask {
    /// A slide in the beam of a lamp with a [`Cone`]: window bars, the lens of a flashlight. The cone touches the four
    /// sides of the picture; seen from the lamp it stands upright, straight up or down with its top to the south.
    /// Without a cone no mask.
    Slide(i32),
    /// The light of a real lamp by direction, from [`IesProfile::texture`](crate::ies::IesProfile::texture). It turns
    /// with the lamp's [`Cone`]; without one the lamp hangs, and its horizontal angle 0 looks east, 90 south.
    Profile(i32),
}

/// The cone a [`PointLight`] is narrowed to. Angles are measured from the middle to the edge,
/// in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// Direction the light travels (need not be normalized); zero = no light.
    pub dir: Vec3,
    /// Full light up to this angle, at most `outer`.
    pub inner: f32,
    /// No light from this angle on, 1 to [`MAX_CONE`].
    pub outer: f32,
}

/// Largest [`Cone::outer`]. The wider the cone, the coarser its one shadow map: at 45 degrees it
/// is as fine as a cube face, at 70 a third of that, and beyond it falls apart.
pub const MAX_CONE: f32 = 70.0;

/// A [`Cone`] as the renderer computes with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ConeShape {
    /// Unit direction the light travels.
    pub axis: Vec3,
    /// Axes of its shadow map, each `1 / tan` of the map's half angle long: a point `p` from
    /// the light lies on the map at `(p.right, p.up) / p.axis` within -1..1.
    pub right: Vec3,
    /// See `right`.
    pub up: Vec3,
    /// The edge: `cos * scale + offset`, clamped to 0..1 and squared, is the share of the light.
    pub scale: f32,
    /// See `scale`.
    pub offset: f32,
}

/// The shining rectangle of a [`PointLight`]: a window, a neon tube, a softbox. It shines to one side only, and
/// colour times strength is how bright the rectangle itself is: a white surface right before it becomes as bright. From
/// there its light thins out as the rectangle looks smaller; the `radius` only ends it, from half of the way on.
/// Surfaces with a `Surface` mirror it in its size. Its shadow falls from its middle, so it has hard edges, and what is
/// drawn as the panel itself must lie behind the light. No [`LightMask::Slide`] fits it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    /// Where it shines (need not be normalized).
    pub facing: Vec3,
    /// Half its width, level for a panel that hangs on a wall; a panel without a size gives no light of its own and
    /// the lamp stays a point.
    pub half_width: f32,
    /// Half its height.
    pub half_height: f32,
}

impl Panel {
    /// From its middle to its right side and to its upper one; `None` without a size.
    pub fn sides(&self) -> Option<[Vec3; 2]> {
        let (right, up) = light_basis(self.facing);
        let sized = self.half_width > 0.0 && self.half_height > 0.0;
        sized.then(|| [right * self.half_width, up * self.half_height])
    }

    /// Its light on a surface that faces it, as a share of its own brightness: 1 right before it, exact for a round one
    /// seen straight on. `to` leads from the surface to its middle. 0 behind it, 1 without a size.
    pub fn share(&self, to: Vec3) -> f32 {
        let Some([wide, high]) = self.sides() else {
            return 1.0;
        };
        let d2 = to.dot(to);
        let seen = -4.0 * wide.cross(high).dot(to);
        if !(seen > 0.0) {
            return 0.0;
        }
        let seen = seen / d2.sqrt();
        seen / (core::f32::consts::PI * d2 + seen)
    }
}

/// How much wider than the light a cone's shadow map is, as a factor and an addition to its tangent: room for soft
/// edges and the offset along the normal.
const MAP_ROOM: (f32, f32) = (1.05, 0.02);

impl Cone {
    /// The cone with its angles brought into range.
    pub fn shape(&self) -> ConeShape {
        // written so that NaN falls to the lower limit
        let within = |v: f32, lo: f32, hi: f32| if v > lo { v.clamp(lo, hi) } else { lo };
        let outer = within(self.outer, 1.0, MAX_CONE);
        let inner = within(self.inner, 0.0, outer);
        let (sin, cos) = knorke_math::det::sin_cos(outer.to_radians());
        let (_, full) = knorke_math::det::sin_cos(inner.to_radians());
        let axis = self.dir.normalized();
        let (right, up) = light_basis(axis);
        let tan = sin / cos * MAP_ROOM.0 + MAP_ROOM.1;
        let scale = 1.0 / knorke_math::det::max(full - cos, 1e-4);
        ConeShape {
            axis,
            right: right * (1.0 / tan),
            up: up * (1.0 / tan),
            scale,
            offset: -cos * scale,
        }
    }
}

impl ConeShape {
    /// The axes of a lamp without a cone that hangs down: `scale` 0, for it has no edge.
    pub fn hanging() -> Self {
        let axis = Vec3::new(0.0, -1.0, 0.0);
        let (right, up) = light_basis(axis);
        Self {
            axis,
            right,
            up,
            scale: 0.0,
            offset: 0.0,
        }
    }

    /// How much wider the shadow map is than the light and so than a [`LightMask::Slide`].
    pub fn slide_scale(&self) -> f32 {
        let tan = self.map_tan();
        MAP_ROOM.0 * tan / (tan - MAP_ROOM.1)
    }

    /// Share of the light, 0..1, that reaches a point; `to` leads from it to the light, `d` is
    /// its length. At the light itself all of it.
    pub fn factor(&self, to: Vec3, d: f32) -> f32 {
        if !(d > 0.0) {
            return 1.0;
        }
        let cos = -self.axis.dot(to) / d;
        let t = (cos * self.scale + self.offset).clamp(0.0, 1.0);
        t * t
    }

    /// Tangent of the shadow map's half angle (1 = as wide as a cube face).
    pub fn map_tan(&self) -> f32 {
        let l = self.right.length();
        if l > 0.0 { 1.0 / l } else { 1.0 }
    }
}

/// sRGB colour decoded to linear 0..1 per channel (table, ADR 0013 §6) times strength (may
/// exceed 1 for strength > 1); alpha is ignored.
pub fn color_scaled(c: Srgba8, strength: f32) -> [f32; 3] {
    let l = c.to_linear();
    [l.r * strength, l.g * strength, l.b * strength]
}

/// Distance falloff `(1 - (d/r)^2)^2` inside the radius, 0 outside.
pub fn falloff(d: f32, r: f32) -> f32 {
    if !(r > 0.0) || !(d < r) {
        return 0.0;
    }
    let q = d / r;
    let t = 1.0 - q * q;
    t * t
}

impl PointLight {
    /// The share of its light that arrives `d` away, before cone, mask and shadow; a panel's own share comes on top.
    pub fn reach(&self, d: f32) -> f32 {
        let far = || falloff(d * d, self.radius * self.radius);
        if self.panel.is_some_and(|p| p.sides().is_some()) {
            return far();
        }
        match self.bulb {
            Some(size) => far() / (d * d).max(size * size).max(1e-4),
            None => falloff(d, self.radius),
        }
    }
}

/// Integer hash to 0..1 (MurmurHash3 finaliser; kept, the CPU light's flicker depends on it).
fn hash01(step: i64, seed: u32) -> f32 {
    let mut h = (step as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (seed as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    knorke_types::unit_f32(h)
}

/// Deterministic flicker noise in 0..1: a hashed value per 1/12 s step, blended linearly to the next.
pub fn noise(time: f64, seed: u32) -> f32 {
    if !time.is_finite() {
        return 0.0;
    }
    let s = time * 12.0;
    let step = s.floor();
    let t = (s - step) as f32;
    let a = hash01(step as i64, seed);
    let b = hash01(step as i64 + 1, seed);
    a + (b - a) * t
}

/// Strength of a point light at `time` (seconds), flicker applied.
pub fn flickered_strength(l: &PointLight, time: f64) -> f32 {
    l.strength * (1.0 - l.flicker.clamp(0.0, 1.0) * noise(time, l.seed))
}

/// Colour times flickered strength of a point light at `time`; None when the flicker leaves no
/// light (strength 0 or less), so the light takes no part in the frame.
pub fn frame_color(l: &PointLight, time: f64) -> Option<[f32; 3]> {
    let strength = flickered_strength(l, time);
    (strength > 0.0).then(|| color_scaled(l.color, strength))
}

/// Light of points lit as a whole (particles) before the point lights: ambient plus the sun as
/// for an upward-facing surface, without shadow.
pub fn point_base(ambient: (Srgba8, f32), sun: Option<Sun>) -> [f32; 3] {
    let mut l = color_scaled(ambient.0, ambient.1);
    if let Some(sun) = sun.filter(|s| s.strength > 0.0) {
        let lam = (-sun.dir.normalized().y).max(0.0);
        let c = color_scaled(sun.color, sun.strength).map(|c| c * lam);
        for (l, c) in l.iter_mut().zip(c) {
            *l += c;
        }
    }
    l
}

/// Light at `p` lit as a whole: `base` ([`point_base`]) plus each of the frame's point lights
/// (light, colour times flickered strength) with its falloff, as if facing it, without shadow.
pub fn light_point<'a>(
    base: [f32; 3],
    lights: impl IntoIterator<Item = (&'a PointLight, [f32; 3])>,
    p: Vec3,
) -> [f32; 3] {
    let mut l = base;
    for (light, c) in lights {
        let fall = falloff((light.pos - p).length(), light.radius);
        if fall > 0.0 {
            for (l, c) in l.iter_mut().zip(c) {
                *l += c * fall;
            }
        }
    }
    l
}

/// Steps the light to `levels` steps by its strongest channel, keeping the hue (toon look);
/// 0 levels = unchanged.
pub fn step_light(l: [f32; 3], levels: u32) -> [f32; 3] {
    if levels == 0 {
        return l;
    }
    let m = l[0].max(l[1]).max(l[2]);
    if !(m > 0.0) {
        return [0.0; 3];
    }
    let n = levels as f32;
    let s = (m * n).round() / n / m;
    l.map(|v| v * s)
}

/// The lights of a scene: sun, ambient light, sky tint and persistent point lights by id.
///
/// Ids are never reused (counted from 0, as `LightScene::create_light`), so a light keeps its id
/// and with it its place in the pick ([`pick_lights`] breaks ties by id).
#[derive(Clone, Debug)]
pub struct Lights {
    /// The sun, if any.
    pub sun: Option<Sun>,
    /// Ambient light colour (alpha ignored) and strength.
    pub ambient: (Srgba8, f32),
    /// Sky colour (alpha ignored) and strength: with lighting it multiplies the background and
    /// the backdrops with `BACKDROP_TINT` (see [`sky_tint`](Self::sky_tint)).
    pub sky_tint: (Srgba8, f32),
    points: BTreeMap<u32, PointLight>,
    next_id: u32,
}

impl Default for Lights {
    fn default() -> Self {
        Self {
            sun: None,
            ambient: (Srgba8::WHITE, 0.0),
            sky_tint: (Srgba8::WHITE, 1.0),
            points: BTreeMap::new(),
            next_id: 0,
        }
    }
}

impl Lights {
    /// No sun, no ambient light, no point lights, no sky tint.
    pub fn new() -> Self {
        Self::default()
    }

    /// The sky tint as a linear factor per channel.
    pub fn sky_tint(&self) -> [f32; 3] {
        color_scaled(self.sky_tint.0, self.sky_tint.1)
    }

    /// Adds a point light and returns its id.
    pub fn create(&mut self, l: PointLight) -> u32 {
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        self.points.insert(id, l);
        id
    }

    /// Changes a light; false for an unknown or destroyed id.
    pub fn set(&mut self, id: u32, l: PointLight) -> bool {
        match self.points.get_mut(&id) {
            Some(p) => {
                *p = l;
                true
            }
            None => false,
        }
    }

    /// Removes a light; false for an unknown or destroyed id.
    pub fn destroy(&mut self, id: u32) -> bool {
        self.points.remove(&id).is_some()
    }

    /// Light `id`, if it exists.
    pub fn get(&self, id: u32) -> Option<&PointLight> {
        self.points.get(&id)
    }

    /// The point lights in id order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, &PointLight)> + Clone {
        self.points.iter().map(|(&id, l)| (id, l))
    }

    /// The point lights of a frame at `time`, as the CPU light picks them ([`pick_lights`] over
    /// the box `(lo, hi)`, then [`frame_color`]): (id, colour times flickered strength) in id
    /// order, written to `out`. Returns how many. No allocation.
    pub fn frame_lights(
        &self,
        lo: Vec3,
        hi: Vec3,
        eye: Vec3,
        time: f64,
        out: &mut [(u32, [f32; 3]); MAX_LIGHTS],
    ) -> usize {
        let mut ids = [0; MAX_LIGHTS];
        let n = pick_lights(self.iter(), lo, hi, eye, &mut ids);
        let mut count = 0;
        for id in &ids[..n] {
            if let Some(c) = self.points.get(id).and_then(|l| frame_color(l, time)) {
                out[count] = (*id, c);
                count += 1;
            }
        }
        count
    }
}

/// The point lights a frame uses: those that reach the visible box `(lo, hi)`, at most
/// [`MAX_LIGHTS`] nearest to `eye` (ties by smaller id), written to `out` in id order. Returns
/// how many. `lights` yields each light once with its id. No allocation.
pub fn pick_lights<'a>(
    lights: impl IntoIterator<Item = (u32, &'a PointLight)>,
    lo: Vec3,
    hi: Vec3,
    eye: Vec3,
    out: &mut [u32; MAX_LIGHTS],
) -> usize {
    let gap = |v: f32, a: f32, b: f32| {
        if v < a {
            a - v
        } else if v > b {
            v - b
        } else {
            0.0
        }
    };
    let mut picked: [(f32, u32); MAX_LIGHTS + 1] = [(0.0, 0); MAX_LIGHTS + 1];
    let mut len = 0;
    // Keep the MAX_LIGHTS nearest (ties by smaller id) without a heap allocation: insertion
    // into a sorted array, dropping the farthest when full. Same set as sorting all of them.
    let key = |a: &(f32, u32), b: &(f32, u32)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
    for (id, l) in lights {
        // sphere against box: squared distance from the centre to the box
        let (dx, dy, dz) = (
            gap(l.pos.x, lo.x, hi.x),
            gap(l.pos.y, lo.y, hi.y),
            gap(l.pos.z, lo.z, hi.z),
        );
        if !(l.radius > 0.0
            && l.strength > 0.0
            && dx * dx + dy * dy + dz * dz < l.radius * l.radius)
        {
            continue;
        }
        let v = l.pos - eye;
        let d = v.dot(v);
        let e = (if d.is_nan() { f32::INFINITY } else { d }, id);
        let mut at = len;
        while at > 0 && key(&e, &picked[at - 1]).is_lt() {
            at -= 1;
        }
        if at >= MAX_LIGHTS {
            continue;
        }
        picked.copy_within(at..len.min(MAX_LIGHTS), at + 1);
        picked[at] = e;
        len = (len + 1).min(MAX_LIGHTS);
    }
    let picked = &mut picked[..len];
    picked.sort_by_key(|p| p.1);
    for (o, p) in out.iter_mut().zip(picked.iter()) {
        *o = p.1;
    }
    len
}

/// Orthonormal `(right, up)` of a light looking along `fwd`; stable for straight down/up and
/// horizontal. The axes of the sun shadow map and of the point lights' cube faces.
pub fn light_basis(fwd: Vec3) -> (Vec3, Vec3) {
    let f = fwd.normalized();
    let reference = if f.y.abs() > 0.99 {
        Vec3::new(0.0, 0.0, 1.0)
    } else {
        Vec3::new(0.0, 1.0, 0.0)
    };
    let right = reference.cross(f).normalized();
    let up = f.cross(right);
    (right, up)
}

/// The box of the orthographic sun shadow map (both light paths build it alike, 3D-3 C2): the
/// map covers `[-half, half]` along `right` and `up` around `origin`, depth is the distance from
/// `origin` along `fwd` (the normalized sun direction) within `[near, far]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunBox {
    /// Centre of the map: the eye, snapped to whole texels in light space.
    pub origin: Vec3,
    /// Map x axis.
    pub right: Vec3,
    /// Map y axis.
    pub up: Vec3,
    /// Depth axis, the direction the light travels.
    pub fwd: Vec3,
    /// Half-size of the map in world units.
    pub half: f32,
    /// Depth range of everything that can block light.
    pub near: f32,
    /// See `near`.
    pub far: f32,
}

/// The sun shadow box of a frame seen from `eye`, for a map of `res` texels (at least 1) with
/// half-size `half`, around casters between the heights `y0` and `y1`. Snapping the origin to
/// whole texels keeps the shadow from crawling as the eye moves. None for a sun that casts no
/// shadow (off, no strength, no direction).
pub fn sun_box(sun: &Sun, eye: Vec3, half: f32, res: usize, y0: f32, y1: f32) -> Option<SunBox> {
    if !sun.shadows || !(sun.strength > 0.0) {
        return None;
    }
    let fwd = sun.dir.normalized();
    if fwd.length() == 0.0 {
        return None;
    }
    let (right, up) = light_basis(fwd);
    let texel = 2.0 * half / res as f32;
    let snap = |v: f32| (v / texel).round() * texel;
    let origin = right * snap(eye.dot(right)) + up * snap(eye.dot(up));
    // the casters' height range plus a margin
    let margin = 1.0;
    let (y0, y1) = (y0 - margin, y1 + margin);
    // depth range: corners of the box around the eye that holds all casters
    let r = half * core::f32::consts::SQRT_2 + margin;
    let (mut near, mut far) = (f32::INFINITY, f32::NEG_INFINITY);
    for cx in [-r, r] {
        for cy in [y0, y1] {
            for cz in [-r, r] {
                let d = (Vec3::new(eye.x + cx, cy, eye.z + cz) - origin).dot(fwd);
                // only compared, never shown: det::min gives the same order as f32::min
                near = knorke_math::det::min(near, d);
                far = knorke_math::det::max(far, d);
            }
        }
    }
    Some(SunBox {
        origin,
        right,
        up,
        fwd,
        half,
        near,
        far,
    })
}

/// Upper limit of the soft shadow width in world units (larger values, inf and NaN are clamped).
pub const MAX_SOFT: f32 = 64.0;

/// Soft shadow width from a `shadow_soft` option: 0 for zero, negative or NaN, at most
/// [`MAX_SOFT`] (both light paths, 3D-3 C4).
pub fn soft_width(soft: f32) -> f32 {
    if soft > 0.0 { soft.min(MAX_SOFT) } else { 0.0 }
}

/// Light-space texel index of texel (0, 0) of a sun map of `res` texels over the box `[-half,
/// half]` around `origin` (axes `right`, `up`): the anchor of the stipple pattern of see-through
/// casters (both light paths, 3D-3 C4). The map moves in whole texels with the eye, so the
/// pattern stays on the world, not on the map.
pub fn stipple_origin(origin: Vec3, right: Vec3, up: Vec3, half: f32, res: usize) -> (i64, i64) {
    let texel = 2.0 * half / res as f32;
    let k = |v: f32| if v.is_finite() { v.round() as i64 } else { 0 };
    (k(origin.dot(right) / texel), k(origin.dot(up) / texel))
}

/// Shadow bias for a surface: constant part plus a slope part that grows as the light grazes it.
pub fn slope_bias(bias: f32, n_dot_l: f32) -> f32 {
    bias + 2.0 * bias * (1.0 - n_dot_l.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cone_fades_from_inner_to_outer() {
        let cone = Cone {
            dir: Vec3::new(0.0, 0.0, 3.0),
            inner: 10.0,
            outer: 30.0,
        };
        let s = cone.shape();
        // the light at the origin, a point three units away at `deg` from the middle
        let at = |s: &ConeShape, deg: f32| {
            let (sin, cos) = knorke_math::det::sin_cos(deg.to_radians());
            s.factor(Vec3::new(-3.0 * sin, 0.0, -3.0 * cos), 3.0)
        };
        assert_eq!((at(&s, 0.0), at(&s, 9.9)), (1.0, 1.0));
        assert_eq!((at(&s, 30.1), at(&s, 180.0)), (0.0, 0.0));
        assert!(at(&s, 15.0) > at(&s, 25.0) && at(&s, 25.0) > 0.0);
        // the edge lies on the map, close to its border
        let (sin, cos) = knorke_math::det::sin_cos(30f32.to_radians());
        let x = Vec3::new(sin, 0.0, cos).dot(s.right).abs() / cos;
        assert!((0.85..1.0).contains(&x), "{x}");
        assert_eq!(s.factor(Vec3::default(), 0.0), 1.0, "at the light");
        // broken values: no NaN, no direction = no light
        let wide = |inner, outer| Cone {
            inner,
            outer,
            ..cone
        };
        for c in [
            wide(f32::NAN, f32::NAN),
            wide(200.0, 500.0),
            wide(-1.0, 0.0),
        ] {
            let s = c.shape();
            assert!((0.0..=1.0).contains(&at(&s, 20.0)), "{c:?}");
            assert_eq!(at(&s, 90.0), 0.0, "{c:?}");
        }
        let none = Cone {
            dir: Vec3::default(),
            ..cone
        };
        assert_eq!(at(&none.shape(), 0.0), 0.0);
    }

    #[test]
    fn falloff_shape() {
        assert_eq!(falloff(0.0, 2.0), 1.0);
        assert_eq!(falloff(2.0, 2.0), 0.0);
        assert_eq!(falloff(3.0, 2.0), 0.0);
        assert!((falloff(1.0, 2.0) - 0.5625).abs() < 1e-6);
        assert_eq!(falloff(0.5, 0.0), 0.0);
    }

    #[test]
    fn noise_is_deterministic_and_bounded() {
        for k in 0..200 {
            let t = k as f64 * 0.037;
            let n = noise(t, 3);
            assert!((0.0..=1.0).contains(&n));
            assert_eq!(n, noise(t, 3));
        }
        // continuous across a step boundary
        assert!((noise(1.0 / 12.0 - 1e-9, 5) - noise(1.0 / 12.0, 5)).abs() < 1e-4);
        assert_ne!(noise(0.0, 1), noise(0.0, 2));
    }

    #[test]
    fn pick_keeps_the_nearest_reaching_lights_in_id_order() {
        let at = |x: f32, radius: f32| PointLight {
            pos: Vec3::new(x, 0.0, 0.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius,
            flicker: 0.0,
            seed: 0,
            shadows: false,
            ..Default::default()
        };
        // Lights 0..20 at x = 1..=20 all reach the box around the origin; light 20 at x = -50 does
        // not. The 16 nearest are 0..16, given back in id order whatever order they come in.
        let mut lights: Vec<PointLight> = (1..=20).map(|x| at(x as f32, 100.0)).collect();
        lights.push(at(-50.0, 5.0));
        let mut out = [0; MAX_LIGHTS];
        let n = pick_lights(
            lights.iter().enumerate().map(|(i, l)| (i as u32, l)).rev(),
            Vec3::new(-1.0, -1.0, -1.0),
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(0.0, 0.0, 0.0),
            &mut out,
        );
        assert_eq!(n, MAX_LIGHTS);
        assert_eq!(out, std::array::from_fn(|i| i as u32));
    }

    #[test]
    fn lights_keep_their_ids_and_skip_dark_flicker() {
        let torch = |x: f32, flicker: f32| PointLight {
            pos: Vec3::new(x, 0.0, 0.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius: 10.0,
            flicker,
            seed: 1,
            shadows: false,
            ..Default::default()
        };
        let mut ls = Lights::new();
        let a = ls.create(torch(1.0, 0.0));
        let b = ls.create(torch(2.0, 0.0));
        assert!(ls.destroy(a));
        let c = ls.create(torch(3.0, 0.0));
        assert_eq!((b, c), (1, 2), "ids are never reused");
        assert!(!ls.set(a, torch(0.0, 0.0)));
        // a light without strength after flicker takes no part
        let (lo, hi) = (Vec3::splat(-100.0), Vec3::splat(100.0));
        let mut out = [(0, [0.0; 3]); MAX_LIGHTS];
        assert_eq!(ls.frame_lights(lo, hi, Vec3::ZERO, 0.0, &mut out), 2);
        assert_eq!(out[..2].iter().map(|o| o.0).collect::<Vec<_>>(), [1, 2]);
        let mut dark = torch(2.0, 0.5);
        dark.strength = 0.0;
        assert!(ls.set(b, dark));
        assert_eq!(ls.frame_lights(lo, hi, Vec3::ZERO, 0.0, &mut out), 1);
        assert_eq!(out[0].0, 2);
    }

    #[test]
    fn step_light_keeps_the_hue() {
        assert_eq!(step_light([0.3, 0.2, 0.1], 0), [0.3, 0.2, 0.1]);
        assert_eq!(step_light([0.0, -1.0, 0.0], 4), [0.0; 3]);
        let l = step_light([0.6, 0.3, 0.0], 4);
        assert!((l[0] - 0.5).abs() < 1e-6 && (l[1] - 0.25).abs() < 1e-6);
    }
}
