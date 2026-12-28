//! Texel pool (3D-2 decision 1): every texture with its far levels in one RGBA8 buffer plus a
//! table, so the fragment shader samples and picks levels exactly like `Texture::sample` and
//! `Texture::level` without samplers, mips or an atlas.

use knorke_scene3d::texture::Texture;
use knorke_scene3d::textures::Textures;
use knorke_types::Revision;

/// Table entry of one texture or level: first texel in the pool, width, height, and the entry
/// of the next level (widest first; 0 = none). Entries 0..n are the textures by id, their levels
/// follow, so 0 never names a level. If any texture has a [`Surface`](knorke_scene3d::textures::Surface)
/// or a normal map, one more entry per texture id follows the levels: roughness and metallic as
/// float bits (roughness 0 = matte), the finish, and the map's id with its repeats in the upper
/// half (0 = none), starting at [`TexelPool::surfaces`]. A texture with a
/// [`Glow`](knorke_scene3d::textures::Glow), a depth, a coat or a map of its surface has two entries for
/// extras after those: the glow's map + 1 (0 = the texture itself), its strength, the depth and the coat as
/// float bits; then the surface's map + 1 (0 = none). The finish then has the top bit set and the
/// number of the first of them from bit 4 on. A texture that mixes
/// [`Layers`](knorke_scene3d::textures::Layers) has nothing there but, in place of the finish, [`LAYERED`] + the entry
/// with the four ids, 16 bits each, and the repeats along u and v as float bits. The height of a
/// [smooth](Texture::smooth) texture has its top bit set; of one that lies in a hardware texture as well the bits from
/// 16 on say where ([`TexelPool::place`]), so no texture may be higher than 65535 texels.
pub type TexInfo = [u32; 4];

/// Bit of the height in [`TexInfo`]: the surface programs mix neighbouring texels and levels.
pub(crate) const SMOOTH: u32 = 1 << 31;

/// The bits of the height in [`TexInfo`] that are the height.
pub(crate) const HEIGHT: u32 = 0xffff;

/// Bit of the finish in [`TexInfo`]: the entry of extras follows from bit 4 on.
const EXTRAS: u32 = 1 << 31;

/// Beyond every [`Finish`](knorke_scene3d::textures::Finish): only `scene3d_layers.frag` knows it, to the others the
/// texture of shares is a matte one.
const LAYERED: u32 = 256;

/// Below this roughness the highlight of a point-sized light shrinks under a pixel.
const MIN_ROUGHNESS: f32 = 0.045;

/// All textures of a scene as one texel buffer and one table, rebuilt only when the store's
/// levels revision changes. Buffers are reused, so a rebuild allocates only while they grow.
#[derive(Debug, Default)]
pub struct TexelPool {
    texels: Vec<[u8; 4]>,
    infos: Vec<TexInfo>,
    surfaces: u32,
    textures: usize,
    revision: Option<Revision>,
    /// Whether hardware textures hold the large levels of photos.
    photos: bool,
    /// Ids of photos that are kept whole all the same.
    whole: Vec<usize>,
}

/// The widest level of a photo that stays in the pool while hardware textures hold the others.
pub(crate) const TAIL: usize = 256;

/// The level of a photo that is `side` texels wide, and all after it.
pub(crate) fn photo_levels(t: &Texture, side: usize) -> impl Iterator<Item = &Texture> {
    let skip = (t.width / side).ilog2() as usize;
    std::iter::once(t).chain(&t.mips).skip(skip)
}

impl TexelPool {
    /// An empty pool.
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings the pool up to `store`; true if it was rebuilt (then the GPU copy is stale).
    pub fn refresh(&mut self, store: &Textures) -> bool {
        if self.revision == Some(store.levels_revision()) {
            return false;
        }
        self.texels.clear();
        self.infos.clear();
        let list = store.as_slice();
        self.textures = list.len();
        let (photos, whole) = (self.photos, std::mem::take(&mut self.whole));
        let side = |id: usize, t: &Texture| {
            let tail = photos && t.is_photo() && !whole.contains(&id);
            if tail { TAIL } else { t.width }
        };
        for (id, t) in list.iter().enumerate() {
            let first = photo_levels(t, side(id, t)).next();
            self.push(first.unwrap_or(t), t.smooth);
        }
        for (id, t) in list.iter().enumerate() {
            let mut prev = id;
            for m in photo_levels(t, side(id, t)).skip(1) {
                let k = self.infos.len();
                self.infos[prev][3] = k as u32;
                self.push(m, false);
                prev = k;
            }
        }
        self.whole = whole;
        self.surfaces = 0;
        let (surfaces, reliefs) = (store.surfaces(), store.reliefs());
        let has_extras = (0..list.len()).any(|id| extras(store, id).is_some());
        let layers = store.layers();
        if surfaces.iter().any(Option::is_some)
            || reliefs.iter().any(Option::is_some)
            || layers.iter().any(Option::is_some)
            || has_extras
        {
            self.surfaces = self.infos.len() as u32;
            self.infos
                .extend(surfaces.iter().zip(reliefs).map(|(s, relief)| {
                    let map = relief.filter(|&(map, _)| map < 1 << 16);
                    let map = map.map_or(0, |(map, repeat)| map as u32 | u32::from(repeat) << 16);
                    s.map_or([0, 0, 0, map], |s| {
                        let rough = s.roughness.clamp(MIN_ROUGHNESS, 1.0);
                        [
                            rough.to_bits(),
                            s.metallic.clamp(0.0, 1.0).to_bits(),
                            s.finish as u32,
                            map,
                        ]
                    })
                }));
            for id in 0..list.len() {
                if let Some(rows) = extras(store, id) {
                    let entry = self.infos.len() as u32;
                    self.infos[self.surfaces as usize + id][2] |= EXTRAS | entry << 4;
                    self.infos.extend(rows);
                }
            }
            for (id, l) in layers.iter().enumerate() {
                let Some(l) = l else { continue };
                let entry = self.infos.len() as u32;
                self.infos[self.surfaces as usize + id] = [0, 0, LAYERED + entry, 0];
                let [a, b, c, d] = l.textures.map(|t| t as u32);
                let [u, v] = l.repeat.map(f32::to_bits);
                self.infos.push([a | b << 16, c | d << 16, u, v]);
            }
        }
        self.revision = Some(store.levels_revision());
        true
    }

    /// The entry of texture 0's surface in [`infos`](Self::infos); 0 = no texture has one (the
    /// surface programs then skip the lookup).
    pub fn surfaces(&self) -> u32 {
        self.surfaces
    }

    /// Leaves the large levels of photos to hardware textures, but for those [`keep_whole`](Self::keep_whole) names.
    /// True if that is new.
    #[cfg(any(test, feature = "gpu"))]
    pub(crate) fn leave_photos(&mut self, leave: bool) -> bool {
        let new = self.photos != leave;
        if new {
            self.photos = leave;
            self.revision = None;
        }
        new
    }

    /// Holds photo `id` whole from the next refresh on.
    #[cfg(feature = "gpu")]
    pub(crate) fn keep_whole(&mut self, id: usize) {
        if !self.whole.contains(&id) {
            self.whole.push(id);
            self.revision = None;
        }
    }

    /// Whether photo `id` is one [`keep_whole`](Self::keep_whole) named.
    #[cfg(feature = "gpu")]
    pub(crate) fn is_whole(&self, id: usize) -> bool {
        self.whole.contains(&id)
    }

    /// Notes where texture `id` lies in a hardware texture: 15 bits (renderer/photos.rs), 0 = nowhere.
    #[cfg(any(test, feature = "gpu"))]
    pub(crate) fn place(&mut self, id: usize, at: u32) {
        let height = &mut self.infos[id][2];
        *height = *height & (SMOOTH | HEIGHT) | at << 16;
    }

    fn push(&mut self, t: &Texture, smooth: bool) {
        let height = t.height as u32 | if smooth { SMOOTH } else { 0 };
        self.infos
            .push([self.texels.len() as u32, t.width as u32, height, 0]);
        self.texels.extend_from_slice(&t.texels);
    }

    /// How many textures there are.
    #[cfg(feature = "gpu")]
    pub(crate) fn textures(&self) -> usize {
        self.textures
    }

    /// Whether any texture has an entry of extras.
    #[cfg(any(test, feature = "gpu"))]
    pub(crate) fn has_extras(&self) -> bool {
        let surfaces = self.infos.iter().skip(self.surfaces as usize);
        self.surfaces != 0 && surfaces.take(self.textures).any(|i| i[2] & EXTRAS != 0)
    }

    /// The entries of texture `id` and its levels, widest first.
    #[cfg(feature = "gpu")]
    pub(crate) fn chain(&self, id: usize) -> impl Iterator<Item = TexInfo> + '_ {
        let next = |k: u32| self.infos.get(k as usize).copied();
        std::iter::successors(self.infos.get(id).copied(), move |i| {
            next(i[3]).filter(|_| i[3] != 0)
        })
    }

    /// The texels of every texture and level, back to back.
    pub fn texels(&self) -> &[[u8; 4]] {
        &self.texels
    }

    /// One entry per texture id, then the levels.
    pub fn infos(&self) -> &[TexInfo] {
        &self.infos
    }

    /// The entry of texture `id` for a footprint of `lod` (log2 texels per pixel), as
    /// `Texture::level` picks it; reference for the shader's `Level`. `None` for an unknown id.
    pub fn level(&self, id: usize, lod: f32) -> Option<TexInfo> {
        let base = *self.infos.get(id)?;
        if lod < 1.0 || base[3] == 0 {
            return Some(base);
        }
        let need = base[1] as f32 / (1u64 << (lod as u32).min(30)) as f32;
        let (mut best, mut k) = (base, base[3]);
        while k != 0 {
            let m = self.infos[k as usize];
            if (m[1] as f32) < need - 0.5 {
                break;
            }
            best = m;
            k = m[3];
        }
        Some(best)
    }

    /// The texel the fragment shader reads for texture `id` at (u, v): nearest texel, repeated
    /// (`wrap`) or clamped to the edge. Same operations as `Texture::sample` /
    /// `Texture::sample_clamp`; reference for the shader. `None` for an unknown id.
    pub fn sample(&self, id: usize, u: f32, v: f32, wrap: bool) -> Option<[u8; 4]> {
        self.sample_info(*self.infos.get(id)?, u, v, wrap)
    }

    /// [`sample`](Self::sample) of one table entry (a texture or a level).
    pub fn sample_info(&self, info: TexInfo, u: f32, v: f32, wrap: bool) -> Option<[u8; 4]> {
        let [offset, w, h, _] = info;
        let (w, h) = (i64::from(w), i64::from(h & HEIGHT));
        let x = (u * w as f32).floor() as i64;
        let y = (v * h as f32).floor() as i64;
        let (x, y) = if wrap {
            (x.rem_euclid(w), y.rem_euclid(h))
        } else {
            (x.clamp(0, w - 1), y.clamp(0, h - 1))
        };
        self.texels
            .get(offset as usize + (y * w + x) as usize)
            .copied()
    }
}

/// The entries of extras of texture `id`, if it has any.
fn extras(store: &Textures, id: usize) -> Option<[TexInfo; 2]> {
    let (glow, depth) = (store.glows()[id], store.depths()[id]);
    let entry = |map: Option<i32>| map.map_or(0, |map| map as u32 + 1);
    let surface = entry(store.surface_maps()[id]);
    let strength = glow.map_or(0.0, |g| g.strength);
    let coat = store.surfaces()[id].map_or(0.0, |s| s.coat.clamp(0.0, 1.0));
    (glow.is_some() || depth > 0.0 || coat > 0.0 || surface > 0).then_some([
        [
            entry(glow.and_then(|g| g.map)),
            strength.to_bits(),
            depth.to_bits(),
            coat.to_bits(),
        ],
        [surface, 0, 0, 0],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_types::{splitmix64, unit_f32};

    fn texture(w: usize, h: usize, seed: u64) -> Texture {
        let px: Vec<u8> = (0..w * h * 4)
            .map(|i| splitmix64(seed + i as u64) as u8)
            .collect();
        Texture::from_rgba(w, h, &px).unwrap()
    }

    #[test]
    fn a_photo_leaves_its_tail() {
        let photo = |side| texture(side, side, 1).as_photo(knorke_scene3d::Photo::Color);
        let mut store = Textures::default();
        // too small, large, and not square
        store.add(photo(256));
        store.add(photo(1024));
        store.add(texture(512, 1024, 5).as_photo(knorke_scene3d::Photo::Color));
        let mut pool = TexelPool::new();
        assert!(pool.refresh(&store));
        let sizes = |pool: &TexelPool| [0, 1, 2].map(|id| pool.infos()[id][1]);
        assert_eq!(sizes(&pool), [256, 1024, 512]);
        assert!(pool.leave_photos(true) && !pool.leave_photos(true));
        assert!(pool.refresh(&store));
        assert_eq!(sizes(&pool), [256, 256, 512]);
        pool.place(1, 0x7abc);
        let info = pool.infos()[1];
        assert_eq!(info[2], SMOOTH | 0x7abc << 16 | 256);
        // what does not know of hardware textures goes on from that level
        let t = &store.as_slice()[1];
        assert_eq!(
            pool.sample(1, 0.3, 0.7, true),
            Some(t.mips[1].sample(0.3, 0.7))
        );
        assert_eq!(pool.level(1, 3.0).unwrap()[1..3], [32, 32]);
        pool.place(1, 0);
        assert_eq!(pool.infos()[1][2], SMOOTH | 256);
    }

    #[test]
    fn pool_samples_like_the_textures() {
        let mut store = Textures::default();
        let sizes = [(1, 1), (4, 4), (7, 3), (16, 32), (5, 64)];
        for (i, &(w, h)) in sizes.iter().enumerate() {
            store.add(texture(w, h, i as u64 * 1000));
        }
        // caller-made levels of any size
        assert!(store.add_level(3, texture(6, 6, 7)));
        assert!(store.add_level(3, texture(3, 2, 8)));
        let mut pool = TexelPool::new();
        assert!(pool.refresh(&store));
        assert!(!pool.refresh(&store), "same revision: no rebuild");
        let mut s = 3u64;
        let mut r = || {
            s = splitmix64(s);
            -5.0 + 10.0 * unit_f32(s)
        };
        for (id, t) in store.as_slice().iter().enumerate() {
            for _ in 0..500 {
                let (u, v) = (r(), r());
                assert_eq!(pool.sample(id, u, v, true), Some(t.sample(u, v)));
                assert_eq!(pool.sample(id, u, v, false), Some(t.sample_clamp(u, v)));
            }
            // exact texel edges and the last texel before 1
            for u in [0.0, 1.0, -0.0, 0.999_999, -1.0, 2.0] {
                assert_eq!(pool.sample(id, u, u, true), Some(t.sample(u, u)));
                assert_eq!(pool.sample(id, u, u, false), Some(t.sample_clamp(u, u)));
            }
            // every footprint picks the level Texture::level picks
            for k in 0..200 {
                let lod = -1.0 + k as f32 * 0.07;
                let level = t.level(lod);
                let info = pool.level(id, lod).unwrap();
                assert_eq!(
                    (info[1], info[2]),
                    (level.width as u32, level.height as u32)
                );
                for _ in 0..20 {
                    let (u, v) = (r(), r());
                    assert_eq!(pool.sample_info(info, u, v, true), Some(level.sample(u, v)));
                }
            }
        }
        assert_eq!(pool.sample(pool.infos().len(), 0.0, 0.0, true), None);
        // a new texture changes the revision and is picked up
        store.add(texture(2, 2, 99));
        assert!(pool.refresh(&store));
        assert_eq!(
            pool.infos()[sizes.len()][1..3],
            [2, 2],
            "ids first, then the levels"
        );
        // a mask changes only the levels: picked up as well
        assert!(store.contour_auto(4, 1.0));
        assert!(pool.refresh(&store));
        // surfaces follow the levels, clamped; none = no entries
        assert_eq!(pool.surfaces(), 0);
        let n = pool.infos().len();
        let s = knorke_scene3d::textures::Surface {
            roughness: 0.0,
            metallic: 2.0,
            finish: knorke_scene3d::textures::Finish::Hair,
            coat: 0.0,
        };
        assert!(store.set_surface(2, Some(s)));
        assert!(pool.refresh(&store));
        assert_eq!(pool.surfaces() as usize, n);
        assert_eq!(pool.infos().len(), n + store.len());
        assert_eq!(pool.infos()[n + 1], [0; 4], "matte");
        assert_eq!(
            pool.infos()[n + 2],
            [MIN_ROUGHNESS.to_bits(), 1f32.to_bits(), 2, 0]
        );
        assert!(store.set_relief(1, Some((3, 26))) && pool.refresh(&store));
        assert_eq!(pool.infos()[n + 1], [0, 0, 0, 26 << 16 | 3]);
        assert!(store.set_relief(1, None) && !pool.has_extras());
        // extras follow the surfaces
        let glow = |map| Some(knorke_scene3d::textures::Glow { map, strength: 2.0 });
        assert!(store.set_glow(2, glow(Some(0))) && !store.set_glow(2, glow(Some(99))));
        assert!(store.set_glow(3, glow(None)) && pool.refresh(&store));
        let first = n + store.len();
        assert_eq!(pool.infos()[n + 2][2], 2 | EXTRAS | (first as u32) << 4);
        assert_eq!(pool.infos()[n + 3][2], EXTRAS | (first as u32 + 2) << 4);
        assert_eq!(
            pool.infos()[first..],
            [
                [1, 2f32.to_bits(), 0, 0],
                [0; 4],
                [0, 2f32.to_bits(), 0, 0],
                [0; 4]
            ]
        );
        assert!(store.set_glow(2, None) && store.set_glow(3, None));
        assert!(store.set_depth(3, 0.25) && !store.set_depth(3, 2.0) && pool.refresh(&store));
        assert_eq!(
            pool.infos()[first..],
            [[0, 0, 0.25f32.to_bits(), 0], [0; 4]]
        );
        assert!(store.set_depth(3, 0.0));
        let coated = Some(knorke_scene3d::textures::Surface { coat: 7.0, ..s });
        assert!(store.set_surface(2, coated) && pool.refresh(&store));
        assert_eq!(pool.infos()[first..], [[0, 0, 0, 1f32.to_bits()], [0; 4]]);
        assert!(pool.has_extras());
        assert!(store.set_surface(2, Some(s)) && pool.refresh(&store) && !pool.has_extras());
        assert!(store.set_surface_map(2, Some(0)) && !store.set_surface_map(2, Some(99)));
        assert!(pool.refresh(&store));
        assert_eq!(pool.infos()[first..], [[0; 4], [1, 0, 0, 0]]);
        assert!(store.set_surface_map(2, None) && pool.refresh(&store) && !pool.has_extras());
        // layers follow the surfaces
        let l = knorke_scene3d::textures::Layers {
            textures: [0, 1, 2, 3],
            repeat: [8.0, 4.0],
        };
        assert!(store.set_layers(4, Some(l)) && pool.refresh(&store));
        let at = n + store.len();
        assert_eq!(pool.infos()[n + 4], [0, 0, LAYERED + at as u32, 0]);
        assert!(!pool.has_extras());
        let ids = [1 << 16, 3 << 16 | 2];
        assert_eq!(
            pool.infos()[at],
            [ids[0], ids[1], 8f32.to_bits(), 4f32.to_bits()]
        );
        assert!(!store.set_layers(
            4,
            Some(knorke_scene3d::textures::Layers {
                repeat: [0.0; 2],
                ..l
            })
        ));
        // no mix of mixes: the shader takes the entry of one for a normal map
        let mix = |textures| Some(knorke_scene3d::textures::Layers { textures, ..l });
        assert!(!store.set_layers(4, mix([4, 1, 2, 3])) && !store.set_layers(5, mix([4, 1, 2, 3])));
        assert!(!store.set_layers(0, mix([1, 2, 3, 5])));
        assert!(store.set_layers(4, None));
        assert!(store.set_surface(2, None) && pool.refresh(&store));
        assert_eq!((pool.surfaces(), pool.infos().len()), (0, n));
    }
}
