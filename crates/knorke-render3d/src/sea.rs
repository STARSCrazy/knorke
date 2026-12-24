//! Uniform of the sea and the sky (`knorke_scene3d::sea`), which only the GPU renderer draws:
//! `scene3d_sea.hlsli` has the same breakers as [`Moment`](knorke_scene3d::sea::Moment).
use knorke_math::Vec2;
use knorke_scene3d::sea::{AGAIN, Sea, Shore, Sky, TILES, WIDTHS};

use crate::view::ViewUniform;

/// Uniform of the sea programs (`SeaFrame` of `scene3d_sea.hlsli`).
pub type SeaUniform = [[f32; 4]; 12];
/// The uniform of `sea` and `sky` for a frame with the view uniform `view` at `time` seconds;
/// `background` is the frame's (linear, tinted).
pub(crate) fn sea_uniform(
    sea: &Sea,
    sky: &Sky,
    steep: &[f32; TILES],
    view: &ViewUniform,
    background: [f32; 3],
    time: f64,
    under: Option<f32>,
) -> SeaUniform {
    let shore = sea.shore.unwrap_or(Shore {
        at: Vec2::ZERO,
        out: Vec2::new(0.0, 1.0),
        slope: 0.0,
        breakers: 0.0,
        seconds: 1.0,
        runs: 0.0,
    });
    let deep = sea.color.to_linear();
    // the ways the picture looks around, for the fan of the mesh
    let [cx, cy, focal, _] = view[4];
    let size = [view[5][0], view[5][1]];
    let ahead = view[3];
    let middle = ahead[2].atan2(ahead[0]);
    let mut wide = 0.0_f32;
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let (sx, sy) = ((x * size[0] - cx) / focal, (cy - y * size[1]) / focal);
        let d = |i: usize| ahead[i] + view[1][i] * sx + view[2][i] * sy;
        let off = d(2).atan2(d(0)) - middle;
        wide = wide.max(off.sin().atan2(off.cos()).abs());
    }
    // looking down it sees all around
    let steep_view = ahead[1].abs() + (0.5 * size[1] / focal).atan().sin();
    if steep_view > 0.85 {
        wide = std::f32::consts::PI;
    }
    let seconds = shore.seconds.max(0.5);
    let since = (time.rem_euclid(AGAIN * f64::from(seconds))) as f32;
    let drift = |v: f32| (f64::from(v) * time).rem_euclid(3.0e5) as f32;
    [
        [sea.level, since, shore.slope, seconds],
        [shore.at.x, shore.at.y, shore.out.x, shore.out.y],
        [
            shore.breakers,
            shore.runs,
            middle,
            (1.06 * wide + 0.03).min(std::f32::consts::PI),
        ],
        [sea.absorbs[0], sea.absorbs[1], sea.absorbs[2], 0.0],
        [deep.r, deep.g, deep.b, 0.0],
        [WIDTHS[0], WIDTHS[1], WIDTHS[2], WIDTHS[3]],
        [steep[0], steep[1], steep[2], steep[3]],
        [WIDTHS[4], steep[4], time.rem_euclid(4096.0) as f32, 0.0],
        [background[0], background[1], background[2], sky.sun],
        [sky.clouds, drift(sky.drift.x), drift(sky.drift.y), 0.0],
        [
            size[0],
            size[1],
            under.unwrap_or(0.0),
            f32::from(u8::from(under.is_some())),
        ],
        view[4],
    ]
}
