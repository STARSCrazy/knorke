//! Replays a frame Syndicate dumped (m1, report on DLL v2: Knorke ~35 % darker than Chiaro, the
//! whole gap from the tile grid's static shadows) through Knorke's table and through Chiaro.dll in
//! the same process, and prints how far they differ, per variant. A measurement, no verdict.
//! Needs `--features sdl-build-shared`, `KNORKE_FRAME_DUMP` (the dump directory: lights.bin,
//! grid_*.bin, settings.bin, projection.bin, scene/surface/glow/material.rgba) and
//! `KNORKE_CHIARO_DLL`; skipped otherwise.
#![cfg(feature = "sdl-build-shared")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use std::path::{Path, PathBuf};

use knorke_gpu::test_support::{any_device, sampled_rgba8};
use knorke_gpu::{Device, Gpu, LiveCounter};
use knorke_light2d::ChiApi;
use knorke_light2d::ffi::{
    ChiId, ChiLightDesc, ChiProfileShape, ChiProjection, ChiSettings, ChiTileGridDesc, light_flags,
};
use support::{chi_texture, render_with, sdl_error};

const SIZE: (u32, u32) = (512, 480);

/// The dump, read once.
struct Dump {
    lights: Vec<ChiLightDesc>,
    grid: ChiTileGridDesc,
    solid: Vec<u8>,
    base_levels: Vec<u8>,
    cell_opacity: Vec<u8>,
    edges: Vec<u8>,
    settings: ChiSettings,
    projection: ChiProjection,
    scene: Vec<u8>,
    surface: Vec<u8>,
    glow: Vec<u8>,
    material: Vec<u8>,
}

/// `T` from the start of `bytes`, which must be exactly its size.
fn pod<T>(bytes: &[u8]) -> T {
    assert_eq!(
        bytes.len(),
        size_of::<T>(),
        "{}",
        core::any::type_name::<T>()
    );
    // SAFETY: the C structs of the dump hold plain numbers and pointers (patched before use),
    // and the length matches.
    unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast()) }
}

fn read(dir: &Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

impl Dump {
    fn load(dir: &Path) -> Self {
        let lights = read(dir, "lights.bin");
        let lights = lights
            .chunks(size_of::<ChiLightDesc>())
            .map(pod::<ChiLightDesc>)
            .collect();
        let solid = read(dir, "grid_solid.bin");
        let base_levels = read(dir, "grid_base_levels.bin");
        Self {
            lights,
            grid: pod(&read(dir, "grid_desc.bin")),
            solid,
            base_levels,
            cell_opacity: read(dir, "grid_cell_opacity.bin"),
            edges: read(dir, "grid_edges.bin"),
            settings: pod(&read(dir, "settings.bin")),
            projection: pod(&read(dir, "projection.bin")),
            scene: read(dir, "scene.rgba"),
            surface: read(dir, "surface.rgba"),
            glow: read(dir, "glow.rgba"),
            material: read(dir, "material.rgba"),
        }
    }
}

/// Changes a cell (index, top, base, opacity) to new (top, base, opacity), for both libraries.
type Remap = fn(usize, u8, u8, u8) -> (u8, u8, u8);

/// Which grid channels and lights a variant uses.
#[derive(Clone, Copy)]
struct Grid {
    base_levels: bool,
    /// Changes each cell's (top, base) levels, for both libraries alike.
    remap: Option<Remap>,
    cell_opacity: bool,
    edges: bool,
}

const FULL_GRID: Grid = Grid {
    base_levels: true,
    remap: None,
    cell_opacity: true,
    edges: true,
};

/// Switches the light's shadow off, and the bits that need one (both libraries refuse them).
fn unshadow(d: &mut ChiLightDesc) {
    d.flags &= !(light_flags::SHADOWS_STATIC_ONLY
        | light_flags::SHADOWS_DYNAMIC_ONLY
        | light_flags::INSIDE_OBSTACLE);
    d.flags |= light_flags::NO_SHADOWS;
}

fn grid_without(base_levels: bool, cell_opacity: bool, edges: bool) -> Grid {
    Grid {
        base_levels,
        remap: None,
        cell_opacity,
        edges,
    }
}

/// Syndicate's bounce fill (`chiaro_sdl.c`): falloff 1 and source size 96.
fn is_fill(d: &ChiLightDesc) -> bool {
    d.falloff == 1.0 && d.source_size == 96.0
}

/// The frame through `api` with `lights` and the channels of `grid`.
fn render(
    api: &ChiApi,
    device: &Device,
    dump: &Dump,
    lights: &[ChiLightDesc],
    grid: Grid,
) -> Vec<u8> {
    let live = LiveCounter::default();
    let gpu = Gpu::new(device, &live);
    let (w, h) = SIZE;
    let tex = |px: &[u8]| sampled_rgba8(gpu, w, h, px);
    let (scene, surface, glow, material) = (
        tex(&dump.scene),
        tex(&dump.surface),
        tex(&dump.glow),
        tex(&dump.material),
    );
    let mut solid = dump.solid.clone();
    let mut base_levels = dump.base_levels.clone();
    let mut cell_opacity = dump.cell_opacity.clone();
    if let Some(f) = grid.remap {
        for i in 0..solid.len() {
            (solid[i], base_levels[i], cell_opacity[i]) =
                f(i, solid[i], base_levels[i], cell_opacity[i]);
        }
    }
    let channel = |on: bool, c: &Vec<u8>| if on { c.as_ptr() } else { core::ptr::null() };
    let (bytes, stats) = render_with(
        api,
        device,
        SIZE,
        |api, ctx| {
            let mut g = dump.grid;
            g.solid = solid.as_ptr();
            g.base_levels = channel(grid.base_levels, &base_levels);
            g.cell_opacity = channel(grid.cell_opacity, &cell_opacity);
            g.edges = channel(grid.edges, &dump.edges);
            // SAFETY: live context; the settings and grid hold plain values and the channels
            // above, which outlive the calls; all-zero is a valid profile shape.
            unsafe {
                assert!((api.SetSettings)(ctx, &dump.settings), "{}", sdl_error());
                assert_ne!((api.CreateTileGrid)(ctx, &g).id, 0, "{}", sdl_error());
                // Syndicate's profiles in its order (`create_profiles`): the dumped ids are
                // slot + 1 of that order. Animations are left out (same for both libraries).
                let profiles: Vec<ChiId> = [0, 1, 2]
                    .map(|preset| {
                        let mut shape: ChiProfileShape = core::mem::zeroed();
                        (api.InitProfileShape)(&mut shape, preset);
                        (api.CreateProfile)(ctx, &shape)
                    })
                    .to_vec();
                let lights: Vec<ChiLightDesc> = lights
                    .iter()
                    .map(|d| {
                        let mut d = *d;
                        let slot = (d.profile.id & 0xF_FFFF) as usize;
                        d.profile = if slot == 0 {
                            ChiId { id: 0 }
                        } else {
                            profiles[slot - 1]
                        };
                        d.animation = ChiId { id: 0 };
                        d
                    })
                    .collect();
                let n = lights.len() as u32;
                assert!(
                    (api.SetFrameLights)(ctx, lights.as_ptr(), n),
                    "{}",
                    sdl_error()
                );
            }
        },
        |api, _, _, f| {
            f.projection = &dump.projection;
            f.scene = chi_texture(api, &scene);
            f.buffers.surface = chi_texture(api, &surface);
            f.buffers.glow = chi_texture(api, &glow);
            f.buffers.material = chi_texture(api, &material);
        },
    );
    eprintln!(
        "  {} lights: drawn {}, shadowed {}, warnings {:#x}",
        lights.len(),
        stats.lights_drawn,
        stats.shadow_lights,
        stats.warnings
    );
    bytes
}

fn mean(bytes: &[u8]) -> f64 {
    bytes.iter().map(|&b| f64::from(b)).sum::<f64>() / bytes.len() as f64
}

/// The pixel where the two pictures differ most (summed over RGB) and that difference.
fn worst_pixel(a: &[u8], b: &[u8]) -> ((u32, u32), u32, [u8; 3], [u8; 3]) {
    let (i, d) = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .map(|(p, q)| (0..3).map(|c| u32::from(p[c].abs_diff(q[c]))).sum::<u32>())
        .enumerate()
        .max_by_key(|&(_, d)| d)
        .unwrap_or((0, 0));
    let px = |s: &[u8]| [s[i * 4], s[i * 4 + 1], s[i * 4 + 2]];
    ((i as u32 % SIZE.0, i as u32 / SIZE.0), d, px(a), px(b))
}

#[test]
fn syndicate_frame_against_chiaro() {
    let Some(dir) = std::env::var_os("KNORKE_FRAME_DUMP").map(PathBuf::from) else {
        eprintln!("skipped: KNORKE_FRAME_DUMP not set");
        return;
    };
    let Some(chiaro) = support::chiaro_api() else {
        eprintln!("skipped: KNORKE_CHIARO_DLL not set");
        return;
    };
    let Some(device) = any_device() else {
        return;
    };
    let dump = Dump::load(&dir);
    let all = dump.lights.clone();
    let map = |f: &dyn Fn(&mut ChiLightDesc)| -> Vec<ChiLightDesc> {
        all.iter()
            .map(|d| {
                let mut d = *d;
                f(&mut d);
                d
            })
            .collect()
    };
    let unshadowed = map(&|d| unshadow(d));
    let fills_only = map(&|d| {
        if !is_fill(d) {
            unshadow(d);
        }
    });
    let lamps_only = map(&|d| {
        if is_fill(d) {
            unshadow(d);
        }
    });
    let hard_fills = map(&|d| {
        if is_fill(d) {
            d.source_size = 0.0;
        }
    });
    let no_fills: Vec<ChiLightDesc> = all.iter().filter(|d| !is_fill(d)).copied().collect();
    eprintln!(
        "{} lights, {} fills, {} shadowed",
        all.len(),
        all.iter().filter(|d| is_fill(d)).count(),
        all.iter()
            .filter(|d| d.flags & light_flags::NO_SHADOWS == 0)
            .count()
    );
    for (name, lights, grid) in [
        ("no shadows", &unshadowed, FULL_GRID),
        ("full", &all, FULL_GRID),
        ("fills only shadowed", &fills_only, FULL_GRID),
        ("lamps only shadowed", &lamps_only, FULL_GRID),
        ("fills source size 0", &hard_fills, FULL_GRID),
        ("no fills", &no_fills, FULL_GRID),
        ("no base_levels", &all, grid_without(false, true, true)),
        (
            "floor slab (2/1) on the ground",
            &all,
            Grid {
                remap: Some(|_, t, b, o| {
                    let (t, b) = if (t, b) == (2, 1) { (t, 0) } else { (t, b) };
                    (t, b, o)
                }),
                ..FULL_GRID
            },
        ),
        (
            "walls (top > 2) on the ground",
            &all,
            Grid {
                remap: Some(|_, t, b, o| {
                    let (t, b) = if t > 2 { (t, 0) } else { (t, b) };
                    (t, b, o)
                }),
                ..FULL_GRID
            },
        ),
        (
            "floating cells (base > 1) removed",
            &all,
            Grid {
                remap: Some(|_, t, b, o| {
                    let (t, b) = if b > 1 { (0, 0) } else { (t, b) };
                    (t, b, o)
                }),
                ..FULL_GRID
            },
        ),
        (
            "only floating cells keep a base",
            &all,
            Grid {
                remap: Some(|_, t, b, o| {
                    let (t, b) = if b > 1 { (t, b) } else { (t, 0) };
                    (t, b, o)
                }),
                ..FULL_GRID
            },
        ),
        (
            "street slab (2/1) removed",
            &all,
            Grid {
                remap: Some(|_, t, b, o| {
                    if (t, b) == (2, 1) {
                        (0, 0, o)
                    } else {
                        (t, b, o)
                    }
                }),
                ..FULL_GRID
            },
        ),
        (
            "street slab removed, lamp housings (10/9) removed",
            &all,
            Grid {
                remap: Some(|_, t, b, o| {
                    if (t, b) == (2, 1) || (t, b) == (10, 9) {
                        (0, 0, o)
                    } else {
                        (t, b, o)
                    }
                }),
                ..FULL_GRID
            },
        ),
        ("no cell_opacity", &all, grid_without(true, false, true)),
        ("no edges", &all, grid_without(true, true, false)),
    ] {
        eprintln!("{name}:");
        let k = render(support::api(), &device, &dump, lights, grid);
        let c = render(chiaro, &device, &dump, lights, grid);
        let (at, d, kp, cp) = worst_pixel(&k, &c);
        eprintln!(
            "{name}: mean knorke {:.2} chiaro {:.2} (k/c {:.3}); worst pixel {at:?} diff {d} knorke {kp:?} chiaro {cp:?}",
            mean(&k),
            mean(&c),
            mean(&k) / mean(&c)
        );
    }
}

/// Each shadowed light of the dump alone through both libraries; prints the five that differ
/// most (mean absolute byte difference) with their parameters.
#[test]
fn syndicate_frame_light_by_light() {
    let (Some(dir), Some(chiaro)) = (
        std::env::var_os("KNORKE_FRAME_DUMP").map(PathBuf::from),
        support::chiaro_api(),
    ) else {
        eprintln!("skipped: KNORKE_FRAME_DUMP or KNORKE_CHIARO_DLL not set");
        return;
    };
    let Some(device) = any_device() else {
        return;
    };
    let dump = Dump::load(&dir);
    let mut rows: Vec<(f64, usize, f64, f64)> = dump
        .lights
        .iter()
        .enumerate()
        .filter(|(_, d)| d.flags & light_flags::NO_SHADOWS == 0)
        .map(|(i, d)| {
            let one = [*d];
            let k = render(support::api(), &device, &dump, &one, FULL_GRID);
            let c = render(chiaro, &device, &dump, &one, FULL_GRID);
            let diff = k
                .iter()
                .zip(&c)
                .map(|(a, b)| f64::from(a.abs_diff(*b)))
                .sum::<f64>()
                / k.len() as f64;
            (diff, i, mean(&k), mean(&c))
        })
        .collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    for &(diff, i, k, c) in rows.iter().take(5) {
        let d = &dump.lights[i];
        eprintln!(
            "light {i}: mean |k-c| {diff:.2}, mean knorke {k:.2} chiaro {c:.2}; kind {} flags {:#x} at ({}, {}, {}) radius {} falloff {} size {} profile {:#x}",
            d.kind, d.flags, d.x, d.y, d.height, d.radius, d.falloff, d.source_size, d.profile.id
        );
    }
}

/// The fill that differs most (light 9) with one parameter changed at a time.
#[test]
fn syndicate_fill_variants() {
    let (Some(dir), Some(chiaro)) = (
        std::env::var_os("KNORKE_FRAME_DUMP").map(PathBuf::from),
        support::chiaro_api(),
    ) else {
        eprintln!("skipped: KNORKE_FRAME_DUMP or KNORKE_CHIARO_DLL not set");
        return;
    };
    let Some(device) = any_device() else {
        return;
    };
    let dump = Dump::load(&dir);
    let base = dump.lights[9];
    let with = |f: &dyn Fn(&mut ChiLightDesc)| {
        let mut d = base;
        f(&mut d);
        d
    };
    let no_base = grid_without(false, true, true);
    for (name, d, grid) in [
        ("as dumped", base, FULL_GRID),
        ("size 0", with(&|d| d.source_size = 0.0), FULL_GRID),
        ("no base_levels", base, no_base),
        (
            "size 0, no 10/9 cells",
            with(&|d| d.source_size = 0.0),
            Grid {
                remap: Some(|_, t, b, o| {
                    let (t, b) = if (t, b) == (10, 9) { (0, 0) } else { (t, b) };
                    (t, b, o)
                }),
                ..FULL_GRID
            },
        ),
        (
            "size 0, floating cells removed",
            with(&|d| d.source_size = 0.0),
            Grid {
                remap: Some(|_, t, b, o| {
                    let (t, b) = if b > 1 { (0, 0) } else { (t, b) };
                    (t, b, o)
                }),
                ..FULL_GRID
            },
        ),
        (
            "size 0, no cell_opacity",
            with(&|d| d.source_size = 0.0),
            grid_without(true, false, true),
        ),
        (
            "size 0, height 1100",
            with(&|d| {
                d.source_size = 0.0;
                d.height = 1100.0;
            }),
            FULL_GRID,
        ),
        ("falloff 2", with(&|d| d.falloff = 2.0), FULL_GRID),
        ("radius 1000", with(&|d| d.radius = 1000.0), FULL_GRID),
        ("radius 1500", with(&|d| d.radius = 1500.0), FULL_GRID),
        ("radius 2000", with(&|d| d.radius = 2000.0), FULL_GRID),
        ("radius 3000", with(&|d| d.radius = 3000.0), FULL_GRID),
        ("height 600", with(&|d| d.height = 600.0), FULL_GRID),
        ("height 2000", with(&|d| d.height = 2000.0), FULL_GRID),
    ] {
        let k = render(support::api(), &device, &dump, &[d], grid);
        let c = render(chiaro, &device, &dump, &[d], grid);
        let (at, diff, kp, cp) = worst_pixel(&k, &c);
        eprintln!(
            "fill {name}: mean knorke {:.2} chiaro {:.2} (k/c {:.3}); worst {at:?} {diff} knorke {kp:?} chiaro {cp:?}",
            mean(&k),
            mean(&c),
            mean(&k) / mean(&c)
        );
    }
}

/// Light 9's cell (column, row) in the dump's grid of 128 columns.
const LAMP_CELL: (usize, usize) = (79, 37);

/// A flat street (every cell 2/1 opaque) with `N` square rings of partly transparent kerbs
/// (3/1, opacity 77) at 2, 4, ... cells around [`LAMP_CELL`], and a lamp housing (10/9) over
/// the lamp if `HOUSING`: every angle of the lamp's row crosses N + 1 runs (the street between
/// the rings counts as one each), N + 2 with the housing.
fn rings<const N: usize, const HOUSING: bool>(i: usize, _: u8, _: u8, _: u8) -> (u8, u8, u8) {
    let (x, y) = (i % 128, i / 128);
    let d = x.abs_diff(LAMP_CELL.0).max(y.abs_diff(LAMP_CELL.1));
    if d == 0 && HOUSING {
        (10, 9, 255)
    } else if d >= 2 && d % 2 == 0 && d / 2 <= N {
        (3, 1, 77)
    } else {
        (2, 1, 255)
    }
}

/// Light 9 hard over [`rings`]: where Knorke's row runs out of slots. With a partly
/// transparent run a row holds six (two pages of three and their transmittances), so 5 rings
/// (6 runs) fit and the housing with 5 rings (7 runs) is past them.
#[test]
fn syndicate_fill_rings() {
    let (Some(dir), Some(chiaro)) = (
        std::env::var_os("KNORKE_FRAME_DUMP").map(PathBuf::from),
        support::chiaro_api(),
    ) else {
        eprintln!("skipped: KNORKE_FRAME_DUMP or KNORKE_CHIARO_DLL not set");
        return;
    };
    let Some(device) = any_device() else {
        return;
    };
    let dump = Dump::load(&dir);
    let mut lamp = dump.lights[9];
    lamp.source_size = 0.0;
    let grid = |remap: Remap| Grid {
        remap: Some(remap),
        edges: false,
        ..FULL_GRID
    };
    for (name, g) in [
        ("0 rings", grid(rings::<0, false>)),
        ("1 ring", grid(rings::<1, false>)),
        ("2 rings", grid(rings::<2, false>)),
        ("3 rings", grid(rings::<3, false>)),
        ("4 rings", grid(rings::<4, false>)),
        ("5 rings", grid(rings::<5, false>)),
        ("housing, 0 rings", grid(rings::<0, true>)),
        ("housing, 1 ring", grid(rings::<1, true>)),
        ("housing, 2 rings", grid(rings::<2, true>)),
        ("housing, 3 rings", grid(rings::<3, true>)),
        ("housing, 4 rings", grid(rings::<4, true>)),
        ("6 rings", grid(rings::<6, false>)),
        ("housing, 5 rings", grid(rings::<5, true>)),
    ] {
        let k = render(support::api(), &device, &dump, &[lamp], g);
        let c = render(chiaro, &device, &dump, &[lamp], g);
        let (at, diff, kp, cp) = worst_pixel(&k, &c);
        eprintln!(
            "rings {name}: mean knorke {:.2} chiaro {:.2} (k/c {:.3}); worst {at:?} {diff} knorke {kp:?} chiaro {cp:?}",
            mean(&k),
            mean(&c),
            mean(&k) / mean(&c)
        );
    }
}
