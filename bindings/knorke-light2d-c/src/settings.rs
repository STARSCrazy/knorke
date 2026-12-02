//! `CHI_Settings` to [`Light2dSettings`] and back. The fields map one to one; Chiaro's "0 =
//! derived" values are `None` in Knorke, the flag bits are `bool`s. A quality preset reads
//! back with the resolutions it uses, as in Chiaro.

use crate::ffi::{
    ChiBloomSettings, ChiColor, ChiGlowSettings, ChiHazeSettings, ChiMaterialSettings,
    ChiOutputSettings, ChiQualitySettings, ChiSettings,
};
use knorke_integration::light2d::Light2dSettings;
use knorke_math::LinearRgba;
use knorke_post::output_rect::ScaleMode;
use knorke_post::settings::{ColorSpace, Filter, PostSettings, Tonemap};
use knorke_types::{Diagnostic, DiagnosticCode};
use light2d::scene::settings::{
    Filter as MediumFilter, GlowColor, LightSettings, Quality, Resolutions,
};
use light2d::support::frame_warnings::DebugChecks;

/// An enum field of `CHI_Settings` holds a value `Chiaro.h` does not define, or a flag field an
/// unknown bit.
pub(crate) const BAD_ENUM: DiagnosticCode = DiagnosticCode::new("knorke.light2d_c.settings.enum");

/// `CHI_OUTPUT_DITHER`.
const OUTPUT_DITHER: u32 = 1;
/// `CHI_HAZE_NO_SHAFTS`.
const HAZE_NO_SHAFTS: u32 = 1;
/// Knee of `CHI_TONEMAP_SOFT` when the tone curve read back is another one (Chiaro's default).
const DEFAULT_KNEE: f32 = 0.8;

fn bad(field: &str, value: u32) -> Diagnostic {
    Diagnostic::error(
        BAD_ENUM,
        format!("settings.{field} = {value} is not defined"),
    )
}

fn color(c: ChiColor) -> LinearRgba {
    LinearRgba::rgb(c.r, c.g, c.b)
}

fn chi_color(c: LinearRgba) -> ChiColor {
    ChiColor {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

/// `0` is Chiaro's "derived".
fn derived(v: f32) -> Option<f32> {
    (v != 0.0).then_some(v)
}

/// The settings of `c`, validated by Knorke.
///
/// # Errors
/// [`BAD_ENUM`], or the first field Knorke refuses (`knorke.light2d.settings.*`,
/// `knorke.post.settings.*`).
pub(crate) fn from_chi(c: &ChiSettings) -> Result<Light2dSettings, Diagnostic> {
    let q = &c.quality;
    let quality = match q.preset {
        0 => Quality::Exact,
        1 => Quality::High,
        2 => Quality::Medium,
        3 => Quality::Low,
        4 => Quality::Custom(Resolutions {
            light: q.light_resolution,
            shadow: q.shadow_resolution,
            medium: q.medium_resolution,
        }),
        v => return Err(bad("quality.preset", v)),
    };
    let mut light = LightSettings {
        ambient: color(c.ambient),
        surface_height_step: c.surface_height_step,
        medium_height_step: derived(c.medium_height_step),
        ..LightSettings::default()
    };
    light.quality.quality = quality;
    light.quality.medium_filter = match q.medium_filter {
        0 => MediumFilter::Nearest,
        1 => MediumFilter::Linear,
        v => return Err(bad("quality.medium_filter", v)),
    };
    let m = &c.material;
    light.material.specular_scale = m.specular_scale;
    light.material.wetness = m.wetness;
    light.material.wet_stretch = derived(m.wet_stretch);
    light.material.wet_breakup = derived(m.wet_breakup);
    light.material.wet_ripple_size = derived(m.wet_ripple_size);
    light.glow.scale = c.glow.scale;
    light.glow.color = match c.glow.color {
        0 => GlowColor::Buffer,
        1 => GlowColor::Scene,
        v => return Err(bad("glow.color", v)),
    };
    let h = &c.haze;
    if h.flags & !HAZE_NO_SHAFTS != 0 {
        return Err(bad("haze.flags", h.flags));
    }
    light.haze.density = h.density;
    light.haze.height_falloff = derived(h.height_falloff);
    light.haze.color = color(h.color);
    light.haze.anisotropy = h.anisotropy;
    light.haze.shafts = h.flags & HAZE_NO_SHAFTS == 0;
    light.debug_checks = debug_checks(c.debug_checks);

    let mut post = PostSettings::default();
    let o = &c.output;
    let out = &mut post.output;
    out.scale_mode = match o.scale_mode {
        0 => ScaleMode::Stretch,
        1 => ScaleMode::Fit,
        2 => ScaleMode::Integer,
        v => return Err(bad("output.scale_mode", v)),
    };
    out.filter = match o.filter {
        0 => Filter::Nearest,
        1 => Filter::Linear,
        v => return Err(bad("output.filter", v)),
    };
    out.scene_color_space = match o.scene_color_space {
        0 => ColorSpace::Srgb,
        1 => ColorSpace::Linear,
        v => return Err(bad("output.scene_color_space", v)),
    };
    out.letterbox = [o.letterbox.r, o.letterbox.g, o.letterbox.b];
    out.exposure_ev = o.exposure_ev;
    out.tonemap = match o.tonemap {
        0 => Tonemap::None,
        1 => Tonemap::Soft {
            knee: o.tonemap_knee,
        },
        2 => Tonemap::Aces,
        v => return Err(bad("output.tonemap", v)),
    };
    out.saturation = o.saturation;
    out.contrast = o.contrast;
    out.tint = color(o.tint);
    out.vignette.strength = o.vignette;
    out.vignette.radius = o.vignette_radius;
    out.vignette.softness = o.vignette_softness;
    out.vignette.color = color(o.vignette_color);
    if o.flags & !OUTPUT_DITHER != 0 {
        return Err(bad("output.flags", o.flags));
    }
    out.dither = o.flags & OUTPUT_DITHER != 0;
    let b = &c.bloom;
    post.bloom.enabled = b.enabled != 0;
    post.bloom.threshold = b.threshold;
    post.bloom.knee = b.knee;
    post.bloom.intensity = b.intensity;
    post.bloom.radius = b.radius;

    light.validate().map_err(|e| e.to_diagnostic())?;
    post.validate().map_err(|e| e.to_diagnostic())?;
    Ok(Light2dSettings { light, post })
}

/// `CHI_DEBUG_*` bits; `CHI_DEBUG_ALL` and unknown bits switch on what Knorke has.
fn debug_checks(bits: u32) -> DebugChecks {
    [
        (1, DebugChecks::LAYERS),
        (2, DebugChecks::LIGHTS),
        (4, DebugChecks::OBSTACLES),
    ]
    .into_iter()
    .filter(|(bit, _)| bits & bit != 0)
    .fold(DebugChecks::NONE, |all, (_, c)| all | c)
}

/// `s` as `CHI_Settings` (CRT is not part of it).
pub(crate) fn to_chi(s: &Light2dSettings) -> ChiSettings {
    let l = &s.light;
    let o = &s.post.output;
    let r = l.quality.quality.resolutions();
    ChiSettings {
        ambient: chi_color(l.ambient),
        quality: ChiQualitySettings {
            preset: match l.quality.quality {
                Quality::Exact => 0,
                Quality::High => 1,
                Quality::Medium => 2,
                Quality::Low => 3,
                Quality::Custom(_) => 4,
            },
            light_resolution: r.light,
            shadow_resolution: r.shadow,
            medium_resolution: r.medium,
            medium_filter: match l.quality.medium_filter {
                MediumFilter::Nearest => 0,
                MediumFilter::Linear => 1,
            },
        },
        output: ChiOutputSettings {
            scale_mode: match o.scale_mode {
                ScaleMode::Stretch => 0,
                ScaleMode::Fit => 1,
                ScaleMode::Integer => 2,
            },
            filter: match o.filter {
                Filter::Nearest => 0,
                Filter::Linear => 1,
            },
            scene_color_space: match o.scene_color_space {
                ColorSpace::Srgb => 0,
                ColorSpace::Linear => 1,
            },
            letterbox: ChiColor {
                r: o.letterbox[0],
                g: o.letterbox[1],
                b: o.letterbox[2],
            },
            exposure_ev: o.exposure_ev,
            tonemap: match o.tonemap {
                Tonemap::None => 0,
                Tonemap::Soft { .. } => 1,
                Tonemap::Aces => 2,
            },
            tonemap_knee: match o.tonemap {
                Tonemap::Soft { knee } => knee,
                _ => DEFAULT_KNEE,
            },
            saturation: o.saturation,
            contrast: o.contrast,
            tint: chi_color(o.tint),
            vignette: o.vignette.strength,
            vignette_radius: o.vignette.radius,
            vignette_softness: o.vignette.softness,
            vignette_color: chi_color(o.vignette.color),
            flags: if o.dither { OUTPUT_DITHER } else { 0 },
        },
        surface_height_step: l.surface_height_step,
        material: ChiMaterialSettings {
            specular_scale: l.material.specular_scale,
            wetness: l.material.wetness,
            wet_stretch: l.material.wet_stretch.unwrap_or(0.0),
            wet_breakup: l.material.wet_breakup.unwrap_or(0.0),
            wet_ripple_size: l.material.wet_ripple_size.unwrap_or(0.0),
        },
        glow: ChiGlowSettings {
            scale: l.glow.scale,
            color: match l.glow.color {
                GlowColor::Buffer => 0,
                GlowColor::Scene => 1,
            },
        },
        bloom: ChiBloomSettings {
            enabled: u32::from(s.post.bloom.enabled),
            threshold: s.post.bloom.threshold,
            knee: s.post.bloom.knee,
            intensity: s.post.bloom.intensity,
            radius: s.post.bloom.radius,
        },
        haze: ChiHazeSettings {
            flags: if l.haze.shafts { 0 } else { HAZE_NO_SHAFTS },
            density: l.haze.density,
            height_falloff: l.haze.height_falloff.unwrap_or(0.0),
            color: chi_color(l.haze.color),
            anisotropy: l.haze.anisotropy,
        },
        medium_height_step: l.medium_height_step.unwrap_or(0.0),
        debug_checks: [
            (1, DebugChecks::LAYERS),
            (2, DebugChecks::LIGHTS),
            (4, DebugChecks::OBSTACLES),
        ]
        .into_iter()
        .filter(|(_, c)| l.debug_checks.contains(*c))
        .fold(0, |bits, (bit, _)| bits | bit),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip() {
        let s = Light2dSettings::default();
        let back = from_chi(&to_chi(&s)).unwrap();
        assert_eq!(to_chi(&back), to_chi(&s));
    }

    #[test]
    fn unknown_enum_values_are_refused() {
        let mut c = to_chi(&Light2dSettings::default());
        c.output.tonemap = 7;
        assert_eq!(from_chi(&c).unwrap_err().code, BAD_ENUM);
    }
}
