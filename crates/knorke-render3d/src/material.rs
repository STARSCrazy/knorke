//! The material table of a frame (3D-2 C3): per texture id the id to sample and the scroll
//! offset at the frame time, as `Textures::resolve` gives them. The grid vertex shader looks a
//! quad's id up here, so animation and scrolling change no chunk.

use knorke_scene3d::textures::Textures;

/// One entry, as `scene3d_grid.vert` reads it: texture id to sample, du and dv (float bits),
/// 1 if the id scrolls (then the face repeats, as `Textures::resolve_quad`).
pub type Material = [u32; 4];

/// The table of `store` at `time` into `out` (cleared first, one entry per texture id).
pub fn materials(store: &Textures, time: f64, out: &mut Vec<Material>) {
    out.clear();
    out.extend((0..store.len() as i32).map(|id| {
        let (frame, off) = store.resolve(id, time);
        let [du, dv] = off.unwrap_or([0.0, 0.0]);
        [
            frame as u32,
            du.to_bits(),
            dv.to_bits(),
            off.is_some() as u32,
        ]
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_scene3d::texture::Texture;

    #[test]
    fn table_follows_resolve() {
        let mut store = Textures::default();
        let t = |c: u8| Texture::from_rgba(1, 1, &[c, c, c, 255]).unwrap();
        let a = store.add(t(10));
        let b = store.add(t(20));
        let anim = store.add_anim(&[a, b], 2.0);
        store.set_scroll(b, 0.25, -0.5);
        let mut out = Vec::new();
        for time in [0.0, 0.3, 0.6, 1.7] {
            materials(&store, time, &mut out);
            assert_eq!(out.len(), 3);
            for (id, m) in out.iter().enumerate() {
                let (frame, off) = store.resolve(id as i32, time);
                assert_eq!(m[0], frame as u32);
                assert_eq!(m[3] == 1, off.is_some());
                if let Some([du, dv]) = off {
                    assert_eq!([m[1], m[2]], [du.to_bits(), dv.to_bits()]);
                }
            }
            assert_eq!(out[anim as usize][0] as i32, store.resolve(anim, time).0);
        }
    }
}
