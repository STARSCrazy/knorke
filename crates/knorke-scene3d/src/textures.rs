//! Texture store: textures by id, their opaque flags, animations and scroll speeds, and a
//! [`Revision`] that changes with every texture change. Animation and scroll are resolved at draw
//! time from a frame time ([`Textures::resolve`]), the same way for every renderer.

use crate::anim::anim_frame;
use crate::grid::Quad;
use crate::texture::Texture;
use knorke_types::Revision;

#[derive(Clone, Debug)]
struct Anim {
    frames: Vec<usize>,
    fps: f32,
}

/// How a texture's faces reflect light: metallic-roughness as in glTF. Only the GPU renderer
/// (`knorke-render3d`) reads it; without one a texture stays matte (Lambert), as on the CPU.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Surface {
    /// 0 = mirror-like highlight, 1 = fully rough. The renderer keeps it above 0.045.
    pub roughness: f32,
    /// 0 = non-metal (white highlight, 4 % reflectance), 1 = metal (highlight in the texel's
    /// colour, no diffuse light).
    pub metallic: f32,
    /// What it is made of, where roughness and metallic do not tell.
    pub finish: Finish,
    /// How much of a thin clear varnish lies over it, 0 = none to 1: lacquered wood, car paint,
    /// a wet stone. It mirrors sharply by itself, smooth over any normal map, and takes a little
    /// light from what is below, more where the eye grazes it.
    pub coat: f32,
}

/// Materials that light does not treat like paint or metal. Only meshes with a normal per
/// vertex show them, any other keeps [`Finish::Plain`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Finish {
    /// Metallic-roughness alone.
    #[default]
    Plain = 0,
    /// Light seeps in: towards the shadow it fades later in red than in blue.
    Skin = 1,
    /// Strands along the texture's v axis: the highlight is a band across them, broken up by
    /// how bright each strand is in the texture.
    Hair = 2,
    /// An eyeball: the texture shows the iris in its middle, 0.24 of its width in radius. A clear
    /// wet cornea stands out before it, and the white grows darker towards the lids.
    Eye = 3,
    /// Cloth with bands that send light back to where it came from, as on a safety vest: they
    /// flare up for the one who holds the lamp. A texel's alpha says how much of it is band, from
    /// one half (cloth) to 1.
    Reflector = 4,
    /// Cloth with bands that shine by themselves, in the texture's colour; alpha as with
    /// [`Finish::Reflector`]. They light nothing around them: that takes a light of its own.
    Glow = 5,
    /// Woven or knitted cloth: threads stand up and catch light that grazes them.
    Cloth = 6,
}

/// Light a texture gives off by itself, whatever falls on it: windows at night, screens, embers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    /// The texture whose colours shine, black = not at all; once across the coordinates of the one
    /// they belong to. `None` = that texture itself.
    pub map: Option<i32>,
    /// Factor on those colours: at 1 it is as bright as if fully lit, and what goes beyond white
    /// blooms in `knorke-post`.
    pub strength: f32,
}

/// Four grounds in one, such as grass, soil, rock and snow. The texture they are given to
/// ([`Textures::set_layers`]) is not shown itself: its red, green and blue say how much there is
/// of the first three, and what is missing to 1 is the fourth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layers {
    /// Texture ids. Each brings its own [`Surface`] and normal map. Where two meet, the spots
    /// brighter than the rest of the one last longest between those of the other, as stones stick out of sand.
    pub textures: [i32; 4],
    /// How often they repeat within the coordinates of the texture of shares, along u and v.
    pub repeat: [f32; 2],
}

/// Textures by id (`i32`, as the draw calls take them; negative = none).
#[derive(Clone, Debug, Default)]
pub struct Textures {
    list: Vec<Texture>,
    /// Per texture: no base-level texel is transparent (shadow rasterizing skips the alpha test).
    opaque: Vec<bool>,
    /// Per texture id: the animation, if the id is one.
    anims: Vec<Option<Anim>>,
    /// Per texture id: scroll speed in texture coordinates per second.
    scroll: Vec<[f32; 2]>,
    /// Per texture id: its surface, if it is not matte.
    surfaces: Vec<Option<Surface>>,
    /// Per texture id: the texture that says which way it faces, and how often it goes into it.
    reliefs: Vec<Option<(i32, u16)>>,
    /// Per texture id: how deep its normal map goes.
    depths: Vec<f32>,
    /// Per texture id: the texture that says how rough and metallic it is from place to place.
    surface_maps: Vec<Option<i32>>,
    /// Per texture id: the light it gives off.
    glows: Vec<Option<Glow>>,
    /// Per texture id: what it mixes.
    layers: Vec<Option<Layers>>,
    /// Per texture id: the `revision` its texels are from.
    changed: Vec<Revision>,
    /// Ids of removed textures, for the next ones.
    free: Vec<i32>,
    /// Bumped on add, replace and new level; part of the light pass's shadow cache keys.
    revision: Revision,
    /// Bumped with `revision` and whenever far levels change without it (masks, falloff).
    levels_revision: Revision,
}

impl Textures {
    fn bump(&mut self) {
        self.revision.bump();
        self.levels_revision.bump();
    }
}

fn all_opaque(t: &Texture) -> bool {
    t.texels.iter().all(|t| t[3] >= 128)
}

impl Textures {
    /// Number of texture ids.
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// No textures.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The textures by id.
    pub fn as_slice(&self) -> &[Texture] {
        &self.list
    }

    /// Per texture id: no texel of the base level has alpha below 128.
    pub fn opaque(&self) -> &[bool] {
        &self.opaque
    }

    /// Changes on every texture change (add, replace, new level).
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// Changes with [`revision`](Self::revision) and whenever the far levels change (contour
    /// masks, falloff): the key for a copy of every level, such as the GPU texel pool.
    pub fn levels_revision(&self) -> Revision {
        self.levels_revision
    }

    /// Per texture id the [`revision`](Self::revision) its texels are from: the key for a copy of one texture.
    pub fn changed(&self) -> &[Revision] {
        &self.changed
    }

    /// Texture `id`, if any.
    pub fn get(&self, id: i32) -> Option<&Texture> {
        self.list.get(id.max(0) as usize).filter(|_| id >= 0)
    }

    /// Adds a texture and returns its id, that of a removed one if there is any.
    pub fn add(&mut self, t: Texture) -> i32 {
        if let Some(id) = self.free.pop() {
            self.replace(id, t);
            return id;
        }
        self.opaque.push(all_opaque(&t));
        self.list.push(t);
        self.anims.push(None);
        self.scroll.push([0.0, 0.0]);
        self.surfaces.push(None);
        self.reliefs.push(None);
        self.depths.push(0.0);
        self.surface_maps.push(None);
        self.glows.push(None);
        self.layers.push(None);
        self.bump();
        self.changed.push(self.revision);
        self.list.len() as i32 - 1
    }

    /// Takes texture `id` out, which nothing may draw any more: a later one gets its id. False for
    /// an unknown id or one already taken out.
    pub fn remove(&mut self, id: i32) -> bool {
        let hole = Texture::from_rgba(1, 1, &[0; 4]).expect("one texel");
        if self.free.contains(&id) || !self.replace(id, hole) {
            return false;
        }
        let i = id as usize;
        self.scroll[i] = [0.0, 0.0];
        self.surfaces[i] = None;
        self.reliefs[i] = None;
        self.depths[i] = 0.0;
        self.surface_maps[i] = None;
        self.glows[i] = None;
        self.layers[i] = None;
        self.free.push(id);
        true
    }

    /// Replaces texture `id`; false for an unknown id. A replaced animation becomes a plain texture.
    pub fn replace(&mut self, id: i32, t: Texture) -> bool {
        match self.list.get_mut(id.max(0) as usize) {
            Some(slot) if id >= 0 => {
                self.opaque[id as usize] = all_opaque(&t);
                self.anims[id as usize] = None;
                *slot = t;
                self.bump();
                self.changed[id as usize] = self.revision;
                true
            }
            _ => false,
        }
    }

    /// Animated texture: a new texture id that draws `frames[anim_frame(time, fps, n)]` at the
    /// frame time. Frames must be existing textures that are not animations themselves.
    /// Returns -1 for no frames, an invalid frame or fps <= 0 (or NaN).
    pub fn add_anim(&mut self, frames: &[i32], fps: f32) -> i32 {
        let n = self.list.len();
        let valid = |&f: &i32| f >= 0 && (f as usize) < n && !self.is_anim(f as usize);
        if frames.is_empty() || !(fps > 0.0) || !fps.is_finite() || !frames.iter().all(valid) {
            return -1;
        }
        let frames: Vec<usize> = frames.iter().map(|&f| f as usize).collect();
        // the slot holds a copy of the first frame, so code that reads the texture itself (sizes) works
        let id = self.add(self.list[frames[0]].clone()) as usize;
        self.anims[id] = Some(Anim { frames, fps });
        id as i32
    }

    /// True if id `id` is an animation.
    pub fn is_anim(&self, id: usize) -> bool {
        matches!(self.anims.get(id), Some(Some(_)))
    }

    /// Scrolls texture `id` by (du, dv) texture coordinates per second of frame time. Applies
    /// wherever the id is drawn (also clamped faces, which then repeat). False for an unknown id.
    pub fn set_scroll(&mut self, id: i32, du: f32, dv: f32) -> bool {
        if id < 0 || id as usize >= self.list.len() || !du.is_finite() || !dv.is_finite() {
            return false;
        }
        self.scroll[id as usize] = [du, dv];
        true
    }

    /// Gives texture `id` a [`Surface`] (`None` = matte again), which a replaced texture keeps.
    /// The renderer looks it up by the texture it samples: an animation takes the surface of
    /// its current frame, not its own. False for an unknown id or values that are not finite.
    pub fn set_surface(&mut self, id: i32, surface: Option<Surface>) -> bool {
        let finite = surface.is_none_or(|s| {
            [s.roughness, s.metallic, s.coat]
                .iter()
                .all(|v| v.is_finite())
        });
        if id < 0 || id as usize >= self.list.len() || !finite {
            return false;
        }
        if self.surfaces[id as usize] != surface {
            self.surfaces[id as usize] = surface;
            // the texel pool carries the surfaces; shadows do not depend on them
            self.levels_revision.bump();
        }
        true
    }

    /// Per texture id its [`Surface`], `None` for matte.
    pub fn surfaces(&self) -> &[Option<Surface>] {
        &self.surfaces
    }

    /// Lets texture `map` say from place to place what the [`Surface`] of texture `id` says for all
    /// of it (`None` = nothing), as glTF packs it: green times its roughness, blue times its
    /// metallic, and red is how much of the light from all around gets into the creases there. Once
    /// across the coordinates of `id`; without a [`Surface`] it does nothing. The GPU renderer and the path tracer
    /// know it. False for an unknown id.
    pub fn set_surface_map(&mut self, id: i32, map: Option<i32>) -> bool {
        let known = |id: i32| id >= 0 && (id as usize) < self.list.len();
        if !known(id) || !map.is_none_or(known) {
            return false;
        }
        if self.surface_maps[id as usize] != map {
            self.surface_maps[id as usize] = map;
            self.levels_revision.bump();
        }
        true
    }

    /// Per texture id the map of its surface.
    pub fn surface_maps(&self) -> &[Option<i32>] {
        &self.surface_maps
    }

    /// Gives texture `id` a normal map (`None` = none): texture `map`, tangent space, red along
    /// u and green against v as in glTF, repeated so often within the coordinates of `id`. Meshes
    /// and grids show it, sprites that turn to the eye do not. It is read as `id` is: mixed between
    /// its texels if that is [smooth](Texture::smooth), else texel by texel. The GPU renderer's
    /// alone. False for an unknown id or 0 repeats.
    pub fn set_relief(&mut self, id: i32, relief: Option<(i32, u16)>) -> bool {
        let known = |id: i32| id >= 0 && (id as usize) < self.list.len();
        if !known(id) || relief.is_some_and(|(map, repeat)| !known(map) || repeat == 0) {
            return false;
        }
        if self.reliefs[id as usize] != relief {
            self.reliefs[id as usize] = relief;
            self.levels_revision.bump();
        }
        true
    }

    /// Lets texture `id` say where which of `layers` lies (`None` = it is shown itself again). Like
    /// [`Finish`] only meshes with a normal per vertex show it, not crowds, if `id` is
    /// [smooth](Texture::smooth). False for an unknown id, a repeat that is not above 0, or a mix of mixes.
    pub fn set_layers(&mut self, id: i32, layers: Option<Layers>) -> bool {
        // the texel pool has 16 bits for each
        let known = |id: i32| (0..1 << 16).contains(&id) && (id as usize) < self.list.len();
        let plain = |t: i32| known(t) && t != id && self.layers[t as usize].is_none();
        let named = || {
            self.layers
                .iter()
                .flatten()
                .any(|l| l.textures.contains(&id))
        };
        let good = |l: Layers| {
            l.textures.into_iter().all(plain)
                && l.repeat.iter().all(|&r| r > 0.0 && r.is_finite())
                && !named()
        };
        if !known(id) || !layers.is_none_or(good) {
            return false;
        }
        if self.layers[id as usize] != layers {
            self.layers[id as usize] = layers;
            self.levels_revision.bump();
        }
        true
    }

    /// Per texture id what it mixes, see [`set_layers`](Self::set_layers).
    pub fn layers(&self) -> &[Option<Layers>] {
        &self.layers
    }

    /// Per texture id its normal map and how often it repeats, see
    /// [`set_relief`](Self::set_relief).
    pub fn reliefs(&self) -> &[Option<(i32, u16)>] {
        &self.reliefs
    }

    /// Lets the eye see into the [relief](Self::set_relief) of texture `id`: its map's alpha is the
    /// height, 255 = the surface itself, 0 = `depth` below it, 0 to 1 in widths of the map (0 =
    /// flat). Then what is high hides what is low behind it and shades it from the sun. Seen from
    /// behind, and where it would be finer than the pixels, the surface stays flat; its outline
    /// always does. False for an unknown id or another depth.
    pub fn set_depth(&mut self, id: i32, depth: f32) -> bool {
        let known = id >= 0 && (id as usize) < self.list.len();
        if !known || !(0.0..=1.0).contains(&depth) {
            return false;
        }
        if self.depths[id as usize] != depth {
            self.depths[id as usize] = depth;
            self.levels_revision.bump();
        }
        true
    }

    /// Per texture id how deep its relief is, see [`set_depth`](Self::set_depth).
    pub fn depths(&self) -> &[f32] {
        &self.depths
    }

    /// Lets texture `id` shine by itself (`None` = not) on meshes, grids and sprites that are not
    /// additive. It lights nothing around it: that takes a light of its own. The GPU renderer's
    /// alone. False for an unknown id or a strength that is not finite or below 0.
    ///
    /// [`Finish::Glow`] is another thing: bands on cloth that never get brighter than white.
    pub fn set_glow(&mut self, id: i32, glow: Option<Glow>) -> bool {
        let known = |id: i32| id >= 0 && (id as usize) < self.list.len();
        let good = |g: Glow| g.map.is_none_or(known) && g.strength.is_finite() && g.strength >= 0.0;
        if !known(id) || !glow.is_none_or(good) {
            return false;
        }
        if self.glows[id as usize] != glow {
            self.glows[id as usize] = glow;
            self.levels_revision.bump();
        }
        true
    }

    /// Per texture id its [`Glow`].
    pub fn glows(&self) -> &[Option<Glow>] {
        &self.glows
    }

    /// Gives texture `id` a far level of its own (see [`Texture::add_level`]).
    pub fn add_level(&mut self, id: i32, level: Texture) -> bool {
        match self.list.get_mut(id.max(0) as usize) {
            Some(t) if id >= 0 => {
                t.add_level(level);
                self.bump();
                self.changed[id as usize] = self.revision;
                true
            }
            _ => false,
        }
    }

    /// Mask for level `level` of texture `id` (see [`Texture::set_level_contour`]). Leaves the
    /// revision alone: masks only change the far levels, which the light pass does not read.
    pub fn set_level_contour(&mut self, id: i32, level: usize, mask: Option<&[u8]>) -> bool {
        match self.list.get_mut(id.max(0) as usize) {
            Some(t) if id >= 0 => {
                let ok = t.set_level_contour(level, mask.map(|m| m.to_vec()));
                if ok {
                    self.levels_revision.bump();
                }
                ok
            }
            _ => false,
        }
    }

    /// Automatic contour mask from the picture of texture `id` (see [`Texture::contour_auto`]);
    /// strength 0 removes the mask. Leaves the revision alone like [`Textures::set_level_contour`].
    pub fn contour_auto(&mut self, id: i32, strength: f32) -> bool {
        match self.list.get_mut(id.max(0) as usize) {
            Some(t) if id >= 0 => {
                let m = t.contour_auto(strength);
                let ok = t.set_contour(m);
                if ok {
                    self.levels_revision.bump();
                }
                ok
            }
            _ => false,
        }
    }

    /// Rebuilds the far levels of masked, non-animated textures whose falloff differs from `f`
    /// (see [`Texture::set_contour_falloff`]). Leaves the revision alone like the masks.
    pub fn set_contour_falloff(&mut self, f: f32) {
        for (i, t) in self.list.iter_mut().enumerate() {
            if t.contour_falloff != f && t.contour.is_some() && self.anims[i].is_none() {
                t.set_contour_falloff(f);
                self.levels_revision.bump();
            }
        }
    }

    /// Texture id to sample and texture coordinate offset (each in [0, 1)) for id `id` at `time`:
    /// the current frame for an animation, else `id` itself; no offset when the id does not scroll.
    pub fn resolve(&self, id: i32, time: f64) -> (i32, Option<[f32; 2]>) {
        if id < 0 {
            return (id, None);
        }
        let id = id as usize;
        let frame = match self.anims.get(id) {
            Some(Some(a)) => a.frames[anim_frame(time, a.fps, a.frames.len() as u32) as usize],
            _ => id,
        };
        (frame as i32, self.offset(id, time))
    }

    fn offset(&self, id: usize, time: f64) -> Option<[f32; 2]> {
        let s = *self.scroll.get(id)?;
        if s == [0.0, 0.0] {
            return None;
        }
        let f = |speed: f32| {
            let x = speed as f64 * time;
            if x.is_finite() {
                (x - x.floor()) as f32 % 1.0
            } else {
                0.0
            }
        };
        Some([f(s[0]), f(s[1])])
    }

    /// Quad with its animation frame and scroll offset at `time` applied (scrolling faces repeat).
    pub fn resolve_quad(&self, q: &Quad, time: f64) -> Quad {
        let (texture, off) = self.resolve(q.texture, time);
        let mut r = Quad { texture, ..*q };
        if let Some([du, dv]) = off {
            for uv in r.uv.iter_mut() {
                uv[0] += du;
                uv[1] += dv;
            }
            r.wrap = true;
        }
        r
    }

    /// True if texture `id` (its frame at `time`) has no transparent texel.
    pub fn is_opaque(&self, id: i32, time: f64) -> bool {
        let (frame, _) = self.resolve(id, time);
        frame >= 0 && self.opaque.get(frame as usize).copied().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(a: u8) -> Texture {
        Texture::from_rgba(1, 1, &[1, 2, 3, a]).unwrap()
    }

    #[test]
    fn revision_follows_changes_and_animation_resolves_by_time() {
        let mut t = Textures::default();
        let a = t.add(tex(255));
        let b = t.add(tex(0));
        let r = t.revision();
        let anim = t.add_anim(&[a, b], 2.0);
        assert!(t.revision() > r);
        assert_eq!(t.resolve(anim, 0.0).0, a);
        assert_eq!(t.resolve(anim, 0.6).0, b);
        assert!(t.is_opaque(anim, 0.0) && !t.is_opaque(anim, 0.6));
        assert_eq!(t.add_anim(&[anim], 1.0), -1, "no animation of animations");
        assert!(t.set_scroll(a, 0.5, 0.0));
        assert_eq!(t.resolve(a, 1.5), (a, Some([0.75, 0.0])));
        let r = t.revision();
        assert!(t.replace(anim, tex(255)));
        assert!(t.revision() > r && !t.is_anim(anim as usize));
        assert!(!t.replace(9, tex(255)) && t.get(-1).is_none());
    }

    #[test]
    fn a_removed_texture_gives_its_id_to_the_next() {
        let mut t = Textures::default();
        let [a, b] = [t.add(tex(255)), t.add(tex(255))];
        t.set_scroll(a, 0.5, 0.0);
        assert!(t.remove(a) && !t.remove(a) && !t.remove(7));
        assert_eq!((t.add(tex(255)), t.resolve(a, 1.0)), (a, (a, None)));
        assert!(t.add(tex(255)) > b);
    }

    #[test]
    fn levels_revision_follows_masks_and_falloff() {
        let mut t = Textures::default();
        let id = t.add(Texture::from_rgba(4, 4, &[9; 64]).unwrap());
        let (r, l) = (t.revision(), t.levels_revision());
        assert!(t.set_level_contour(id, 0, Some(&[255; 16])));
        assert!(
            t.revision() == r && t.levels_revision() > l,
            "mask: levels only"
        );
        let l = t.levels_revision();
        t.set_contour_falloff(1.0);
        assert!(t.levels_revision() > l, "falloff rebuilt the levels");
        let l = t.levels_revision();
        t.set_contour_falloff(1.0);
        assert!(t.levels_revision() == l, "same falloff: nothing rebuilt");
        assert!(!t.set_level_contour(id, 0, Some(&[1; 3])) && t.levels_revision() == l);
        t.add(tex(255));
        assert!(t.revision() > r && t.levels_revision() > l);
    }

    #[test]
    fn surface_changes_only_the_levels_revision() {
        let mut t = Textures::default();
        let id = t.add(tex(255));
        let (r, l) = (t.revision(), t.levels_revision());
        let s = Surface {
            roughness: 0.3,
            metallic: 1.0,
            ..Surface::default()
        };
        assert!(t.set_surface(id, Some(s)));
        assert_eq!(t.surfaces(), [Some(s)]);
        assert!(t.revision() == r && t.levels_revision() > l);
        let l = t.levels_revision();
        assert!(
            t.set_surface(id, Some(s)) && t.levels_revision() == l,
            "same: no rebuild"
        );
        let nan = Surface {
            roughness: f32::NAN,
            ..s
        };
        assert!(
            !t.set_surface(id, Some(nan)) && !t.set_surface(1, None) && !t.set_surface(-1, None)
        );
        assert!(t.replace(id, tex(0)) && t.surfaces() == [Some(s)]);
        assert!(t.set_surface(id, None) && t.surfaces() == [None]);
        let (r, l) = (t.revision(), t.levels_revision());
        assert!(t.set_relief(id, Some((id, 26))) && t.reliefs() == [Some((id, 26))]);
        assert!(t.revision() == r && t.levels_revision() > l);
        assert!(!t.set_relief(id, Some((id, 0))) && !t.set_relief(id, Some((1, 1))));
    }
}
