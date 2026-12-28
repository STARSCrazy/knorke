//! Checks the committed test packs (`tests/data/test.*.kpak`) and, when they were built, the
//! packs of every crate with shaders (`target/shaders/<crate>.*.kpak`, from
//! `cargo xtask shaders`).
//!
//! The reflection contracts are ported from Chiaro tests/gpu/ShaderLibraryTests.cpp
//! (revision 9bc5b9b); they run against the built packs and skip when they are absent.

use std::path::PathBuf;

use knorke_gpu::ShaderPacks;
use knorke_gpu::kpak::{Reflection, ShaderFormat, ShaderPack, Stage};

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

#[test]
fn committed_test_packs_are_valid() {
    for format in ShaderFormat::ALL {
        let bytes = std::fs::read(data(&format.pack_file_name("test"))).unwrap();
        let pack = ShaderPack::parse(&bytes).unwrap();
        assert_eq!(pack.format(), format);
        let names: Vec<_> = pack.iter().map(|p| p.name).collect();
        assert_eq!(
            names,
            [
                "bloom_down.frag",
                "bloom_up.frag",
                "clear_height.frag",
                "fullscreen.vert"
            ]
        );
        let vert = pack.get("fullscreen.vert").unwrap();
        assert_eq!(vert.stage, Stage::Vertex);
        assert_eq!(vert.reflection, Reflection::default());
        assert_eq!(vert.entry_point, format.default_entry_point());
        let down = pack.get("bloom_down.frag").unwrap();
        assert_eq!(down.stage, Stage::Fragment);
        assert_eq!(
            (down.reflection.samplers, down.reflection.uniform_buffers),
            (1, 1)
        );
        if format == ShaderFormat::Spirv {
            assert_eq!(
                &vert.code[..4],
                &0x0723_0203u32.to_le_bytes(),
                "SPIR-V magic"
            );
        }
    }
}

/// The packs of every crate with shaders in `format`, or `None` with a skip note.
fn full_packs(format: ShaderFormat) -> Option<ShaderPacks> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/shaders");
    let mut packs = ShaderPacks::new();
    for name in [
        "knorke-gpu",
        "knorke-light2d",
        "knorke-post",
        "knorke-integration",
        "knorke-render3d",
    ] {
        let path = dir.join(format.pack_file_name(name));
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!(
                "skipped: {} missing (run `cargo xtask shaders`)",
                path.display()
            );
            return None;
        };
        packs.add(bytes).unwrap();
    }
    Some(packs)
}

fn r(samplers: u16, storage_buffers: u16, uniform_buffers: u16) -> Reflection {
    rt(samplers, 0, storage_buffers, uniform_buffers)
}

fn rt(
    samplers: u16,
    storage_textures: u16,
    storage_buffers: u16,
    uniform_buffers: u16,
) -> Reflection {
    Reflection {
        samplers,
        storage_textures,
        storage_buffers,
        uniform_buffers,
    }
}

#[test]
fn reflection_counts_match_the_shader_contracts() {
    let Some(pack) = full_packs(ShaderFormat::Spirv) else {
        return;
    };
    let get = |n: &str| pack.get(n).unwrap();
    let check = |n: &str, stage: Stage, want: Reflection| {
        let p = get(n);
        assert_eq!(p.stage, stage, "{n}");
        assert_eq!(p.reflection, want, "{n}");
    };
    use Stage::{Fragment as F, Vertex as V};
    check("fullscreen.vert", V, r(0, 0, 0));
    // scene, light buffer, glow buffer, material, specular/direction sums, surface buffer
    check("composite.frag", F, r(6, 0, 1));
    check("output.frag", F, r(3, 0, 1)); // HDR, overlay, bloom level 0
    // occlusion
    check("occluder.vert", V, r(0, 1, 1));
    check("occluder_height.vert", V, r(0, 2, 1));
    check("tile.vert", V, r(0, 0, 1));
    check("tile_height.frag", F, r(1, 0, 1));
    check("occlusion_mask_height.frag", F, r(1, 0, 1));
    check("solid_height.frag", F, r(0, 0, 0));
    check("rect.vert", V, r(0, 0, 1));
    check("clear_height.frag", F, r(0, 0, 0));
    // 3D scene (knorke-render3d): quads or vertices, material table; view and draw uniforms
    check("scene3d_grid.vert", V, r(0, 2, 2));
    check("scene3d_mesh.vert", V, r(0, 1, 2));
    check("scene3d_smooth.vert", V, r(0, 1, 2));
    check("scene3d_select.comp", Stage::Compute, r(0, 1, 1));
    // rest pose, joints; vertex count and first joint
    check("scene3d_skin.comp", Stage::Compute, r(0, 2, 1));
    // points of the hairs on the cards, posed cards; point count
    check("scene3d_hair.comp", Stage::Compute, r(0, 2, 1));
    // points of the hairs; view and draw uniforms
    check("scene3d_hair.vert", V, r(0, 1, 2));
    check("scene3d_shadow_hair.vert", V, r(0, 1, 2));
    // the probe's six pictures; its size
    check("scene3d_probe.comp", Stage::Compute, r(1, 0, 1));
    // sun shadow map, point shadow atlas; texture table, texel pool, sRGB decode table, probe;
    // draw (texture LOD), light and look uniforms
    check("scene3d_surface.frag", F, rt(0, 3, 4, 3));
    check("scene3d_smooth.frag", F, rt(0, 3, 4, 3));
    // what is rare: the lamps beyond the first 16 too
    check("scene3d_surface_rich.frag", F, rt(0, 3, 5, 3));
    check("scene3d_smooth_rich.frag", F, rt(0, 3, 5, 3));
    check("scene3d_bend.frag", F, rt(0, 3, 5, 3));
    check("scene3d_backdrop.vert", V, r(0, 0, 0));
    // the pool's three buffers and the layers; right, up, forward, projection, background; look
    check("scene3d_backdrop.frag", F, r(0, 4, 2));
    check("scene3d_particle.vert", V, r(0, 1, 2)); // particles; view, first particle
    check("scene3d_particle.frag", F, r(0, 3, 1)); // the pool's three buffers; look
    // transparency: as the surface, with the blend uniform (alpha, mode, texture LOD)
    check("scene3d_blend.frag", F, rt(0, 2, 4, 3));
    check("scene3d_particle_blend.frag", F, r(0, 3, 1));
    // look pass: picture and surface target; palette; pixel uniform
    check("scene3d_look.frag", F, rt(0, 2, 1, 1));
    // ambient occlusion: the depth buffer; for the shade the map too; their uniform
    check("scene3d_ambient_occlusion.frag", F, r(1, 0, 1));
    check("scene3d_ambient_shade.frag", F, r(2, 0, 1));
    // mist: the depth buffer, both shadow maps; mist, light and look uniforms; then depth and map
    check("scene3d_mist.frag", F, rt(1, 2, 0, 3));
    check("scene3d_mist_lay.frag", F, r(2, 0, 1));
    check("scene3d_sea_waves.frag", F, r(0, 0, 2));
    check("scene3d_sea_foam.frag", F, r(0, 0, 0));
    check("scene3d_sea_ground.frag", F, r(2, 0, 1));
    check("scene3d_sea_under.frag", F, r(2, 0, 4));
    check("scene3d_sea.vert", V, r(1, 0, 2));
    // the sky's table, its uniform and what tells of rare light too
    check("scene3d_sea.frag", F, rt(4, 2, 2, 4));
    check("scene3d_sky.frag", F, r(1, 0, 3));
    // the motion: picture and depth; with the maps of what moves by itself
    check("scene3d_motion.frag", F, r(2, 0, 1));
    check("scene3d_motion_own.frag", F, r(4, 0, 1));
    check("scene3d_ways.vert", V, r(0, 2, 2)); // vertices now and before; view, motion
    check("scene3d_ways.frag", F, r(1, 0, 1));
    check("scene3d_way_tiles.frag", F, r(1, 0, 1));
    // what flares in the lens: the picture, then maps
    check("scene3d_flare_bright.frag", F, r(1, 0, 1));
    check("scene3d_flare_spread.frag", F, r(1, 0, 1));
    check("scene3d_flare_glass.frag", F, r(1, 0, 1));
    // the lens: the picture; then depth, the metered brightness, the blurred front, the flare and the colour
    // table too
    check("scene3d_meter.frag", F, r(1, 0, 1));
    check("scene3d_near.frag", F, r(2, 0, 1));
    check("scene3d_lens.frag", F, r(5, 1, 1));
    // a smaller picture into a larger target: the picture
    check("scene3d_upscale.frag", F, r(1, 0, 1));
    check("scene3d_sharpen.frag", F, r(1, 0, 1));
    // smooth edges: the picture
    check("scene3d_edges.frag", F, r(1, 0, 0));
    // stains: their buffer and the view; the depth buffer too
    check("scene3d_stain.vert", V, r(0, 1, 1));
    check("scene3d_stain.frag", F, r(1, 1, 1));
    // what the next frame mirrors: picture and depth
    check("scene3d_mirror.frag", F, r(2, 0, 1));
    // shadow casters: quads or vertices, material table; sun box and draw uniforms
    check("scene3d_shadow_grid.vert", V, r(0, 2, 2));
    check("scene3d_shadow_mesh.vert", V, r(0, 1, 2));
    check("scene3d_shadow.frag", F, r(0, 3, 1)); // the pool's three buffers; stipple
    check("scene3d_shadow_clear.frag", F, r(0, 0, 0));
    // bloom
    for n in ["bloom_prefilter.frag", "bloom_down.frag", "bloom_up.frag"] {
        check(n, F, r(1, 0, 1));
    }
    // ambient zones
    check("ambient_zone.vert", V, r(0, 1, 1));
    for n in ["ambient_zone.frag", "ambient_zone_dual.frag"] {
        check(n, F, r(2, 0, 1));
    }
    for (plain, zones) in [
        ("composite.frag", "composite_zones.frag"),
        ("composite_medium.frag", "composite_medium_zones.frag"),
        (
            "composite_medium_nearest.frag",
            "composite_medium_nearest_zones.frag",
        ),
        ("medium_base.frag", "medium_base_zones.frag"),
    ] {
        let (p, z) = (get(plain), get(zones));
        assert_eq!(z.reflection.samplers, p.reflection.samplers + 1, "{zones}");
        let extra = u16::from(plain == "medium_base.frag");
        assert_eq!(
            z.reflection.uniform_buffers,
            p.reflection.uniform_buffers + extra
        );
        assert_eq!(z.reflection.storage_buffers, 0);
    }
    check("pattern_id.frag", F, r(0, 0, 0));
    check("tile_pattern_id.frag", F, r(1, 2, 1));
    // The mask is always drawn with heights: the plain mask programs are not shipped.
    for p in [
        "clear.frag",
        "solid.frag",
        "tile.frag",
        "occlusion_mask.frag",
    ] {
        assert!(pack.get(p).is_err(), "{p}");
    }
    // ADR 0019: the light rows replaced Chiaro's light programs, so none of them is shipped.
    let dropped = [
        "light.",
        "light_",
        "directional",
        "jfa_",
        "medium_polar",
        "medium_sun",
    ];
    // Only the 3D programs above read textures as storage; the 2D ones use samplers.
    for p in pack.iter().filter(|p| !p.name.starts_with("scene3d")) {
        assert_eq!(p.reflection.storage_textures, 0, "{}", p.name);
    }
    for p in pack.iter() {
        assert!(!dropped.iter().any(|d| p.name.starts_with(d)), "{}", p.name);
    }
}

#[test]
fn msl_blobs_use_the_main0_entry_point() {
    let Some(pack) = full_packs(ShaderFormat::Msl) else {
        return;
    };
    for p in pack.iter() {
        assert_eq!(p.entry_point, "main0");
        let text = std::str::from_utf8(p.code).unwrap();
        assert!(text.contains("main0("), "{}", p.name);
    }
}
