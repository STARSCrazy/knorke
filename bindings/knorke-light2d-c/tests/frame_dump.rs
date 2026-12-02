//! Replays a frame Syndicate dumped (m1, report on DLL v2: Knorke ~35 % darker than Chiaro, the
//! whole gap from the tile grid's static shadows) through Knorke's table and through Chiaro.dll in
//! the same process, and prints how far they differ, per variant. A measurement, no verdict.
//! Needs `--features sdl-build-shared`, `KNORKE_FRAME_DUMP` (the dump directory: lights.bin,
//! grid_*.bin, settings.bin, projection.bin, scene/surface/glow/material.rgba; a second dump adds
//! sky.bin, shapes.bin, profile_<id>.bin and the time in info.txt, all optional) and
//! `KNORKE_CHIARO_DLL`; skipped otherwise. Ratios of means count RGB only where they say so: the
//! alpha byte (255) pulls a ratio towards 1. `KNORKE_FRAME_OUT` (a directory) receives the
//! pictures as PPM, `KNORKE_LIGHT` picks the light of `syndicate_fill_variants` (default 9).
#![cfg(feature = "sdl-build-shared")]
// The tests call the C table like a host does.
#![allow(unsafe_code, unreachable_pub)]

mod support;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use knorke_gpu::test_support::{any_device, sampled_rgba8};
use knorke_gpu::{Device, Gpu, LiveCounter};
use knorke_light2d::ChiApi;
use knorke_light2d::ffi::{
    ChiAnimationDesc, ChiId, ChiLightDesc, ChiProfileShape, ChiProjection, ChiSettings,
    ChiShapeDesc, ChiTileGridDesc, light_flags,
};
use support::{chi_texture, render_with, sdl_error};

const SIZE: (u32, u32) = (512, 480);

/// Syndicate's animations in its creation order (`chiaro_open`): fire, the three blast
/// envelopes, neon. The dumped ids are slot + 1 of that order.
fn animation_descs(api: &ChiApi) -> Vec<ChiAnimationDesc> {
    let init = |kind: u32| {
        let mut d = ChiAnimationDesc::default();
        // SAFETY: writable struct.
        unsafe { (api.InitAnimationDesc)(&mut d, kind) };
        d
    };
    let mut fire = init(3);
    fire.period = 7.0 / 72.0;
    fire.minimum = 0.75;
    fire.low_color = [1.0, 0.8, 0.6];
    let mut list = vec![fire];
    // lightlook_blast: attack, hold, decay in milliseconds.
    for (attack, hold, decay) in [(20.0, 0.0, 160.0), (25.0, 30.0, 220.0), (30.0, 60.0, 300.0)] {
        let mut d = init(4);
        d.period = 0.0;
        d.minimum = 0.0;
        d.attack = attack / 1000.0;
        d.hold = hold / 1000.0;
        d.decay = decay / 1000.0;
        list.push(d);
    }
    let mut neon = init(1);
    neon.period = 1.6;
    neon.duty = 0.5;
    neon.count = 1;
    neon.minimum = 0.15;
    list.push(neon);
    list
}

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
    /// The persistent sky light (`sky.bin`), if dumped.
    sky: Option<ChiLightDesc>,
    /// The actors (`shapes.bin`), if dumped.
    shapes: Vec<ChiShapeDesc>,
    /// The profile shapes (`profile_<id>.bin`) in id order; empty: the presets.
    profiles: Vec<ChiProfileShape>,
    /// `info.time` of the frame (`info.txt`), 0 if not given.
    time: f64,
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
            sky: std::fs::read(dir.join("sky.bin")).ok().map(|b| pod(&b)),
            shapes: std::fs::read(dir.join("shapes.bin"))
                .map(|b| {
                    b.chunks(size_of::<ChiShapeDesc>())
                        .map(|c| {
                            let mut d: ChiShapeDesc = pod(c);
                            assert_ne!(d.kind, 0, "polygon actors are not replayed");
                            d.vertices = core::ptr::null();
                            d
                        })
                        .collect()
                })
                .unwrap_or_default(),
            profiles: {
                let mut files: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)
                    .map(|r| {
                        r.filter_map(|e| {
                            let p = e.ok()?.path();
                            let id = p
                                .file_name()?
                                .to_str()?
                                .strip_prefix("profile_")?
                                .strip_suffix(".bin")?
                                .parse()
                                .ok()?;
                            Some((id, p))
                        })
                        .collect()
                    })
                    .unwrap_or_default();
                files.sort();
                files
                    .iter()
                    .map(|(_, p)| pod(&std::fs::read(p).expect("profile")))
                    .collect()
            },
            time: std::fs::read_to_string(dir.join("info.txt"))
                .ok()
                .and_then(|t| {
                    let rest = t.split(" time ").nth(1)?;
                    rest.split_whitespace().next()?.parse().ok()
                })
                .unwrap_or(0.0),
        }
    }
}

/// What a variant replays besides the lights and the grid.
#[derive(Clone, Copy)]
struct Extras {
    /// The dumped sky light.
    sky: bool,
    /// The dumped actors.
    shapes: bool,
    /// Syndicate's animations and the dumped time.
    animations: bool,
}

/// Lights and grid only, as the first dump had them.
const PLAIN: Extras = Extras {
    sky: false,
    shapes: false,
    animations: false,
};

/// Everything the dump has.
const ALL: Extras = Extras {
    sky: true,
    shapes: true,
    animations: true,
};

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
    render_full(api, device, dump, lights, grid, PLAIN)
}

/// [`render`] with `extras`.
fn render_full(
    api: &ChiApi,
    device: &Device,
    dump: &Dump,
    lights: &[ChiLightDesc],
    grid: Grid,
    extras: Extras,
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
                let shapes: Vec<ChiProfileShape> = if dump.profiles.is_empty() {
                    [0, 1, 2]
                        .map(|preset| {
                            let mut shape: ChiProfileShape = core::mem::zeroed();
                            (api.InitProfileShape)(&mut shape, preset);
                            shape
                        })
                        .to_vec()
                } else {
                    dump.profiles.clone()
                };
                let profiles: Vec<ChiId> =
                    shapes.iter().map(|s| (api.CreateProfile)(ctx, s)).collect();
                let animations: Vec<ChiId> = if extras.animations {
                    animation_descs(api)
                        .iter()
                        .map(|d| {
                            let id = (api.CreateAnimation)(ctx, d);
                            assert_ne!(id.id, 0, "{}", sdl_error());
                            id
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                if let (true, Some(sky)) = (extras.sky, dump.sky) {
                    assert_ne!((api.CreateLight)(ctx, &sky).id, 0, "{}", sdl_error());
                }
                if extras.shapes {
                    for d in &dump.shapes {
                        assert_ne!((api.CreateShape)(ctx, d).id, 0, "{}", sdl_error());
                    }
                }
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
                        let slot = (d.animation.id & 0xF_FFFF) as usize;
                        d.animation = if slot == 0 || animations.is_empty() {
                            ChiId { id: 0 }
                        } else {
                            animations[slot - 1]
                        };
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
            if extras.animations {
                f.time = dump.time;
            }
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
    let index = std::env::var("KNORKE_LIGHT").map_or(9, |v| v.parse().expect("KNORKE_LIGHT"));
    let base = dump.lights[index];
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
        let tag = name;
        save(&format!("fill{index}_k_{tag}"), &k);
        save(&format!("fill{index}_c_{tag}"), &c);
        let (at, diff, kp, cp) = worst_pixel(&k, &c);
        eprintln!(
            "fill {name}: rgb k/c {:.3}; mean knorke {:.2} chiaro {:.2} (k/c {:.3}); worst {at:?} {diff} knorke {kp:?} chiaro {cp:?}",
            ratio(mean_rgb(&k), mean_rgb(&c)),
            mean(&k),
            mean(&c),
            mean(&k) / mean(&c)
        );
    }
}

/// The cell of the fill `syndicate_fill_penumbra` looks at (a [`Remap`] captures nothing).
static OWN_CELL: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The fills' source size (96 as dumped, 0) over the dumped grid and over grids without the
/// street slab (2/1, 90 % of the cells), for the whole frame and for single fills
/// (`KNORKE_LIGHT`, default 10).
#[test]
fn syndicate_fill_penumbra() {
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
    let index = std::env::var("KNORKE_LIGHT").map_or(10, |v| v.parse().expect("KNORKE_LIGHT"));
    let sized = |lights: &[ChiLightDesc], size: f32| -> Vec<ChiLightDesc> {
        lights
            .iter()
            .map(|d| {
                let mut d = *d;
                if is_fill(&d) {
                    d.source_size = size;
                }
                d
            })
            .collect()
    };
    let remapped = |remap: Remap| Grid {
        remap: Some(remap),
        ..FULL_GRID
    };
    let grids: [(&str, Grid); 4] = [
        ("dumped grid", FULL_GRID),
        (
            "slab removed",
            remapped(|_, t, b, o| {
                if (t, b) == (2, 1) {
                    (0, 0, o)
                } else {
                    (t, b, o)
                }
            }),
        ),
        (
            "slab and housings removed",
            remapped(|_, t, b, o| match (t, b) {
                (2, 1) | (10, 9) => (0, 0, o),
                _ => (t, b, o),
            }),
        ),
        (
            "housings removed",
            remapped(|_, t, b, o| {
                if (t, b) == (10, 9) {
                    (0, 0, o)
                } else {
                    (t, b, o)
                }
            }),
        ),
    ];
    // Knorke's lamp with a size is upright too (height +- size): at 1144 its upper half lies in
    // the housings (10/9, from 1152). Lowered by the size, it ends at their base.
    let lowered: Vec<ChiLightDesc> = dump
        .lights
        .iter()
        .map(|d| {
            let mut d = *d;
            if is_fill(&d) {
                d.height -= d.source_size;
            }
            d
        })
        .collect();
    let lowered_k = mean_rgb(&render(support::api(), &device, &dump, &lowered, FULL_GRID));
    let lowered_c = mean_rgb(&render(chiaro, &device, &dump, &lowered, FULL_GRID));
    eprintln!(
        "penumbra frame fills lowered by their size: knorke {:.2} chiaro {:.2} (k/c {:.3})",
        lowered_k.iter().sum::<f64>() / 3.0,
        lowered_c.iter().sum::<f64>() / 3.0,
        ratio(lowered_k, lowered_c)
    );
    // The single fill's own cell (no rotation in the dump), for "own housing removed".
    let fill = dump.lights[index];
    let g = dump.grid;
    let cell = ((fill.y - g.y) / g.cell_size[1]) as usize * g.columns as usize
        + ((fill.x - g.x) / g.cell_size[0]) as usize;
    OWN_CELL.store(cell, Ordering::Relaxed);
    let own: (&str, Grid) = (
        "own housing removed",
        remapped(|i, t, b, o| {
            if i == OWN_CELL.load(Ordering::Relaxed) && (t, b) == (10, 9) {
                (0, 0, o)
            } else {
                (t, b, o)
            }
        }),
    );
    for (scope, lights) in [
        ("frame", dump.lights.clone()),
        ("fill", vec![dump.lights[index]]),
    ] {
        let mut grids = grids.to_vec();
        if scope == "fill" {
            grids.push(own);
        }
        for (grid_name, grid) in grids {
            let mut means = Vec::new();
            for size in [96.0, 0.0] {
                let l = sized(&lights, size);
                let k = mean_rgb(&render(support::api(), &device, &dump, &l, grid));
                let c = mean_rgb(&render(chiaro, &device, &dump, &l, grid));
                means.push((k, c));
            }
            let sum = |m: [f64; 3]| m.iter().sum::<f64>() / 3.0;
            let ((k96, c96), (k0, c0)) = (means[0], means[1]);
            eprintln!(
                "penumbra {scope} {grid_name}: size 96 knorke {:.2} chiaro {:.2} (k/c {:.3}); size 0 knorke {:.2} chiaro {:.2} (k/c {:.3}); 96/0 knorke {:.3} chiaro {:.3}",
                sum(k96),
                sum(c96),
                ratio(k96, c96),
                sum(k0),
                sum(c0),
                ratio(k0, c0),
                ratio(k96, k0),
                ratio(c96, c0)
            );
        }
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

/// Mean of the RGB bytes only (alpha left out: it is 255 in both pictures and pulls a ratio
/// towards 1).
fn mean_rgb(bytes: &[u8]) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for p in bytes.as_chunks::<4>().0 {
        for c in 0..3 {
            sum[c] += f64::from(p[c]);
        }
    }
    let n = (bytes.len() / 4) as f64;
    sum.map(|s| s / n)
}

/// Mean RGB of the play area (x 192..960) of a 24-bit bottom-up BMP screenshot, `None` if
/// the file is missing.
fn screenshot_mean(path: &Path) -> Option<[f64; 3]> {
    let b = std::fs::read(path).ok()?;
    let off = u32::from_le_bytes(b[10..14].try_into().ok()?) as usize;
    let w = i32::from_le_bytes(b[18..22].try_into().ok()?) as usize;
    let h = i32::from_le_bytes(b[22..26].try_into().ok()?).unsigned_abs() as usize;
    assert_eq!(u16::from_le_bytes([b[28], b[29]]), 24, "24-bit BMP");
    let stride = (w * 3).div_ceil(4) * 4;
    let mut sum = [0.0; 3];
    for y in 0..h {
        for x in 192..w {
            let p = off + y * stride + x * 3;
            // BGR
            for c in 0..3 {
                sum[c] += f64::from(b[p + 2 - c]);
            }
        }
    }
    let n = ((w - 192) * h) as f64;
    Some(sum.map(|s| s / n))
}

/// Writes RGBA8 `bytes` as a binary PPM into `KNORKE_FRAME_OUT`, if set.
fn save(name: &str, bytes: &[u8]) {
    let Some(dir) = std::env::var_os("KNORKE_FRAME_OUT").map(PathBuf::from) else {
        return;
    };
    let mut out = format!("P6\n{} {}\n255\n", SIZE.0, SIZE.1).into_bytes();
    for p in bytes.as_chunks::<4>().0 {
        out.extend_from_slice(&p[..3]);
    }
    let name: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    std::fs::write(dir.join(format!("{name}.ppm")), out).expect("write ppm");
}

fn ratio(k: [f64; 3], c: [f64; 3]) -> f64 {
    k.iter().sum::<f64>() / c.iter().sum::<f64>()
}

/// One variant per line of the file `KNORKE_SPOTS` (`name: op; op; ...`), each over the whole
/// second dump (sky, actors, animations) with the fills at source size 0 (Syndicate's setting
/// since 2026-12-02; `fills96` keeps the dumped 96). Ops: `only i,j`, `drop i,j`,
/// `unshadow i,j|all`, `set i field value` (height, x, y, radius, size, flags),
/// `cell x y top base opacity`, `box x0 y0 x1 y1 top base opacity` (inclusive),
/// `replace t/b/o t/b/o`, `noopacity`, `nobase`, `noedges`, `plain`, `knorke` (Knorke only).
/// Prints mean RGB and k/c for the frame and for the regions in `KNORKE_REGIONS`
/// (`x0,y0,x1,y1;...`); pictures go to `KNORKE_FRAME_OUT`. A measurement tool, no verdict.
#[test]
fn syndicate_spots() {
    let (Some(dir), Some(spec), Some(chiaro)) = (
        std::env::var_os("KNORKE_FRAME_DUMP").map(PathBuf::from),
        std::env::var_os("KNORKE_SPOTS").map(PathBuf::from),
        support::chiaro_api(),
    ) else {
        eprintln!("skipped: KNORKE_FRAME_DUMP, KNORKE_SPOTS or KNORKE_CHIARO_DLL not set");
        return;
    };
    let Some(device) = any_device() else {
        return;
    };
    let regions: Vec<[u32; 4]> = std::env::var("KNORKE_REGIONS")
        .unwrap_or_default()
        .split(';')
        .filter(|r| !r.trim().is_empty())
        .map(|r| {
            let v: Vec<u32> = r
                .split(',')
                .map(|n| n.trim().parse().expect("region"))
                .collect();
            [v[0], v[1], v[2], v[3]]
        })
        .collect();
    let region_mean = |px: &[u8], [x0, y0, x1, y1]: [u32; 4]| {
        let mut sum = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * SIZE.0 + x) * 4) as usize;
                sum += (0..3).map(|c| f64::from(px[i + c])).sum::<f64>();
            }
        }
        sum / f64::from(3 * (x1 - x0) * (y1 - y0))
    };
    let text = std::fs::read_to_string(&spec).expect("KNORKE_SPOTS");
    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let (name, ops) = line.split_once(':').unwrap_or((line, ""));
        let mut dump = Dump::load(&dir);
        let mut lights: Vec<Option<ChiLightDesc>> = dump.lights.iter().map(|d| Some(*d)).collect();
        let mut grid = FULL_GRID;
        let mut extras = ALL;
        let mut fills0 = true;
        let mut knorke_only = false;
        let list = |s: &str, n: usize| -> Vec<usize> {
            if s == "all" {
                (0..n).collect()
            } else {
                s.split(',')
                    .map(|i| i.trim().parse().expect("index"))
                    .collect()
            }
        };
        let tbo = |s: &str| -> (u8, u8, u8) {
            let v: Vec<u8> = s.split('/').map(|n| n.parse().expect("t/b/o")).collect();
            (v[0], v[1], v[2])
        };
        for op in ops.split(';').map(str::trim).filter(|o| !o.is_empty()) {
            let w: Vec<&str> = op.split_whitespace().collect();
            let n = lights.len();
            let cols = dump.grid.columns as usize;
            match w[0] {
                "fills96" => fills0 = false,
                "only" => {
                    let keep = list(w[1], n);
                    for (i, l) in lights.iter_mut().enumerate() {
                        if !keep.contains(&i) {
                            *l = None;
                        }
                    }
                }
                "drop" => {
                    for i in list(w[1], n) {
                        lights[i] = None;
                    }
                }
                "unshadow" => {
                    for i in list(w[1], n) {
                        if let Some(d) = &mut lights[i] {
                            unshadow(d);
                        }
                    }
                }
                "set" => {
                    let v: f32 = w[3].parse().expect("value");
                    for i in list(w[1], n) {
                        if let Some(d) = &mut lights[i] {
                            match w[2] {
                                "height" => d.height = v,
                                "x" => d.x = v,
                                "y" => d.y = v,
                                "radius" => d.radius = v,
                                "size" => d.source_size = v,
                                "flags" => d.flags = v as u32,
                                f => panic!("field {f}"),
                            }
                        }
                    }
                }
                "cell" | "box" => {
                    let v: Vec<usize> = w[1..].iter().map(|n| n.parse().expect("n")).collect();
                    let (x0, y0, x1, y1, rest) = if w[0] == "cell" {
                        (v[0], v[1], v[0], v[1], &v[2..])
                    } else {
                        (v[0], v[1], v[2], v[3], &v[4..])
                    };
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            let i = y * cols + x;
                            dump.solid[i] = rest[0] as u8;
                            dump.base_levels[i] = rest[1] as u8;
                            dump.cell_opacity[i] = rest[2] as u8;
                        }
                    }
                }
                "replace" => {
                    let (from, to) = (tbo(w[1]), tbo(w[2]));
                    for i in 0..dump.solid.len() {
                        if (dump.solid[i], dump.base_levels[i], dump.cell_opacity[i]) == from {
                            (dump.solid[i], dump.base_levels[i], dump.cell_opacity[i]) = to;
                        }
                    }
                }
                "noopacity" => grid.cell_opacity = false,
                "nobase" => grid.base_levels = false,
                "noedges" => grid.edges = false,
                "plain" => extras = PLAIN,
                "knorke" => knorke_only = true,
                o => panic!("op {o}"),
            }
        }
        let lights: Vec<ChiLightDesc> = lights
            .into_iter()
            .flatten()
            .map(|mut d| {
                if fills0 && is_fill(&d) {
                    d.source_size = 0.0;
                }
                d
            })
            .collect();
        let k = render_full(support::api(), &device, &dump, &lights, grid, extras);
        save(&format!("k_{name}"), &k);
        let c = if knorke_only {
            None
        } else {
            let c = render_full(chiaro, &device, &dump, &lights, grid, extras);
            save(&format!("c_{name}"), &c);
            Some(c)
        };
        let mut out = format!(
            "spot {name}: frame k {:.2}",
            mean_rgb(&k).iter().sum::<f64>() / 3.0
        );
        if let Some(c) = &c {
            out += &format!(
                " c {:.2} (k/c {:.3})",
                mean_rgb(c).iter().sum::<f64>() / 3.0,
                ratio(mean_rgb(&k), mean_rgb(c))
            );
        }
        for r in &regions {
            let km = region_mean(&k, *r);
            out += &format!("; {r:?} k {km:.2}");
            if let Some(c) = &c {
                let cm = region_mean(c, *r);
                out += &format!(" c {cm:.2} ({:.3})", km / cm);
            }
        }
        eprintln!("{out}");
    }
}

/// The second dump (sky light, actors, profiles, animations) replayed in full through both
/// libraries, compared with each other and with Syndicate's screenshots (in the dump's parent
/// directory), then one ingredient changed at a time. A measurement, no verdict.
#[test]
fn syndicate_full_frame_against_chiaro() {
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
    eprintln!(
        "{} lights, sky {}, {} shapes, {} profiles, time {}",
        dump.lights.len(),
        dump.sky.is_some(),
        dump.shapes.len(),
        dump.profiles.len(),
        dump.time
    );
    for (name, api) in [("knorke", support::api()), ("chiaro", chiaro)] {
        for (i, p) in dump.profiles.iter().enumerate() {
            let mut own = ChiProfileShape::default();
            // SAFETY: writable struct.
            unsafe { (api.InitProfileShape)(&mut own, i as u32) };
            if own != *p {
                eprintln!("{name}: preset {i} differs from the dump: {own:?} vs {p:?}");
            }
        }
    }
    if let Some(parent) = dir.parent() {
        let k = screenshot_mean(&parent.join("screenshot_knorke_vulkan.bmp"));
        let c = screenshot_mean(&parent.join("screenshot_chiaro_vulkan.bmp"));
        if let (Some(k), Some(c)) = (k, c) {
            eprintln!(
                "screenshots: knorke {k:.1?} chiaro {c:.1?} (k/c {:.3})",
                ratio(k, c)
            );
        }
    }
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
    let fills_unshadowed = map(&|d| {
        if is_fill(d) {
            unshadow(d);
        }
    });
    let lamps_unshadowed = map(&|d| {
        if !is_fill(d) {
            unshadow(d);
        }
    });
    let no_fills: Vec<ChiLightDesc> = all.iter().filter(|d| !is_fill(d)).copied().collect();
    let only = |sky, shapes, animations| Extras {
        sky,
        shapes,
        animations,
    };
    let remapped = |remap: Remap| Grid {
        remap: Some(remap),
        ..FULL_GRID
    };
    let variants: [(&str, &Vec<ChiLightDesc>, Grid, Extras); 14] = [
        ("full", &all, FULL_GRID, ALL),
        (
            "street slab (2/1) on the ground",
            &all,
            remapped(|_, t, b, o| {
                if (t, b) == (2, 1) {
                    (t, 0, o)
                } else {
                    (t, b, o)
                }
            }),
            ALL,
        ),
        (
            "lamp housings (10/9) removed",
            &all,
            remapped(|_, t, b, o| {
                if (t, b) == (10, 9) {
                    (0, 0, o)
                } else {
                    (t, b, o)
                }
            }),
            ALL,
        ),
        (
            "slab on the ground, housings removed",
            &all,
            remapped(|_, t, b, o| match (t, b) {
                (2, 1) => (t, 0, o),
                (10, 9) => (0, 0, o),
                _ => (t, b, o),
            }),
            ALL,
        ),
        ("no shadows", &unshadowed, FULL_GRID, ALL),
        ("no sky", &all, FULL_GRID, only(false, true, true)),
        ("no shapes", &all, FULL_GRID, only(true, false, true)),
        ("no animations", &all, FULL_GRID, only(true, true, false)),
        ("plain (as the first dump)", &all, FULL_GRID, PLAIN),
        (
            "no cell_opacity",
            &all,
            grid_without(true, false, true),
            ALL,
        ),
        ("no edges", &all, grid_without(true, true, false), ALL),
        ("fills unshadowed", &fills_unshadowed, FULL_GRID, ALL),
        ("lamps unshadowed", &lamps_unshadowed, FULL_GRID, ALL),
        ("no fills", &no_fills, FULL_GRID, ALL),
    ];
    for (name, lights, grid, extras) in variants {
        eprintln!("{name}:");
        let k = render_full(support::api(), &device, &dump, lights, grid, extras);
        let c = render_full(chiaro, &device, &dump, lights, grid, extras);
        let tag = name;
        save(&format!("k_{tag}"), &k);
        save(&format!("c_{tag}"), &c);
        let (km, cm) = (mean_rgb(&k), mean_rgb(&c));
        let (at, d, kp, cp) = worst_pixel(&k, &c);
        eprintln!(
            "{name}: rgb knorke {km:.1?} chiaro {cm:.1?} (k/c {:.3}; with alpha {:.3}); worst {at:?} diff {d} knorke {kp:?} chiaro {cp:?}",
            ratio(km, cm),
            mean(&k) / mean(&c)
        );
    }
}
