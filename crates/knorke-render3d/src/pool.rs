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
/// half (0 = none), starting at [`TexelPool::surfaces`]. A texture that mixes
/// [`Layers`](knorke_scene3d::textures::Layers) has nothing there but, in place of the finish, [`LAYERED`] + the entry
/// with the four ids, 16 bits each, and the repeats along u and v as float bits. The height of a
/// [smooth](Texture::smooth) texture has its top bit set.
pub type TexInfo = [u32; 4];

/// Bit of the height in [`TexInfo`]: the surface programs mix neighbouring texels and levels.
pub(crate) const SMOOTH: u32 = 1 << 31;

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
    revision: Option<Revision>,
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
        for t in list {
            self.push(t);
        }
        for (id, t) in list.iter().enumerate() {
            let mut prev = id;
            for m in &t.mips {
                let k = self.infos.len();
                self.infos[prev][3] = k as u32;
                self.push(m);
                prev = k;
            }
        }
        self.surfaces = 0;
        let (surfaces, reliefs) = (store.surfaces(), store.reliefs());
        let layers = store.layers();
        if surfaces.iter().any(Option::is_some)
            || reliefs.iter().any(Option::is_some)
            || layers.iter().any(Option::is_some)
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

    fn push(&mut self, t: &Texture) {
        let height = t.height as u32 | if t.smooth { SMOOTH } else { 0 };
        self.infos
            .push([self.texels.len() as u32, t.width as u32, height, 0]);
        self.texels.extend_from_slice(&t.texels);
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
        let (w, h) = (i64::from(w), i64::from(h & !SMOOTH));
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
        assert!(store.set_relief(1, None));
        // layers follow the surfaces
        let l = knorke_scene3d::textures::Layers {
            textures: [0, 1, 2, 3],
            repeat: [8.0, 4.0],
        };
        assert!(store.set_layers(4, Some(l)) && pool.refresh(&store));
        let at = n + store.len();
        assert_eq!(pool.infos()[n + 4], [0, 0, LAYERED + at as u32, 0]);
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
