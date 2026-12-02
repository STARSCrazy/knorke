//! Lights, obstacles, profiles and animations: the `CHI_*Desc` structs to the descriptions
//! of knorke-light2d and back, the `Init*`/constructor helpers and the store functions.
//!
//! Origin: chiaro @ e8a149a, `src/capi/CApi.cpp` (the constructors `CHI_PointLight` ...
//! `CHI_MoonLight`, `CHI_BoxShape`, `CHI_CircleShape`) and `src/shadows/ObstacleDesc.cpp`
//! (`InitPublicShapeDesc`, `InitPublicTileGridDesc`); zlib license, notice in the header copy.
//! Altered: written in Rust; defaults come from the Knorke descriptions, which port Chiaro's.

use core::ptr::null;

use knorke_math::{At, GridFrame, LinearRgba, Vec2, Vec3, det};
use knorke_types::{Diagnostic, DiagnosticCode};
use light2d::StoreResources;
use light2d::scene::animation::AnimationStore;
use light2d::scene::animation::{AnimationDesc, AnimationType};
use light2d::scene::light::{Height, LightDesc, LightType, MaskMode, ShadowFilter};
use light2d::scene::light_store::LightStore;
use light2d::scene::mask_store::MaskStore;
use light2d::scene::obstacle::{
    ObstacleCommon, ObstacleError, ObstacleId, ObstacleStore, Shape, ShapeDesc, TileGridDesc,
};
use light2d::scene::profile::{ProfilePreset, ProfileShape, build_shape_profile};
use light2d::scene::profile_store::ProfileStore;

use crate::context::{ChiContext, context};
use crate::ffi::{
    ChiAnimationDesc, ChiColor, ChiId, ChiLightDesc, ChiProfileShape, ChiShapeDesc,
    ChiTileGridDesc, ChiVec3, HEIGHT_AUTO, light_flags, obstacle_flags,
};
use crate::ids::Ids;
use crate::{fail_with, guard};

/// A desc names an id that is not live, a type or flag the header does not define, or a
/// feature this library does not implement (masks, `COMPARE_CELLS` on create).
pub(crate) const BAD_DESC: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.desc");

fn bad(message: String) -> Diagnostic {
    Diagnostic::error(BAD_DESC, message)
}

/// The stores of a context with the id tables in front of them.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    pub(crate) lights: LightStore,
    pub(crate) obstacles: ObstacleStore,
    pub(crate) profiles: ProfileStore,
    pub(crate) animations: AnimationStore,
    /// Always empty (masks are not implemented); the light resources need one.
    pub(crate) masks: MaskStore,
    light_ids: Ids,
    obstacle_ids: Ids,
    profile_ids: Ids,
    animation_ids: Ids,
    /// Reused buffers: the frame lights and the corners of a polygon (no allocation per frame).
    frame_lights: Vec<LightDesc>,
    corners: Vec<Vec2>,
}

impl Scene {
    fn light(&self, c: &ChiLightDesc) -> Result<LightDesc, Diagnostic> {
        let kind = match c.kind {
            0 => LightType::Point,
            1 => LightType::Spot,
            2 => LightType::Directional,
            3 => LightType::Line,
            4 => LightType::Rect,
            t => return Err(bad(format!("light type {t} is not defined"))),
        };
        if c.flags & !light_flags::ALL != 0 {
            return Err(bad(format!("unknown light flags {:#x}", c.flags)));
        }
        if c.mask.id != 0 {
            return Err(bad("light masks are not implemented".to_owned()));
        }
        let flag = |bit| c.flags & bit != 0;
        let mut d = LightDesc::new(kind);
        d.cast_shadows = !flag(light_flags::NO_SHADOWS);
        d.enabled = !flag(light_flags::DISABLED);
        d.two_sided = flag(light_flags::TWO_SIDED);
        d.soft_near_field = flag(light_flags::SOFT_NEAR_FIELD);
        d.inside_obstacle = flag(light_flags::INSIDE_OBSTACLE);
        d.shadow_filter = match (
            flag(light_flags::SHADOWS_DYNAMIC_ONLY),
            flag(light_flags::SHADOWS_STATIC_ONLY),
        ) {
            (false, false) => ShadowFilter::All,
            (true, false) => ShadowFilter::DynamicOnly,
            (false, true) => ShadowFilter::StaticOnly,
            (true, true) => {
                return Err(bad(
                    "SHADOWS_DYNAMIC_ONLY and SHADOWS_STATIC_ONLY exclude each other".to_owned(),
                ));
            }
        };
        d.position = At::new(Vec2::new(c.x, c.y));
        // CHI_HEIGHT_AUTO is -1; Chiaro treats every negative height as auto.
        d.height = if c.height < 0.0 {
            Height::Auto
        } else {
            Height::At(c.height)
        };
        d.color = LinearRgba::rgb(c.color.r, c.color.g, c.color.b);
        d.intensity = c.intensity;
        d.specular = c.specular;
        d.haze = c.haze;
        d.radius = c.radius;
        d.falloff = c.falloff;
        d.source_radius = c.source_size;
        d.flicker = c.flicker;
        d.flicker_speed = c.flicker_speed;
        d.direction = vec3(c.direction);
        d.inner_angle = c.inner_angle;
        d.outer_angle = c.outer_angle;
        d.axis = vec3(c.axis);
        d.half_width = c.half_width;
        d.profile = self.id(&self.profile_ids, c.profile, "profile")?;
        d.profile_rotation = c.profile_rotation;
        d.animation = self.id(&self.animation_ids, c.animation, "animation")?;
        d.animation_offset = c.animation_offset;
        d.mask_mode = if c.mask_mode == 1 {
            MaskMode::Window
        } else {
            MaskMode::Projector
        };
        d.mask_angle = (c.mask_angle != 0.0).then_some(c.mask_angle);
        d.mask_rotation = c.mask_rotation;
        d.mask_center = vec3(c.mask_center);
        d.mask_u = vec3(c.mask_u);
        d.mask_v = vec3(c.mask_v);
        Ok(d)
    }

    /// The handle of a referenced id; 0 is none, any other id must be live.
    fn id<T>(
        &self,
        ids: &Ids,
        id: ChiId,
        what: &str,
    ) -> Result<Option<knorke_types::Handle<T>>, Diagnostic> {
        if id.id == 0 {
            return Ok(None);
        }
        ids.get(id.id)
            .map(Some)
            .ok_or_else(|| bad(format!("{what} id {:#x} is not live", id.id)))
    }

    fn create_light(&mut self, c: &ChiLightDesc) -> Result<u32, Diagnostic> {
        let d = self.light(c)?;
        let res = StoreResources::new(&self.animations, &self.masks).with_profiles(&self.profiles);
        let h = self
            .lights
            .create(&d, &res)
            .map_err(|e| e.to_diagnostic())?;
        Ok(self.light_ids.insert(h))
    }

    fn set_light(&mut self, id: ChiId, c: &ChiLightDesc) -> Result<(), Diagnostic> {
        let h = self
            .light_ids
            .get(id.id)
            .ok_or_else(|| bad(format!("light id {:#x} is not live", id.id)))?;
        let d = self.light(c)?;
        let res = StoreResources::new(&self.animations, &self.masks).with_profiles(&self.profiles);
        self.lights
            .update(h, &d, &res)
            .map_err(|e| e.to_diagnostic())
    }

    fn destroy_light(&mut self, id: ChiId) -> Result<(), Diagnostic> {
        let h = self
            .light_ids
            .get(id.id)
            .ok_or_else(|| bad(format!("light id {:#x} is not live", id.id)))?;
        self.lights.destroy(h).map_err(|e| e.to_diagnostic())?;
        self.light_ids.remove(id.id);
        Ok(())
    }

    fn set_frame_lights(&mut self, descs: &[ChiLightDesc]) -> Result<(), Diagnostic> {
        let mut list = core::mem::take(&mut self.frame_lights);
        list.clear();
        let converted = descs
            .iter()
            .try_for_each(|c| self.light(c).map(|d| list.push(d)));
        let result = converted.and_then(|()| {
            let res =
                StoreResources::new(&self.animations, &self.masks).with_profiles(&self.profiles);
            self.lights
                .set_frame_lights(&list[..], &res)
                .map_err(|e| e.to_diagnostic())
        });
        self.frame_lights = list;
        result
    }

    /// Runs `f` with the shape of `c` (a polygon's corners in the reused buffer).
    fn with_shape<R>(
        &mut self,
        c: &ChiShapeDesc,
        f: impl FnOnce(&mut ObstacleStore, &ShapeDesc<'_>) -> Result<R, ObstacleError>,
    ) -> Result<R, Diagnostic> {
        if c.flags & !(obstacle_flags::ALL & !obstacle_flags::COMPARE_CELLS) != 0 {
            return Err(bad(format!("unknown shape flags {:#x}", c.flags)));
        }
        let shape = match c.kind {
            0 => {
                self.corners.clear();
                if c.vertex_count > 0 {
                    if c.vertices.is_null() {
                        return Err(bad("polygon vertices are NULL".to_owned()));
                    }
                    // SAFETY: `vertex_count` (x, y) pairs (contract point 2).
                    let xy = unsafe {
                        core::slice::from_raw_parts(c.vertices, 2 * c.vertex_count as usize)
                    };
                    self.corners
                        .extend(xy.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)));
                }
                Shape::Polygon(&self.corners)
            }
            1 => Shape::Circle { radius: c.radius },
            2 => Shape::Box {
                width: c.width,
                depth: c.depth,
            },
            t => return Err(bad(format!("shape type {t} is not defined"))),
        };
        let desc = ShapeDesc {
            common: common(
                c.flags,
                c.x,
                c.y,
                c.rotation,
                c.height,
                c.base_height,
                c.opacity,
            ),
            shape,
        };
        f(&mut self.obstacles, &desc).map_err(|e| e.to_diagnostic())
    }

    fn obstacle(&self, id: ChiId) -> Result<ObstacleId, Diagnostic> {
        self.obstacle_ids
            .get(id.id)
            .ok_or_else(|| bad(format!("obstacle id {:#x} is not live", id.id)))
    }

    fn create_shape(&mut self, c: &ChiShapeDesc) -> Result<u32, Diagnostic> {
        let h = self.with_shape(c, |store, d| store.create_shape(d))?;
        Ok(self.obstacle_ids.insert(h))
    }

    fn set_shape(&mut self, id: ChiId, c: &ChiShapeDesc) -> Result<(), Diagnostic> {
        let h = self.obstacle(id)?;
        self.with_shape(c, |store, d| store.set_shape(h, d))
    }

    fn create_tile_grid(&mut self, c: &ChiTileGridDesc) -> Result<u32, Diagnostic> {
        if c.flags & obstacle_flags::COMPARE_CELLS != 0 {
            return Err(bad("COMPARE_CELLS is for CHI_SetTileGrid only".to_owned()));
        }
        // SAFETY: contract point 2 (caller of the table function).
        let h = unsafe { with_grid(c, |d| self.obstacles.create_tile_grid(d)) }?;
        Ok(self.obstacle_ids.insert(h))
    }

    fn set_tile_grid(&mut self, id: ChiId, c: &ChiTileGridDesc) -> Result<(), Diagnostic> {
        let h = self.obstacle(id)?;
        let compare = c.flags & obstacle_flags::COMPARE_CELLS != 0;
        let store = &mut self.obstacles;
        // SAFETY: contract point 2 (caller of the table function).
        unsafe {
            with_grid(c, |d| {
                if compare {
                    store.set_tile_grid_compare(h, d)
                } else {
                    store.set_tile_grid(h, d)
                }
            })
        }
    }

    fn destroy_obstacle(&mut self, id: ChiId) -> Result<(), Diagnostic> {
        let h = self.obstacle(id)?;
        self.obstacles.destroy(h).map_err(|e| e.to_diagnostic())?;
        self.obstacle_ids.remove(id.id);
        Ok(())
    }

    fn create_profile(&mut self, c: &ChiProfileShape) -> Result<u32, Diagnostic> {
        let shape = ProfileShape {
            peak_angle: c.peak_angle,
            peak_angle_c90: c.peak_angle_c90,
            spread_angle: c.spread_angle,
            nadir: c.nadir,
            cutoff_angle: c.cutoff_angle,
            cutoff_fade_angle: c.cutoff_fade_angle,
            gain: c.gain,
        };
        let values = build_shape_profile(&shape).map_err(|e| e.to_diagnostic())?;
        let h = self
            .profiles
            .create(values)
            .map_err(|e| e.to_diagnostic())?;
        Ok(self.profile_ids.insert(h))
    }

    fn create_animation(&mut self, c: &ChiAnimationDesc) -> Result<u32, Diagnostic> {
        let kind = animation_type(c.kind)
            .ok_or_else(|| bad(format!("animation type {} is not defined", c.kind)))?;
        let d = AnimationDesc {
            start: c.start,
            kind,
            period: c.period,
            minimum: c.minimum,
            low_color: LinearRgba::rgb(c.low_color[0], c.low_color[1], c.low_color[2]),
            duty: c.duty,
            count: c.count,
            attack: c.attack,
            hold: c.hold,
            decay: c.decay,
        };
        let h = self.animations.create(&d).map_err(|e| e.to_diagnostic())?;
        Ok(self.animation_ids.insert(h))
    }
}

/// Runs `f` with the tile grid of `c`; its channels borrow the caller's memory.
///
/// # Safety
/// Each non-null channel of `c` holds `columns * rows` bytes (contract point 2).
unsafe fn with_grid<R>(
    c: &ChiTileGridDesc,
    f: impl FnOnce(&TileGridDesc<'_>) -> Result<R, ObstacleError>,
) -> Result<R, Diagnostic> {
    if c.flags & !obstacle_flags::ALL != 0 {
        return Err(bad(format!("unknown tile grid flags {:#x}", c.flags)));
    }
    if c.solid.is_null() {
        return Err(bad("tile grid solid is NULL".to_owned()));
    }
    let cells = c.columns as usize * c.rows as usize;
    let channel = |p: *const u8| {
        // SAFETY: `cells` bytes (caller).
        (!p.is_null()).then(|| unsafe { core::slice::from_raw_parts(p, cells) })
    };
    let desc = TileGridDesc {
        common: common(
            c.flags,
            c.x,
            c.y,
            c.rotation,
            c.height,
            c.base_height,
            c.opacity,
        ),
        columns: c.columns,
        rows: c.rows,
        // Cell (0, 0)'s corner at the obstacle's position (ADR 0032).
        frame: GridFrame {
            origin: Vec2::ZERO,
            cell_size: Vec2::new(c.cell_size[0], c.cell_size[1]),
        },
        level_height: c.level_height,
        edge_width: c.edge_width,
        solid: channel(c.solid).unwrap_or(&[]),
        base_levels: channel(c.base_levels),
        opacity: channel(c.cell_opacity),
        edges: channel(c.edges),
    };
    f(&desc).map_err(|e| e.to_diagnostic())
}

fn animation_type(kind: u32) -> Option<AnimationType> {
    Some(match kind {
        0 => AnimationType::Pulse,
        1 => AnimationType::Flash,
        2 => AnimationType::Beacon,
        3 => AnimationType::Fire,
        4 => AnimationType::Envelope,
        _ => return None,
    })
}
fn common(
    flags: u32,
    x: f32,
    y: f32,
    rotation: f32,
    height: f32,
    base_height: f32,
    opacity: f32,
) -> ObstacleCommon {
    ObstacleCommon {
        position: At::new(Vec2::new(x, y)),
        rotation,
        height,
        base_height,
        opacity,
        dynamic: flags & obstacle_flags::DYNAMIC != 0,
        enabled: flags & obstacle_flags::DISABLED == 0,
        shadow_footprint: flags & obstacle_flags::FOOTPRINT_SHADOW != 0,
    }
}

fn vec3(v: ChiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

fn chi_vec3(v: Vec3) -> ChiVec3 {
    ChiVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

/// `CHI_InitLightDesc`: Knorke's defaults (a port of Chiaro's) in C form.
fn init_light(kind: u32) -> ChiLightDesc {
    let t = match kind {
        1 => LightType::Spot,
        2 => LightType::Directional,
        3 => LightType::Line,
        4 => LightType::Rect,
        _ => LightType::Point,
    };
    let d = LightDesc::new(t);
    let p = d.position.raw();
    ChiLightDesc {
        kind: kind.min(4),
        flags: 0,
        x: p.x,
        y: p.y,
        height: match d.height {
            Height::Auto => HEIGHT_AUTO,
            Height::At(h) => h,
        },
        color: ChiColor {
            r: d.color.r,
            g: d.color.g,
            b: d.color.b,
        },
        intensity: d.intensity,
        specular: d.specular,
        haze: d.haze,
        radius: d.radius,
        falloff: d.falloff,
        source_size: d.source_radius,
        flicker: d.flicker,
        flicker_speed: d.flicker_speed,
        direction: chi_vec3(d.direction),
        inner_angle: d.inner_angle,
        outer_angle: d.outer_angle,
        axis: chi_vec3(d.axis),
        half_width: d.half_width,
        profile_rotation: d.profile_rotation,
        animation_offset: d.animation_offset,
        mask_mode: 0,
        mask_angle: d.mask_angle.unwrap_or(0.0),
        mask_rotation: d.mask_rotation,
        mask_center: chi_vec3(d.mask_center),
        mask_u: chi_vec3(d.mask_u),
        mask_v: chi_vec3(d.mask_v),
        ..ChiLightDesc::default()
    }
}

// ---- the table's functions --------------------------------------------------------------

/// Writes `value` to `desc` if it is not NULL and returns `desc` (the constructors' form).
///
/// # Safety
/// `desc` is NULL or valid for writing one value (contract point 3).
unsafe fn put<T>(desc: *mut T, value: impl FnOnce() -> T) -> *mut T {
    if !desc.is_null() {
        // SAFETY: valid for writing (caller).
        unsafe { desc.write(value()) };
    }
    desc
}

pub(crate) unsafe extern "C" fn init_light_desc(desc: *mut ChiLightDesc, kind: u32) {
    // SAFETY: contract point 3.
    unsafe { put(desc, || init_light(kind)) };
}

pub(crate) unsafe extern "C" fn point_light(
    desc: *mut ChiLightDesc,
    x: f32,
    y: f32,
    radius: f32,
    color: ChiColor,
    intensity: f32,
) -> *mut ChiLightDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiLightDesc {
            x,
            y,
            height: HEIGHT_AUTO,
            radius,
            color,
            intensity,
            ..init_light(0)
        })
    }
}

pub(crate) unsafe extern "C" fn spot_light(
    desc: *mut ChiLightDesc,
    x: f32,
    y: f32,
    height: f32,
    direction: ChiVec3,
    outer_angle: f32,
    radius: f32,
    color: ChiColor,
    intensity: f32,
) -> *mut ChiLightDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiLightDesc {
            x,
            y,
            height,
            direction,
            outer_angle,
            inner_angle: outer_angle * 2.0 / 3.0,
            radius,
            color,
            intensity,
            ..init_light(1)
        })
    }
}

pub(crate) unsafe extern "C" fn line_light(
    desc: *mut ChiLightDesc,
    a: ChiVec3,
    b: ChiVec3,
    radius: f32,
    color: ChiColor,
    intensity: f32,
) -> *mut ChiLightDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiLightDesc {
            x: (a.x + b.x) * 0.5,
            y: (a.y + b.y) * 0.5,
            height: (a.z + b.z) * 0.5,
            axis: ChiVec3 {
                x: (b.x - a.x) * 0.5,
                y: (b.y - a.y) * 0.5,
                z: (b.z - a.z) * 0.5,
            },
            radius,
            color,
            intensity,
            ..init_light(3)
        })
    }
}

pub(crate) unsafe extern "C" fn rect_light(
    desc: *mut ChiLightDesc,
    center: ChiVec3,
    facing: ChiVec3,
    half_length: ChiVec3,
    half_width: f32,
    radius: f32,
    color: ChiColor,
    intensity: f32,
) -> *mut ChiLightDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiLightDesc {
            x: center.x,
            y: center.y,
            height: center.z,
            direction: facing,
            axis: half_length,
            half_width,
            radius,
            color,
            intensity,
            ..init_light(4)
        })
    }
}

/// `direction = -(cos e cos a, cos e sin a, sin e)` in degrees, exact zeros at the quarter
/// angles (Chiaro computes in double and zeroes |v| < 1e-7; `det` keeps it platform-equal).
fn sun_direction(azimuth: f32, elevation: f32) -> ChiVec3 {
    let rad = core::f32::consts::PI / 180.0;
    let (sa, ca) = det::sin_cos(azimuth * rad);
    let (se, ce) = det::sin_cos(elevation * rad);
    let clean = |v: f32| if v.abs() < 1e-6 { 0.0 } else { v };
    ChiVec3 {
        x: clean(-ce * ca),
        y: clean(-ce * sa),
        z: clean(-se),
    }
}

pub(crate) unsafe extern "C" fn sun_light(
    desc: *mut ChiLightDesc,
    azimuth: f32,
    elevation: f32,
    color: ChiColor,
    intensity: f32,
) -> *mut ChiLightDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiLightDesc {
            direction: sun_direction(azimuth, elevation),
            color,
            intensity,
            source_size: 0.25,
            ..init_light(2)
        })
    }
}

pub(crate) unsafe extern "C" fn moon_light(
    desc: *mut ChiLightDesc,
    azimuth: f32,
    elevation: f32,
    intensity: f32,
) -> *mut ChiLightDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiLightDesc {
            direction: sun_direction(azimuth, elevation),
            color: ChiColor {
                r: 0.75,
                g: 0.85,
                b: 1.0,
            },
            intensity,
            source_size: 0.5,
            ..init_light(2)
        })
    }
}

/// Runs `f` on the context's scene; `on_error` is the C answer of a failure.
///
/// # Safety
/// Contract point 1.
unsafe fn with_scene<T>(
    p: *mut ChiContext,
    function: &str,
    on_error: T,
    f: impl FnOnce(&mut Scene) -> Result<T, Diagnostic>,
) -> T
where
    T: Copy,
{
    // SAFETY: contract point 1 (caller).
    let Some(c) = (unsafe { context(p, function) }) else {
        return on_error;
    };
    guard(on_error, || match f(&mut c.scene) {
        Ok(v) => v,
        Err(d) => {
            fail_with(&d.at(function.to_owned()));
            on_error
        }
    })
}

/// The struct behind `p`, or an error naming `what`.
///
/// # Safety
/// `p` is NULL or points to an initialised value (contract point 2).
unsafe fn input<'a, T>(p: *const T, what: &str) -> Result<&'a T, Diagnostic> {
    // SAFETY: caller.
    unsafe { p.as_ref() }.ok_or_else(|| bad(format!("{what} is NULL")))
}

pub(crate) unsafe extern "C" fn create_light(
    context: *mut ChiContext,
    desc: *const ChiLightDesc,
) -> ChiId {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_CreateLight", ChiId::default(), |s| {
            s.create_light(input(desc, "desc")?).map(|id| ChiId { id })
        })
    }
}

pub(crate) unsafe extern "C" fn set_light(
    context: *mut ChiContext,
    light: ChiId,
    desc: *const ChiLightDesc,
) -> bool {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_SetLight", false, |s| {
            s.set_light(light, input(desc, "desc")?).map(|()| true)
        })
    }
}

pub(crate) unsafe extern "C" fn destroy_light(context: *mut ChiContext, light: ChiId) -> bool {
    // SAFETY: contract point 1.
    unsafe {
        with_scene(context, "CHI_DestroyLight", false, |s| {
            s.destroy_light(light).map(|()| true)
        })
    }
}

pub(crate) unsafe extern "C" fn set_frame_lights(
    context: *mut ChiContext,
    descs: *const ChiLightDesc,
    count: u32,
) -> bool {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_SetFrameLights", false, |s| {
            if count > 0 && descs.is_null() {
                return Err(bad("descs is NULL".to_owned()));
            }
            let list = if count == 0 {
                &[][..]
            } else {
                // SAFETY: `count` descs (contract point 2).
                core::slice::from_raw_parts(descs, count as usize)
            };
            s.set_frame_lights(list).map(|()| true)
        })
    }
}

pub(crate) unsafe extern "C" fn init_shape_desc(desc: *mut ChiShapeDesc, kind: u32) {
    // SAFETY: contract point 3.
    unsafe { put(desc, || init_shape(kind)) };
}

fn init_shape(kind: u32) -> ChiShapeDesc {
    ChiShapeDesc {
        kind,
        flags: 0,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        height: 0.0,
        base_height: 0.0,
        opacity: 1.0,
        vertices: null(),
        vertex_count: 0,
        radius: 1.0,
        width: 1.0,
        depth: 1.0,
    }
}

pub(crate) unsafe extern "C" fn box_shape(
    desc: *mut ChiShapeDesc,
    x: f32,
    y: f32,
    width: f32,
    depth: f32,
    height: f32,
) -> *mut ChiShapeDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiShapeDesc {
            x,
            y,
            width,
            depth,
            height,
            ..init_shape(2)
        })
    }
}

pub(crate) unsafe extern "C" fn circle_shape(
    desc: *mut ChiShapeDesc,
    x: f32,
    y: f32,
    radius: f32,
    height: f32,
) -> *mut ChiShapeDesc {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiShapeDesc {
            x,
            y,
            radius,
            height,
            ..init_shape(1)
        })
    }
}

pub(crate) unsafe extern "C" fn init_tile_grid_desc(desc: *mut ChiTileGridDesc) {
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiTileGridDesc {
            flags: 0,
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            height: 0.0,
            base_height: 0.0,
            opacity: 1.0,
            columns: 0,
            rows: 0,
            cell_size: [1.0, 1.0],
            level_height: 0.0,
            edge_width: 0.0,
            solid: null(),
            base_levels: null(),
            cell_opacity: null(),
            edges: null(),
        })
    };
}

pub(crate) unsafe extern "C" fn create_shape(
    context: *mut ChiContext,
    desc: *const ChiShapeDesc,
) -> ChiId {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_CreateShape", ChiId::default(), |s| {
            s.create_shape(input(desc, "desc")?).map(|id| ChiId { id })
        })
    }
}

pub(crate) unsafe extern "C" fn set_shape(
    context: *mut ChiContext,
    obstacle: ChiId,
    desc: *const ChiShapeDesc,
) -> bool {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_SetShape", false, |s| {
            s.set_shape(obstacle, input(desc, "desc")?).map(|()| true)
        })
    }
}

pub(crate) unsafe extern "C" fn create_tile_grid(
    context: *mut ChiContext,
    desc: *const ChiTileGridDesc,
) -> ChiId {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_CreateTileGrid", ChiId::default(), |s| {
            s.create_tile_grid(input(desc, "desc")?)
                .map(|id| ChiId { id })
        })
    }
}

pub(crate) unsafe extern "C" fn set_tile_grid(
    context: *mut ChiContext,
    obstacle: ChiId,
    desc: *const ChiTileGridDesc,
) -> bool {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_SetTileGrid", false, |s| {
            s.set_tile_grid(obstacle, input(desc, "desc")?)
                .map(|()| true)
        })
    }
}

pub(crate) unsafe extern "C" fn destroy_obstacle(
    context: *mut ChiContext,
    obstacle: ChiId,
) -> bool {
    // SAFETY: contract point 1.
    unsafe {
        with_scene(context, "CHI_DestroyObstacle", false, |s| {
            s.destroy_obstacle(obstacle).map(|()| true)
        })
    }
}

pub(crate) unsafe extern "C" fn init_profile_shape(shape: *mut ChiProfileShape, preset: u32) {
    let preset = match preset {
        1 => ProfilePreset::HatLamp,
        2 => ProfilePreset::LedStreet,
        _ => ProfilePreset::Downlight,
    };
    let s = ProfileShape::preset(preset);
    // SAFETY: contract point 3.
    unsafe {
        put(shape, || ChiProfileShape {
            peak_angle: s.peak_angle,
            peak_angle_c90: s.peak_angle_c90,
            spread_angle: s.spread_angle,
            nadir: s.nadir,
            cutoff_angle: s.cutoff_angle,
            cutoff_fade_angle: s.cutoff_fade_angle,
            gain: s.gain,
        })
    };
}

pub(crate) unsafe extern "C" fn create_profile(
    context: *mut ChiContext,
    shape: *const ChiProfileShape,
) -> ChiId {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_CreateProfile", ChiId::default(), |s| {
            s.create_profile(input(shape, "shape")?)
                .map(|id| ChiId { id })
        })
    }
}

pub(crate) unsafe extern "C" fn init_animation_desc(desc: *mut ChiAnimationDesc, kind: u32) {
    let d = AnimationDesc::new(animation_type(kind).unwrap_or(AnimationType::Pulse));
    // SAFETY: contract point 3.
    unsafe {
        put(desc, || ChiAnimationDesc {
            start: d.start,
            kind: kind.min(4),
            period: d.period,
            minimum: d.minimum,
            low_color: d.low_color.rgb_array(),
            duty: d.duty,
            count: d.count,
            attack: d.attack,
            hold: d.hold,
            decay: d.decay,
        })
    };
}

pub(crate) unsafe extern "C" fn create_animation(
    context: *mut ChiContext,
    desc: *const ChiAnimationDesc,
) -> ChiId {
    // SAFETY: contract points 1, 2.
    unsafe {
        with_scene(context, "CHI_CreateAnimation", ChiId::default(), |s| {
            s.create_animation(input(desc, "desc")?)
                .map(|id| ChiId { id })
        })
    }
}

/// `CHI_EncodeNormal`: the shared normal codec; NULL `normal` is up.
pub(crate) unsafe extern "C" fn encode_normal(normal: *const f32, out: *mut u8) {
    if out.is_null() {
        return;
    }
    let n = (!normal.is_null()).then(|| {
        // SAFETY: three floats (contract point 2).
        let v = unsafe { core::slice::from_raw_parts(normal, 3) };
        Vec3::new(v[0], v[1], v[2])
    });
    let bytes = encode(n);
    // SAFETY: room for two bytes (contract point 3).
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out, 2) };
}

/// `CHI_DecodeNormal`.
pub(crate) unsafe extern "C" fn decode_normal(x: u8, y: u8, out: *mut f32) {
    if !out.is_null() {
        let v = light2d::support::codec::decode_normal(x, y);
        // SAFETY: room for three floats (contract point 3).
        unsafe { core::ptr::copy_nonoverlapping([v.x, v.y, v.z].as_ptr(), out, 3) };
    }
}

fn encode(n: Option<Vec3>) -> [u8; 2] {
    light2d::support::codec::encode_normal(n)
}
