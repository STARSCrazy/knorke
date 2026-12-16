//! Backdrops: background layers behind all geometry (sky, mountain and forest bands, sun, moon).
//!
//! They are drawn only where no opaque geometry was drawn, back to front, before transparent
//! fragments are blended on top. They receive no light, cast no shadows, write no depth and are not
//! pickable. Directions use the camera axes (x east, y up, z south; azimuth 0 = north, positive turns
//! towards east).
//!
//! Band mapping (all angles in radians inside, degrees in the API). For the ray d through the pixel
//! centre (normalised):
//!   a = atan2(d.x, -d.z)                      azimuth of the ray
//!   e = asin(d.y)                             elevation of the ray
//!   u = (a - azimuth) / 2pi * repeats  (+ scroll u)
//!   v = 1 - (e - elevation) / height   (+ scroll v)
//! v = 0 is the top texel row (at elevation + height), v = 1 the bottom edge (at elevation). Outside
//! 0 <= v < 1 the band has a hole, unless CLAMP_TOP (v < 0 -> top row) or CLAMP_BOTTOM (v >= 1 ->
//! bottom row). The legacy sky (`Renderer::set_sky`) is the band elevation 0, height 90, both clamps,
//! alpha ignored, drawn behind every backdrop.

use std::collections::BTreeMap;
use std::f32::consts::PI;

use crate::blend::BLEND_NONE;
use crate::texture::Texture;
use crate::textures::Textures;
use crate::view::View;

/// A band around the horizon.
pub const BACKDROP_BAND: i32 = 0;
/// An upright image at one direction in the sky (sun, moon).
pub const BACKDROP_SPOT: i32 = 1;

/// Band: above its top edge show the top texel row instead of a hole.
pub const BACKDROP_CLAMP_TOP: u32 = 1;
/// Band: below its bottom edge show the bottom texel row instead of a hole.
pub const BACKDROP_CLAMP_BOTTOM: u32 = 2;
/// The sky tint (`set_sky_tint`) multiplies this layer (only with `Options::lighting`, like the sky).
pub const BACKDROP_TINT: u32 = 4;
/// Distance fog colours this layer as if it were infinitely far (`fog_min` of the fog colour mix).
pub const BACKDROP_FOG: u32 = 8;
/// Internal: texel alpha is ignored (legacy sky).
const PUBLIC_FLAGS: u32 = BACKDROP_CLAMP_TOP | BACKDROP_CLAMP_BOTTOM | BACKDROP_TINT | BACKDROP_FOG;

/// One background layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    /// BACKDROP_BAND or BACKDROP_SPOT.
    pub kind: i32,
    /// Texture id.
    pub texture: i32,
    /// Lower = further back; ties by id (lower id further back).
    pub order: i32,
    /// BACKDROP_* flags.
    pub flags: u32,
    /// Degrees. Band: azimuth where u = 0 lies. Spot: direction of the image centre.
    pub azimuth: f32,
    /// Degrees. Band: elevation of the bottom edge (0 = horizon, negative = below). Spot: elevation
    /// of the image centre.
    pub elevation: f32,
    /// Band: angular height in degrees (> 0).
    pub height: f32,
    /// Band: texture repeats per 360 degrees (<= 0 counts as 1).
    pub repeats: f32,
    /// Spot: wanted angular height of the image in degrees; it is drawn at the whole-number scale
    /// (texel = s x s pixels, s >= 1) nearest to that size at the current field of view. 0 = s = 1.
    pub size: f32,
    /// BLEND_NONE (texel alpha < 128 = hole), BLEND_ALPHA or BLEND_ADD (alpha * texel alpha, 1/8 steps).
    pub blend: i32,
    /// Opacity 0..1 for BLEND_ALPHA / BLEND_ADD.
    pub alpha: f32,
}

impl Default for Backdrop {
    fn default() -> Self {
        Backdrop {
            kind: BACKDROP_BAND,
            texture: -1,
            order: 0,
            flags: BACKDROP_TINT,
            azimuth: 0.0,
            elevation: 0.0,
            height: 90.0,
            repeats: 1.0,
            size: 0.0,
            blend: BLEND_NONE,
            alpha: 1.0,
        }
    }
}

impl Backdrop {
    /// Valid kind and finite numbers (texture checked by the renderer); band height > 0.
    pub fn is_valid(&self) -> bool {
        let fin = [
            self.azimuth,
            self.elevation,
            self.height,
            self.repeats,
            self.size,
            self.alpha,
        ]
        .iter()
        .all(|v| v.is_finite());
        fin && match self.kind {
            BACKDROP_BAND => self.height > 0.0,
            BACKDROP_SPOT => self.size >= 0.0,
            _ => false,
        }
    }

    /// The layer with only the public `BACKDROP_*` flags (the renderer keeps internal bits for
    /// its legacy sky).
    pub fn public(mut self) -> Backdrop {
        self.flags &= PUBLIC_FLAGS;
        self
    }
}

/// Internal flag of the legacy sky layer: draw texels whatever their alpha. Never accepted from a
/// host ([`Backdrop::public`] removes it).
pub const BACKDROP_IGNORE_ALPHA: u32 = 1 << 31;

fn rad(deg: f32) -> f32 {
    // dividing first keeps 90 degrees exactly FRAC_PI_2 (the legacy sky)
    deg / 180.0 * PI
}

/// A layer ready for one frame (fields as the renderers read them) (texture frame and scroll resolved, spot placed on screen).
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)] // fields are the resolved Backdrop values
pub enum Layer {
    /// A band around the horizon (angles in radians).
    Band {
        tex: usize,
        az: f32,
        lo: f32,
        h: f32,
        rep: f32,
        off: Option<[f32; 2]>,
        flags: u32,
        blend: i32,
        alpha: f32,
    },
    /// Screen rectangle x0..x0 + w * s, y0..y0 + h * s.
    Spot {
        tex: usize,
        x0: i64,
        y0: i64,
        s: i64,
        w: i64,
        h: i64,
        flags: u32,
        blend: i32,
        alpha: f32,
    },
}

impl Layer {
    /// `tex` is the texture frame to sample, `t` that texture.
    pub fn new(
        b: &Backdrop,
        tex: usize,
        t: &Texture,
        off: Option<[f32; 2]>,
        view: &View,
    ) -> Option<Layer> {
        let (blend, alpha) = (b.blend, b.alpha);
        match b.kind {
            BACKDROP_BAND => Some(Layer::Band {
                tex,
                az: rad(b.azimuth),
                lo: rad(b.elevation),
                h: rad(b.height),
                rep: if b.repeats > 0.0 { b.repeats } else { 1.0 },
                off,
                flags: b.flags,
                blend,
                alpha,
            }),
            BACKDROP_SPOT => {
                let (sa, ca) = rad(b.azimuth).sin_cos();
                let (se, ce) = rad(b.elevation).sin_cos();
                let d = knorke_math::Vec3::new(ce * sa, se, -ce * ca);
                let vz = d.dot(view.forward);
                if vz <= 1e-6 {
                    return None;
                }
                let px = view.cx + d.dot(view.right) / vz * view.focal;
                let py = view.cy - d.dot(view.up) / vz * view.focal;
                let (w, h) = (t.width as i64, t.height as i64);
                let s = if b.size > 0.0 {
                    ((rad(b.size) * view.focal / h as f32).round() as i64).clamp(1, 1 << 12)
                } else {
                    1
                };
                if !(px.abs() < 1e7 && py.abs() < 1e7) {
                    return None;
                }
                let x0 = (px - (w * s) as f32 * 0.5).round() as i64;
                let y0 = (py - (h * s) as f32 * 0.5).round() as i64;
                Some(Layer::Spot {
                    tex,
                    x0,
                    y0,
                    s,
                    w,
                    h,
                    flags: b.flags,
                    blend,
                    alpha,
                })
            }
            _ => None,
        }
    }
}

/// Persistent backdrops by id (ids never reused) and the legacy sky: the backdrop part of a
/// scene. Validation checks texture ids against the scene's textures.
#[derive(Clone, Debug, Default)]
pub struct Backdrops {
    sky: Option<(usize, f32)>,
    items: BTreeMap<u32, Backdrop>,
    next: u32,
}

impl Backdrops {
    fn ok(store: &Textures, b: &Backdrop) -> bool {
        b.is_valid() && b.texture >= 0 && (b.texture as usize) < store.len()
    }

    /// New backdrop; its id (never reused), or None for an invalid backdrop (unknown kind or
    /// texture, band height <= 0, numbers not finite).
    pub fn create(&mut self, store: &Textures, b: Backdrop) -> Option<u32> {
        if !Self::ok(store, &b) {
            return None;
        }
        let id = self.next;
        self.next = id.wrapping_add(1);
        self.items.insert(id, b.public());
        Some(id)
    }

    /// Changes a backdrop; false for an unknown id or an invalid backdrop (then nothing changes).
    pub fn set(&mut self, store: &Textures, id: u32, b: Backdrop) -> bool {
        let ok = Self::ok(store, &b);
        match self.items.get_mut(&id) {
            Some(slot) if ok => {
                *slot = b.public();
                true
            }
            _ => false,
        }
    }

    /// Removes a backdrop; false for an unknown or destroyed id.
    pub fn destroy(&mut self, id: u32) -> bool {
        self.items.remove(&id).is_some()
    }

    /// Backdrop `id`, if it exists.
    pub fn get(&self, id: u32) -> Option<Backdrop> {
        self.items.get(&id).copied()
    }

    /// Legacy sky: texture `texture` of `store` repeated `repeats` times around the horizon; -1
    /// (or an unknown id) removes it.
    pub fn set_sky(&mut self, store: &Textures, texture: i32, repeats: f32) {
        self.sky = if texture >= 0 && (texture as usize) < store.len() {
            Some((texture as usize, if repeats > 0.0 { repeats } else { 1.0 }))
        } else {
            None
        };
    }

    /// Layers of a frame at `time`, back to front: the legacy sky, then backdrops by
    /// (order, id). The one derivation every renderer uses. Empty (no allocation) when nothing
    /// is set; `order` is scratch.
    pub fn layers(
        &self,
        store: &Textures,
        time: f64,
        view: &View,
        out: &mut Vec<Layer>,
        order: &mut Vec<(i32, u32)>,
    ) {
        out.clear();
        if self.sky.is_none() && self.items.is_empty() {
            return;
        }
        let sky = self.sky.map(|(id, rep)| Backdrop {
            texture: id as i32,
            repeats: rep,
            flags: BACKDROP_CLAMP_TOP
                | BACKDROP_CLAMP_BOTTOM
                | BACKDROP_TINT
                | BACKDROP_IGNORE_ALPHA,
            ..Backdrop::default()
        });
        // (order, id) is unique, so the unstable sort (no allocation) is deterministic.
        order.clear();
        order.extend(self.items.iter().map(|(&id, b)| (b.order, id)));
        order.sort_unstable();
        for b in sky
            .iter()
            .chain(order.iter().map(|(_, id)| &self.items[id]))
        {
            let (frame, off) = store.resolve(b.texture, time);
            let Some(t) = store.as_slice().get(frame as usize) else {
                continue;
            };
            if let Some(l) = Layer::new(b, frame as usize, t, off, view) {
                out.push(l);
            }
        }
    }
}
