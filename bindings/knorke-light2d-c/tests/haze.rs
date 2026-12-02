//! Haze through the C table (report on DLL v1, m10: light shafts under awning lamps missing):
//! a shadowed lamp beside a tall box in haze, iso projection as Syndicate's. With shafts the box
//! cuts a dark wedge into the lit haze, so the picture differs from `CHI_HAZE_NO_SHAFTS`; and haze
//! adds light over the picture without haze. Skipped without a GPU unless `KNORKE_REQUIRE_GPU=1`.
#![cfg(feature = "sdl")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use knorke_gpu::test_support::any_device;
use knorke_light2d::ffi::{ChiColor, ChiLightDesc, ChiProjection, ChiShapeDesc};
use support::{H, W, render_c, sdl_error};

/// Syndicate's iso projection (8 world units per pixel), world (0, 0, 0) at the scene centre.
const ISO: ChiProjection = ChiProjection {
    origin: [W as f32 / 2.0, H as f32 / 2.0],
    x_axis: [1.0 / 8.0, 0.5 / 8.0],
    y_axis: [-1.0 / 8.0, 0.5 / 8.0],
    z_axis: [0.0, -1.0 / 8.0],
};

/// The picture with haze of `density`, shafts on or off.
fn hazy(density: f32, shafts: bool) -> Vec<u8> {
    let device = any_device().expect("checked by the caller");
    let (bytes, stats) = render_c(
        &device,
        |api, ctx| {
            let mut s = support::settings(api, ctx);
            s.haze.density = density;
            s.haze.height_falloff = 200.0;
            s.haze.color = ChiColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
            };
            s.haze.flags = if shafts { 0 } else { 1 };
            let white = ChiColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
            };
            let mut d = ChiLightDesc::default();
            // SAFETY: all-zero is a valid desc (NULL vertices); BoxShape fills it.
            let mut b: ChiShapeDesc = unsafe { core::mem::zeroed() };
            // SAFETY: live context, writable/initialised structs.
            unsafe {
                assert!((api.SetSettings)(ctx, &s), "{}", sdl_error());
                (api.PointLight)(&mut d, -60.0, 0.0, 300.0, white, 3.0);
                d.height = 160.0;
                assert_ne!((api.CreateLight)(ctx, &d).id, 0, "{}", sdl_error());
                (api.BoxShape)(&mut b, 0.0, 0.0, 40.0, 40.0, 400.0);
                assert_ne!((api.CreateShape)(ctx, &b).id, 0, "{}", sdl_error());
            }
        },
        |_, _, _, f| f.projection = &ISO,
    );
    assert_eq!(stats.lights_drawn, 1);
    bytes
}

fn sum(bytes: &[u8]) -> u64 {
    bytes.iter().map(|&b| u64::from(b)).sum()
}

#[test]
fn haze_scatters_and_its_shafts_follow_the_flag() {
    if any_device().is_none() {
        return;
    }
    let clear = hazy(0.0, true);
    let shafts = hazy(0.004, true);
    let flat = hazy(0.004, false);
    eprintln!(
        "sum clear {}, haze with shafts {}, haze without shafts {}",
        sum(&clear),
        sum(&shafts),
        sum(&flat)
    );
    assert!(sum(&shafts) > sum(&clear), "haze adds scattered light");
    assert!(
        sum(&shafts) < sum(&flat),
        "the box's shadow darkens the haze only with shafts"
    );
}
