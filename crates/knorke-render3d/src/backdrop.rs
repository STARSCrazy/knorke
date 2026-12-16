//! Backdrop layers as `scene3d_backdrop.frag` reads them (3D-2 C4).

use knorke_scene3d::backdrop::Layer;

/// One layer: (kind 0 band / 1 spot, texture id, flags, blend), then band (azimuth, elevation,
/// height, repeats) and (du, dv, 1 = scrolls, alpha), or spot (x0, y0, scale, width) and
/// (height, 0, 0, alpha) with the integers as bits.
pub type BackLayer = [[u32; 4]; 3];

/// The layers of a frame (from `Backdrops::layers`) into `out` (cleared first).
pub fn back_layers(layers: &[Layer], out: &mut Vec<BackLayer>) {
    let f = f32::to_bits;
    // Spot rectangles lie within a few times 1e7 pixels (Layer::new), so they fit an i32.
    let i = |v: i64| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32 as u32;
    out.clear();
    out.extend(layers.iter().map(|l| match *l {
        Layer::Band {
            tex,
            az,
            lo,
            h,
            rep,
            off,
            flags,
            blend,
            alpha,
        } => {
            let [du, dv] = off.unwrap_or([0.0, 0.0]);
            [
                [0, tex as u32, flags, blend as u32],
                [f(az), f(lo), f(h), f(rep)],
                [f(du), f(dv), f(off.map_or(0.0, |_| 1.0)), f(alpha)],
            ]
        }
        Layer::Spot {
            tex,
            x0,
            y0,
            s,
            w,
            h,
            flags,
            blend,
            alpha,
        } => [
            [1, tex as u32, flags, blend as u32],
            [i(x0), i(y0), i(s), i(w)],
            [i(h), 0, 0, f(alpha)],
        ],
    }));
}
