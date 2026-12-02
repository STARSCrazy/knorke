//! `CHI_Context`: the borrowed device, the renderer, the stores and the settings; `Render`,
//! the settings and the frame statistics.

use core::ffi::c_int;
use core::ptr::{NonNull, null_mut};

use knorke_gpu::sys::gpu::{SDL_GPUCommandBuffer, SDL_GPUDevice, SDL_GetGPUShaderFormats};
use knorke_gpu::{CommandBuffer, Device, Gpu, LiveCounter, preferred_format};
use knorke_integration::light2d::{Light2dFrame, Light2dRenderer, Light2dSettings};
use knorke_math::{At, Projection, Vec2};
use knorke_types::{Diagnostic, DiagnosticCode};
use light2d::stages::lighting::DetailMode;
use light2d::stages::pass_plan::SceneStores;
use light2d::support::frame_warnings::{Warning, WarningSet};

use crate::ffi::{
    ChiFrame, ChiFrameStats, ChiProjection, ChiSettings, ChiTexture, OLDEST_MICRO, VERSION,
};
use crate::scene::Scene;
use crate::textures::{ChiStreamingTexture, Role, flush_offscreen, resolve};
use crate::{fail, fail_with, guard, ok, settings, shaders};

/// What `Render` refuses before it records anything (NULL layers, bad projection or time).
pub(crate) const BAD_FRAME: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.frame");
/// The device pointer of `CreateContext` is NULL, or the device has no shader format the
/// library carries.
pub(crate) const BAD_DEVICE: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.device");

/// `CHI_Context`. Single-threaded like the device it borrows (contract point 5).
#[derive(Debug)]
pub struct ChiContext {
    // Field order is drop order: everything that borrows `device` or `live` comes first. Their
    // `'static` is not true by itself; the boxes below make it true (see `gpu`).
    renderer: Light2dRenderer<'static>,
    /// The live streaming textures; the context releases their GPU objects when it goes.
    pub(crate) streams: Vec<*mut ChiStreamingTexture>,
    pub(crate) scene: Scene,
    pub(crate) settings: Light2dSettings,
    stats: ChiFrameStats,
    live: Box<LiveCounter>,
    pub(crate) device: Box<Device>,
}

impl ChiContext {
    fn new(raw: *mut SDL_GPUDevice) -> Result<Self, Diagnostic> {
        // SAFETY: `raw` is NULL or a live device that outlives the context (contract point 4);
        // the borrowed `Device` never destroys it.
        let device = unsafe { Device::borrow_raw(raw) }
            .ok_or_else(|| Diagnostic::error(BAD_DEVICE, "device is NULL"))?;
        // SAFETY: a live device (above).
        let formats = unsafe { SDL_GetGPUShaderFormats(raw) };
        let format = preferred_format(formats).ok_or_else(|| {
            Diagnostic::error(BAD_DEVICE, "the device takes no known shader format")
        })?;
        let packs = shaders::packs(format)?;
        let device = Box::new(device);
        let live = Box::new(LiveCounter::default());
        let renderer = Light2dRenderer::new(gpu_of(&device, &live), packs)?;
        Ok(Self {
            renderer,
            streams: Vec::new(),
            scene: Scene::default(),
            settings: Light2dSettings::default(),
            stats: ChiFrameStats::default(),
            live,
            device,
        })
    }

    /// The device and counter as `Gpu<'static>`, for objects stored in the context or in its
    /// streaming textures.
    pub(crate) fn gpu(&self) -> Gpu<'static> {
        gpu_of(&self.device, &self.live)
    }

    fn render(
        &mut self,
        cmd: NonNull<SDL_GPUCommandBuffer>,
        f: &ChiFrame,
    ) -> Result<(), Diagnostic> {
        if !f.layers.is_null() || f.skip_layers != 0 {
            return Err(Diagnostic::error(
                BAD_FRAME,
                "frame.layers and frame.skip_layers are not supported; pass NULL and 0",
            ));
        }
        if !f.time.is_finite() {
            return Err(Diagnostic::error(BAD_FRAME, "frame.time must be finite"));
        }
        let projection = if f.projection.is_null() {
            Projection::default()
        } else {
            // SAFETY: non-null and initialised (contract point 2).
            to_projection(unsafe { &*f.projection })
        };
        projection.validate().map_err(|e| e.to_diagnostic())?;
        let b = &f.buffers;
        flush_offscreen(&[
            &f.scene,
            &f.target,
            &b.overlay,
            &b.occlusion,
            &b.surface,
            &b.material,
            &b.glow,
            &b.medium,
        ])?;
        let device = &*self.device;
        let input = |t: &ChiTexture, name: &str| resolve(device, t, Role::Input, name);
        let scene = input(&f.scene, "frame.scene")?
            .ok_or_else(|| Diagnostic::error(BAD_FRAME, "frame.scene is empty"))?;
        let target = resolve(device, &f.target, Role::Target, "frame.target")?
            .ok_or_else(|| Diagnostic::error(BAD_FRAME, "frame.target is empty"))?;
        let frame = Light2dFrame {
            overlay: input(&b.overlay, "buffers.overlay")?,
            occlusion: input(&b.occlusion, "buffers.occlusion")?,
            surface: input(&b.surface, "buffers.surface")?,
            material: input(&b.material, "buffers.material")?,
            glow: input(&b.glow, "buffers.glow")?,
            medium: input(&b.medium, "buffers.medium")?,
            time: f.time,
            ..Light2dFrame::new(scene, target, &projection)
        };
        let s = &self.scene;
        let stores = SceneStores {
            profiles: Some(&s.profiles),
            animations: Some(&s.animations),
            masks: Some(&s.masks),
            ..SceneStores::new(&s.lights, &s.obstacles)
        };
        // SAFETY: a live command buffer of this device outside any pass (contract point 4);
        // the wrapper never submits or cancels a buffer it did not acquire.
        let mut cmd = unsafe { CommandBuffer::from_raw(device, cmd) };
        let prepared = self.renderer.prepare(&frame, &stores, &self.settings)?;
        let record = self
            .renderer
            .record(&mut cmd, &frame, &self.settings, prepared)?;
        let list = self.renderer.plan().lights();
        self.stats = ChiFrameStats {
            draw_calls: record.lighting.draws,
            // Chiaro counts since context creation.
            target_allocations: self.stats.target_allocations + prepared.light.allocations,
            live_gpu_objects: self.live.live(),
            lights_drawn: record.lighting.lights_drawn,
            shadow_lights: list.row_shadows + list.directional_shadows,
            flat_lights: list.flat_lights,
            material_mode: match prepared.light.lighting.detail_mode {
                DetailMode::None => 0,
                DetailMode::Exact => 1,
                DetailMode::Direction => 2,
            },
            warnings: warning_bits(record.warnings),
            unreachable_lights: list.unreachable_lights,
            facing_away_lights: list.facing_away_lights,
            ..ChiFrameStats::default()
        };
        // Frame lights last one render (Chiaro).
        self.scene.lights.clear_frame_lights();
        Ok(())
    }
}

impl Drop for ChiContext {
    fn drop(&mut self) {
        // The application may destroy its streaming textures after the context (Chiaro):
        // they lose their GPU objects now, while the device is still borrowed.
        for &s in &self.streams {
            // SAFETY: `streams` holds only live textures (removed on destroy), contract 5.
            unsafe { (*s).release() };
        }
    }
}

fn gpu_of(device: &Device, live: &LiveCounter) -> Gpu<'static> {
    // SAFETY: both live in boxes of the context that are never moved out or replaced, and
    // they drop after every field holding a `Gpu` (field order) and after the streaming
    // textures' GPU objects (`Drop`), so the references stay valid as long as they are used.
    unsafe { Gpu::new(&*(device as *const Device), &*(live as *const LiveCounter)) }
}

fn to_projection(p: &ChiProjection) -> Projection {
    let v = |a: [f32; 2]| Vec2::new(a[0], a[1]);
    Projection {
        origin: At::new(v(p.origin)),
        x_axis: v(p.x_axis),
        y_axis: v(p.y_axis),
        z_axis: v(p.z_axis),
    }
}

/// The `CHI_WARN_*` bits of `w`; `UnshadowedLights` has no Chiaro bit.
fn warning_bits(w: WarningSet) -> u32 {
    w.iter()
        .map(|k| match k {
            Warning::StaleLayers => 0x1,
            Warning::HalfAlpha => 0x2,
            Warning::FlatLights => 0x4,
            Warning::UnreachableLights => 0x8,
            Warning::ThinObstacles => 0x10,
            Warning::FacingAwayLights => 0x20,
            Warning::BlownOutHighlights => 0x40,
            Warning::FlatMedium => 0x80,
            Warning::AmbientZoneHeights => 0x100,
            Warning::PatternDestroyed => 0x200,
            Warning::PatternNoAlpha => 0x400,
            // UnshadowedLights and kinds Chiaro never had.
            _ => 0,
        })
        .fold(0, |a, b| a | b)
}

/// Checks the header version like Chiaro: same major and minor, micro in
/// `OLDEST_MICRO..=3`; sets the SDL error otherwise.
pub(crate) fn check_version(header: c_int) -> bool {
    let (major, minor, micro) = (header / 1_000_000, header / 1000 % 1000, header % 1000);
    if major == 0 && minor == 5 && (OLDEST_MICRO..=VERSION % 1000).contains(&micro) {
        return true;
    }
    fail(&format!(
        "the program was compiled against Chiaro.h {major}.{minor}.{micro}, but the library \
         implements 0.5.{} (ABI revisions {OLDEST_MICRO} to {}); use the header in \
         bindings/knorke-light2d-c/include",
        VERSION % 1000,
        VERSION % 1000
    ))
}

/// The context behind `p`, or `None` after setting the SDL error.
///
/// # Safety
/// `p` is NULL or a live context (contract point 1), not used elsewhere during the call.
pub(crate) unsafe fn context<'a>(p: *mut ChiContext, function: &str) -> Option<&'a mut ChiContext> {
    if p.is_null() {
        fail(&format!("{function}: context is NULL"));
        return None;
    }
    // SAFETY: a live context, used by this call only (contract points 1, 5).
    Some(unsafe { &mut *p })
}

pub(crate) unsafe extern "C" fn create_context(
    device: *mut SDL_GPUDevice,
    header_version: c_int,
) -> *mut ChiContext {
    if !check_version(header_version) {
        return null_mut();
    }
    guard(null_mut(), || match ChiContext::new(device) {
        Ok(c) => Box::into_raw(Box::new(c)),
        Err(d) => {
            fail_with(&d);
            null_mut()
        }
    })
}

pub(crate) unsafe extern "C" fn destroy_context(context: *mut ChiContext) {
    if !context.is_null() {
        // SAFETY: from `Box::into_raw` in `create_context`, destroyed once (contract point 1).
        guard((), || drop(unsafe { Box::from_raw(context) }));
    }
}

pub(crate) unsafe extern "C" fn render(
    context: *mut ChiContext,
    cmd: *mut SDL_GPUCommandBuffer,
    frame: *const ChiFrame,
) -> bool {
    // SAFETY: contract point 1.
    let Some(c) = (unsafe { self::context(context, "CHI_Render") }) else {
        return false;
    };
    let (Some(cmd), false) = (NonNull::new(cmd), frame.is_null()) else {
        return fail("CHI_Render: cmdbuf and frame must not be NULL");
    };
    // SAFETY: non-null and initialised (contract point 2).
    let frame = unsafe { &*frame };
    guard(false, || ok(c.render(cmd, frame)))
}

pub(crate) unsafe extern "C" fn get_frame_stats(
    context: *const ChiContext,
    stats: *mut ChiFrameStats,
) -> bool {
    // SAFETY: contract point 1; only read here.
    let Some(c) = (unsafe { self::context(context.cast_mut(), "CHI_GetFrameStats") }) else {
        return false;
    };
    if stats.is_null() {
        return fail("CHI_GetFrameStats: stats is NULL");
    }
    // SAFETY: valid for writing one value (contract point 3).
    unsafe { stats.write(c.stats) };
    true
}

pub(crate) unsafe extern "C" fn get_default_settings(out: *mut ChiSettings) {
    if !out.is_null() {
        // SAFETY: valid for writing one value (contract point 3).
        unsafe { out.write(settings::to_chi(&Light2dSettings::default())) };
    }
}

pub(crate) unsafe extern "C" fn get_settings(
    context: *const ChiContext,
    out: *mut ChiSettings,
) -> bool {
    // SAFETY: contract point 1; only read here.
    let Some(c) = (unsafe { self::context(context.cast_mut(), "CHI_GetSettings") }) else {
        return false;
    };
    if out.is_null() {
        return fail("CHI_GetSettings: out is NULL");
    }
    // SAFETY: valid for writing one value (contract point 3).
    unsafe { out.write(settings::to_chi(&c.settings)) };
    true
}

pub(crate) unsafe extern "C" fn set_settings(
    context: *mut ChiContext,
    s: *const ChiSettings,
) -> bool {
    // SAFETY: contract point 1.
    let Some(c) = (unsafe { self::context(context, "CHI_SetSettings") }) else {
        return false;
    };
    if s.is_null() {
        return fail("CHI_SetSettings: settings is NULL");
    }
    // SAFETY: non-null and initialised (contract point 2).
    let s = unsafe { &*s };
    guard(false, || ok(settings::from_chi(s).map(|s| c.settings = s)))
}

/// `CHI_SetSaturation`, exported by name too (Syndicate looks it up for its colour grading).
pub(crate) unsafe extern "C" fn set_saturation(context: *mut ChiContext, saturation: f32) -> bool {
    // SAFETY: contract point 1.
    let Some(c) = (unsafe { self::context(context, "CHI_SetSaturation") }) else {
        return false;
    };
    let mut s = c.settings;
    s.post.output.saturation = saturation;
    match s.post.validate() {
        Ok(()) => {
            c.settings = s;
            true
        }
        Err(e) => fail_with(&e.to_diagnostic()),
    }
}
