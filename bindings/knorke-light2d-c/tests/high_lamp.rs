//! Syndicate's floodlights (report on DLL v1, m1): a lamp 1144 units up with radius 1740 over
//! ground at z 256, iso projection with 8 world units per pixel and a surface buffer in steps of
//! 8, on a 960 x 720 scene, as `chiaro_sdl.c` sets them. The ground under it must be lit like
//! the same geometry shifted down to z 0. Skipped without a GPU unless `KNORKE_REQUIRE_GPU=1`.
#![cfg(feature = "sdl")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use knorke_gpu::test_support::{any_device, sampled_rgba8};
use knorke_gpu::{Gpu, LiveCounter};
use knorke_light2d::ffi::{
    ChiColor, ChiLightDesc, ChiProfileShape, ChiProjection, ChiTileGridDesc, ChiVec3, light_flags,
};
use support::{chi_texture, render_sized, sdl_error};

const UNITS_PER_PIXEL: f32 = 8.0;
const SIZE: (u32, u32) = (960, 720);

/// Syndicate's `set_projection` with the world origin at scene pixel `origin`.
fn projection(origin: [f32; 2]) -> ChiProjection {
    let u = UNITS_PER_PIXEL;
    ChiProjection {
        origin,
        x_axis: [1.0 / u, 0.5 / u],
        y_axis: [-1.0 / u, 0.5 / u],
        z_axis: [0.0, -1.0 / u],
    }
}

#[derive(Clone, Copy, Debug)]
struct Lamp {
    height: f32,
    radius: f32,
    ground: f32,
    shadows: bool,
    profile: bool,
    /// World position of the lamp (Syndicate's maps run to about 32768).
    at: [f32; 2],
    /// Small kerb-like lights before it (Syndicate: about 160 frame lights).
    crowd: u32,
    /// Syndicate's material buffer: flat detail normal, a matte or glossy material byte.
    material: Option<u8>,
    /// The ground as a tile grid of solid cells with their top at the ground (Syndicate's map:
    /// levels of 128 units, the ground cells two levels high at z 256).
    ground_grid: bool,
}

/// The red byte of the ground point under `lamp` (at the scene centre; surface buffer
/// everywhere at the ground's height, normal up).
fn ground_under(lamp: Lamp) -> u8 {
    let device = any_device().expect("checked by the caller");
    let live = LiveCounter::default();
    let gpu = Gpu::new(&device, &live);
    let (w, h) = SIZE;
    let step = 8.0;
    let r = (lamp.ground / step) as u8;
    let surface_px: Vec<u8> = (0..w * h).flat_map(|_| [r, 128, 128, 255]).collect();
    let surface = sampled_rgba8(gpu, w, h, &surface_px);
    let material = lamp.material.map(|b| {
        let px: Vec<u8> = (0..w * h).flat_map(|_| [128, 128, b, 255]).collect();
        sampled_rgba8(gpu, w, h, &px)
    });
    // The ground point (at, ground) at the scene centre.
    let u = UNITS_PER_PIXEL;
    let [x, y] = lamp.at;
    let p = projection([
        w as f32 / 2.0 - (x - y) / u,
        h as f32 / 2.0 - (x + y) * 0.5 / u + lamp.ground / u,
    ]);
    let (bytes, stats) = render_sized(
        &device,
        SIZE,
        |api, ctx| {
            let mut s = support::settings(api, ctx);
            s.surface_height_step = step;
            s.ambient = ChiColor {
                r: 0.0,
                g: 0.0,
                b: 0.0,
            };
            let white = ChiColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
            };
            let mut d = ChiLightDesc::default();
            // SAFETY: live context, writable/initialised structs.
            unsafe {
                assert!((api.SetSettings)(ctx, &s), "{}", sdl_error());
                (api.PointLight)(&mut d, x, y, lamp.radius, white, 2.4);
                d.height = lamp.height;
                if !lamp.shadows {
                    d.flags |= light_flags::NO_SHADOWS;
                }
                if lamp.profile {
                    let mut shape = ChiProfileShape::default();
                    (api.InitProfileShape)(&mut shape, 2);
                    d.profile = (api.CreateProfile)(ctx, &shape);
                    assert_ne!(d.profile.id, 0, "{}", sdl_error());
                    // As Syndicate: the profile's axis points down.
                    d.direction = ChiVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: -1.0,
                    };
                }
                // Kerb strips as Syndicate sets them: radius 272, 64 over the ground, no shadows, on a
                // grid around the lamp but away from the point measured.
                let mut all = Vec::new();
                for i in 0..lamp.crowd {
                    let mut k = ChiLightDesc::default();
                    let (gx, gy) = ((i % 16) as f32 - 7.5, (i / 16) as f32 - 5.0);
                    (api.PointLight)(
                        &mut k,
                        x + 400.0 + gx * 300.0,
                        y + gy * 300.0,
                        272.0,
                        white,
                        0.5,
                    );
                    k.height = lamp.ground + 64.0;
                    k.flags |= light_flags::NO_SHADOWS;
                    all.push(k);
                }
                all.push(d);
                if lamp.ground_grid {
                    // 64 x 64 cells of 128 around the lamp, every one solid up to the ground.
                    let levels = (lamp.ground / 128.0) as u8;
                    let solid = vec![levels; 64 * 64];
                    // All-zero is a valid desc (NULL channels); InitTileGridDesc fills it.
                    let mut g: ChiTileGridDesc = core::mem::zeroed();
                    (api.InitTileGridDesc)(&mut g);
                    g.x = x - 32.0 * 128.0;
                    g.y = y - 32.0 * 128.0;
                    g.columns = 64;
                    g.rows = 64;
                    g.cell_size = [128.0, 128.0];
                    g.level_height = 128.0;
                    g.solid = solid.as_ptr();
                    // Ground at z 0 has no cells (level 0 is empty).
                    if levels > 0 {
                        assert_ne!((api.CreateTileGrid)(ctx, &g).id, 0, "{}", sdl_error());
                    }
                }
                assert!(
                    (api.SetFrameLights)(ctx, all.as_ptr(), all.len() as u32),
                    "{}",
                    sdl_error()
                );
            }
        },
        |api, _, _, f| {
            f.projection = &p;
            f.buffers.surface = chi_texture(api, &surface);
            if let Some(m) = &material {
                f.buffers.material = chi_texture(api, m);
            }
        },
    );
    let at = ((h / 2 * w + w / 2) * 4) as usize;
    eprintln!(
        "{lamp:?}: centre {:?}, drawn {}, shadowed {}, flat {}, unreachable {}, facing away {}",
        &bytes[at..][..4],
        stats.lights_drawn,
        stats.shadow_lights,
        stats.flat_lights,
        stats.unreachable_lights,
        stats.facing_away_lights
    );
    bytes[at]
}

/// Shadows, profile, world position, other lights, material byte, ground as tile grid.
type Case = (bool, bool, [f32; 2], u32, Option<u8>, bool);

#[test]
fn a_high_floodlight_lights_the_ground_like_the_same_drop_at_z_0() {
    if any_device().is_none() {
        return;
    }
    // (shadows, profile, world position, other lights, material byte, ground as tile grid)
    let cases: [Case; 9] = [
        (false, false, [0.0, 0.0], 0, None, false),
        (true, true, [0.0, 0.0], 0, None, false),
        (false, false, [0.0, 0.0], 160, None, false),
        (true, true, [0.0, 0.0], 160, None, false),
        (false, false, [0.0, 0.0], 0, Some(0), false),
        (false, false, [0.0, 0.0], 0, Some(0xBC), false),
        // Light 7 of Syndicate's m1.
        (false, false, [20352.0, 9600.0], 0, None, false),
        (true, true, [20352.0, 9600.0], 0, None, false),
        // Syndicate's map: the ground is the top of solid cells.
        (true, false, [20352.0, 9600.0], 0, None, true),
    ];
    for (shadows, profile, at, crowd, material, ground_grid) in cases {
        let lamp = |height, ground| Lamp {
            height,
            radius: 1740.0,
            ground,
            shadows,
            profile,
            at,
            crowd,
            material,
            ground_grid,
        };
        let raised = ground_under(lamp(1144.0, 256.0));
        let at_zero = ground_under(lamp(888.0, 0.0));
        // A drop of 888 of 1740: window (1 - 0.26)^falloff, clearly lit.
        assert!(at_zero > 60, "the ground at z 0 is lit: {at_zero}");
        assert!(
            raised.abs_diff(at_zero) <= 2,
            "the same drop over ground at z 256 lights the same: {raised} vs {at_zero}"
        );
    }
}
