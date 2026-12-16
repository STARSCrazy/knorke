//! Texel pool (3D-2 decision 1): every texture's base level in one RGBA8 buffer plus a table,
//! so the fragment shader samples exactly like `Texture::sample` without samplers or an atlas.
//! Far levels (texture LOD) join in C7.

use knorke_scene3d::textures::Textures;
use knorke_types::Revision;

/// Table entry of one texture id: first texel in the pool, width, height, unused.
pub type TexInfo = [u32; 4];

/// All textures of a scene as one texel buffer and one table, rebuilt only when the store's
/// revision changes. Buffers are reused, so a rebuild allocates only while they grow.
#[derive(Debug, Default)]
pub struct TexelPool {
    texels: Vec<[u8; 4]>,
    infos: Vec<TexInfo>,
    revision: Option<Revision>,
}

impl TexelPool {
    /// An empty pool.
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings the pool up to `store`; true if it was rebuilt (then the GPU copy is stale).
    pub fn refresh(&mut self, store: &Textures) -> bool {
        if self.revision == Some(store.revision()) {
            return false;
        }
        self.texels.clear();
        self.infos.clear();
        for t in store.as_slice() {
            self.infos
                .push([self.texels.len() as u32, t.width as u32, t.height as u32, 0]);
            self.texels.extend_from_slice(&t.texels);
        }
        self.revision = Some(store.revision());
        true
    }

    /// The texels of every texture, back to back.
    pub fn texels(&self) -> &[[u8; 4]] {
        &self.texels
    }

    /// One entry per texture id.
    pub fn infos(&self) -> &[TexInfo] {
        &self.infos
    }

    /// The texel the fragment shader reads for texture `id` at (u, v): nearest texel, repeated
    /// (`wrap`) or clamped to the edge. Same operations as `Texture::sample` /
    /// `Texture::sample_clamp`; reference for the shader. `None` for an unknown id.
    pub fn sample(&self, id: usize, u: f32, v: f32, wrap: bool) -> Option<[u8; 4]> {
        let [offset, w, h, _] = *self.infos.get(id)?;
        let (w, h) = (i64::from(w), i64::from(h));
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
    use knorke_scene3d::texture::Texture;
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
        let mut pool = TexelPool::new();
        assert!(pool.refresh(&store));
        assert!(!pool.refresh(&store), "same revision: no rebuild");
        assert_eq!(pool.infos().len(), sizes.len());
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
        }
        assert_eq!(pool.sample(sizes.len(), 0.0, 0.0, true), None);
        // a new texture changes the revision and is picked up
        store.add(texture(2, 2, 99));
        assert!(pool.refresh(&store));
        assert_eq!(pool.infos().len(), sizes.len() + 1);
    }
}
