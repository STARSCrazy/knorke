//! The GPU passes (3D-2 C3, feature `gpu`): opaque grid chunks and meshes into the host's linear
//! HDR target, with a depth target of its own (reverse-Z, `GREATER`).
//!
//! Ownership (ADR 0002): the host owns device, command buffer and the colour target. Per frame:
//!
//! 1. [`Renderer3d::prepare`]: everything that can fail or allocate (depth target, pipelines,
//!    texel pool and material table, changed grid chunks and meshes written to upload buffers).
//! 2. [`Renderer3d::record`]: one copy pass with the uploads, one render pass with the draws in
//!    list order. Never submits, presents or reads back.
//!
//! Drawn: the backdrop (sky and background layers, a full-screen pass first), grids, meshes,
//! sprites and particles of the scene's emitters. Opaque ones in list order with depth written;
//! then the transparent ones (C6), depth tested but not written, sorted far to near per entry (a
//! grid quad, a sprite, a mesh, a particle; at equal depth in list order). The CPU sorts per
//! pixel instead, so intersecting transparent surfaces and large transparent meshes can differ.
//!
//! With `Options3d::lighting` the surfaces are lit by the scene's lights (3D-3 C1, forward): the
//! light table ([`FrameLight`]) is a fragment uniform, the surface programs add ambient, sun and
//! point lights per pixel as the CPU light does per sample, particles get one light value each,
//! additive surfaces stay unlit. A shadowing sun reads its shadow map (C2, `shadow.rs`), drawn
//! in a pass of its own before the scene, and only when its key changed: the box, the casters
//! (grid revisions, shadow-only quads, meshes, sprites) and the textures they resolve to.
//! Shadowing point lights (C3) read their six cube faces from one row each of the cube atlas;
//! a row is drawn again only when its key changed: the light's position and the casters within
//! its reach. Soft shadows and the stippled shadows of see-through casters (C4) follow the CPU:
//! the casters' alpha rides in their quads (or a mesh draw's uniform) into the shadow programs.
//! The look (C5, `look.rs`) is one uniform of every colour program: fog per fragment, sky
//! gradient and tint in the backdrop program, and the colour grade on every output (linear, so
//! the target's blend gives the CPU's graded pixel).
//!
//! The look pass (C6, `scene3d_look.frag`) does what the CPU does after shading: palette with
//! Bayer dither and outlines from depth jumps and normal creases. With either on, the scene
//! draws into a picture of its own (RGBA16F); with outlines the opaque draws write the face
//! normal and view depth into a second target, and the transparent draws follow in a pass
//! without it. The look pass then reads both and writes every pixel of the host's target once.

use std::cmp::Reverse;
use std::hash::{Hash, Hasher};
use std::iter::once;

mod after;
mod air;
mod ambient;
mod bend;
mod bounce;
mod clouds;
mod cover;
mod crowd;
mod effect;
mod flare;
mod hair;
mod kept;
mod lens;
mod memory;
mod mirror;
mod mist;
mod motion;
mod need;
#[cfg(feature = "virtual-geometry")]
mod occlusion;
mod photos;
mod picture;
mod probe;
mod relight;
mod sea;
mod skin;
mod stains;
#[cfg(feature = "virtual-geometry")]
pub(crate) mod stream;
mod swarm;
mod temporal;
mod upscale;
mod warm;

use knorke_gpu::sys::gpu::{
    SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ, SDL_GPU_COMPAREOP_ALWAYS, SDL_GPU_COMPAREOP_GREATER,
    SDL_GPU_COMPAREOP_LESS, SDL_GPU_TEXTUREFORMAT_D32_FLOAT,
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREFORMAT_R32_FLOAT,
    SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET, SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUBufferUsageFlags, SDL_GPUTextureFormat,
    SDL_GPUTextureUsageFlags, SDL_GPUViewport,
};
use knorke_gpu::{
    Bindings, Blend, BufferRef, ColorTarget, CommandBuffer, Cull, DepthState, DepthTarget, Gpu,
    Load, PipelineCache, PipelineRef, ProgramDesc, ProgramIndex, RenderPass, Samplers,
    SecondTarget, ShaderLibrary, ShaderPacks, StageBindings, Texture, TextureDesc, TextureRef,
    UploadBuffer,
};
use knorke_math::{Srgba8, Vec3, Vec3Ext, bytemuck};
use knorke_scene3d::Crowd;
use knorke_scene3d::backdrop::Layer;
use knorke_scene3d::blend::{BLEND_ADD, BLEND_ALPHA};
use knorke_scene3d::grid::GridMap;
use knorke_scene3d::light::{ConeShape, MAX_LIGHTS, SunBox, sun_box};
use knorke_scene3d::look::Look;
use knorke_scene3d::mesh::{Mesh, MeshDraw};
use knorke_scene3d::palette::Palette;
use knorke_scene3d::particles::{
    Emitted, PARTICLE_ADDITIVE, PARTICLE_BUDGET, Particle, particle_rect,
};
use knorke_scene3d::scene::{DrawItem, DrawList, Scene3d, SceneGrid};
use knorke_scene3d::sprite::{SPRITE_BILLBOARD, SPRITE_NO_SHADOW, Sprite};
use knorke_scene3d::view::View;
use knorke_types::{BitSet, Diagnostic, DiagnosticCode, Handle, HandleMap, Revision, StableHasher};

use crowd::{CrowdDraw, GpuCrowd};
pub use effect::{EffectId, RENDER3D_EFFECT};
use hair::HairCast;
pub use hair::RENDER3D_HAIR;
pub use memory::Memory3d;
pub use photos::Photos;
pub use skin::RENDER3D_POSE;
use swarm::{Flight, Flights};
pub use upscale::Upscaler;

use crate::backdrop::{BackLayer, back_layers};
use crate::grid_chunks::{CHUNK, GridChunks, GridQuad, NO_CAST, build_shadow, grid_quad};
use crate::inspect::{Inspect, Map};
use crate::light::{FrameLight, LightUniform, MOST_LEVELS, NEAR_BOXES, NO_LIGHT, unlit};
use crate::look::{
    AmbientOcclusion, Bounce, Exposure, Film, Flare, FlareUniform, Focus, Fog, FogUniform,
    LensUniform, LookUniform, Mist, MistUniform, OcclusionUniform, Outlines, PixelUniform,
    look_uniform, palette_table, pixel_uniform,
};
use crate::many::ManyLights;
use crate::material::{Material, materials};
use crate::pool::TexelPool;
use crate::shadow::{
    SunRows, billboard_caster, cone_rows, face_anchor, face_rows, sun_anchor, sun_anchor_at,
    sun_rows,
};
use crate::view::{ViewUniform, stand, view_uniform};
use knorke_scene3d::{Sea, Sky};

/// The shader packs [`Renderer3d::new`] needs, by file stem (`<stem>.<format>.kpak`, ADR 0014 §3).
pub const SHADER_PACKS: [&str; 1] = ["knorke-render3d"];

/// Format of the depth target.
pub const DEPTH_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_D32_FLOAT;

/// The target has no size, or `record` got another size than `prepare`.
pub const RENDER3D_INVALID_TARGET: DiagnosticCode =
    DiagnosticCode::new("knorke.render3d.frame.invalid_target");
/// `record` without a successful `prepare`, or a resource of the frame is gone.
pub const RENDER3D_NOT_PREPARED: DiagnosticCode =
    DiagnosticCode::new("knorke.render3d.frame.not_prepared");
/// `take_probe` got a picture size that is no power of two or too large, `take_light` more places
/// or `take_room` another room than there is room for.
pub const RENDER3D_PROBE_SIZE: DiagnosticCode = DiagnosticCode::new("knorke.render3d.probe.size");
/// A grid's quad cache is older than its map: `Scene3d::prepare` was not called after a change.
pub const RENDER3D_STALE_GRID: DiagnosticCode = DiagnosticCode::new("knorke.render3d.grid.stale");

const GRID: ProgramIndex = 0;
const MESH_CULL: ProgramIndex = 1;
const MESH: ProgramIndex = 2;
/// Grid quads seen from both sides: sprites.
const QUADS: ProgramIndex = 3;
const BACKDROP: ProgramIndex = 4;
const PARTICLES: ProgramIndex = 5;
/// `MESH_CULL` and `MESH` for meshes with a normal per vertex (C13).
const SMOOTH_CULL: ProgramIndex = 6;
const SMOOTH: ProgramIndex = 7;
const HAIR: ProgramIndex = 8;
/// Transparent programs: `+ 2` with back faces culled, `+ 1` additive (see [`blended`]).
const BLEND_QUADS: ProgramIndex = 9;
const BLEND_MESH: ProgramIndex = 13;
/// `+ 1` additive.
const BLEND_PARTICLES: ProgramIndex = 17;
/// Into the sun shadow map: grid quads (chunks, shadow-only quads, sprite casters), meshes.
const SHADOW_QUADS: ProgramIndex = 19;
const SHADOW_MESH: ProgramIndex = 20;
/// Clears one row of the cube atlas.
const SHADOW_CLEAR: ProgramIndex = 21;
const SHADOW_HAIR: ProgramIndex = 22;
/// `program + NORMALS`: the opaque programs `GRID..=HAIR` with the second target the
/// outlines read (3D-3 C6).
const NORMALS: ProgramIndex = 23;
/// The look pass: palette, dither and outlines into the host's target.
const LOOK: ProgramIndex = 32;
/// Ambient occlusion (C10): what each pixel is open to, then its shade over the picture.
const OCCLUSION: ProgramIndex = 33;
const SHADE: ProgramIndex = 34;
/// Mist: walked through the light, then laid over the picture.
const MIST: ProgramIndex = 35;
const MIST_LAY: ProgramIndex = 36;
/// The lens: how bright the picture is, then the picture through it.
const METER: ProgramIndex = 37;
const LENS: ProgramIndex = 38;
/// The picture the next frame's smooth surfaces mirror.
const MIRROR: ProgramIndex = 39;
/// The scene's stains over the opaque picture.
const STAIN: ProgramIndex = 40;
/// Sea and sky: the waves' tiles, the foam's pattern, what shows through the water, the surface,
/// sun and clouds.
const SEA_WAVES: ProgramIndex = 41;
const SEA_FOAM: ProgramIndex = 42;
const SEA_GROUND: ProgramIndex = 43;
const SEA: ProgramIndex = 44;
const SKY: ProgramIndex = 45;
/// The water between an eye under it and what stands there.
const SEA_UNDER: ProgramIndex = 46;
/// Smooth edges in the finished picture.
const EDGES: ProgramIndex = 47;
/// What is before the thing in focus, blurred.
const NEAR: ProgramIndex = 48;
/// What flares in the lens: the bright light, spread, then what the glass makes of it.
const FLARE_BRIGHT: ProgramIndex = 49;
const FLARE_SPREAD: ProgramIndex = 50;
const FLARE_GLASS: ProgramIndex = 51;
/// The motion since the last frame; [`MOTION_OWN`] where something moves by itself too.
const MOTION: ProgramIndex = 52;
/// A mesh at many places: `+ 1` seen from both sides, `+ 2` with a normal per vertex, and
/// `+ CROWD_NORMALS` with the outlines' second target.
const CROWD: ProgramIndex = 53;
const CROWD_NORMALS: ProgramIndex = 4;
const SHADOW_CROWD: ProgramIndex = 61;
/// Particles by the time alone and bands through points, `+ 1` additive.
const SWARM: ProgramIndex = 62;
const RIBBON: ProgramIndex = 64;
/// The depth of the opaque picture for those two.
const DEPTH_COPY: ProgramIndex = 66;
/// The air: its table of the whole sky, the sky and what lies before distant things.
const AIR_TABLE: ProgramIndex = 75;
const AIR: ProgramIndex = 76;
const HAZE: ProgramIndex = 77;
/// The sky as a picture.
const SKY_PICTURE: ProgramIndex = 78;
/// Clouds with a body: their pattern, and the walk through them.
const CLOUD_NOISE: ProgramIndex = 79;
const CLOUDS: ProgramIndex = 80;
/// `MIST_LAY` for what has edges.
const SMOOTH_LAY: ProgramIndex = 81;
/// `MIST` with banks of fog in it.
const FOGS: ProgramIndex = 82;
/// `MIST_LAY` for clouds.
const CLOUD_LAY: ProgramIndex = 83;
/// Glass that bends what is behind it, `+ 1` with back faces culled; it knows all that [`RICH`] does.
const BEND: ProgramIndex = 84;
/// How far each pixel of what moves by itself goes, the longest such way of each tile, and [`MOTION`] with both.
const WAYS: ProgramIndex = 86;
const WAY_TILES: ProgramIndex = 87;
const MOTION_OWN: ProgramIndex = 88;
/// Many frames to one picture: the samples gathered, the ways as large as the full picture, and
/// the picture sharpened.
const TEMPORAL: ProgramIndex = 89;
const TEMPORAL_WAYS: ProgramIndex = 90;
const SHARPEN: ProgramIndex = 91;
/// `SHADOW_QUADS`, `SHADOW_MESH`, `SHADOW_HAIR` and `SHADOW_CROWD` into maps that are kept, then what empties a part of one.
const KEPT: ProgramIndex = 92;
const KEPT_CLEAR: ProgramIndex = KEPT + 4;
/// Programs in all.
const COUNT: usize = 97;
/// `program + RICH`: a program again that also knows what is rare ([`rich`]): panels, masks, the lamps beyond the first
/// 16, textures with extras (`pool.rs`) and rooms. Only frames with one of them pay for that.
const RICH: ProgramIndex = COUNT;
/// `program + PHOTOS`: once more, and it also reads photos from hardware textures ([`photo`]), for frames with some.
const PHOTOS: ProgramIndex = 2 * COUNT;

/// `SMOOTH_CULL` and `SMOOTH` for a texture that mixes others, and `+ LAYERED_NORMALS` with the outlines' second target.
const LAYERED: ProgramIndex = 67;
const LAYERED_NORMALS: ProgramIndex = 2;
/// Contact shadows, and the opaque picture with less light: what is left of it, then the fog's
/// share of what went.
const CONTACT: ProgramIndex = 71;
const RELIGHT: ProgramIndex = 72;
const RELIGHT_FOG: ProgramIndex = 73;
/// The light surfaces send on to others.
const BOUNCE: ProgramIndex = 74;

const fn bends(p: ProgramIndex) -> bool {
    p == BEND || p == BEND + 1
}

/// Format of the second target of the opaque programs with outlines or less light: face normal and view depth
/// in full floats, as the CPU's G-buffer compares them.
const SURFACE_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT;
/// Format of the picture the scene draws into before the look pass: the linear HDR target's.
const PICTURE_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT;

/// Format of the sun shadow map and the cube atlas: linear depth along the light's axis (3D-3 E2).
pub const SHADOW_FORMAT: SDL_GPUTextureFormat = SDL_GPU_TEXTUREFORMAT_R32_FLOAT;

/// The shadow programs: nearest caster by the depth test, no culling (the CPU's shadow raster
/// draws both sides).
const fn shadow(vertex: &'static str) -> ProgramDesc {
    ProgramDesc {
        cull: Cull::None,
        depth: Some(DepthState {
            format: DEPTH_FORMAT,
            compare: SDL_GPU_COMPAREOP_LESS,
            write: true,
        }),
        ..ProgramDesc::new(vertex, "scene3d_shadow.frag", Blend::Opaque)
    }
}

const DEPTH: Option<DepthState> = Some(DepthState {
    format: DEPTH_FORMAT,
    compare: SDL_GPU_COMPAREOP_GREATER,
    write: true,
});

/// A transparent program: depth tested, not written. Additive adds the shader's (already
/// alpha-weighted) colour, alpha mode mixes by the shader's alpha; neither writes the target's
/// alpha.
const fn blended(
    vertex: &'static str,
    fragment: &'static str,
    cull: bool,
    add: bool,
) -> ProgramDesc {
    ProgramDesc {
        cull: if cull { Cull::Front } else { Cull::None },
        depth: Some(DepthState {
            format: DEPTH_FORMAT,
            compare: SDL_GPU_COMPAREOP_GREATER,
            write: false,
        }),
        ..ProgramDesc::new(
            vertex,
            fragment,
            if add {
                Blend::AdditiveRgb
            } else {
                Blend::AlphaRgb
            },
        )
    }
}

/// The CPU's front faces are clockwise on screen, the GPU's counter-clockwise: culling the CPU's
/// back faces is `Cull::Front` here.
const SCENE_PROGRAMS: [ProgramDesc; NORMALS] = [
    ProgramDesc {
        cull: Cull::Front,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_grid.vert", "scene3d_surface.frag", Blend::Opaque)
    },
    ProgramDesc {
        cull: Cull::Front,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_mesh.vert", "scene3d_surface.frag", Blend::Opaque)
    },
    ProgramDesc {
        cull: Cull::None,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_mesh.vert", "scene3d_surface.frag", Blend::Opaque)
    },
    ProgramDesc {
        cull: Cull::None,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_grid.vert", "scene3d_surface.frag", Blend::Opaque)
    },
    // behind everything: no depth test, no depth written
    ProgramDesc {
        cull: Cull::None,
        depth: Some(DepthState {
            format: DEPTH_FORMAT,
            compare: SDL_GPU_COMPAREOP_ALWAYS,
            write: false,
        }),
        ..ProgramDesc::new(
            "scene3d_backdrop.vert",
            "scene3d_backdrop.frag",
            Blend::Opaque,
        )
    },
    ProgramDesc {
        cull: Cull::None,
        depth: DEPTH,
        ..ProgramDesc::new(
            "scene3d_particle.vert",
            "scene3d_particle.frag",
            Blend::Opaque,
        )
    },
    ProgramDesc {
        cull: Cull::Front,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_smooth.vert", "scene3d_smooth.frag", Blend::Opaque)
    },
    ProgramDesc {
        cull: Cull::None,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_smooth.vert", "scene3d_smooth.frag", Blend::Opaque)
    },
    ProgramDesc {
        cull: Cull::None,
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_hair.vert", "scene3d_smooth.frag", Blend::Opaque)
    },
    blended("scene3d_grid.vert", "scene3d_blend.frag", false, false),
    blended("scene3d_grid.vert", "scene3d_blend.frag", false, true),
    blended("scene3d_grid.vert", "scene3d_blend.frag", true, false),
    blended("scene3d_grid.vert", "scene3d_blend.frag", true, true),
    blended("scene3d_mesh.vert", "scene3d_blend.frag", false, false),
    blended("scene3d_mesh.vert", "scene3d_blend.frag", false, true),
    blended("scene3d_mesh.vert", "scene3d_blend.frag", true, false),
    blended("scene3d_mesh.vert", "scene3d_blend.frag", true, true),
    blended(
        "scene3d_particle.vert",
        "scene3d_particle_blend.frag",
        false,
        false,
    ),
    blended(
        "scene3d_particle.vert",
        "scene3d_particle_blend.frag",
        false,
        true,
    ),
    shadow("scene3d_shadow_grid.vert"),
    shadow("scene3d_shadow_mesh.vert"),
    // over one atlas row, under the casters: depth neither tested nor written
    ProgramDesc {
        cull: Cull::None,
        depth: Some(DepthState {
            format: DEPTH_FORMAT,
            compare: SDL_GPU_COMPAREOP_ALWAYS,
            write: false,
        }),
        ..ProgramDesc::new(
            "scene3d_backdrop.vert",
            "scene3d_shadow_clear.frag",
            Blend::Opaque,
        )
    },
    shadow("scene3d_shadow_hair.vert"),
];

/// What the outlines read.
const NORMAL_TARGET: Option<SecondTarget> = Some(SecondTarget {
    format: SURFACE_FORMAT,
    blend: Blend::Opaque,
});

/// The look pass: every pixel once, no depth.
const LOOK_PROGRAM: ProgramDesc =
    ProgramDesc::new("scene3d_backdrop.vert", "scene3d_look.frag", Blend::Opaque);

/// The fragment shader for [`RICH`] in place of `fragment`, if that is lit.
const fn rich(fragment: &str) -> Option<&'static str> {
    match fragment.as_bytes() {
        b"scene3d_surface.frag" => Some("scene3d_surface_rich.frag"),
        b"scene3d_smooth.frag" => Some("scene3d_smooth_rich.frag"),
        b"scene3d_blend.frag" => Some("scene3d_blend_rich.frag"),
        b"scene3d_mist.frag" => Some("scene3d_mist_rich.frag"),
        b"scene3d_fogs.frag" => Some("scene3d_fogs_rich.frag"),
        b"scene3d_crowd.frag" => Some("scene3d_crowd_rich.frag"),
        b"scene3d_crowd_smooth.frag" => Some("scene3d_crowd_smooth_rich.frag"),
        b"scene3d_layers.frag" => Some("scene3d_layers_rich.frag"),
        _ => None,
    }
}

/// The fragment shader for [`PHOTOS`] in place of the one for [`RICH`]. See-through surfaces, whose order by depth
/// would change the program too often for so many samplers, have none ([`photos::by_program`]).
const fn photo(rich: &str) -> Option<&'static str> {
    match rich.as_bytes() {
        b"scene3d_surface_rich.frag" => Some("scene3d_surface_photo.frag"),
        b"scene3d_smooth_rich.frag" => Some("scene3d_smooth_photo.frag"),
        b"scene3d_crowd_rich.frag" => Some("scene3d_crowd_photo.frag"),
        b"scene3d_crowd_smooth_rich.frag" => Some("scene3d_crowd_smooth_photo.frag"),
        b"scene3d_layers_rich.frag" => Some("scene3d_layers_photo.frag"),
        _ => None,
    }
}

/// The program of an opaque mesh.
const fn mesh_program(layered: bool, smooth: bool, cull: bool) -> ProgramIndex {
    match (layered, smooth, cull) {
        (true, _, true) => LAYERED,
        (true, _, false) => LAYERED + 1,
        (false, false, true) => MESH_CULL,
        (false, false, false) => MESH,
        (false, true, true) => SMOOTH_CULL,
        (false, true, false) => SMOOTH,
    }
}

/// The scene programs, the opaque ones again with a second target, the look pass
/// and the passes of ambient occlusion, mist, lens, mirror, stains, sea and sky, those over the
/// finished picture, the crowds, swarms and ribbons, the mixed textures, less light, air, clouds
/// and fog; then all of them once more for [`RICH`] and for [`PHOTOS`].
static PROGRAMS: [ProgramDesc; 3 * COUNT] = {
    let mut all = [LOOK_PROGRAM; 3 * COUNT];
    let mut i = 0;
    while i < LOOK {
        all[i] = if i < NORMALS {
            SCENE_PROGRAMS[i]
        } else {
            ProgramDesc {
                second: NORMAL_TARGET,
                ..SCENE_PROGRAMS[i - NORMALS]
            }
        };
        i += 1;
    }
    all[OCCLUSION] = ProgramDesc::new(
        "scene3d_backdrop.vert",
        "scene3d_ambient_occlusion.frag",
        Blend::Opaque,
    );
    // the shade's colour over the picture by its alpha
    all[SHADE] = ProgramDesc::new(
        "scene3d_backdrop.vert",
        "scene3d_ambient_shade.frag",
        Blend::AlphaRgb,
    );
    all[MIST] = ProgramDesc::new("scene3d_backdrop.vert", "scene3d_mist.frag", Blend::Opaque);
    // the brightness of before by what its alpha leaves
    all[METER] = ProgramDesc::new(
        "scene3d_backdrop.vert",
        "scene3d_meter.frag",
        Blend::AlphaRgb,
    );
    all[LENS] = ProgramDesc::new("scene3d_backdrop.vert", "scene3d_lens.frag", Blend::Opaque);
    all[STAIN] = ProgramDesc::new(
        "scene3d_stain.vert",
        "scene3d_stain.frag",
        Blend::MultiplyRgb,
    );
    all[MIRROR] = ProgramDesc::new(
        "scene3d_backdrop.vert",
        "scene3d_mirror.frag",
        Blend::Opaque,
    );
    all[MIST_LAY] = ProgramDesc::new(
        "scene3d_backdrop.vert",
        "scene3d_mist_lay.frag",
        Blend::AlphaRgb,
    );
    let full = "scene3d_backdrop.vert";
    all[SEA_WAVES] = ProgramDesc::new(full, "scene3d_sea_waves.frag", Blend::Opaque);
    all[SEA_FOAM] = ProgramDesc::new(full, "scene3d_sea_foam.frag", Blend::Opaque);
    all[SEA_GROUND] = ProgramDesc::new(full, "scene3d_sea_ground.frag", Blend::Opaque);
    all[SEA_UNDER] = ProgramDesc::new(full, "scene3d_sea_under.frag", Blend::Opaque);
    all[CONTACT] = ProgramDesc::new(full, "scene3d_contact.frag", Blend::Opaque);
    all[RELIGHT] = ProgramDesc::new(full, "scene3d_relight.frag", Blend::MultiplyRgb);
    all[RELIGHT_FOG] = ProgramDesc::new(full, "scene3d_relight.frag", Blend::AdditiveRgb);
    all[BOUNCE] = ProgramDesc::new(full, "scene3d_bounce.frag", Blend::Opaque);
    all[SKY] = ProgramDesc::new(full, "scene3d_sky.frag", Blend::Opaque);
    all[AIR_TABLE] = ProgramDesc::new(full, "scene3d_air_table.frag", Blend::Opaque);
    all[AIR] = ProgramDesc::new(full, "scene3d_air.frag", Blend::AlphaRgb);
    all[HAZE] = ProgramDesc::new(full, "scene3d_haze.frag", Blend::AlphaRgb);
    all[SKY_PICTURE] = ProgramDesc::new(full, "scene3d_sky_picture.frag", Blend::Opaque);
    all[CLOUD_NOISE] = ProgramDesc::new(full, "scene3d_cloud_noise.frag", Blend::Opaque);
    all[SMOOTH_LAY] = ProgramDesc::new(full, "scene3d_smooth_lay.frag", Blend::AlphaRgb);
    all[CLOUD_LAY] = ProgramDesc::new(full, "scene3d_cloud_lay.frag", Blend::AlphaRgb);
    all[CLOUDS] = ProgramDesc::new(full, "scene3d_clouds.frag", Blend::Opaque);
    all[FOGS] = ProgramDesc::new(full, "scene3d_fogs.frag", Blend::Opaque);
    all[SEA] = ProgramDesc {
        depth: DEPTH,
        ..ProgramDesc::new("scene3d_sea.vert", "scene3d_sea.frag", Blend::Opaque)
    };
    all[EDGES] = ProgramDesc::new(full, "scene3d_edges.frag", Blend::Opaque);
    all[NEAR] = ProgramDesc::new(full, "scene3d_near.frag", Blend::Opaque);
    all[FLARE_BRIGHT] = ProgramDesc::new(full, "scene3d_flare_bright.frag", Blend::Opaque);
    all[FLARE_SPREAD] = ProgramDesc::new(full, "scene3d_flare_spread.frag", Blend::Opaque);
    all[FLARE_GLASS] = ProgramDesc::new(full, "scene3d_flare_glass.frag", Blend::Opaque);
    all[MOTION] = ProgramDesc::new(full, "scene3d_motion.frag", Blend::Opaque);
    all[WAYS] = ProgramDesc::new("scene3d_ways.vert", "scene3d_ways.frag", Blend::Opaque);
    all[WAY_TILES] = ProgramDesc::new(full, "scene3d_way_tiles.frag", Blend::Opaque);
    all[MOTION_OWN] = ProgramDesc::new(full, "scene3d_motion_own.frag", Blend::Opaque);
    all[TEMPORAL] = ProgramDesc {
        second: temporal::DEEP_TARGET,
        ..ProgramDesc::new(full, "scene3d_temporal.frag", Blend::Opaque)
    };
    all[TEMPORAL_WAYS] = ProgramDesc::new(full, "scene3d_temporal_ways.frag", Blend::Opaque);
    all[SHARPEN] = ProgramDesc::new(full, "scene3d_sharpen.frag", Blend::Opaque);
    let mut cull = 0;
    while cull < 2 {
        // only its nearest face, which shows what is behind the whole of it
        all[BEND + cull] = ProgramDesc {
            depth: DEPTH,
            ..blended("scene3d_smooth.vert", "scene3d_bend.frag", cull == 1, false)
        };
        cull += 1;
    }
    let mut i = 0;
    while i < 2 * CROWD_NORMALS {
        let (vertex, fragment) = if i & 2 == 0 {
            ("scene3d_crowd.vert", "scene3d_crowd.frag")
        } else {
            ("scene3d_crowd_smooth.vert", "scene3d_crowd_smooth.frag")
        };
        all[CROWD + i] = ProgramDesc {
            cull: if i & 1 == 0 { Cull::Front } else { Cull::None },
            depth: DEPTH,
            second: if i < CROWD_NORMALS {
                None
            } else {
                NORMAL_TARGET
            },
            ..ProgramDesc::new(vertex, fragment, Blend::Opaque)
        };
        i += 1;
    }
    all[SHADOW_CROWD] = shadow("scene3d_shadow_crowd.vert");
    let casters = [SHADOW_QUADS, SHADOW_MESH, SHADOW_HAIR, SHADOW_CROWD];
    let mut i = 0;
    while i < casters.len() {
        all[KEPT + i] = ProgramDesc {
            depth: None,
            blend: Blend::Min,
            ..all[casters[i]]
        };
        i += 1;
    }
    all[KEPT_CLEAR] = ProgramDesc {
        depth: None,
        ..all[SHADOW_CLEAR]
    };
    let (swarm, ribbon) = ("scene3d_swarm.vert", "scene3d_ribbon.vert");
    all[SWARM] = blended(swarm, "scene3d_swarm.frag", false, false);
    all[SWARM + 1] = blended(swarm, "scene3d_swarm.frag", false, true);
    all[RIBBON] = blended(ribbon, "scene3d_swarm.frag", false, false);
    all[RIBBON + 1] = blended(ribbon, "scene3d_swarm.frag", false, true);
    all[DEPTH_COPY] = ProgramDesc::new(full, "scene3d_depth.frag", Blend::Opaque);
    let mut i = 0;
    while i < 2 * LAYERED_NORMALS {
        all[LAYERED + i] = ProgramDesc {
            fragment: "scene3d_layers.frag",
            ..all[SMOOTH_CULL + i % 2 + if i < LAYERED_NORMALS { 0 } else { NORMALS }]
        };
        i += 1;
    }
    let mut i = 0;
    while i < RICH {
        all[RICH + i] = all[i];
        if let Some(fragment) = rich(all[i].fragment) {
            all[RICH + i].fragment = fragment;
        }
        all[PHOTOS + i] = all[RICH + i];
        if let Some(fragment) = photo(all[RICH + i].fragment) {
            all[PHOTOS + i].fragment = fragment;
        }
        i += 1;
    }
    all
};

/// `Some(additive)` for a mode the CPU blends (`Blend::new`: BLEND_ALPHA or BLEND_ADD); any other
/// mode draws opaque.
fn blend_mode(mode: i32) -> Option<bool> {
    match mode {
        BLEND_ALPHA => Some(false),
        BLEND_ADD => Some(true),
        _ => None,
    }
}

/// Adds a transparent entry at view depth `depth`; its place in the list breaks depth ties.
fn push_glass(glass: &mut Vec<Glass>, depth: f32, what: GlassKind) {
    let seq = glass.len() as u32;
    glass.push(Glass { depth, seq, what });
}

/// Mean of a quad's four corners.
fn quad_centre(q: &GridQuad) -> Vec3 {
    let c = |i: usize| Vec3::new(q[i][0], q[i][1], q[i][2]);
    (c(0) + c(1) + c(2) + c(3)) * 0.25
}

/// Per-frame settings of the GPU renderer (the CPU renderer's `Options` the GPU has so far).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options3d {
    /// Colour where nothing is drawn; alpha is ignored.
    pub background: Srgba8,
    /// Grid columns farther than this (world units) are skipped; 0 = no limit.
    pub draw_distance: f32,
    /// Far surfaces take the textures' smaller levels, picked as the CPU picks them. The levels
    /// come from the scene: the CPU's `contour_falloff` is applied to its textures by the host
    /// (`Textures::set_contour_falloff`), as the CPU renderer's `prepare_textures`.
    pub texture_lod: bool,
    /// > 0 picks smaller levels earlier (softer), < 0 later.
    pub lod_bias: f32,
    /// Between two levels an ordered dither picks the farther one for a growing share of the
    /// pixels; false = nearest level.
    pub lod_dither: bool,
    /// One level per grid face or sprite (clamped faces only) instead of per pixel.
    pub face_lod: bool,
    /// Light the surfaces by the scene's lights (`Scene3d::lights`), the sun and the point lights
    /// with their shadows; off = the unlit picture (texel times draw light).
    pub lighting: bool,
    /// With `lighting`: light from sky, horizon and ground in place of the ambient light, and
    /// their mirror image on textures with a surface. `None` = the ambient light, as the CPU.
    pub environment: Option<crate::light::Environment>,
    /// With `lighting`: light from the pictures [`Renderer3d::take_probe`] took of the scene,
    /// in place of ambient light and environment. `None`, or no pictures taken yet = without.
    pub probe: Option<crate::light::Probe>,
    /// With `lighting`: light is not cut off at white, on no surface and in no picture of the probe.
    /// For hosts that bring the picture into a screen's range themselves, as
    /// `knorke-post` does with its tone curve: a sunlit wall then keeps its colour and lights the
    /// room as brightly as it should. Particles still end at white.
    pub open_light: bool,
    /// Light steps (toon look); 0 = smooth light.
    pub light_levels: u32,
    /// Sun shadow map size in texels (the CPU's `shadow_res`).
    pub shadow_res: u32,
    /// Half-size of the sun shadow box around the eye in world units; the host sets it as the
    /// CPU renderer's `shadow_half` (shadow size, else draw distance, else 32). Grid columns
    /// this near cast shadows beyond the draw distance too.
    pub shadow_half: f32,
    /// Half-size of a second sun shadow box right before the eye, with a map of its own of
    /// `shadow_res`: fine shadows on what is near, whatever `shadow_half` is. Costs a second
    /// drawing of the casters; 0 = none. The CPU has no such box. Over its outer tenth its shadow
    /// passes into that of the next wider box.
    pub shadow_near: f32,
    /// With `shadow_near`: how many finer boxes there are in all, 1 to 3, each the same factor
    /// wider than the last on the way to `shadow_half`, so that the shadows coarsen evenly into
    /// the distance. Each has a map of its own and draws the casters once more. Single hairs cast
    /// into the finest only.
    pub shadow_cascades: u8,
    /// Shadows of the sun as fine near the eye as far away: so many boxes, 2 to 8, around the eye, the widest
    /// `shadow_half` and each of the others half as wide as the next, in place of those of `shadow_near`. Each has a
    /// map of `shadow_res`, which is kept: what stands is drawn once, and where the eye goes only the strips that come
    /// into a box. What moves is drawn into each box it lies in every frame, over a copy of the maps, which takes as
    /// much memory again from the first thing that moves on. 0 = off.
    ///
    /// A thing counts as standing after eight frames in which it looked the same. A mesh in the wind and a posed one
    /// that moves never do. With 2048 texels a box spans about as many pixels of a full HD picture as it has texels.
    pub shadow_levels: u8,
    /// Beyond the 16 lamps nearest to the eye up to 1008 more shine, without shadows and only on
    /// surfaces, not on particles or in mist. A pixel asks only the lamps around it. With 16
    /// lamps or fewer it costs nothing.
    pub many_lights: bool,
    /// Shadow bias in world units; the slope term is 2x this scaled by 1 - n.l (the CPU's
    /// `shadow_bias`).
    pub shadow_bias: f32,
    /// Point light shadow cube face size in texels (the CPU's `point_shadow_res`); a light with
    /// a cone has one map of this size. `PointLight::shadow_res` takes its place for one light.
    pub point_shadow_res: u32,
    /// Width of the sun's soft shadow edges in world units, a stepped penumbra; 0 = hard (the
    /// CPU's `shadow_soft`).
    pub shadow_soft: f32,
    /// The same for point light shadows (the CPU's `point_shadow_soft`).
    pub point_shadow_soft: f32,
    /// The edges of shadows are as wide as they are by nature: sharp at the foot of a post, the softer the farther
    /// away what casts them stands. The number is how wide the sun stands in the sky, in degrees; the real one is
    /// 0.53 wide. It takes the place of `shadow_soft`, and of `point_shadow_soft` for lamps with a
    /// `PointLight::bulb`, which is the radius of what glows. `shadow_bias` has no part in these shadows.
    ///
    /// No edge gets narrower than about two texels of its map. What stands more than 100 units away counts as that
    /// far, and in a lamp's light what stands nearer to it than a quarter of the way counts as there. Mist, the sea,
    /// particles and billboards keep the hard shadow. `None` = the old edges.
    pub penumbra: Option<f32>,
    /// See-through casters (alpha blended sprites, meshes and grid glass) cast a stippled shadow
    /// by their alpha; false = none (the CPU's `shadow_stipple`).
    pub shadow_stipple: bool,
    /// Distance fog (the CPU's `fog_start`, `fog_end`, `fog_min`, `fog_color`), lit or not.
    pub fog: Fog,
    /// Sky gradient and colour grade, as the CPU renderer's `look()`.
    pub look: Look,
    /// Legacy directional shading by the face normal, unlit only: the direction the light
    /// travels (the CPU's `sun_dir`).
    pub sun_dir: [f32; 3],
    /// Its strength 0..1, 0 = off (the CPU's `sun_strength`).
    pub sun_strength: f32,
    /// Reduce the colours to [`Frame3d::palette`] (the CPU's `quantize`); without a palette off.
    pub quantize: bool,
    /// Bayer dithering before the palette reduction (the CPU's `dither`).
    pub dither: bool,
    /// Dither strength in colour steps (0..255, the CPU's `dither_strength`).
    pub dither_strength: f32,
    /// Outlines from depth jumps and normal creases (the CPU's `outlines` and `outline_*`).
    pub outlines: Option<Outlines>,
    /// Smooth textures with holes (hair, lashes, leaves) cover of each 2 x 2 pixels as many as
    /// their alpha says, in place of all or none: for hosts that shrink the picture to half its
    /// width and height, where it gives soft edges. At full size it shows as a fine pattern.
    pub soft_cutouts: bool,
    /// Shade in creases, corners and under things, from the frame's depth (3D-3 C10); `None` =
    /// off. Lit or not, over the opaque draws only.
    pub ambient_occlusion: Option<AmbientOcclusion>,
    /// With `lighting`: fine shadows right where things touch, which the shadow maps miss, from
    /// the frame's depth: the foot of a chair, a pebble, the nose. A surface looks this many
    /// world units (0.3 = a hand) towards the sun and the lamp that is the strongest there; the
    /// shadow fades out over the last third. They take only the light of those two, and only
    /// where the shadow maps let it by. What the picture does not show casts none, nor does what
    /// stands more than half as far before the way to the light. `None` = off.
    pub contact_shadows: Option<f32>,
    /// With `lighting`: surfaces light others near them with their own colour, as far as the
    /// picture shows both; `None` = off.
    pub bounce: Option<Bounce>,
    /// With `lighting`: mist that shows the beams of sun and lamps; `None` = clear air.
    pub mist: Option<Mist>,
    /// With `lighting`: water to the horizon; `None` = no sea.
    pub sea: Option<Sea>,
    /// With `lighting`: the sun's disc and clouds over background and gradient; `None` = neither.
    /// They cover the backdrop's layers.
    pub sky: Option<Sky>,
    /// Brightness that follows the picture; `None` = as it is.
    pub exposure: Option<Exposure>,
    /// Blur of what is far behind or close before the eye; `None` = all sharp.
    pub focus: Option<Focus>,
    /// Dark corners, grain and coloured edges; `None` = none of them.
    pub film: Option<Film>,
    /// Glow, ghosts and ring that bright light leaves in the lens; `None` = clean glass.
    pub flare: Option<Flare>,
    /// Blur along the way things go in the picture, by the camera's motion and their own: the share
    /// of the time between two frames the shutter is open, 0 = none, 0.5 = as film. A thing that
    /// keeps up with the camera stays sharp. By itself moves an opaque [`MeshDraw`] whose mesh got
    /// other vertices or another pose since the last frame, and as many; its last ones are kept for
    /// that. Crowds, swarms, single hairs, sprites, grids and see-through things count as standing in
    /// the world. A cut of the camera to another place blurs nothing.
    pub motion_blur: f32,
    /// Edges of the finished picture without steps, found by their brightness; textures lose a
    /// trace of their finest detail. Not with a palette (`quantize`), and the lines of `outlines`
    /// stay hard too.
    pub smooth_edges: bool,
    /// Gathers the picture from many frames (Unreal: Temporal Super Resolution): smooth edges, calm
    /// textures, and thin things that do not flicker. The scene is drawn at this share of the
    /// target's width and height, 0.5 to 1, each frame shifted by a part of a pixel; the picture
    /// has the target's full size and nearly its detail after some eight frames at 1, thirty at 0.5.
    /// The share may change from frame to frame, [`DynamicResolution`](crate::DynamicResolution)
    /// picks one. In place of `smooth_edges`; not with a palette (`quantize`) or `outlines`, which
    /// are about hard pixels.
    ///
    /// The picture needs frames to follow each other: draw one per frame shown, with the
    /// scene's own view. What the camera's motion moves and a [`MeshDraw`] with new vertices or pose
    /// is found again in the last picture. Crowds, swarms, hairs, sprites, particles and
    /// see-through things are not: while they move they are as coarse as the share says and may
    /// leave a faint trail of a few pixels. `None` = every frame for itself.
    pub temporal: Option<f32>,
    /// With `lighting`: smooth surfaces mirror what the last frame showed around them, so things
    /// that move too, in place of the probe's picture of the place. What was not in that picture
    /// comes from the probe as before; transparent draws and mist are never mirrored.
    pub reflections: bool,
    /// Keeps the scene's photos ([`Texture::as_photo`](knorke_scene3d::Texture::as_photo)) as
    /// hardware textures; `None` = they are smooth textures like any other.
    pub photos: Option<Photos>,
    /// Shows one part of the frame, as depth, light or overdraw, in place of the picture (3D-3
    /// C11); `None` = the picture.
    pub inspect: Option<Inspect>,
}

impl Default for Options3d {
    fn default() -> Self {
        Self {
            background: Srgba8::BLACK,
            draw_distance: 0.0,
            texture_lod: false,
            lod_bias: 0.0,
            lod_dither: true,
            face_lod: false,
            lighting: false,
            open_light: false,
            light_levels: 0,
            shadow_res: 512,
            shadow_half: 32.0,
            shadow_near: 0.0,
            shadow_cascades: 1,
            shadow_levels: 0,
            many_lights: false,
            shadow_bias: 0.02,
            point_shadow_res: 128,
            shadow_soft: 0.0,
            point_shadow_soft: 0.0,
            penumbra: None,
            shadow_stipple: true,
            fog: Fog::default(),
            look: Look::default(),
            sun_dir: [0.0, -1.0, 0.0],
            sun_strength: 0.0,
            quantize: false,
            dither: false,
            dither_strength: 24.0,
            outlines: None,
            soft_cutouts: false,
            ambient_occlusion: None,
            contact_shadows: None,
            bounce: None,
            mist: None,
            sea: None,
            sky: None,
            exposure: None,
            focus: None,
            film: None,
            flare: None,
            motion_blur: 0.0,
            smooth_edges: false,
            temporal: None,
            reflections: false,
            photos: None,
            inspect: None,
            environment: None,
            probe: None,
        }
    }
}

impl Options3d {
    /// Texels a side of a shadow map of `lamp`.
    fn lamp_res(&self, lamp: &knorke_scene3d::light::PointLight) -> u32 {
        lamp.shadow_res.unwrap_or(self.point_shadow_res).max(1)
    }

    /// Whether sea or sky are drawn.
    fn over_water(&self) -> bool {
        self.lighting && (self.sea.is_some() || self.sky.is_some())
    }

    /// How far contact shadows reach, if there are any.
    fn contact(&self) -> Option<f32> {
        self.contact_shadows
            .filter(|&far| self.lighting && far > 0.0)
    }

    /// The light surfaces send on, if they do.
    fn bounced(&self) -> Option<&Bounce> {
        let bounce = self.bounce.as_ref();
        bounce.filter(|b| self.lighting && b.reach > 0.0 && b.strength > 0.0)
    }

    /// The ambient occlusion, if it is on the light around alone.
    fn around(&self) -> Option<&AmbientOcclusion> {
        let all = self.ambient_occlusion.as_ref();
        all.filter(|a| self.lighting && a.ambient_only)
    }

    /// The same surfaces and light without anything that is laid over them or that changes the
    /// finished picture; of the sky what lights them.
    fn bare(self) -> Self {
        Self {
            quantize: false,
            outlines: None,
            ambient_occlusion: None,
            contact_shadows: None,
            bounce: None,
            mist: None,
            sea: None,
            sky: self.sky.and_then(Sky::bare),
            exposure: None,
            focus: None,
            film: None,
            flare: None,
            motion_blur: 0.0,
            smooth_edges: false,
            temporal: None,
            reflections: false,
            inspect: None,
            ..self
        }
    }

    /// Whether the picture goes through the lens passes.
    fn lens(&self) -> bool {
        self.exposure.is_some()
            || self.focus.is_some()
            || self.film.is_some()
            || self.flare.is_some()
            || self.reflections
            || self.bounced().is_some()
    }
}

/// What one frame draws: the scene (after `Scene3d::prepare`), the list, the view (computed by
/// the host with the CPU's floats, `View::new`) and the frame time for animation and scroll.
#[derive(Clone, Copy)]
pub struct Frame3d<'a> {
    /// The scene.
    pub scene: &'a Scene3d,
    /// Draws in order.
    pub list: &'a DrawList,
    /// Camera basis and projection.
    pub view: View,
    /// Frame time in seconds.
    pub time: f64,
    /// Settings.
    pub options: Options3d,
    /// Output palette (the CPU renderer's `palette()`), used with `Options3d::quantize`.
    pub palette: Option<&'a Palette>,
}

/// What the last `prepare` did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats3d {
    /// Grid chunks written for upload.
    pub chunk_uploads: u32,
    /// Meshes written for upload.
    pub mesh_uploads: u32,
    /// Vertices of the meshes posed this frame (`Mesh::posed`).
    pub skinned: u32,
    /// Draw calls of the frame.
    pub draws: u32,
    /// Shadow maps the frame draws because their key changed, as the CPU counts them: the sun
    /// map and each point light's cube (one each).
    pub shadow_maps_rebuilt: u32,
    /// Draw calls into those shadow maps.
    pub shadow_draws: u32,
    /// Transparent ones among `draws`.
    pub transparent: u32,
    /// Vertices of `draws`; without virtual geometry, whose detail the GPU picks.
    pub vertices: u32,
    /// Point lights that light the frame.
    pub lights: u32,
    /// Photos ([`Options3d::photos`]) that show less than the picture needs, because they are on their way or the
    /// budget has no room.
    pub photos_waiting: u32,
    /// Bytes of photos the frame brings to the GPU.
    pub photo_bytes: u32,
    /// Grid chunks and meshes left out of `draws` because they lie outside the view or beyond
    /// their sight range (`MeshDraw::sight`, `Options3d::draw_distance`).
    pub culled: u32,
}

/// A storage buffer and the bytes of its last write.
#[derive(Debug)]
struct Buffer<'d> {
    upload: UploadBuffer<'d>,
    bytes: u32,
}

impl<'d> Buffer<'d> {
    fn new(gpu: Gpu<'d>, name: &'static str) -> Self {
        Self::with_usage(gpu, SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ, name)
    }

    fn with_usage(gpu: Gpu<'d>, usage: SDL_GPUBufferUsageFlags, name: &'static str) -> Self {
        Self {
            upload: UploadBuffer::new(gpu, usage, 4096, name),
            bytes: 0,
        }
    }

    /// Writes `data`, zero-padded to whole 16-byte elements (at least one, so an empty table
    /// still binds). The copy to the GPU is recorded by [`Buffer::upload`].
    fn write(&mut self, data: &[u8]) -> Result<(), Diagnostic> {
        let bytes = data.len().div_ceil(16).max(1) * 16;
        self.upload.reserve(bytes as u64)?;
        let mut mapped = self.upload.map()?;
        let out = &mut mapped.bytes()[..bytes];
        out[..data.len()].copy_from_slice(data);
        out[data.len()..].fill(0);
        self.bytes = bytes as u32;
        Ok(())
    }

    fn upload(&self, copy: &mut knorke_gpu::CopyPass<'_>) -> Result<(), Diagnostic> {
        copy.upload_to_buffer(&self.upload, self.bytes)
    }

    fn buffer(&self) -> Result<BufferRef<'_>, Diagnostic> {
        self.upload
            .buffer_ref()
            .ok_or_else(|| not_prepared("a buffer"))
    }
}

fn map_ref<'a>(t: &'a Option<Texture<'_>>, what: &str) -> Result<TextureRef<'a>, Diagnostic> {
    t.as_ref()
        .map(|t| t.texture_ref())
        .ok_or_else(|| not_prepared(what))
}

pub(crate) fn not_prepared(what: &str) -> Diagnostic {
    Diagnostic::error(
        RENDER3D_NOT_PREPARED,
        format!("{what} is missing: record needs a successful prepare of the same frame"),
    )
}

/// The GPU copy of one grid: a buffer and a quad count per chunk.
#[derive(Debug)]
struct GpuGrid<'d> {
    chunks: GridChunks,
    buffers: Vec<Buffer<'d>>,
    quads: Vec<u32>,
    /// Per chunk its transparent quads with their alpha, kept on the CPU for the per-frame sort.
    glass: Vec<Vec<(GridQuad, f32)>>,
    /// Per chunk its shadow-only quads (`build_shadow`) and their count; built only while the sun
    /// casts shadows.
    shadow_buffers: Vec<Buffer<'d>>,
    shadow_quads: Vec<u32>,
    /// The renderer's opacity generation the shadow-only quads were built for; None: stale.
    shadow_built: Option<u64>,
    /// Per chunk the box around its quads, the transparent ones too.
    boxes: Vec<Bounds>,
    /// Per chunk the height range of its quads and of its shadow-only quads (empty: +inf, -inf).
    heights: Vec<(f32, f32)>,
    shadow_heights: Vec<(f32, f32)>,
}

/// The GPU copy of one mesh at the revision it was written from.
#[derive(Debug)]
struct GpuMesh<'d> {
    revision: Revision,
    buffer: skin::Vertices<'d>,
    /// Mean of the vertices: where a transparent draw of the mesh sorts.
    centre: Vec3,
    /// Corners of the box around the vertices.
    bounds: Bounds,
    kept: motion::Kept<'d>,
}

/// The uniform of `scene3d_grid.vert`: eye x, eye z, farthest column distance, material count
/// (bits); first quad (bits), unused.
type GridParams = [f32; 8];

/// One particle as `scene3d_particle.vert` reads it: pixel rectangle, texture rectangle, (depth
/// near / z, texture id bits, alpha, 1 = additive), linear tint.
type GpuParticle = [[f32; 4]; 4];

/// One transparent entry of the frame, sorted far to near by `depth` (view z), then by `seq`
/// (list order) before it becomes a draw.
#[derive(Clone, Copy, Debug)]
struct Glass {
    depth: f32,
    seq: u32,
    what: GlassKind,
}

#[derive(Clone, Copy, Debug)]
enum GlassKind {
    /// A grid quad (back faces culled) or a sprite face (seen from both sides).
    Quad {
        quad: GridQuad,
        cull: bool,
        alpha: f32,
        add: bool,
    },
    Mesh {
        mesh: Handle<Mesh>,
        vertices: u32,
        /// the first four of `Draw::Mesh`
        params: [f32; 4],
        cull: bool,
        alpha: f32,
        add: bool,
        /// [`MeshDraw::bend`], 0 = not.
        bend: f32,
    },
    /// Alpha and mode inside.
    Particle(GpuParticle),
    /// And whether it adds.
    Flight(Flight, bool),
}

/// Where a transparent draw reads its vertices.
#[derive(Clone, Copy, Debug)]
enum Source {
    /// The frame's sprite buffer, which holds the transparent quads after the sprites.
    Quads,
    Mesh(Handle<Mesh>),
    Particles,
}

/// One vertex as `scene3d_mesh.vert` reads it: (x, y, z, u), (v, normal xyz): its own, else its
/// face's.
type MeshVertex = [[f32; 4]; 2];

/// Puts the way `strand` runs into the length of the unit normal `n`, as
/// `scene3d_strand.hlsli` reads it.
fn with_strand(n: Vec3, strand: Vec3) -> Vec3 {
    let s = if n.z >= 0.0 { 1.0 } else { -1.0 };
    let k = -1.0 / (s + n.z);
    let m = n.x * n.y * k;
    let a = Vec3::new(1.0 + s * n.x * n.x * k, s * m, -s * n.x);
    let b = Vec3::new(m, s + n.y * n.y * k, -n.y);
    let turn = strand.dot(b).atan2(strand.dot(a));
    n * (2.0 + turn * (0.9 / core::f32::consts::PI))
}

fn mesh_vertices(mesh: &Mesh) -> impl Iterator<Item = MeshVertex> + '_ {
    let (own, face) = (mesh.vertex_normals(), mesh.normals());
    let strands = mesh.strands();
    let normal = move |i: usize| match (own, strands.get(i)) {
        (Some(own), Some(&strand)) => with_strand(own[i], strand),
        (Some(own), None) => own[i],
        (None, _) => face[i / 3],
    };
    mesh.vertices()
        .iter()
        .enumerate()
        .map(move |(i, v)| (v, normal(i)))
        .map(|(v, n)| [[v.x, v.y, v.z, v.u], [v.v, n.x, n.y, n.z]])
}

#[derive(Clone, Copy, Debug)]
enum Draw {
    Grid {
        grid: Handle<SceneGrid>,
        chunk: u32,
        vertices: u32,
        params: GridParams,
    },
    /// The backdrop over the whole target: right, up, forward, projection (as the view
    /// uniform), background colour, layer count (bits).
    Backdrop { params: [[f32; 4]; 6] },
    /// The particles of one `DrawItem::Emitters` from the frame's particle buffer: first, count.
    Particles { first: u32, count: u32 },
    /// A run of sprites next to each other in the list, from the frame's sprite buffer.
    Sprites { quads: u32, params: GridParams },
    Mesh {
        mesh: Handle<Mesh>,
        vertices: u32,
        /// du, dv, light, texture id (bits), up to which height it is wet, how much and slime, what shows
        /// through there (r + 256 g + 65536 b), and what is worn there with how much shows of both
        /// plus the cheek centres, skin response and pupil dilation of a smooth mesh.
        params: [f32; 20],
        cull: bool,
        /// A normal per vertex.
        smooth: bool,
        /// And a texture that mixes others.
        layered: bool,
    },
    /// A mesh at many places, and its program.
    Crowd(ProgramIndex, CrowdDraw),
    /// Single hairs on a posed mesh.
    Hairs {
        mesh: Handle<Mesh>,
        vertices: u32,
        /// points of a hair (bits), 1 = hairs shade each other, light, texture id (bits), wet as `Mesh`
        params: GridParams,
    },
    /// A transparent draw: one quad or mesh, or a run of particles of one mode.
    Blend {
        program: ProgramIndex,
        source: Source,
        vertices: u32,
        /// Vertex uniform: `GridParams` for quads, the first four of `Draw::Mesh` for meshes, the first
        /// particle (bits) for particles; the rest unused.
        params: GridParams,
        /// Fragment uniform of `scene3d_blend.frag`: draw alpha, 1 = additive, how much it bends.
        blend: [f32; 4],
    },
    /// A swarm or a ribbon among the transparent draws, and whether it adds.
    Flight(Flight, bool),
}

#[derive(Clone, Copy, Debug)]
enum Upload {
    Chunk(Handle<SceneGrid>, u32),
    ShadowChunk(Handle<SceneGrid>, u32),
    Mesh(Handle<Mesh>),
    Crowd(Handle<Crowd>),
}

/// One draw of the sun shadow pass.
#[derive(Clone, Copy, Debug)]
enum ShadowDraw {
    /// A grid chunk's quads (`shadow_only` false) or its shadow-only quads; columns up to
    /// `farthest` from the eye cast.
    Chunk {
        grid: Handle<SceneGrid>,
        chunk: u32,
        shadow_only: bool,
        vertices: u32,
        farthest: f32,
    },
    /// Casters of the frame's caster buffer from quad `first`: sprite faces and grid glass for
    /// every light, or (`sun` true) the billboards turned towards the sun.
    Casters {
        first: u32,
        vertices: u32,
        sun: bool,
    },
    Mesh {
        mesh: Handle<Mesh>,
        vertices: u32,
        #[cfg(feature = "virtual-geometry")]
        virtual_pages: bool,
        /// du, dv, texture id (bits) last, the caster alpha in place of the light
        params: [f32; 4],
    },
    Crowd(CrowdDraw),
}

/// Widens the height range `h` by `y`.
fn widen(h: &mut (f32, f32), y: f32) {
    h.0 = h.0.min(y);
    h.1 = h.1.max(y);
}

/// Widens the height range `h` by the range `o` (empty ranges add nothing).
fn merge(h: &mut (f32, f32), o: (f32, f32)) {
    h.0 = h.0.min(o.0);
    h.1 = h.1.max(o.1);
}

/// The height range of `quads` (their corners).
fn quad_heights(quads: &[GridQuad], h: &mut (f32, f32)) {
    for q in quads {
        q[..4].iter().for_each(|c| widen(h, c[1]));
    }
}

const NO_HEIGHTS: (f32, f32) = (f32::INFINITY, f32::NEG_INFINITY);

/// Lower and upper corner of a box.
type Bounds = (Vec3, Vec3);

/// The box around `points` (none: +inf, -inf).
fn bounds(points: impl Iterator<Item = Vec3>) -> Bounds {
    let none = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
    points.fold(none, |(lo, hi), p| (lo.min(p), hi.max(p)))
}

/// The corners of `quads`.
fn corners<'a>(quads: impl Iterator<Item = &'a GridQuad>) -> impl Iterator<Item = Vec3> {
    quads.flat_map(|q| [0, 1, 2, 3].map(|i| Vec3::new(q[i][0], q[i][1], q[i][2])))
}

/// Whether a thing in the box `b` shows in `view`, no farther from the eye than `sight` (0 = any
/// distance).
fn shows(view: &View, b: &Bounds, sight: f32) -> bool {
    view.sees(b.0, b.1) && !(sight > 0.0 && view.distance(b.0, b.1) > sight)
}

/// The box of chunk `chunk` of `map`: its cells widened by one cell, as far as a swinging door
/// reaches out, and the height range `heights`.
fn chunk_box(map: &GridMap, chunk: u32, heights: (f32, f32)) -> Bounds {
    let per_row = map.width.div_ceil(CHUNK);
    let c = chunk as usize;
    let (x0, z0) = ((c % per_row) * CHUNK, (c / per_row) * CHUNK);
    let (x1, z1) = ((x0 + CHUNK).min(map.width), (z0 + CHUNK).min(map.depth));
    let edge = |i: usize, d: f32| (i as f32 + d) * map.cell_size;
    (
        Vec3::new(edge(x0, -1.0), heights.0, edge(z0, -1.0)),
        Vec3::new(edge(x1, 1.0), heights.1, edge(z1, 1.0)),
    )
}

/// Distance from `light` to the `chunk_box`, and whether the draw
/// distance `farthest` from `eye` keeps every column of the chunk: the grid shadow program's
/// test at the corner columns, the farthest ones.
fn chunk_reach(
    map: &GridMap,
    chunk: u32,
    heights: (f32, f32),
    light: Vec3,
    eye: Vec3,
    farthest: f32,
) -> (f32, bool) {
    let per_row = map.width.div_ceil(CHUNK);
    let c = chunk as usize;
    let (x0, z0) = ((c % per_row) * CHUNK, (c / per_row) * CHUNK);
    let (x1, z1) = ((x0 + CHUNK).min(map.width), (z0 + CHUNK).min(map.depth));
    let s = map.cell_size;
    let (lo, hi) = chunk_box(map, chunk, heights);
    let gap = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
    let d = Vec3::new(
        gap(light.x, lo.x, hi.x),
        gap(light.y, lo.y, hi.y),
        gap(light.z, lo.z, hi.z),
    );
    // the column centres exactly as GridChunks::build; NaN keeps a column, as in the shader
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    let keeps = |x: usize, z: usize| {
        let cx = (x as f32 + 0.5) * s - eye.x;
        let cz = (z as f32 + 0.5) * s - eye.z;
        !((cx * cx + cz * cz).sqrt() > farthest)
    };
    let corners = [(x0, z0), (x1 - 1, z0), (x0, z1 - 1), (x1 - 1, z1 - 1)];
    let all = farthest == f32::INFINITY || corners.iter().all(|&(x, z)| keeps(x, z));
    (d.length(), all)
}

/// A place in the cube atlas: the light drawn there and the key of its content (None: stale).
#[derive(Clone, Copy, Debug)]
struct CubeRow {
    light: u32,
    /// One map instead of six faces side by side.
    cone: bool,
    /// Upper left corner in texels.
    at: (u32, u32),
    /// Texels a side of a face.
    res: u32,
    key: Option<u64>,
}

impl CubeRow {
    fn width(&self) -> u32 {
        if self.cone { self.res } else { 6 * self.res }
    }

    fn right(&self) -> u32 {
        self.at.0 + self.width()
    }

    fn bottom(&self) -> u32 {
        self.at.1 + self.res
    }

    /// Whether `other` is a place for the same maps.
    fn fits(&self, other: &Self) -> bool {
        (self.light, self.cone, self.res) == (other.light, other.cone, other.res)
    }

    /// Whether the two share no texel.
    fn is_beside(&self, other: &Self) -> bool {
        self.right() <= other.at.0
            || other.right() <= self.at.0
            || self.bottom() <= other.at.1
            || other.bottom() <= self.at.1
    }
}

/// A point light whose cube the frame draws.
#[derive(Clone, Copy, Debug)]
struct CubeJob {
    /// Index into `cube_rows`.
    slot: usize,
    key: u64,
    pos: Vec3,
    cone: Option<ConeShape>,
    /// Its draws: `cube_draws[draws.0..draws.1]` index `shadow_draws`.
    draws: (u32, u32),
    /// Its single hairs: `cube_hairs[hairs.0..hairs.1]`.
    hairs: (u32, u32),
    /// Its billboards turned towards it, in the caster buffer.
    billboards: (u32, u32),
}

impl CubeJob {
    /// Maps it draws.
    fn faces(&self) -> u32 {
        if self.cone.is_some() { 1 } else { 6 }
    }
}

/// The longest hair reaches so far from the middle of its hairstyle, in metres.
const HAIR_REACH: f32 = 0.6;

/// Whether hair around `centre` may show on the map of a lamp.
fn on_face(rows: &SunRows, centre: Vec3) -> bool {
    let [origin, right, up, ahead] = rows.map(|r| Vec3::new(r[0], r[1], r[2]));
    let d = centre - origin;
    let deep = d.dot(ahead) + HAIR_REACH;
    let beside = |axis: Vec3| d.dot(axis).abs() <= deep + HAIR_REACH * axis.length();
    beside(right) && beside(up)
}

/// Half-sizes of the finer sun shadow boxes, the finest first.
fn near_boxes(o: &Options3d) -> impl Iterator<Item = f32> + Clone + use<> {
    let near = o.shadow_near;
    let count = match usize::from(o.shadow_cascades).clamp(1, NEAR_BOXES) {
        _ if near.is_nan() || near <= 0.0 => 0,
        n if near < o.shadow_half => n,
        _ => 1,
    };
    let factor = (o.shadow_half / near).powf(1.0 / count.max(1) as f32);
    (0..count).map(move |k| near * factor.powi(k as i32))
}

fn viewport(x: u32, y: u32, w: u32, h: u32) -> SDL_GPUViewport {
    SDL_GPUViewport {
        x: x as f32,
        y: y as f32,
        w: w as f32,
        h: h as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    }
}

/// The GPU 3D renderer: draws a [`Frame3d`] as the CPU renderer does (lit, with its shadows).
///
/// One renderer belongs to one scene: it keeps GPU copies of grid chunks and meshes by handle and
/// revision, and another `Scene3d` can repeat both, so its frames would show the stale copies.
/// Draw another scene with another renderer.
pub struct Renderer3d<'d> {
    gpu: Gpu<'d>,
    shaders: ShaderLibrary<'d>,
    pipelines: PipelineCache<'d>,
    samplers: Samplers<'d>,
    depth: Option<Texture<'d>>,
    pool: TexelPool,
    texels: Buffer<'d>,
    infos: Buffer<'d>,
    srgb: Buffer<'d>,
    material_table: Vec<Material>,
    materials: Buffer<'d>,
    /// Pool and decode table written by the last prepare and not yet copied.
    pool_pending: bool,
    infos_pending: bool,
    srgb_pending: bool,
    photos: Option<Box<photos::PhotoMaps<'d>>>,
    /// The lamps beyond the picked ones, made with the first frame that has any.
    many: ManyLights,
    many_rows: Option<Buffer<'d>>,
    many_pending: bool,
    /// [`PHOTOS`] or [`RICH`] if the frame needs those programs, else 0.
    rich: ProgramIndex,
    grids: HandleMap<SceneGrid, GpuGrid<'d>>,
    meshes: HandleMap<Mesh, GpuMesh<'d>>,
    crowds: HandleMap<Crowd, GpuCrowd<'d>>,
    /// The posed meshes' bodies and joints, from the first one on.
    skins: Option<skin::Skins<'d>>,
    hair: Option<hair::Hair<'d>>,
    #[cfg(feature = "virtual-geometry")]
    streams: HandleMap<Mesh, stream::Stream<'d>>,
    #[cfg(feature = "virtual-geometry")]
    active_streams: Vec<Handle<Mesh>>,
    #[cfg(feature = "virtual-geometry")]
    pyramid: Option<Box<occlusion::DepthPyramid<'d>>>,
    #[cfg(feature = "virtual-geometry")]
    occlusion: Option<Box<occlusion::Occlusion<'d>>>,
    #[cfg(feature = "virtual-geometry")]
    selector: Option<knorke_gpu::Compute64<'d>>,
    #[cfg(feature = "virtual-geometry")]
    indices: UploadBuffer<'d>,
    #[cfg(feature = "virtual-geometry")]
    indices_pending: bool,
    #[cfg(feature = "virtual-geometry")]
    selection_view: Option<View>,
    /// The view of `freeze_selection`.
    #[cfg(feature = "virtual-geometry")]
    frozen: Option<View>,
    /// The view the scene is drawn with, and the host's for the whole target; they differ with
    /// `Options3d::temporal`.
    view: ViewUniform,
    shown: ViewUniform,
    /// Clear colour of the target: the background, tinted and graded.
    clear: [f32; 4],
    /// Fragment uniform of the surface programs: texture LOD on, bias, dither, per face.
    lod: [f32; 4],
    /// Fragment uniform of the surface programs: the frame's light table.
    light: LightUniform,
    /// Fragment uniform of every colour program: fog, grade, sky gradient and tint.
    look: LookUniform,
    draws: Vec<Draw>,
    /// Single hairs, drawn after all other opaque things.
    hair_draws: Vec<Draw>,
    /// Those that cast into the finer sun map; second parameter: its texels.
    /// With the vertices for the finer sun map.
    hair_casts: Vec<(HairCast, u32)>,
    uploads: Vec<Upload>,
    stale: BitSet,
    quad_scratch: Vec<GridQuad>,
    vertex_scratch: Vec<MeshVertex>,
    place_scratch: Vec<[[f32; 4]; 3]>,
    /// The frame's sprite faces, written whole every frame.
    sprite_quads: Vec<GridQuad>,
    sprites: Buffer<'d>,
    layers: Vec<Layer>,
    layer_order: Vec<(i32, u32)>,
    back: Vec<BackLayer>,
    backdrop: Buffer<'d>,
    emitted: Vec<Emitted>,
    particle_list: Vec<GpuParticle>,
    particles: Buffer<'d>,
    /// The frame's transparent entries before sorting.
    glass: Vec<Glass>,
    /// The sun shadow map and the depth target of its pass; they grow to the map size only.
    shadow_map: Option<Texture<'d>>,
    shadow_depth: Option<Texture<'d>>,
    /// The frame's shadow pass: draws, sprite casters, the box as the shadow programs read it.
    shadow_draws: Vec<ShadowDraw>,
    /// Sprite faces, grid glass, billboards turned towards each light: their caster alpha in
    /// place of the light (1 = opaque, below 1 stippled).
    caster_quads: Vec<GridQuad>,
    casters: Buffer<'d>,
    sun: SunRows,
    /// The stipple anchor of the sun map (`sun_anchor`).
    sun_anchor: [i32; 4],
    /// Rows and anchor of the finer boxes, the finest first (`Options3d::shadow_near`).
    sun_near: Vec<(SunRows, [i32; 4])>,
    /// Key of the map's content, and the key the frame draws the map for (None: the map is
    /// current or the sun casts no shadow).
    shadow_key: Option<u64>,
    shadow_pending: Option<u64>,
    /// With kept maps: what stands and what moves, and the sun's boxes.
    standing: kept::Casters,
    levels: kept::Levels<'d>,
    /// The frame's casting billboard sprites, their alpha the caster alpha: each light gets them
    /// turned towards it.
    billboards: Vec<Sprite>,
    /// The cube atlas: six faces side by side per shadowing point light, one map for each with a
    /// cone (1 x 1 texel without any light: the surface programs bind it), and the depth target
    /// of its pass; both grow only.
    cube_map: Option<Texture<'d>>,
    cube_depth: Option<Texture<'d>>,
    /// The `point_shadow_res` the atlas was made for, its width and its height.
    cube_size: (u32, u32, u32),
    cube_rows: [Option<CubeRow>; MAX_LIGHTS],
    cube_jobs: Vec<CubeJob>,
    cube_draws: Vec<u32>,
    /// Index into `hair_casts` and vertices.
    cube_hairs: Vec<(u32, u32)>,
    /// The caster buffer is written for this frame's shadow passes.
    casters_pending: bool,
    /// Per texture id: no transparent texel at the frame's time (the shadow-only quads depend
    /// on it).
    opaque: Vec<bool>,
    /// Counts the changes of `opaque`.
    opacity_gen: u64,
    quad_cache: Vec<knorke_scene3d::grid::Quad>,
    stats: Stats3d,
    /// Target format and size of the last prepare.
    target: Option<(SDL_GPUTextureFormat, u32, u32)>,
    /// The look pass uniform of the frame (C6), Some with a palette to quantize to or outlines;
    /// the scene then draws into `picture` (format [`PICTURE_FORMAT`]), else into the target.
    pixel: Option<PixelUniform>,
    /// The opaque programs write normal and view depth into the second target, for the outlines
    /// and for the passes that take light away.
    surfaces: bool,
    /// Colour format the scene programs draw into this frame.
    scene_format: SDL_GPUTextureFormat,
    /// The picture before the look pass and the opaque surfaces the outlines read (1 x 1
    /// without outlines: the look pass binds it); made again only for another size.
    picture: Option<Texture<'d>>,
    surface: Option<Texture<'d>>,
    /// The palette tables (`palette_table`), the colours they were written for and their bytes.
    palette: Buffer<'d>,
    palette_colors: Vec<[u8; 3]>,
    palette_bytes: Vec<u8>,
    palette_pending: bool,
    /// The probe's pictures and table, from the first `take_probe` on.
    probe: Option<Box<probe::ProbeMaps<'d>>>,
    /// The ambient occlusion uniform of the frame (C10), `None` = off, and its map, from the
    /// first frame with it on.
    ambient: Option<OcclusionUniform>,
    ambient_map: Option<Texture<'d>>,
    /// The uniform of the passes that take light away (`None` = none does) and the map of the
    /// contact shadows.
    relight: Option<OcclusionUniform>,
    contact_map: Option<Texture<'d>>,
    /// The light surfaces send on, while `Options3d::bounce` is on.
    bounce: Option<bounce::Bounced<'d>>,
    /// The frame's capsules.
    capsule_list: Vec<relight::GpuCapsule>,
    capsules: Buffer<'d>,
    /// The frames are the probe's pictures of the place, without what moves in it.
    probing: bool,
    /// Opaque meshes show their back faces too, as they cast shadows.
    both_sides: bool,
    /// The same of the mist.
    mist: Option<MistUniform>,
    /// The banks of fog in it, if there are any.
    fogs: Option<FogUniform>,
    mist_map: Option<Texture<'d>>,
    /// Sea and sky of the frame (`None` = neither).
    sea: Option<sea::SeaDraw>,
    sea_maps: Option<Box<sea::SeaMaps<'d>>>,
    /// Whether the frame has air, and what it is drawn from, since the first that had.
    air: bool,
    air_maps: Option<Box<air::AirMaps<'d>>>,
    clouds: clouds::Cloudy<'d>,
    /// The passes over the frame's finished picture, and the pictures between them.
    after: Vec<after::After>,
    between: [Option<Texture<'d>>; 2],
    /// The colour table ([`Renderer3d::set_lut`]), and whether it still has to go to the GPU.
    lut: Option<Buffer<'d>>,
    lut_pending: bool,
    /// The host's own passes ([`Renderer3d::add_effect`]).
    effects: Vec<effect::Effect<'d>>,
    motion: motion::Motion<'d>,
    /// While `Options3d::temporal` is on.
    temporal: Option<temporal::Temporal<'d>>,
    /// The lens, while it is one of them.
    lens: LensUniform,
    meter: Option<Texture<'d>>,
    near_map: Option<Texture<'d>>,
    flare: FlareUniform,
    /// The flare, and a map on the way there.
    flare_maps: [Option<Texture<'d>>; 2],
    /// Frame time of the last metered picture; whether the frame starts the meter anew.
    metered: Option<f64>,
    meter_fresh: bool,
    /// What the next frame mirrors, while the reflections are on.
    mirror: Option<mirror::Mirror<'d>>,
    pictures: picture::Pictures<'d>,
    /// The picture that bending glass reads, while there is any.
    behind: Option<Texture<'d>>,
    /// Whether something in the frame bends what is behind it.
    bends: bool,
    /// From the first stain on.
    stains: Option<stains::Stains<'d>>,
    /// From the first swarm or ribbon on.
    flights: Option<Flights<'d>>,
}

/// `fog` by the depth from where `view` looks from.
fn fog_from(fog: &Fog, view: &View) -> Fog {
    Fog {
        start: fog.start + view.away,
        end: fog.end + view.away,
        ..*fog
    }
}

impl<'d> Renderer3d<'d> {
    /// Takes the shader packs (at least [`SHADER_PACKS`]); fails with a
    /// `knorke.gpu.shader_pack.*` diagnostic if a program is missing.
    pub fn new(gpu: Gpu<'d>, packs: ShaderPacks) -> Result<Self, Diagnostic> {
        let shaders = ShaderLibrary::from_packs(gpu, packs)?;
        let pipelines = PipelineCache::new(&shaders, &PROGRAMS)?;
        Ok(Self {
            gpu,
            shaders,
            pipelines,
            samplers: Samplers::new(gpu)?,
            depth: None,
            pool: TexelPool::new(),
            texels: Buffer::new(gpu, "texel pool"),
            infos: Buffer::new(gpu, "texture table"),
            srgb: Buffer::new(gpu, "sRGB decode table"),
            material_table: Vec::new(),
            materials: Buffer::new(gpu, "material table"),
            pool_pending: false,
            infos_pending: false,
            srgb_pending: false,
            photos: None,
            many: ManyLights::default(),
            many_rows: None,
            many_pending: false,
            rich: 0,
            grids: HandleMap::new(),
            meshes: HandleMap::new(),
            crowds: HandleMap::new(),
            skins: None,
            hair: None,
            #[cfg(feature = "virtual-geometry")]
            streams: HandleMap::new(),
            #[cfg(feature = "virtual-geometry")]
            active_streams: Vec::new(),
            #[cfg(feature = "virtual-geometry")]
            pyramid: None,
            #[cfg(feature = "virtual-geometry")]
            occlusion: None,
            #[cfg(feature = "virtual-geometry")]
            selector: None,
            #[cfg(feature = "virtual-geometry")]
            indices: UploadBuffer::new(
                gpu,
                knorke_gpu::sys::gpu::SDL_GPU_BUFFERUSAGE_INDEX,
                4096,
                "geometry indices",
            ),
            #[cfg(feature = "virtual-geometry")]
            indices_pending: false,
            #[cfg(feature = "virtual-geometry")]
            selection_view: None,
            #[cfg(feature = "virtual-geometry")]
            frozen: None,
            view: [[0.0; 4]; 6],
            shown: [[0.0; 4]; 6],
            clear: [0.0; 4],
            lod: [0.0; 4],
            light: NO_LIGHT,
            look: [[0.0; 4]; 8],
            draws: Vec::new(),
            hair_draws: Vec::new(),
            hair_casts: Vec::new(),
            uploads: Vec::new(),
            stale: BitSet::default(),
            quad_scratch: Vec::new(),
            vertex_scratch: Vec::new(),
            place_scratch: Vec::new(),
            sprite_quads: Vec::new(),
            sprites: Buffer::new(gpu, "sprites"),
            layers: Vec::new(),
            layer_order: Vec::new(),
            back: Vec::new(),
            backdrop: Buffer::new(gpu, "backdrop layers"),
            emitted: Vec::new(),
            particle_list: Vec::new(),
            particles: Buffer::new(gpu, "particles"),
            glass: Vec::new(),
            shadow_map: None,
            shadow_depth: None,
            shadow_draws: Vec::new(),
            caster_quads: Vec::new(),
            casters: Buffer::new(gpu, "shadow casters"),
            sun: [[0.0; 4]; 4],
            sun_anchor: [0; 4],
            sun_near: Vec::new(),
            shadow_key: None,
            shadow_pending: None,
            standing: Default::default(),
            levels: Default::default(),
            billboards: Vec::new(),
            cube_map: None,
            cube_depth: None,
            cube_size: (0, 0, 0),
            cube_rows: [None; MAX_LIGHTS],
            cube_jobs: Vec::new(),
            cube_draws: Vec::new(),
            cube_hairs: Vec::new(),
            casters_pending: false,
            opaque: Vec::new(),
            opacity_gen: 0,
            quad_cache: Vec::new(),
            stats: Stats3d::default(),
            target: None,
            pixel: None,
            surfaces: false,
            scene_format: PICTURE_FORMAT,
            picture: None,
            surface: None,
            palette: Buffer::new(gpu, "palette tables"),
            palette_colors: Vec::new(),
            palette_bytes: Vec::new(),
            palette_pending: false,
            probe: None,
            ambient: None,
            ambient_map: None,
            relight: None,
            contact_map: None,
            bounce: None,
            capsule_list: Vec::new(),
            capsules: Buffer::new(gpu, "capsules"),
            probing: false,
            both_sides: false,
            mist: None,
            fogs: None,
            mist_map: None,
            sea: None,
            sea_maps: None,
            air: false,
            air_maps: None,
            clouds: Default::default(),
            after: Vec::new(),
            between: [None, None],
            lut: None,
            lut_pending: false,
            effects: Vec::new(),
            motion: motion::Motion::default(),
            temporal: None,
            lens: [[0.0; 4]; 5],
            meter: None,
            near_map: None,
            flare: [[0.0; 4]; 2],
            flare_maps: [None, None],
            mirror: None,
            pictures: picture::Pictures::default(),
            behind: None,
            bends: false,
            stains: None,
            flights: None,
            metered: None,
            meter_fresh: true,
        })
    }

    /// What the last [`prepare`](Self::prepare) did.
    pub fn stats(&self) -> Stats3d {
        self.stats
    }

    /// A map of the last recorded frame, `None` if it drew none. The renderer reads nothing
    /// back (ADR 0002); a host that wants to look at it does, after the frame is done.
    pub fn map(&self, map: Map) -> Option<TextureRef<'_>> {
        let texture = match map {
            Map::SunShadow => (self.levels.map()).or(self
                .shadow_map
                .as_ref()
                .filter(|_| self.shadow_key.is_some())),
            Map::PointShadows => self.cube_map.as_ref().filter(|_| self.cube_size.1 > 0),
            Map::Occlusion => self.ambient_map.as_ref().filter(|_| self.ambient.is_some()),
        };
        texture.map(|t| t.texture_ref())
    }

    /// Everything that can fail or allocate, for drawing `frame` into `target` (linear HDR,
    /// `COLOR_TARGET` usage). Steady state (nothing in the scene changed) allocates nothing.
    pub fn prepare(
        &mut self,
        frame: &Frame3d<'_>,
        target: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        self.target = None;
        #[cfg(feature = "virtual-geometry")]
        if let Some(p) = self.pyramid.as_mut() {
            p.split = 0;
        }
        #[cfg(feature = "virtual-geometry")]
        if let Some(o) = self.occlusion.as_mut() {
            o.active = false;
        }
        self.draws.clear();
        self.hair_draws.clear();
        self.hair_casts.clear();
        self.uploads.clear();
        self.sprite_quads.clear();
        self.particle_list.clear();
        self.glass.clear();
        self.shadow_draws.clear();
        self.caster_quads.clear();
        self.shadow_pending = None;
        self.levels.begin();
        self.billboards.clear();
        self.cube_jobs.clear();
        self.cube_draws.clear();
        self.cube_hairs.clear();
        self.casters_pending = false;
        self.stats = Stats3d::default();
        let inspected;
        let frame = if frame.options.inspect.is_some() {
            inspected = Frame3d {
                options: Options3d {
                    background: Srgba8::BLACK,
                    fog: Fog::default(),
                    look: Look::default(),
                    sky: None,
                    inspect: frame.options.inspect,
                    ..frame.options.bare()
                },
                palette: None,
                ..*frame
            };
            &inspected
        } else {
            frame
        };
        let (full, format) = ((target.width(), target.height()), target.format());
        if full.0 == 0 || full.1 == 0 {
            return Err(Diagnostic::error(
                RENDER3D_INVALID_TARGET,
                "the target has no size",
            ));
        }
        self.shown = view_uniform(&frame.view, full.0, full.1);
        let (view, (w, h)) = self.plan_temporal(frame, full)?;
        let frame = &Frame3d { view, ..*frame };
        let o = &frame.options;
        self.view = view_uniform(&frame.view, w, h);
        self.prepare_bend(frame, w, h)?;
        self.plan_relight(frame)?;
        self.prepare_look(frame, (w, h), format)?;
        self.prepare_after(frame, full)?;
        self.prepare_temporal()?;
        self.ensure_depth(
            w,
            h,
            o.ambient_occlusion.is_some()
                || o.contact().is_some()
                || !frame.scene.capsules.is_empty()
                || o.mist.is_some()
                || !frame.scene.fogs.is_empty()
                || o.over_water()
                || self.reads_depth_after()
                || !frame.scene.stains.is_empty()
                || self.flies(frame),
        )?;
        self.prepare_textures(frame)?;
        for p in 0..LOOK {
            if p >= NORMALS && !self.surfaces {
                break;
            }
            let f = if (SHADOW_QUADS..NORMALS).contains(&p) {
                SHADOW_FORMAT
            } else {
                self.scene_format
            };
            self.pipelines.get(&mut self.shaders, p, f)?;
        }
        if self.pixel.is_some() {
            self.pipelines.get(&mut self.shaders, LOOK, format)?;
        }
        self.prepare_ambient(frame, w, h)?;
        self.prepare_relight(w, h)?;
        self.prepare_bounce(o, w, h)?;
        self.prepare_mist(frame, w, h)?;
        self.prepare_air(frame)?;
        self.prepare_sea(frame, w, h)?;
        self.prepare_stains(frame)?;
        self.prepare_flights(frame, (w, h))?;
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        self.lod = [
            flag(o.texture_lod),
            o.lod_bias + self.finer(),
            flag(o.lod_dither),
            flag(o.face_lod),
        ];
        let mut light = FrameLight::new(
            &frame.scene.lights,
            &self.view,
            frame.time,
            o.lighting,
            o.light_levels,
        );
        light.set_soft(o.shadow_soft, o.point_shadow_soft);
        if let Some(degrees) = o.penumbra.filter(|_| o.lighting) {
            light.set_penumbra(degrees);
        }
        if o.open_light {
            light.set_open();
        }
        if let Some(environment) = o.environment.filter(|_| o.lighting) {
            light.set_environment(&environment);
        }
        if let Some(p) = o.probe.filter(|_| o.lighting)
            && let Some(maps) = &self.probe
            && let Some((at, size)) = maps.taken()
        {
            light.set_probe(&p, at, size);
            if let Some((places, share)) = maps.lit(frame.time, self.probing) {
                light.set_places(places, probe::entries(size), share);
            }
            for (room, at, first) in maps.rooms() {
                light.add_room(room, at, first);
            }
        }
        self.prepare_mirror(o, &mut light, w, h)?;
        self.light = light.uniform;
        // with lighting the sky tint multiplies the background (and backdrops with BACKDROP_TINT)
        let tint = o.lighting.then(|| frame.scene.lights.sky_tint());
        let legacy_sun = (o.sun_dir, if o.lighting { 0.0 } else { o.sun_strength });
        self.look = look_uniform(
            &fog_from(&o.fog, &frame.view),
            &o.look,
            tint,
            frame.view.near,
            legacy_sun,
        );
        self.look[6][2] = f32::from_bits(u32::from(o.soft_cutouts) | self.dither_turn() << 1);
        self.look[6][3] = f32::from_bits(o.inspect.map_or(0, |i| i as u32 + 1));
        self.prepare_clouds(frame, w, h)?;
        let bg = frame.options.background.to_linear();
        let background = [bg.r, bg.g, bg.b, 1.0];
        // the clear colour is what the backdrop program gives a pixel without layers or gradient
        let t = tint.unwrap_or([1.0; 3]);
        let bg = o.look.grade([bg.r * t[0], bg.g * t[1], bg.b * t[2]]);
        self.clear = [bg[0], bg[1], bg[2], 1.0];

        let scene = frame.scene;
        // the sun's shadow: casters are collected only for a shadowing sun with a direction
        let shadow_sun = scene
            .lights
            .sun
            .filter(|s| o.lighting && s.shadows && s.strength > 0.0 && s.dir.length() > 0.0);
        let sun_fwd = shadow_sun.map(|s| s.dir.normalized());
        // casters are collected while anything casts: the sun or a picked point light
        let casting = shadow_sun.is_some()
            || (o.lighting
                && light
                    .picked()
                    .iter()
                    .any(|&(id, _)| scene.lights.get(id).is_some_and(|l| l.shadows)));
        if casting {
            self.update_opacity(scene, frame.time);
        }
        // the alpha of a see-through caster as the CPU's `stipple_alpha` (lighting is on while
        // anything casts): alpha blended draws with some alpha, at most 1
        let stipple = |alpha: f32| {
            (o.shadow_stipple && alpha > 0.0).then_some(if alpha < 1.0 { alpha } else { 1.0 })
        };
        let mut heights = NO_HEIGHTS;
        light.set_surfaces(self.pool.surfaces());
        light.set_masks(&scene.lights, &scene.textures, frame.time);
        if o.many_lights
            && light.set_many(
                &mut self.many,
                &self.view,
                &scene.lights,
                &scene.textures,
                frame.time,
            )
        {
            let buffer = self
                .many_rows
                .get_or_insert_with(|| Buffer::new(self.gpu, "many lights"));
            buffer.write(bytemuck::cast_slice(&self.many.rows))?;
            self.many_pending = true;
        }
        let rooms = (self.probe.as_ref()).is_some_and(|maps| maps.rooms().next().is_some());
        // the kept boxes are planned only later
        let sun_casts = o.lighting && scene.lights.sun.is_some_and(|s| s.shadows);
        let kept = sun_casts && o.levels() > 0;
        let rare = light.needs_lamps() || self.pool.has_extras() || rooms || kept;
        self.rich = match &self.photos {
            Some(photos) if photos.any() => PHOTOS,
            _ if rare => RICH,
            _ => 0,
        };
        if self.rich > 0 {
            let last = if self.surfaces { LOOK } else { NORMALS };
            for (p, program) in PROGRAMS[..last].iter().enumerate() {
                if rich(program.fragment).is_some() {
                    self.pipelines
                        .get(&mut self.shaders, self.rich + p, self.scene_format)?;
                }
            }
            if self.mist.is_some() {
                let walk = self.rich + self.mist_programs().0;
                self.pipelines
                    .get(&mut self.shaders, walk, PICTURE_FORMAT)?;
            }
        }
        if self.srgb.bytes == 0 {
            let table: [f32; 256] =
                std::array::from_fn(|c| Srgba8::new(c as u8, 0, 0, 255).to_linear().r);
            self.srgb.write(bytemuck::cast_slice(&table))?;
            self.srgb_pending = true;
        }
        materials(&scene.textures, frame.time, &mut self.material_table);
        self.materials
            .write(bytemuck::cast_slice(&self.material_table))?;
        let material_count = f32::from_bits(self.material_table.len() as u32);

        scene.backdrops.layers(
            &scene.textures,
            frame.time,
            &frame.view,
            &mut self.layers,
            &mut self.layer_order,
        );
        back_layers(&self.layers, &mut self.back);
        // a gradient needs the backdrop program, layers or not
        if !self.back.is_empty() || o.look.sky.is_some() {
            self.backdrop.write(bytemuck::cast_slice(&self.back))?;
            let v = &self.view;
            let count = f32::from_bits(self.back.len() as u32);
            self.draws.push(Draw::Backdrop {
                params: [v[1], v[2], v[3], v[4], background, [count, 0.0, 0.0, 0.0]],
            });
        }

        self.grids.retain_live(|h| scene.grids.contains(h));
        self.meshes.retain_live(|h| scene.meshes.contains(h));
        self.crowds.retain_live(|h| scene.crowds.contains(h));
        if let Some(skins) = &mut self.skins {
            skins.retain(scene);
        }
        if let Some(hair) = &mut self.hair {
            hair.retain(scene);
        }
        #[cfg(feature = "virtual-geometry")]
        {
            for h in self.active_streams.drain(..) {
                if let Some(s) = self.streams.get_mut(h) {
                    s.active = false;
                }
            }
            self.streams.retain_live(|h| scene.meshes.contains(h));
            self.selection_view = Some(self.frozen.unwrap_or(frame.view));
        }
        let eye = frame.view.stand();
        let limit = frame.options.draw_distance;
        // the CPU's frame budget counts every particle handed to drawing, drawn or not
        let mut particle_count = 0usize;
        let params = |farthest: f32, first: usize| -> GridParams {
            let f = f32::from_bits(first as u32);
            [eye.x, eye.z, farthest, material_count, f, 0.0, 0.0, 0.0]
        };
        for item in frame.list.items() {
            match *item {
                DrawItem::Grid(handle) => {
                    let Some(grid) = scene.grids.get(handle) else {
                        continue;
                    };
                    if !grid.mesh().is_current(&grid.map) {
                        return Err(Diagnostic::error(
                            RENDER3D_STALE_GRID,
                            "a grid changed after Scene3d::prepare",
                        ));
                    }
                    if self.grids.get(handle).is_none() {
                        self.grids.insert(
                            handle,
                            GpuGrid {
                                chunks: GridChunks::new(),
                                buffers: Vec::new(),
                                quads: Vec::new(),
                                glass: Vec::new(),
                                shadow_buffers: Vec::new(),
                                shadow_quads: Vec::new(),
                                shadow_built: None,
                                boxes: Vec::new(),
                                heights: Vec::new(),
                                shadow_heights: Vec::new(),
                            },
                        );
                    }
                    let written = self.write_grid(handle, grid).and_then(|()| {
                        if casting {
                            self.write_shadow_quads(handle, grid)
                        } else {
                            Ok(())
                        }
                    });
                    if let Err(e) = written {
                        // its chunks count as written: start over next frame
                        self.grids.remove(handle);
                        return Err(e);
                    }
                    let farthest = if limit > 0.0 {
                        limit + grid.map.cell_size
                    } else {
                        f32::INFINITY
                    };
                    let g = self
                        .grids
                        .get(handle)
                        .ok_or_else(|| not_prepared("a grid"))?;
                    // a column counts by the way to its middle along the ground, and its quads reach a cell beyond it at most
                    let sight = farthest + 2.0 * grid.map.cell_size;
                    let level = |p: Vec3| Vec3::new(p.x, eye.y, p.z);
                    for (chunk, &quads) in g.quads.iter().enumerate() {
                        let glass = &g.glass[chunk];
                        if quads == 0 && glass.is_empty() {
                            continue;
                        }
                        let (low, high) = g.boxes[chunk];
                        if !frame.view.sees(low, high)
                            || frame.view.distance(level(low), level(high)) > sight
                        {
                            self.stats.culled += 1;
                            continue;
                        }
                        for &(quad, alpha) in glass {
                            // the draw distance as the grid shader (and the CPU grid loop) applies it
                            let cx = quad[5][2] - eye.x;
                            let cz = quad[5][3] - eye.z;
                            if (cx * cx + cz * cz).sqrt() > farthest {
                                continue;
                            }
                            let what = GlassKind::Quad {
                                quad,
                                cull: true,
                                alpha,
                                add: false,
                            };
                            push_glass(
                                &mut self.glass,
                                frame.view.to_view(quad_centre(&quad)).z,
                                what,
                            );
                        }
                        if quads > 0 {
                            self.draws.push(Draw::Grid {
                                grid: handle,
                                chunk: chunk as u32,
                                vertices: quads * 6,
                                params: params(farthest, 0),
                            });
                        }
                    }
                    if casting {
                        // the CPU grid loop records the casters of the columns it draws and of
                        // those within the shadow box; the shadow-only quads of the latter only
                        let s = grid.map.cell_size;
                        let near_sun = o.shadow_half + s;
                        let cast = if limit > 0.0 {
                            farthest.max(near_sun)
                        } else {
                            f32::INFINITY
                        };
                        let chunks = g.quads.iter().zip(&g.shadow_quads).enumerate();
                        for (chunk, (&quads, &shadow_quads)) in chunks {
                            for (shadow_only, n, farthest) in
                                [(false, quads, cast), (true, shadow_quads, near_sun)]
                            {
                                if n > 0 {
                                    self.shadow_draws.push(ShadowDraw::Chunk {
                                        grid: handle,
                                        chunk: chunk as u32,
                                        shadow_only,
                                        vertices: n * 6,
                                        farthest,
                                    });
                                }
                            }
                            merge(&mut heights, g.heights[chunk]);
                            merge(&mut heights, g.shadow_heights[chunk]);
                        }
                        // the CPU records every see-through quad of those columns, back faces
                        // too, as a stippled caster
                        for &(quad, alpha) in g.glass.iter().flatten() {
                            let Some(alpha) = stipple(alpha) else {
                                continue;
                            };
                            let cx = quad[5][2] - eye.x;
                            let cz = quad[5][3] - eye.z;
                            if (cx * cx + cz * cz).sqrt() > cast {
                                continue;
                            }
                            let mut c = quad;
                            c[5][0] = alpha;
                            c[5][1] = f32::from_bits(c[5][1].to_bits() & !NO_CAST);
                            quad_heights(&[c], &mut heights);
                            self.caster_quads.push(c);
                        }
                    }
                }
                DrawItem::Mesh(handle, d) => {
                    if d.texture < 0 {
                        continue;
                    }
                    let Some(mesh) = scene.meshes.get(handle) else {
                        continue;
                    };
                    #[cfg(feature = "virtual-geometry")]
                    if self
                        .streams
                        .get(handle)
                        .is_some_and(|s| s.revision != mesh.revision())
                    {
                        self.streams.remove(handle);
                    }
                    // a posed mesh draws the triangles of its body
                    let posed = mesh.pose().and_then(|pose| {
                        let body = scene.meshes.get(pose.body())?;
                        Some((pose, body, body.skin()?))
                    });
                    let body = posed.map_or(mesh, |(_, body, _)| body);
                    let (tex, off) = scene.textures.resolve(d.texture, frame.time);
                    if scene.textures.get(tex).is_none() || body.vertices().is_empty() {
                        continue;
                    }
                    // The proxy can be much larger than the pool for repeated instances.
                    // Only upload it when a non-virtual pass actually consumes it.
                    #[cfg(feature = "virtual-geometry")]
                    let needs_proxy = self.streams.get(handle).is_none()
                        || blend_mode(d.blend).is_some()
                        || (casting
                            && d.cast
                            && self
                                .streams
                                .get(handle)
                                .is_some_and(|s| s.detail.shadow_texels.is_none()));
                    #[cfg(not(feature = "virtual-geometry"))]
                    let needs_proxy = true;
                    if needs_proxy
                        && self
                            .meshes
                            .get(handle)
                            .is_none_or(|m| m.revision != mesh.revision())
                    {
                        match posed {
                            Some((pose, body, skin)) => {
                                self.write_pose(handle, mesh.revision(), pose, body, skin)?;
                            }
                            None => self.write_mesh(handle, mesh)?,
                        }
                    }
                    if self.follows() {
                        self.follow(handle);
                    }
                    // a virtual mesh picks its parts on the GPU
                    let hidden = self.meshes.get(handle).is_some_and(|m| {
                        let reach = Vec3::splat(d.hairs.map_or(0.0, |_| HAIR_REACH));
                        let b = (m.bounds.0 - reach, m.bounds.1 + reach);
                        !shows(&frame.view, &b, d.sight)
                    });
                    #[cfg(feature = "virtual-geometry")]
                    let hidden = hidden && self.streams.get(handle).is_none();
                    self.stats.culled += u32::from(hidden);
                    let [du, dv] = off.unwrap_or([0.0, 0.0]);
                    let vertices = body.vertices().len() as u32;
                    let params = [du, dv, d.light, f32::from_bits(tex as u32)];
                    let texture = unlit(d.channels, tex as u32);
                    let Some(add) = blend_mode(d.blend) else {
                        #[cfg(feature = "virtual-geometry")]
                        if let Some(stream) = self.streams.get_mut(handle)
                            && !stream.active
                        {
                            self.active_streams.push(handle);
                            stream.prepare(self.frozen.as_ref().unwrap_or(&frame.view))?;
                        }
                        let u = d.wet.under;
                        // whole numbers this large are exact
                        let under = u32::from(u.r) | u32::from(u.g) << 8 | u32::from(u.b) << 16;
                        // the lining with 5 bits each, how much shows of both with 4
                        let l = d.wet.lining;
                        let bits = |v: u8, n: u32| u32::from(v) >> (8 - n);
                        // `TakeMuch` of scene3d_strand.hlsli
                        let s = d.wet.slime;
                        let much = (255.0 * d.wet.much.clamp(0.0, 1.0)).round() as u32;
                        let slime = bits(s.r, 5) << 8 | bits(s.g, 5) << 13 | bits(s.b, 5) << 18;
                        let much = much | slime | u32::from(s.a > 0) << 23;
                        let wet = (d.wet.to, much as f32);
                        let lining = bits(l.r, 5) | bits(l.g, 5) << 5 | bits(l.b, 5) << 10;
                        let lining = lining | bits(u.a, 4) << 15 | bits(l.a, 4) << 19;
                        let under = [under as f32, lining as f32];
                        let [a, b] = d.face.cheeks;
                        if !hidden {
                            let smooth = body.vertex_normals().is_some();
                            let layered = smooth && scene.textures.layers()[tex as usize].is_some();
                            let cull = d.cull && !self.both_sides;
                            if layered {
                                let second = if self.surfaces { LAYERED_NORMALS } else { 0 };
                                let program = LAYERED + usize::from(!cull) + second + self.rich;
                                self.pipelines.get(
                                    &mut self.shaders,
                                    program,
                                    self.scene_format,
                                )?;
                            }
                            self.draws.push(Draw::Mesh {
                                mesh: handle,
                                vertices,
                                params: [
                                    du,
                                    dv,
                                    d.light,
                                    texture,
                                    wet.0,
                                    wet.1,
                                    under[0],
                                    under[1],
                                    a.x,
                                    a.y,
                                    a.z,
                                    d.face.flush,
                                    b.x,
                                    b.y,
                                    b.z,
                                    d.face.sheen,
                                    d.face.pupil,
                                    0.,
                                    0.,
                                    0.,
                                ],
                                cull,
                                smooth,
                                layered,
                            });
                        }
                        let of = d.hairs.and_then(|h| Some((h, scene.hairs.get(h.hairs)?)));
                        if let (Some((h, hairs)), Some(_)) = (of, posed)
                            && scene.textures.get(h.texture).is_some()
                            && (!hidden || h.cast && casting && d.cast)
                        {
                            let cards = (mesh.revision(), body.triangle_count());
                            let texels = o.shadow_res.max(1) as f32;
                            let casts = h.cast && casting && d.cast;
                            let sun = (o.finest().filter(|_| casts && shadow_sun.is_some()))
                                .map(|half| 2.0 * half / texels);
                            let finest = |at: Vec3| {
                                let picked = light.picked().iter().filter(|_| casts);
                                let lamps = picked.filter_map(|&(id, _)| {
                                    let l = scene.lights.get(id).filter(|l| l.shadows)?;
                                    let tan = l.cone.map_or(1.0, |c| c.shape().map_tan());
                                    let far = (l.pos - at).length();
                                    HairCast::lamp_texel(far, tan, o.lamp_res(l))
                                });
                                lamps.chain(sun).reduce(f32::min)
                            };
                            let planned =
                                self.write_hair(handle, cards, h, hairs, (&frame.view, finest))?;
                            if let Some((vertices, cast)) = planned {
                                let per = f32::from_bits(hairs.per() as u32);
                                let texture = unlit(d.channels, h.texture as u32);
                                if !hidden {
                                    self.hair_draws.push(Draw::Hairs {
                                        mesh: handle,
                                        vertices,
                                        params: [
                                            per,
                                            f32::from(u8::from(sun.is_some())),
                                            d.light,
                                            texture,
                                            wet.0,
                                            wet.1,
                                            0.0,
                                            0.0,
                                        ],
                                    });
                                }
                                if casts {
                                    let sun = sun.map_or(0, |texel| cast.enough(texel));
                                    self.hair_casts.push((cast, sun));
                                }
                            }
                        }
                        if casting && d.cast {
                            #[cfg(feature = "virtual-geometry")]
                            if let Some(s) = self
                                .streams
                                .get(handle)
                                .filter(|s| s.detail.shadow_texels.is_some())
                            {
                                for b in &s.batches {
                                    let root = &s.records[b.first as usize];
                                    merge(
                                        &mut heights,
                                        (root[0][1] - root[1][1], root[0][1] + root[1][1]),
                                    );
                                }
                                self.shadow_draws.push(ShadowDraw::Mesh {
                                    mesh: handle,
                                    vertices,
                                    params: [du, dv, 1., params[3]],
                                    virtual_pages: true,
                                });
                                continue;
                            }
                            self.cast_mesh(handle, vertices, params, 1.0, &mut heights)?;
                        }
                        continue;
                    };
                    if let Some(alpha) = stipple(d.alpha).filter(|_| casting && d.cast && !add) {
                        self.cast_mesh(handle, vertices, params, alpha, &mut heights)?;
                    }
                    if hidden {
                        continue;
                    }
                    let centre = self
                        .meshes
                        .get(handle)
                        .ok_or_else(|| not_prepared("a mesh"))?
                        .centre;
                    let what = GlassKind::Mesh {
                        mesh: handle,
                        vertices,
                        params: [du, dv, d.light, texture],
                        cull: d.cull,
                        alpha: d.alpha,
                        add,
                        bend: self.bend_of(&d),
                    };
                    push_glass(&mut self.glass, frame.view.to_view(centre).z, what);
                }
                DrawItem::Crowd(handle, d) => {
                    self.prepare_crowd(frame, handle, &d, casting, &mut heights)?;
                }
                DrawItem::Sprite(s) => {
                    // an unknown texture is culled in the shader; sprites have no draw distance
                    // (as on the CPU)
                    let face = s.quad(&frame.view);
                    let mut quad = grid_quad(&face, [eye.x, eye.z]);
                    // point lights light a billboard as facing them and look up its shadow on its axis
                    // (the CPU's BILLBOARD samples); sprites have no draw distance, so the axis takes
                    // the column centre's place
                    if s.flags & SPRITE_BILLBOARD != 0 {
                        quad[5][2] = s.position.x;
                        quad[5][3] = s.position.z;
                        quad[6][3] = 1.0;
                    }
                    let blend = blend_mode(s.blend);
                    // a sprite casts as the CPU's draw_sprite_body records it: a billboard turned
                    // towards each light, any other one its face; opaque, or stippled when alpha
                    // blended
                    let alpha = match blend {
                        None => Some(1.0),
                        Some(false) => stipple(s.alpha),
                        Some(true) => None,
                    };
                    if let Some(alpha) = alpha
                        && casting
                        && s.flags & SPRITE_NO_SHADOW == 0
                        && s.texture >= 0
                    {
                        if s.flags & SPRITE_BILLBOARD != 0 {
                            widen(&mut heights, s.position.y);
                            widen(&mut heights, s.position.y + s.height);
                            self.billboards.push(Sprite { alpha, ..s });
                        } else {
                            let mut c = quad;
                            c[5][0] = alpha;
                            quad_heights(&[c], &mut heights);
                            self.caster_quads.push(c);
                        }
                    }
                    if let Some(add) = blend {
                        let what = GlassKind::Quad {
                            quad,
                            cull: false,
                            alpha: s.alpha,
                            add,
                        };
                        push_glass(
                            &mut self.glass,
                            frame.view.to_view(quad_centre(&quad)).z,
                            what,
                        );
                        continue;
                    }
                    match self.draws.last_mut() {
                        Some(Draw::Sprites { quads, .. }) => *quads += 1,
                        _ => self.draws.push(Draw::Sprites {
                            quads: 1,
                            params: params(f32::INFINITY, self.sprite_quads.len()),
                        }),
                    }
                    self.sprite_quads.push(quad);
                }
                DrawItem::Emitters(grid) => {
                    if scene.emitters.is_empty() || particle_count >= PARTICLE_BUDGET {
                        continue;
                    }
                    let grid = grid.and_then(|h| scene.grids.get(h)).map(|g| &g.map);
                    scene
                        .emitters
                        .particles(frame.time, grid, &mut self.emitted);
                    let emitted = std::mem::take(&mut self.emitted);
                    for e in &emitted {
                        if particle_count >= PARTICLE_BUDGET {
                            break;
                        }
                        particle_count += 1;
                        self.push_particle(frame, &light, &e.particle, e.stretch, (w, h));
                    }
                    self.emitted = emitted;
                }
                DrawItem::Swarm(handle) => {
                    if let Some(s) = scene.swarms.get(handle) {
                        self.push_swarm(frame, s);
                    }
                }
                DrawItem::Ribbon(handle) => {
                    if let Some(r) = scene.ribbons.get(handle) {
                        self.push_ribbon(frame, r);
                    }
                }
                DrawItem::Particle(p) => {
                    if particle_count < PARTICLE_BUDGET {
                        particle_count += 1;
                        self.push_particle(frame, &light, &p, 1.0, (w, h));
                    }
                }
            }
        }
        self.sort_glass([eye.x, eye.z], material_count);
        if !self.caster_quads.is_empty() {
            self.shadow_draws.push(ShadowDraw::Casters {
                first: 0,
                vertices: self.caster_quads.len() as u32 * 6,
                sun: false,
            });
        }
        if let Some(fwd) = sun_fwd
            && !self.billboards.is_empty()
        {
            let first = self.caster_quads.len() as u32;
            let turned = self.billboards.iter().map(|s| billboard_caster(s, -fwd));
            self.caster_quads.extend(turned);
            self.shadow_draws.push(ShadowDraw::Casters {
                first,
                vertices: self.billboards.len() as u32 * 6,
                sun: true,
            });
        }
        let levels = o.levels() > 0;
        if levels {
            self.sort_casters(frame);
        }
        // the map always exists: the surface programs bind it
        let res = o.shadow_res.max(1);
        let own = shadow_sun.is_some() && !levels;
        let size = if own { res } else { 1 };
        let near = near_boxes(o).filter(|_| own);
        let wide = size * (1 + near.clone().count() as u32);
        if self
            .shadow_map
            .as_ref()
            .is_none_or(|t| own && (t.desc().width, t.desc().height) != (wide, size))
        {
            self.shadow_map = None;
            self.shadow_depth = None;
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ.0,
            );
            let desc = TextureDesc::new(wide, size, SHADOW_FORMAT, usage);
            self.shadow_map = Some(Texture::new(self.gpu, desc)?);
            self.shadow_depth = Some(Texture::depth_target(self.gpu, wide, size, DEPTH_FORMAT)?);
            self.shadow_key = None;
        }
        self.sun_near.clear();
        let wide_box = shadow_sun
            .filter(|_| !self.shadow_draws.is_empty())
            .and_then(|s| sun_box(&s, eye, o.shadow_half, res as usize, heights.0, heights.1));
        if let Some(b) = wide_box {
            light.set_sun_shadow(&b, res, o.shadow_bias);
            self.sun = sun_rows(&b);
            self.sun_anchor = sun_anchor(&b, res);
            if levels {
                self.prepare_levels(frame, &b, &mut light)?;
            }
            for (k, half) in near.enumerate() {
                let at = eye + frame.view.forward * (0.7 * half);
                let small = shadow_sun.and_then(|s| sun_box(&s, at, half, res as usize, 0.0, 0.0));
                let Some(small) = small else { break };
                // the depth of every caster the wide box takes: a far wall shades the near
                let small = SunBox {
                    near: b.near,
                    far: b.far,
                    ..small
                };
                light.set_near_sun_shadow(k, &small);
                let [x, y, ..] = sun_anchor(&small, res);
                let left = (k as i64 + 1) * i64::from(res);
                let x = (i64::from(x) - left).rem_euclid(4) as i32;
                self.sun_near.push((sun_rows(&small), [x, y, 0, 0]));
            }
            let key = self.shadow_key_of(frame, &b, res);
            if own && self.shadow_key != Some(key) {
                self.shadow_pending = Some(key);
                self.stats.shadow_maps_rebuilt = 1;
            }
        }
        if casting {
            self.prepare_cubes(frame, &mut light)?;
        }
        self.ensure_cube_atlas()?;
        self.stats.shadow_maps_rebuilt += self.cube_jobs.len() as u32;
        let hairs = self.hair_casts.len() as u32;
        let (kept_maps, kept_draws) = self.levels.count(hairs);
        self.stats.shadow_maps_rebuilt += kept_maps;
        if (self.shadow_pending.is_some() || !self.cube_jobs.is_empty() || kept_draws > 0)
            && !self.caster_quads.is_empty()
        {
            self.casters
                .write(bytemuck::cast_slice(&self.caster_quads))?;
            self.casters_pending = true;
        }
        if let Some(skins) = &mut self.skins {
            skins.write()?;
        }
        self.light = light.uniform;
        self.write_flights()?;
        if !self.particle_list.is_empty() {
            self.particles
                .write(bytemuck::cast_slice(&self.particle_list))?;
        }
        if !self.sprite_quads.is_empty() {
            self.sprites
                .write(bytemuck::cast_slice(&self.sprite_quads))?;
        }
        if let Some(inspect) = o.inspect {
            let blends = inspect == Inspect::Overdraw;
            self.draws.retain_mut(|d| match d {
                Draw::Blend { program, .. } => {
                    // the additive twin counts, whatever the draw does
                    *program = BLEND_QUADS + ((*program - BLEND_QUADS) | 1);
                    blends
                }
                Draw::Flight(_, add) => {
                    *add = true;
                    blends
                }
                Draw::Backdrop { .. } => false,
                _ => true,
            });
        }
        if self.follows() {
            self.prepare_ways(full, (w, h))?;
        }
        if o.lighting {
            self.stats.lights = light.picked().len() as u32;
        }
        self.count_draws();
        self.target = Some((format, full.0, full.1));
        Ok(())
    }

    /// The counters of [`Stats3d`] over the frame's finished draws.
    fn count_draws(&mut self) {
        let s = &mut self.stats;
        s.draws = (self.draws.len() + self.hair_draws.len()) as u32;
        s.shadow_draws = self
            .cube_jobs
            .iter()
            .map(|j| {
                j.faces()
                    * (j.draws.1 - j.draws.0
                        + (j.hairs.1 - j.hairs.0)
                        + u32::from(j.billboards.1 > j.billboards.0))
            })
            .sum();
        if self.shadow_pending.is_some() {
            let maps = 1 + self.sun_near.len() as u32;
            s.shadow_draws += maps * self.shadow_draws.len() as u32 + self.hair_casts.len() as u32;
        }
        s.shadow_draws += self.levels.count(self.hair_casts.len() as u32).1;
        for d in self.draws.iter().chain(&self.hair_draws) {
            s.vertices += match *d {
                #[cfg(feature = "virtual-geometry")]
                Draw::Mesh { mesh, .. } if self.streams.get(mesh).is_some() => 0,
                Draw::Grid { vertices, .. }
                | Draw::Mesh { vertices, .. }
                | Draw::Hairs { vertices, .. } => vertices,
                Draw::Blend { vertices, .. } => {
                    s.transparent += 1;
                    vertices
                }
                Draw::Crowd(_, d) => d.vertices * d.count,
                Draw::Flight(f, _) => {
                    s.transparent += 1;
                    match f {
                        Flight::Swarm(_, count) => 6 * count,
                        Flight::Ribbon([_, points, ..], _) => 6 * (points - 1),
                    }
                }
                Draw::Particles { count, .. } => 6 * count,
                Draw::Sprites { quads, .. } => 6 * quads,
                Draw::Backdrop { .. } => 3,
            };
        }
    }

    /// One particle as the CPU's draw_particle, `stretch` times taller than wide: opaque ones
    /// into the frame's particle buffer (one draw per run), blended ones (additive by flag, else
    /// alpha below 1) among the transparent entries. Lit once per particle by `light`.
    fn push_particle(
        &mut self,
        frame: &Frame3d<'_>,
        light: &FrameLight,
        p: &Particle,
        stretch: f32,
        (w, h): (u32, u32),
    ) {
        let scene = frame.scene;
        let Some(r) = particle_rect(&frame.view, w as usize, h as usize, p, stretch) else {
            return;
        };
        let add = p.flags & PARTICLE_ADDITIVE != 0;
        let blend = add || p.alpha < 1.0;
        let id = if p.texture >= 0 {
            let (tex, _) = scene.textures.resolve(p.texture, frame.time);
            if scene.textures.get(tex).is_none() {
                return;
            }
            tex as u32
        } else {
            u32::MAX
        };
        let t = p.color.to_linear();
        let t = light.particle(&scene.lights, p, [t.r, t.g, t.b]);
        let near = frame.view.near;
        let mode = if add { 1.0 } else { 0.0 };
        let rec: GpuParticle = [
            [r.x0, r.y0, r.x1, r.y1],
            [r.left, r.top, r.width, r.height],
            [near / r.z, f32::from_bits(id), p.alpha, mode],
            [t[0], t[1], t[2], 0.0],
        ];
        if blend {
            push_glass(&mut self.glass, r.z, GlassKind::Particle(rec));
            return;
        }
        let first = self.particle_list.len() as u32;
        self.particle_list.push(rec);
        match self.draws.last_mut() {
            Some(Draw::Particles { count, .. }) => *count += 1,
            _ => self.draws.push(Draw::Particles { first, count: 1 }),
        }
    }

    /// The depth target at `w` x `h`. `sampled`: programs read it after the draws (depth
    /// pyramid, ambient occlusion); a target that could be read stays readable at a new size.
    fn ensure_depth(&mut self, w: u32, h: u32, sampled: bool) -> Result<(), Diagnostic> {
        let readable = |d: &Texture<'_>| d.desc().usage.0 & SDL_GPU_TEXTUREUSAGE_SAMPLER.0 != 0;
        let fits = |d: &Texture<'_>| {
            (d.desc().width, d.desc().height) == (w, h) && (readable(d) || !sampled)
        };
        if self.depth.as_ref().is_some_and(fits) {
            return Ok(());
        }
        let sampled = sampled || self.depth.as_ref().is_some_and(readable);
        // the old target goes before the new one comes
        self.depth = None;
        self.depth = Some(if sampled {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            );
            Texture::new(self.gpu, TextureDesc::new(w, h, DEPTH_FORMAT, usage))?
        } else {
            Texture::depth_target(self.gpu, w, h, DEPTH_FORMAT)?
        });
        Ok(())
    }

    /// The look pass of the frame (C6): its uniform, the picture and surface targets at the
    /// target size `size`, and the palette tables when the palette changed. Without it the scene
    /// draws into the target of format `format`.
    fn prepare_look(
        &mut self,
        frame: &Frame3d<'_>,
        size: (u32, u32),
        format: SDL_GPUTextureFormat,
    ) -> Result<(), Diagnostic> {
        let o = &frame.options;
        let palette = frame.palette.filter(|_| o.quantize);
        let outlines = o.outlines.as_ref();
        self.surfaces = outlines.is_some() || self.relight.is_some();
        self.pixel = None;
        self.scene_format = format;
        let pixel = palette.is_some() || outlines.is_some();
        let surface = if self.surfaces { size } else { (1, 1) };
        for (on, map, size, format) in [
            (pixel, &mut self.picture, size, PICTURE_FORMAT),
            (
                pixel || self.surfaces,
                &mut self.surface,
                surface,
                SURFACE_FORMAT,
            ),
        ] {
            if on {
                let read = SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ;
                cover::fit(map, self.gpu, size, format, read)?;
            }
        }
        if !pixel {
            return Ok(());
        }
        self.scene_format = PICTURE_FORMAT;
        let colors = palette.map_or(&[][..], |p| p.colors());
        if self.palette.bytes == 0 || self.palette_colors != colors {
            match palette {
                Some(p) => palette_table(p, &mut self.palette_bytes),
                None => self.palette_bytes.clear(),
            }
            self.palette.write(&self.palette_bytes)?;
            self.palette_colors.clear();
            self.palette_colors.extend_from_slice(colors);
            self.palette_pending = true;
        }
        let dither = o.dither.then_some(o.dither_strength);
        let n = colors.len();
        self.pixel = Some(pixel_uniform(n, dither, o.lighting, outlines));
        Ok(())
    }

    /// Sorts the frame's transparent entries far to near (at equal depth in list order) and turns
    /// them into draws after the opaque ones: quads go into the sprite buffer after the sprites,
    /// particles into the particle buffer after the opaque ones, one draw per run of a mode.
    fn sort_glass(&mut self, eye: [f32; 2], material_count: f32) {
        self.glass
            .sort_unstable_by(|a, b| b.depth.total_cmp(&a.depth).then(a.seq.cmp(&b.seq)));
        let mode = |add: bool| if add { 1.0 } else { 0.0 };
        for g in &self.glass {
            match g.what {
                GlassKind::Quad {
                    quad,
                    cull,
                    alpha,
                    add,
                } => {
                    let first = f32::from_bits(self.sprite_quads.len() as u32);
                    self.sprite_quads.push(quad);
                    self.draws.push(Draw::Blend {
                        program: BLEND_QUADS + 2 * cull as usize + add as usize,
                        source: Source::Quads,
                        vertices: 6,
                        // the draw distance was applied when the quad was taken
                        params: [
                            eye[0],
                            eye[1],
                            f32::INFINITY,
                            material_count,
                            first,
                            0.0,
                            0.0,
                            0.0,
                        ],
                        blend: [alpha, mode(add), 0.0, 0.0],
                    });
                }
                GlassKind::Mesh {
                    mesh,
                    vertices,
                    params: [du, dv, light, tex],
                    cull,
                    alpha,
                    add,
                    bend,
                } => self.draws.push(Draw::Blend {
                    program: if bend > 0.0 {
                        BEND + cull as usize
                    } else {
                        BLEND_MESH + 2 * cull as usize + add as usize
                    },
                    source: Source::Mesh(mesh),
                    vertices,
                    params: [du, dv, light, tex, 0.0, 0.0, 0.0, 0.0],
                    blend: [alpha, mode(add), bend, 0.0],
                }),
                GlassKind::Flight(f, add) => self.draws.push(Draw::Flight(f, add)),
                GlassKind::Particle(p) => {
                    let program = BLEND_PARTICLES + (p[2][3] != 0.0) as usize;
                    match self.draws.last_mut() {
                        Some(Draw::Blend {
                            program: last,
                            source: Source::Particles,
                            vertices,
                            ..
                        }) if *last == program => *vertices += 6,
                        _ => {
                            let first = f32::from_bits(self.particle_list.len() as u32);
                            self.draws.push(Draw::Blend {
                                program,
                                source: Source::Particles,
                                vertices: 6,
                                params: [first, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                                blend: [0.0; 4],
                            });
                        }
                    }
                    self.particle_list.push(p);
                }
            }
        }
    }

    fn write_grid(
        &mut self,
        handle: Handle<SceneGrid>,
        grid: &SceneGrid,
    ) -> Result<(), Diagnostic> {
        let gpu = self.gpu;
        let g = self
            .grids
            .get_mut(handle)
            .ok_or_else(|| not_prepared("a grid"))?;
        g.chunks.refresh(grid, &mut self.stale);
        g.buffers
            .resize_with(g.chunks.len(), || Buffer::new(gpu, "grid chunk"));
        g.quads.resize(g.chunks.len(), 0);
        g.glass.resize_with(g.chunks.len(), Vec::new);
        g.boxes.resize(g.chunks.len(), Bounds::default());
        g.heights.resize(g.chunks.len(), NO_HEIGHTS);
        // shadow-only quads also read columns two away (`solid_top` of a neighbour): any change
        // rebuilds them all
        if !self.stale.is_empty() {
            g.shadow_built = None;
        }
        for chunk in self.stale.iter() {
            g.chunks
                .build(grid, chunk, &mut self.quad_scratch, &mut g.glass[chunk]);
            g.quads[chunk] = self.quad_scratch.len() as u32;
            g.heights[chunk] = NO_HEIGHTS;
            quad_heights(&self.quad_scratch, &mut g.heights[chunk]);
            let glass = g.glass[chunk].iter().map(|(quad, _)| quad);
            g.boxes[chunk] = bounds(corners(self.quad_scratch.iter().chain(glass)));
            if self.quad_scratch.is_empty() {
                continue;
            }
            g.buffers[chunk].write(bytemuck::cast_slice(&self.quad_scratch))?;
            self.uploads.push(Upload::Chunk(handle, chunk as u32));
            self.stats.chunk_uploads += 1;
        }
        Ok(())
    }

    /// Brings the shadow-only quads of a grid up to date (after `write_grid`, with the frame's
    /// opacity from `update_opacity`).
    fn write_shadow_quads(
        &mut self,
        handle: Handle<SceneGrid>,
        grid: &SceneGrid,
    ) -> Result<(), Diagnostic> {
        let gpu = self.gpu;
        let g = self
            .grids
            .get_mut(handle)
            .ok_or_else(|| not_prepared("a grid"))?;
        if g.shadow_built == Some(self.opacity_gen) {
            return Ok(());
        }
        let n = g.chunks.len();
        g.shadow_buffers
            .resize_with(n, || Buffer::new(gpu, "grid shadow quads"));
        g.shadow_quads.resize(n, 0);
        g.shadow_heights.resize(n, NO_HEIGHTS);
        let opaque = &self.opaque;
        let opaque = |t: i32| t >= 0 && opaque.get(t as usize).copied().unwrap_or(false);
        for chunk in 0..n {
            build_shadow(
                grid,
                chunk,
                &opaque,
                &mut self.quad_cache,
                &mut self.quad_scratch,
            );
            g.shadow_quads[chunk] = self.quad_scratch.len() as u32;
            g.shadow_heights[chunk] = NO_HEIGHTS;
            quad_heights(&self.quad_scratch, &mut g.shadow_heights[chunk]);
            if self.quad_scratch.is_empty() {
                continue;
            }
            g.shadow_buffers[chunk].write(bytemuck::cast_slice(&self.quad_scratch))?;
            self.uploads.push(Upload::ShadowChunk(handle, chunk as u32));
        }
        g.shadow_built = Some(self.opacity_gen);
        Ok(())
    }

    /// Takes each texture's opacity at `time` (`Textures::is_opaque`); a change makes every
    /// grid's shadow-only quads stale (a closed opaque wall hides the block face behind it).
    fn update_opacity(&mut self, scene: &Scene3d, time: f64) {
        let t = &scene.textures;
        let mut changed = self.opaque.len() != t.len();
        self.opaque.resize(t.len(), false);
        for (id, o) in self.opaque.iter_mut().enumerate() {
            let now = t.is_opaque(id as i32, time);
            changed |= *o != now;
            *o = now;
        }
        if changed {
            self.opacity_gen += 1;
        }
    }

    /// The key of the sun map's content: what the shadow programs read.
    fn shadow_key_of(&self, frame: &Frame3d<'_>, b: &SunBox, res: u32) -> u64 {
        let mut h = StableHasher::default();
        let mut f = |v: f32| h.write_u32(v.to_bits());
        for v in [b.origin, b.right, b.up, b.fwd] {
            [v.x, v.y, v.z].into_iter().for_each(&mut f);
        }
        let o = &frame.options;
        let eye = frame.view.stand();
        // the eye picks the grid columns that cast
        for v in [b.half, b.near, b.far, eye.x, eye.z, o.draw_distance] {
            f(v);
        }
        h.write_u32(res);
        for v in self.sun_near.iter().flat_map(|(rows, _)| rows[0]) {
            h.write_u32(v.to_bits());
        }
        h.write_u64(self.texture_key(frame.scene));
        for d in &self.shadow_draws {
            self.hash_draw(frame.scene, d, &mut h);
        }
        for d in &self.hair_casts {
            h.write_u32(d.1);
        }
        h.finish()
    }

    /// What the casters' textures look like to the shadow programs. Texture coordinates and
    /// scroll offsets of opaque textures leave a map unchanged and stay out (as the CPU's key).
    fn texture_key(&self, scene: &Scene3d) -> u64 {
        let mut h = StableHasher::default();
        h.write_u64(scene.textures.revision().0);
        for (id, m) in self.material_table.iter().enumerate() {
            h.write_u32(m[0]);
            if !self.is_opaque(id as u32) {
                h.write_u32(m[1]);
                h.write_u32(m[2]);
                h.write_u32(m[3]);
            }
        }
        self.opaque.iter().for_each(|&o| h.write_u8(o as u8));
        h.finish()
    }

    fn is_opaque(&self, id: u32) -> bool {
        self.opaque.get(id as usize).copied().unwrap_or(false)
    }

    /// Adds what draw `d` puts into a map to `h`.
    fn hash_draw(&self, scene: &Scene3d, d: &ShadowDraw, h: &mut StableHasher) {
        match *d {
            ShadowDraw::Chunk {
                grid,
                chunk,
                shadow_only,
                farthest,
                ..
            } => {
                grid.hash(h);
                if let Some(g) = scene.grids.get(grid) {
                    h.write_u64(g.mesh().revision().0);
                }
                h.write_u32(chunk);
                h.write_u8(shadow_only as u8);
                h.write_u32(farthest.to_bits());
            }
            ShadowDraw::Casters {
                first, vertices, ..
            } => self.hash_quads(first, vertices / 6, h),
            ShadowDraw::Mesh {
                mesh,
                params,
                #[cfg(feature = "virtual-geometry")]
                virtual_pages,
                ..
            } => {
                #[cfg(feature = "virtual-geometry")]
                if virtual_pages && let Some(s) = self.streams.get(mesh) {
                    h.write_u64(s.generation);
                    h.write_u32(s.detail.shadow_texels.unwrap_or_default().to_bits());
                }
                mesh.hash(h);
                if let Some(m) = self.meshes.get(mesh) {
                    h.write_u64(m.revision.0);
                }
                let tex = params[3].to_bits();
                h.write_u32(tex);
                h.write_u32(params[2].to_bits()); // caster alpha
                if !self.is_opaque(tex) {
                    h.write_u32(params[0].to_bits());
                    h.write_u32(params[1].to_bits());
                }
            }
            ShadowDraw::Crowd(ref d) => {
                d.crowd.hash(h);
                if let Some(c) = self.crowds.get(d.crowd) {
                    c.hash_into(h);
                }
                let all = d.uniform.iter().chain([&d.params]).flatten();
                all.for_each(|v| h.write_u32(v.to_bits()));
            }
        }
    }

    fn hash_quads(&self, first: u32, count: u32, h: &mut StableHasher) {
        let quads = &self.caster_quads[first as usize..(first + count) as usize];
        quads
            .iter()
            .flatten()
            .flatten()
            .for_each(|v| h.write_u32(v.to_bits()));
    }

    /// The cubes of the frame's shadowing point lights: an atlas row each (kept by light), the
    /// draws that can reach the light, its billboards turned towards it and its key; a light
    /// whose key changed gets a [`CubeJob`]. As the CPU's `update_shadow_maps`, casters beyond the
    /// distance at which they can change no lookup stay out of a light's draws and key.
    fn prepare_cubes(
        &mut self,
        frame: &Frame3d<'_>,
        light: &mut FrameLight,
    ) -> Result<(), Diagnostic> {
        let scene = frame.scene;
        let o = &frame.options;
        if self.shadow_draws.is_empty() && self.billboards.is_empty() {
            return Ok(());
        }
        let shadowing = |id: u32| scene.lights.get(id).filter(|l| l.shadows);
        self.place_cubes(scene, light, o)?;
        let mut ids = [0; MAX_LIGHTS];
        let count = light.picked().len();
        for (i, &(id, _)) in light.picked().iter().enumerate() {
            ids[i] = id;
        }
        let ids = &ids[..count];
        let textures = self.texture_key(scene);
        let eye = frame.view.stand();
        for (k, &id) in ids.iter().enumerate() {
            let Some(l) = shadowing(id) else {
                continue;
            };
            let slot = self
                .cube_rows
                .iter()
                .position(|r| r.is_some_and(|r| r.light == id))
                .ok_or_else(|| not_prepared("a cube atlas cell"))?;
            let place = self.cube_rows[slot].ok_or_else(|| not_prepared("a cube atlas cell"))?;
            let res = place.res;
            light.set_point_shadow(k, place.at, res, o.shadow_bias);
            let cone = l.cone.map(|c| c.shape());
            let tan = cone.map_or(1.0, |c| c.map_tan());
            // as the CPU: a lookup lies within radius * (1 + 3 / res) of the light with a bias of
            // at most 3 |bias|; a blocker's depth on a face is at least its distance / sqrt(3).
            // A cone's map is `tan` times as wide as a face.
            let reach = l.radius * (1.0 + 3.0 * tan / res as f32) + 3.0 * o.shadow_bias.abs();
            let skip = (1.0 + 2.0 * tan * tan).sqrt() * reach * 1.001 + 1e-3;
            let mut h = StableHasher::default();
            h.write_u64(textures);
            h.write_u32(res);
            [l.pos.x, l.pos.y, l.pos.z]
                .iter()
                .for_each(|v| h.write_u32(v.to_bits()));
            for v in cone.iter().flat_map(|c| [c.axis, c.right, c.up]) {
                [v.x, v.y, v.z]
                    .iter()
                    .for_each(|v| h.write_u32(v.to_bits()));
            }
            let first = self.cube_draws.len() as u32;
            for i in 0..self.shadow_draws.len() {
                let d = self.shadow_draws[i];
                if let ShadowDraw::Casters { sun: true, .. } = d {
                    continue;
                }
                if let ShadowDraw::Chunk {
                    grid,
                    chunk,
                    shadow_only,
                    farthest,
                    ..
                } = d
                {
                    let (Some(sg), Some(g)) = (scene.grids.get(grid), self.grids.get(grid)) else {
                        continue;
                    };
                    let heights = if shadow_only {
                        g.shadow_heights[chunk as usize]
                    } else {
                        g.heights[chunk as usize]
                    };
                    let (near, all_cast) =
                        chunk_reach(&sg.map, chunk, heights, l.pos, eye, farthest);
                    if near > skip {
                        continue;
                    }
                    // the eye picks the casting columns only where the draw distance cuts the chunk
                    if !all_cast {
                        h.write_u32(eye.x.to_bits());
                        h.write_u32(eye.z.to_bits());
                    }
                }
                if let ShadowDraw::Crowd(d) = &d
                    && !self.crowd_reaches(d, l.pos, skip)
                {
                    continue;
                }
                self.hash_draw(scene, &d, &mut h);
                self.cube_draws.push(i as u32);
            }
            let draws = (first, self.cube_draws.len() as u32);
            let first = self.cube_hairs.len() as u32;
            for (i, (cast, _)) in self.hair_casts.iter().enumerate() {
                let far = (cast.centre - l.pos).length();
                let texel = HairCast::lamp_texel(far, tan, res).filter(|_| far < skip);
                if let Some(texel) = texel {
                    let vertices = cast.enough(texel);
                    h.write_u32(vertices);
                    self.cube_hairs.push((i as u32, vertices));
                }
            }
            let hairs = (first, self.cube_hairs.len() as u32);
            let first = self.caster_quads.len() as u32;
            let turned = self
                .billboards
                .iter()
                .map(|s| billboard_caster(s, l.pos - s.position));
            self.caster_quads.extend(turned);
            let billboards = (first, self.caster_quads.len() as u32);
            self.hash_quads(first, billboards.1 - first, &mut h);
            let key = h.finish();
            if place.key == Some(key) {
                continue;
            }
            self.cube_jobs.push(CubeJob {
                slot,
                key,
                pos: l.pos,
                cone,
                draws,
                hairs,
                billboards,
            });
        }
        Ok(())
    }

    /// Gives every shadowing light of the frame its place in the atlas. Lights keep their place
    /// while they cast in the same size; where one finds none, all are packed anew. A new
    /// `point_shadow_res` starts the atlas anew.
    fn place_cubes(
        &mut self,
        scene: &Scene3d,
        light: &FrameLight,
        o: &Options3d,
    ) -> Result<(), Diagnostic> {
        let mut wanted = [None; MAX_LIGHTS];
        for (w, &(id, _)) in wanted.iter_mut().zip(light.picked()) {
            let l = scene.lights.get(id).filter(|l| l.shadows);
            *w = l.map(|l| CubeRow {
                light: id,
                cone: l.cone.is_some(),
                at: (0, 0),
                res: o.lamp_res(l),
                key: None,
            });
        }
        for place in &mut self.cube_rows {
            if place.is_some_and(|p| !wanted.iter().flatten().any(|w| w.fits(&p))) {
                *place = None;
            }
        }
        if wanted.iter().all(Option::is_none) {
            return Ok(());
        }
        if self.cube_size.0 != o.point_shadow_res {
            self.cube_map = None;
            self.cube_depth = None;
            self.cube_size = (o.point_shadow_res, 0, 0);
            self.cube_rows = [None; MAX_LIGHTS];
        }
        let (_, had_width, had_height) = self.cube_size;
        if self.fill_cubes(&wanted, (had_width, had_height)).is_some() {
            return Ok(());
        }
        self.cube_rows = [None; MAX_LIGHTS];
        // the large ones first: small ones find room beside them
        wanted.sort_unstable_by_key(|w| w.map(|w| (Reverse(w.res), w.light)));
        let all = || wanted.iter().flatten();
        let widest = all().map(CubeRow::width).fold(had_width, u32::max);
        let cones = all().filter(|w| w.cone).take(6).map(CubeRow::width).sum();
        let width = widest.max(cones);
        let height = self
            .fill_cubes(&wanted, (width, u32::MAX))
            .ok_or_else(|| not_prepared("a cube atlas cell"))?
            .max(had_height);
        if (width, height) != (had_width, had_height) {
            self.cube_map = None;
            self.cube_depth = None;
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ.0,
            );
            self.cube_map = Some(Texture::new(
                self.gpu,
                TextureDesc::new(width, height, SHADOW_FORMAT, usage),
            )?);
            self.cube_depth = Some(Texture::depth_target(
                self.gpu,
                width,
                height,
                DEPTH_FORMAT,
            )?);
            self.cube_size = (o.point_shadow_res, width, height);
        }
        Ok(())
    }

    /// Places the `wanted` lights that have no place yet in an atlas of this size, each in the
    /// topmost corner between the others that has room for it. How far down they reach, or
    /// `None` if one finds no place.
    fn fill_cubes(
        &mut self,
        wanted: &[Option<CubeRow>],
        (width, height): (u32, u32),
    ) -> Option<u32> {
        for w in wanted.iter().flatten() {
            let used = || self.cube_rows.iter().flatten();
            if used().any(|r| r.fits(w)) {
                continue;
            }
            let rights = || once(0).chain(used().map(CubeRow::right));
            let place = once(0)
                .chain(used().map(CubeRow::bottom))
                .flat_map(|y| rights().map(move |x| CubeRow { at: (x, y), ..*w }))
                .filter(|p| p.right() <= width && p.bottom() <= height)
                .filter(|p| used().all(|r| p.is_beside(r)))
                .min_by_key(|p| (p.at.1, p.at.0))?;
            let free = self.cube_rows.iter().position(Option::is_none)?;
            self.cube_rows[free] = Some(place);
        }
        self.cube_rows.iter().flatten().map(CubeRow::bottom).max()
    }

    /// The atlas always exists: the surface programs bind it.
    fn ensure_cube_atlas(&mut self) -> Result<(), Diagnostic> {
        if self.cube_map.is_none() {
            let usage = SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ.0,
            );
            self.cube_map = Some(Texture::new(
                self.gpu,
                TextureDesc::new(1, 1, SHADOW_FORMAT, usage),
            )?);
        }
        Ok(())
    }

    /// Casts mesh `mesh` (written) with draw `params` and caster `alpha` into the frame's maps.
    fn cast_mesh(
        &mut self,
        mesh: Handle<Mesh>,
        vertices: u32,
        params: [f32; 4],
        alpha: f32,
        heights: &mut (f32, f32),
    ) -> Result<(), Diagnostic> {
        let [du, dv, _, tex] = params;
        self.shadow_draws.push(ShadowDraw::Mesh {
            mesh,
            vertices,
            params: [du, dv, alpha, tex],
            #[cfg(feature = "virtual-geometry")]
            virtual_pages: false,
        });
        let m = self
            .meshes
            .get(mesh)
            .ok_or_else(|| not_prepared("a mesh"))?;
        merge(heights, (m.bounds.0.y, m.bounds.1.y));
        Ok(())
    }

    fn write_mesh(&mut self, handle: Handle<Mesh>, mesh: &Mesh) -> Result<(), Diagnostic> {
        self.vertex_scratch.clear();
        self.vertex_scratch.extend(mesh_vertices(mesh));
        let (buffer, kept) = self.take_vertices(handle);
        let mut buffer = match buffer {
            Some(skin::Vertices::Written(b)) => b,
            _ => Buffer::new(self.gpu, "mesh"),
        };
        buffer.write(bytemuck::cast_slice(&self.vertex_scratch))?;
        let sum = mesh
            .vertices()
            .iter()
            .fold(Vec3::default(), |s, v| s + Vec3::new(v.x, v.y, v.z));
        let corners = mesh.vertices().iter().map(|v| Vec3::new(v.x, v.y, v.z));
        self.meshes.insert(
            handle,
            GpuMesh {
                revision: mesh.revision(),
                buffer: skin::Vertices::Written(buffer),
                centre: sum * (1.0 / mesh.vertices().len().max(1) as f32),
                bounds: bounds(corners),
                kept,
            },
        );
        self.uploads.push(Upload::Mesh(handle));
        self.stats.mesh_uploads += 1;
        Ok(())
    }

    /// Records the uploads and the frame's render pass into `cmd`, drawing into `target`
    /// (the texture `prepare` saw). Never submits (ADR 0002).
    pub fn record(
        &mut self,
        cmd: &mut CommandBuffer<'d>,
        target: TextureRef<'_>,
    ) -> Result<(), Diagnostic> {
        let Some((format, w, h)) = self.target else {
            return Err(not_prepared("the frame"));
        };
        if (target.format(), target.width(), target.height()) != (format, w, h) {
            return Err(Diagnostic::error(
                RENDER3D_INVALID_TARGET,
                "record got another target than prepare",
            ));
        }
        let depth = self
            .depth
            .as_ref()
            .ok_or_else(|| not_prepared("the depth target"))?;
        {
            let mut copy = cmd.copy_pass()?;
            if self.pool_pending {
                self.texels.upload(&mut copy)?;
            }
            if self.infos_pending {
                self.infos.upload(&mut copy)?;
                self.infos_pending = false;
            }
            if let Some(photos) = &mut self.photos {
                photos.upload(&mut copy)?;
            }
            let texels = self.texels.buffer()?;
            self.pictures
                .copy(&mut copy, &self.pool, texels, self.pool_pending)?;
            self.pool_pending = false;
            if self.srgb_pending {
                self.srgb.upload(&mut copy)?;
                self.srgb_pending = false;
            }
            if let Some(lut) = self.lut.as_ref().filter(|_| self.lut_pending) {
                lut.upload(&mut copy)?;
                self.lut_pending = false;
            }
            if let Some(many) = self.many_rows.as_ref().filter(|_| self.many_pending) {
                many.upload(&mut copy)?;
                self.many_pending = false;
            }
            if self.palette_pending {
                self.palette.upload(&mut copy)?;
                self.palette_pending = false;
            }
            self.materials.upload(&mut copy)?;
            if !self.sprite_quads.is_empty() {
                self.sprites.upload(&mut copy)?;
            }
            if matches!(self.draws.first(), Some(Draw::Backdrop { .. })) {
                self.backdrop.upload(&mut copy)?;
            }
            if let Some(stains) = self.stained() {
                stains.upload(&mut copy)?;
            }
            if let Some(flights) = self.flown() {
                flights.upload(&mut copy)?;
            }
            if !self.capsule_list.is_empty() {
                self.capsules.upload(&mut copy)?;
            }
            if !self.particle_list.is_empty() {
                self.particles.upload(&mut copy)?;
            }
            for u in &self.uploads {
                match *u {
                    Upload::Chunk(g, c) => {
                        let g = self.grids.get(g).ok_or_else(|| not_prepared("a grid"))?;
                        g.buffers[c as usize].upload(&mut copy)?;
                    }
                    Upload::ShadowChunk(g, c) => {
                        let g = self.grids.get(g).ok_or_else(|| not_prepared("a grid"))?;
                        g.shadow_buffers[c as usize].upload(&mut copy)?;
                    }
                    Upload::Mesh(m) => {
                        let m = self.meshes.get(m).ok_or_else(|| not_prepared("a mesh"))?;
                        if let skin::Vertices::Written(b) = &m.buffer {
                            b.upload(&mut copy)?;
                        }
                    }
                    Upload::Crowd(c) => {
                        let c = self.crowds.get(c).ok_or_else(|| not_prepared("a crowd"))?;
                        c.places.upload(&mut copy)?;
                    }
                }
            }
            if let Some(skins) = &mut self.skins {
                skins.upload(&mut copy)?;
            }
            if let Some(hair) = &mut self.hair {
                hair.upload(&mut copy)?;
            }
            if self.casters_pending {
                self.casters.upload(&mut copy)?;
                self.casters_pending = false;
            }
            #[cfg(feature = "virtual-geometry")]
            if self.indices_pending {
                copy.upload_to_buffer(&self.indices, self.indices.capacity())?;
                self.indices_pending = false;
            }
            #[cfg(feature = "virtual-geometry")]
            for &h in &self.active_streams {
                self.streams
                    .get(h)
                    .ok_or_else(|| not_prepared("geometry"))?
                    .upload(&mut copy)?;
            }
        }
        if let Some(skins) = &mut self.skins {
            skins.run(cmd, &self.meshes)?;
        }
        if let Some(hair) = &mut self.hair {
            hair.run(cmd, &self.meshes)?;
        }
        #[cfg(feature = "virtual-geometry")]
        let pyramid = self.pyramid.as_deref().filter(|p| p.split > 0);
        #[cfg(feature = "virtual-geometry")]
        for &h in &self.active_streams[..pyramid.map_or(self.active_streams.len(), |p| p.skip)] {
            self.streams
                .get(h)
                .ok_or_else(|| not_prepared("geometry"))?
                .select(
                    cmd,
                    self.selector
                        .as_ref()
                        .ok_or_else(|| not_prepared("selector"))?,
                    self.occlusion.as_deref_mut().filter(|o| o.active),
                    None,
                    self.selection_view
                        .as_ref()
                        .ok_or_else(|| not_prepared("view"))?,
                )?;
        }
        self.uploads.clear();
        if let Some(key) = self.shadow_pending.take() {
            self.record_shadow(cmd)?;
            self.shadow_key = Some(key);
        }
        if let Some(key) = self.levels.pending.take() {
            self.record_levels(cmd)?;
            self.levels.of = Some(key);
        }
        if !self.cube_jobs.is_empty() {
            self.record_cubes(cmd)?;
            for j in &self.cube_jobs {
                if let Some(r) = &mut self.cube_rows[j.slot] {
                    r.key = Some(j.key);
                }
            }
            self.cube_jobs.clear();
        }
        let sun_map = match self.levels.map() {
            Some(map) => map.texture_ref(),
            None => map_ref(&self.shadow_map, "the shadow map")?,
        };
        let shadow_map = [sun_map, map_ref(&self.cube_map, "the cube atlas")?];
        // the opaque programs mirror the last picture; without one any texture does
        let mirror = self.mirror.as_ref().map(|m| m.picture());
        let opaque_maps = [
            shadow_map[0],
            shadow_map[1],
            mirror.unwrap_or(shadow_map[0]),
        ];
        let bend_maps = match &self.behind {
            Some(behind) => [shadow_map[0], shadow_map[1], behind.texture_ref()],
            None => opaque_maps,
        };
        // with the look pass the scene draws into the picture, the opaque surfaces with outlines
        // into a second target; the transparent draws then get a pass without it. Ambient
        // occlusion and mist lie over the opaque picture, so the transparent draws wait for it too.
        let finished = match self.pixel {
            Some(_) => map_ref(&self.picture, "the picture")?,
            None => target,
        };
        let shown = self.scene_target(finished)?;
        let picture = match self.gathers() {
            Some(t) => t.picture()?,
            None => shown,
        };
        // any texture does where the opaque programs write no second target
        let surface = if self.surfaces {
            map_ref(&self.surface, "the surface target")?
        } else {
            picture
        };
        let after = self.ambient.is_some()
            || self.relight.is_some()
            || self.mist.is_some()
            || self.sea.is_some()
            || self.mirror.is_some()
            || self.stained().is_some()
            || self.flown().is_some()
            || self.bends;
        let split = if self.surfaces || after {
            let blend = |d: &Draw| matches!(d, Draw::Blend { .. } | Draw::Flight(..));
            self.draws
                .iter()
                .position(blend)
                .unwrap_or(self.draws.len())
        } else {
            self.draws.len()
        };
        let view = bytemuck::bytes_of(&self.view);
        let srgb = self.srgb.buffer()?;
        // the lit programs bind the probe's table and the lamps beyond the first after the pool; without
        // them any buffer does
        let probe = self.probe.as_ref().and_then(|maps| maps.table());
        let many = self.many_rows.as_ref().map(|b| b.buffer()).transpose()?;
        let all = [
            self.infos.buffer()?,
            self.texels.buffer()?,
            srgb,
            probe.unwrap_or(srgb),
            many.unwrap_or(srgb),
        ];
        let lit = &all[..if self.rich > 0 { 5 } else { 4 }];
        let fragment = &all[..3];
        let photos = self.photos.as_ref().filter(|p| p.any());
        let photos = photos.map(|p| p.bindings());
        let samplers = photos.as_ref().map_or(&[][..], |p| &p[..]);
        let materials = self.materials.buffer()?;
        let light: &[u8] = bytemuck::cast_slice(&self.light[..]);
        let look: &[u8] = bytemuck::cast_slice(&self.look[..]);
        let pipeline = |p: ProgramIndex| self.pipeline(p, self.scene_format);
        // the opaque programs with the second target
        let opaque = if self.surfaces { NORMALS } else { 0 };
        #[cfg(feature = "virtual-geometry")]
        let shows_geometry = self.look[6][3].to_bits() == Inspect::Geometry as u32 + 1;
        let draw = |pass: &mut RenderPass<'_>, d: &Draw| -> Result<(), Diagnostic> {
            if let Draw::Backdrop { params } = d {
                let storage = [
                    fragment[0],
                    fragment[1],
                    fragment[2],
                    self.backdrop.buffer()?,
                ];
                pass.bind_program(
                    pipeline(BACKDROP + opaque)?,
                    &Bindings {
                        fragment: StageBindings {
                            storage_buffers: &storage,
                            uniforms: &[bytemuck::cast_slice(params), look],
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )?;
                pass.draw(3, 1, 0, 0)?;
                return Ok(());
            }
            if let Draw::Blend {
                program,
                source,
                vertices,
                ref params,
                ref blend,
            } = *d
            {
                let grid_buffers;
                let one;
                let smooth;
                let (storage, uniform): (&[BufferRef<'_>], &[u8]) = match source {
                    Source::Quads => {
                        grid_buffers = [self.sprites.buffer()?, materials];
                        (&grid_buffers, bytemuck::cast_slice(params))
                    }
                    Source::Mesh(mesh) => {
                        let m = self
                            .meshes
                            .get(mesh)
                            .ok_or_else(|| not_prepared("a mesh"))?;
                        one = [m.buffer.buffer()?];
                        if bends(program) {
                            // `Draw::Mesh`'s, dry and without a face
                            let mut all = [0.0f32; 20];
                            all[..4].copy_from_slice(&params[..4]);
                            smooth = all;
                            (&one, bytemuck::cast_slice(&smooth))
                        } else {
                            (&one, bytemuck::cast_slice(&params[..4]))
                        }
                    }
                    Source::Particles => {
                        one = [self.particles.buffer()?];
                        (&one, bytemuck::cast_slice(&params[..4]))
                    }
                };
                let surface: [[f32; 4]; 2] = [*blend, self.lod];
                let surface = [bytemuck::cast_slice(&surface), light, look];
                type Fragment<'a> = (
                    ProgramIndex,
                    &'a [&'a [u8]],
                    &'a [TextureRef<'a>],
                    &'a [BufferRef<'a>],
                );
                let (program, blend, textures, buffers): Fragment<'_> = match source {
                    Source::Particles => (program, &surface[2..], &[], fragment),
                    _ if bends(program) => (program, &surface, &bend_maps, &all),
                    _ => (program + self.rich, &surface, &shadow_map, lit),
                };
                pass.bind_program(
                    pipeline(program)?,
                    &Bindings {
                        vertex: StageBindings {
                            storage_buffers: storage,
                            uniforms: &[view, uniform],
                            ..Default::default()
                        },
                        fragment: StageBindings {
                            storage_textures: textures,
                            storage_buffers: buffers,
                            uniforms: blend,
                            ..Default::default()
                        },
                    },
                )?;
                pass.draw(vertices, 1, 0, 0)?;
                return Ok(());
            }
            if let Draw::Particles { first, count } = *d {
                let first = [first, 0, 0, 0];
                pass.bind_program(
                    pipeline(PARTICLES + opaque)?,
                    &Bindings {
                        vertex: StageBindings {
                            storage_buffers: &[self.particles.buffer()?],
                            uniforms: &[view, bytemuck::bytes_of(&first)],
                            ..Default::default()
                        },
                        fragment: StageBindings {
                            storage_buffers: fragment,
                            uniforms: &[look],
                            ..Default::default()
                        },
                    },
                )?;
                pass.draw(count * 6, 1, 0, 0)?;
                return Ok(());
            }
            if let Draw::Flight(flight, add) = d {
                return self.draw_flight(pass, *flight, *add);
            }
            if let Draw::Crowd(program, d) = d {
                // dry and without a face
                let mut params = [0.0; 20];
                params[..4].copy_from_slice(&d.params);
                pass.bind_program(
                    pipeline(*program)?,
                    &Bindings {
                        vertex: StageBindings {
                            storage_buffers: &self.crowd_buffers(d)?,
                            uniforms: &[
                                view,
                                bytemuck::bytes_of(&params),
                                bytemuck::bytes_of(&d.uniform),
                            ],
                            ..Default::default()
                        },
                        fragment: StageBindings {
                            samplers,
                            storage_textures: &opaque_maps,
                            storage_buffers: lit,
                            uniforms: &[bytemuck::bytes_of(&self.lod), light, look],
                        },
                    },
                )?;
                return pass.draw(d.vertices, d.count, 0, 0);
            }
            #[cfg(feature = "virtual-geometry")]
            let mut indirect = None;
            let (program, buffer, vertices, params) = match *d {
                Draw::Grid {
                    grid,
                    chunk,
                    vertices,
                    ref params,
                } => {
                    let g = self.grids.get(grid).ok_or_else(|| not_prepared("a grid"))?;
                    let b = g.buffers[chunk as usize].buffer()?;
                    (GRID, b, vertices, &params[..])
                }
                Draw::Sprites { quads, ref params } => {
                    (QUADS, self.sprites.buffer()?, quads * 6, &params[..])
                }
                Draw::Hairs {
                    mesh,
                    vertices,
                    ref params,
                } => {
                    let hair = self.hair.as_ref().ok_or_else(|| not_prepared("hair"))?;
                    (HAIR, hair.points(mesh)?, vertices, &params[..])
                }
                Draw::Backdrop { .. }
                | Draw::Particles { .. }
                | Draw::Blend { .. }
                | Draw::Crowd(..)
                | Draw::Flight(..) => {
                    return Ok(());
                }
                Draw::Mesh {
                    mesh,
                    vertices,
                    ref params,
                    cull,
                    smooth,
                    layered,
                } => {
                    let p = mesh_program(layered, smooth, cull);
                    let proxy = || {
                        self.meshes
                            .get(mesh)
                            .ok_or_else(|| not_prepared("a mesh"))?
                            .buffer
                            .buffer()
                    };
                    #[cfg(feature = "virtual-geometry")]
                    let buffer = if let Some(stream) = self.streams.get(mesh) {
                        indirect = Some(stream);
                        stream.pool.buffer()
                    } else {
                        proxy()?
                    };
                    #[cfg(not(feature = "virtual-geometry"))]
                    let buffer = proxy()?;
                    (p, buffer, vertices, &params[..])
                }
            };
            let grid_buffers = [buffer, materials];
            let storage: &[BufferRef<'_>] = if program == GRID || program == QUADS {
                &grid_buffers
            } else {
                &grid_buffers[..1]
            };
            let second = if program < LOOK {
                opaque
            } else {
                opaque.min(LAYERED_NORMALS)
            };
            let samplers = if program == HAIR { &[] } else { samplers };
            let bind = |pass: &mut RenderPass<'_>, view: &[u8]| {
                pass.bind_program(
                    pipeline(program + second + self.rich)?,
                    &Bindings {
                        vertex: StageBindings {
                            storage_buffers: storage,
                            uniforms: &[view, bytemuck::cast_slice(params)],
                            ..Default::default()
                        },
                        fragment: StageBindings {
                            samplers,
                            storage_textures: &opaque_maps,
                            storage_buffers: lit,
                            uniforms: &[bytemuck::bytes_of(&self.lod), light, look],
                        },
                    },
                )
            };
            #[cfg(feature = "virtual-geometry")]
            if let Some(stream) = indirect {
                let indices = self
                    .indices
                    .buffer_ref()
                    .ok_or_else(|| not_prepared("geometry indices"))?;
                for batch in &stream.batches {
                    // Mesh vertices stay local. Fragment lighting still uses the world camera.
                    let mut local = self.view;
                    local[0][0] -= batch.offset.x;
                    local[0][1] -= batch.offset.y;
                    local[0][2] -= batch.offset.z;
                    let mut first = batch.first;
                    let end = first + batch.count;
                    let fine = shows_geometry.then(|| stream.fineness(batch));
                    let mask = |i: u32| stream::ranks(stream.records[i as usize][1][3]);
                    while first < end {
                        let mut next = end;
                        if let Some(fine) = &fine {
                            // of levels that fade into each other the one with the middle rank
                            let (lo, hi) = mask(first);
                            if !(lo..hi).contains(&8) {
                                first += 1;
                                continue;
                            }
                            next = first + 1;
                            local[5][2] = fine(first);
                            local[5][3] = if first % 2 == 0 { -1.0 } else { -0.6 };
                        } else if stream.fade {
                            let (lo, hi) = mask(first);
                            if lo == hi {
                                first += 1;
                                continue;
                            }
                            next = first + 1;
                            while next < end {
                                let (a, b) = mask(next);
                                if a != b && (a, b) != (lo, hi) {
                                    break;
                                }
                                next += 1;
                            }
                            local[5][2] = lo as f32;
                            local[5][3] = if (lo, hi) == (0, 16) { 0. } else { hi as f32 };
                        }
                        bind(pass, bytemuck::bytes_of(&local))?;
                        pass.draw_indexed_indirect_range(
                            indices,
                            stream.indirect.buffer(),
                            first,
                            next - first,
                        )?;
                        first = next;
                    }
                }
                return Ok(());
            }
            bind(pass, view)?;
            pass.draw(vertices, 1, 0, 0)
        };
        let opaques = |pass: &mut RenderPass<'_>, draws: &[Draw]| match photos {
            Some(_) => photos::by_program(draws).try_for_each(|d| draw(pass, d)),
            None => draws.iter().try_for_each(|d| draw(pass, d)),
        };
        #[cfg(feature = "virtual-geometry")]
        let start = pyramid.map_or(0, |p| p.split);
        #[cfg(not(feature = "virtual-geometry"))]
        let start = 0;
        #[cfg(feature = "virtual-geometry")]
        if let Some(p) = pyramid {
            let targets = [
                ColorTarget::new(picture, Load::Clear(self.clear)),
                ColorTarget::new(surface, Load::Clear([0.; 4])),
            ];
            let mut pass = cmd.render_pass_with_depth(
                &targets[..if self.surfaces { 2 } else { 1 }],
                DepthTarget {
                    texture: depth.texture_ref(),
                    clear: Some(0.),
                    store: true,
                },
            )?;
            opaques(&mut pass, &self.draws[..start])?;
            drop(pass);
            let camera = self
                .selection_view
                .as_ref()
                .ok_or_else(|| not_prepared("view"))?;
            p.build(cmd, depth.texture_ref(), camera.near)?;
            for &mesh in &self.active_streams[p.skip..] {
                self.streams
                    .get(mesh)
                    .ok_or_else(|| not_prepared("geometry"))?
                    .select(
                        cmd,
                        &p.select,
                        None,
                        Some((p.levels.buffer(), [self.view[5][0], self.view[5][1]])),
                        camera,
                    )?;
            }
        }
        let n = if self.surfaces { 2 } else { 1 };
        {
            let targets = [
                ColorTarget::new(
                    picture,
                    if start == 0 {
                        Load::Clear(self.clear)
                    } else {
                        Load::Load
                    },
                ),
                ColorTarget::new(
                    surface,
                    if start == 0 {
                        Load::Clear([0.0; 4])
                    } else {
                        Load::Load
                    },
                ),
            ];
            let mut pass = cmd.render_pass_with_depth(
                &targets[..n],
                DepthTarget {
                    texture: depth.texture_ref(),
                    clear: (start == 0).then_some(0.0),
                    store: split < self.draws.len()
                        || after
                        || self.reads_depth_after()
                        || !self.hair_draws.is_empty(),
                },
            )?;
            opaques(&mut pass, &self.draws[start..split])?;
        }
        if let Some(stains) = self.stained() {
            self.record_stains(cmd, picture, stains)?;
        }
        if let Some(uniform) = &self.ambient {
            self.record_ambient(cmd, picture, uniform)?;
        }
        if let Some(uniform) = &self.relight {
            if let Some(bounce) = &self.bounce {
                self.record_bounce(cmd, picture, bounce, uniform)?;
            }
            self.record_relight(cmd, picture, shadow_map, all, uniform)?;
        }
        if !self.hair_draws.is_empty() {
            // after ambient occlusion, which would take a thousand hairs for as many creases
            let targets = [picture, surface];
            let mut pass = cmd.render_pass_with_depth(
                &targets.map(|t| ColorTarget::new(t, Load::Load))[..n],
                DepthTarget {
                    texture: depth.texture_ref(),
                    clear: None,
                    store: true,
                },
            )?;
            for d in &self.hair_draws {
                draw(&mut pass, d)?;
            }
        }
        if let Some(mirror) = &self.mirror {
            self.record_mirror(cmd, picture, mirror)?;
        }
        self.record_air(cmd)?;
        if let Some(sea) = &self.sea {
            self.record_sky(cmd, picture, sea)?;
        }
        let (under, dry) = self.lens_in_water();
        // water before the lens hides them; else they lie over the far sea
        if under && dry {
            self.record_far(cmd, picture)?;
        }
        if let Some(sea) = &self.sea {
            self.record_sea(cmd, picture, &shadow_map, sea)?;
        }
        if !under {
            self.record_far(cmd, picture)?;
        }
        if let Some(uniform) = &self.mist {
            self.record_mist(cmd, picture, &shadow_map, uniform)?;
        }
        if let Some(flights) = self.flown() {
            self.record_depth_copy(cmd, flights)?;
        }
        // the copy for what bends holds what is drawn before it
        let bent = |d: &Draw| matches!(d, Draw::Blend { program, .. } if bends(*program));
        let bend = self.draws[split..].iter().position(bent);
        let bend = bend.map_or(self.draws.len(), |k| split + k);
        for draws in [split..bend, bend..self.draws.len()] {
            if draws.is_empty() {
                continue;
            }
            if draws.start == bend {
                self.record_behind(cmd, picture)?;
            }
            let mut pass = cmd.render_pass_with_depth(
                &[ColorTarget::new(picture, Load::Load)],
                DepthTarget {
                    texture: depth.texture_ref(),
                    clear: None,
                    store: self.reads_depth_after(),
                },
            )?;
            for d in &self.draws[draws] {
                draw(&mut pass, d)?;
            }
        }
        self.record_temporal(cmd, shown)?;
        self.record_after(cmd, finished)?;
        if let Some(pixel) = &self.pixel {
            let surface = map_ref(&self.surface, "the surface target")?;
            let fragment = StageBindings {
                storage_textures: &[finished, surface],
                storage_buffers: &[self.palette.buffer()?],
                uniforms: &[bytemuck::cast_slice(&pixel[..])],
                ..Default::default()
            };
            self.cover(cmd, LOOK, target, Load::DontCare, fragment)?;
        }
        #[cfg(feature = "virtual-geometry")]
        for &mesh in &self.active_streams {
            self.streams
                .get_mut(mesh)
                .ok_or_else(|| not_prepared("geometry"))?
                .uploaded();
        }
        self.motion.recorded();
        Ok(())
    }

    /// Records the sun shadow pass: every caster of the frame into the map, nearest by the depth
    /// test (cleared to "nothing", as the CPU's infinite depth).
    fn record_shadow(&self, cmd: &mut CommandBuffer<'d>) -> Result<(), Diagnostic> {
        let map = self
            .shadow_map
            .as_ref()
            .ok_or_else(|| not_prepared("the shadow map"))?;
        let depth = self
            .shadow_depth
            .as_ref()
            .ok_or_else(|| not_prepared("the shadow depth"))?;
        let mut pass = cmd.render_pass_with_depth(
            &[ColorTarget::new(
                map.texture_ref(),
                Load::Clear([f32::MAX; 4]),
            )],
            DepthTarget {
                texture: depth.texture_ref(),
                clear: Some(1.0),
                store: false,
            },
        )?;
        let res = map.desc().height;
        let near = self.sun_near.iter().zip(1..);
        let near = near.map(|((rows, anchor), k)| (k * res, rows, *anchor));
        for (x, rows, anchor) in [(0, &self.sun, self.sun_anchor)].into_iter().chain(near) {
            pass.set_viewport(&viewport(x, 0, res, res));
            for d in &self.shadow_draws {
                self.draw_shadow(&mut pass, d, (rows, res), anchor, false)?;
            }
            let hairs = if x == res { &self.hair_casts[..] } else { &[] };
            for (cast, vertices) in hairs {
                self.draw_hair_shadow(&mut pass, cast, *vertices, (rows, res), anchor, false)?;
            }
        }
        Ok(())
    }

    /// Records the cube faces of the frame's [`CubeJob`]s into their atlas rows: each row is
    /// cleared, then every face drawn with the light's draws and billboards. Other rows keep
    /// their content.
    fn record_cubes(&self, cmd: &mut CommandBuffer<'d>) -> Result<(), Diagnostic> {
        let map = self
            .cube_map
            .as_ref()
            .ok_or_else(|| not_prepared("the cube atlas"))?;
        let depth = self
            .cube_depth
            .as_ref()
            .ok_or_else(|| not_prepared("the cube depth"))?;
        // rows lie apart, so one depth clear serves them all
        let mut pass = cmd.render_pass_with_depth(
            &[ColorTarget::new(map.texture_ref(), Load::Load)],
            DepthTarget {
                texture: depth.texture_ref(),
                clear: Some(1.0),
                store: false,
            },
        )?;
        let clear = self.pipeline(SHADOW_CLEAR, SHADOW_FORMAT)?;
        for j in &self.cube_jobs {
            let place = self.cube_rows[j.slot].ok_or_else(|| not_prepared("a cube atlas cell"))?;
            let faces = j.faces();
            let (res, (x, y)) = (place.res, place.at);
            pass.set_viewport(&viewport(x, y, faces * res, res));
            pass.bind_program(clear, &Bindings::default())?;
            pass.draw(3, 1, 0, 0)?;
            let (first, end) = j.billboards;
            let billboards = ShadowDraw::Casters {
                first,
                vertices: (end - first) * 6,
                sun: false,
            };
            for face in 0..faces {
                pass.set_viewport(&viewport(x + face * res, y, res, res));
                let rows = match &j.cone {
                    Some(cone) => cone_rows(j.pos, cone),
                    None => face_rows(j.pos, face as usize),
                };
                let map = (&rows, res);
                let anchor = face_anchor(x + face * res, y);
                for &i in &self.cube_draws[j.draws.0 as usize..j.draws.1 as usize] {
                    self.draw_shadow(
                        &mut pass,
                        &self.shadow_draws[i as usize],
                        map,
                        anchor,
                        false,
                    )?;
                }
                for &(i, vertices) in &self.cube_hairs[j.hairs.0 as usize..j.hairs.1 as usize] {
                    let cast = &self.hair_casts[i as usize].0;
                    if on_face(&rows, cast.centre) {
                        self.draw_hair_shadow(&mut pass, cast, vertices, map, anchor, false)?;
                    }
                }
                if end > first {
                    self.draw_shadow(&mut pass, &billboards, map, anchor, false)?;
                }
            }
        }
        Ok(())
    }

    /// Single hairs into the finer sun map or that of a lamp, `res` texels wide.
    fn draw_hair_shadow(
        &self,
        pass: &mut RenderPass<'_>,
        cast: &HairCast,
        vertices: u32,
        (rows, res): (&SunRows, u32),
        anchor: [i32; 4],
        kept: bool,
    ) -> Result<(), Diagnostic> {
        let Some(hair) = self.hair.as_ref().filter(|_| vertices > 0) else {
            return Ok(());
        };
        let [per, texture] = cast.params;
        let params = [per, res as f32, 0.0, texture, 0.0, 0.0, 0.0, 0.0];
        pass.bind_program(
            self.pipeline(if kept { KEPT + 2 } else { SHADOW_HAIR }, SHADOW_FORMAT)?,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: &[hair.points(cast.mesh)?],
                    uniforms: &[
                        bytemuck::cast_slice(&rows[..]),
                        bytemuck::cast_slice(&params),
                    ],
                    ..Default::default()
                },
                fragment: StageBindings {
                    storage_buffers: &[
                        self.infos.buffer()?,
                        self.texels.buffer()?,
                        self.srgb.buffer()?,
                    ],
                    uniforms: &[bytemuck::cast_slice(&anchor)],
                    ..Default::default()
                },
            },
        )?;
        pass.draw(vertices, 1, 0, 0)
    }

    /// Draws `d` into a shadow map seen through `rows` (the sun's box or a cube face) with the
    /// stipple `anchor` of that map, `kept`: one of those that stay from frame to frame.
    fn draw_shadow(
        &self,
        pass: &mut RenderPass<'_>,
        d: &ShadowDraw,
        (rows, res): (&SunRows, u32),
        anchor: [i32; 4],
        kept: bool,
    ) -> Result<(), Diagnostic> {
        // only streamed meshes pick their detail by it
        #[cfg(not(feature = "virtual-geometry"))]
        let _ = res;
        let fragment = [
            self.infos.buffer()?,
            self.texels.buffer()?,
            self.srgb.buffer()?,
        ];
        let materials = self.materials.buffer()?;
        let quads;
        let one;
        // eye x and z, farthest column, material count; first quad (bits), 1 = caster alpha in
        // the quads (bits)
        let mut params: GridParams = [0.0; 8];
        let mut crowd = None;
        let (program, storage, vertices): (_, &[BufferRef<'_>], _) = match *d {
            ShadowDraw::Chunk {
                grid,
                chunk,
                shadow_only,
                vertices,
                farthest,
            } => {
                let g = self.grids.get(grid).ok_or_else(|| not_prepared("a grid"))?;
                let b = if shadow_only {
                    &g.shadow_buffers[chunk as usize]
                } else {
                    &g.buffers[chunk as usize]
                };
                quads = [b.buffer()?, materials];
                params[2] = farthest;
                (SHADOW_QUADS, &quads, vertices)
            }
            ShadowDraw::Casters {
                first, vertices, ..
            } => {
                quads = [self.casters.buffer()?, materials];
                params[2] = f32::INFINITY;
                params[4] = f32::from_bits(first);
                params[5] = f32::from_bits(1);
                (SHADOW_QUADS, &quads, vertices)
            }
            ShadowDraw::Mesh {
                mesh,
                vertices,
                params: p,
                #[cfg(feature = "virtual-geometry")]
                virtual_pages,
            } => {
                #[cfg(feature = "virtual-geometry")]
                if virtual_pages {
                    let s = self
                        .streams
                        .get(mesh)
                        .ok_or_else(|| not_prepared("shadow stream"))?;
                    let limit = s
                        .detail
                        .shadow_texels
                        .ok_or_else(|| not_prepared("shadow detail"))?;
                    let program = if kept { KEPT + 1 } else { SHADOW_MESH };
                    let pipeline = self.pipeline(program, SHADOW_FORMAT)?;
                    for (page, count) in s.shadow_pages(rows, res, limit) {
                        pass.bind_program(
                            pipeline,
                            &Bindings {
                                vertex: StageBindings {
                                    storage_buffers: &[s.pool.buffer()],
                                    uniforms: &[
                                        bytemuck::cast_slice(&rows[..]),
                                        bytemuck::bytes_of(&[p, page]),
                                    ],
                                    ..Default::default()
                                },
                                fragment: StageBindings {
                                    storage_buffers: &fragment,
                                    uniforms: &[bytemuck::cast_slice(&anchor)],
                                    ..Default::default()
                                },
                            },
                        )?;
                        pass.draw(count, 1, 0, 0)?;
                    }
                    return Ok(());
                }
                let m = self
                    .meshes
                    .get(mesh)
                    .ok_or_else(|| not_prepared("a mesh"))?;
                one = [m.buffer.buffer()?];
                params[..4].copy_from_slice(&p);
                (SHADOW_MESH, &one, vertices)
            }
            ShadowDraw::Crowd(ref d) => {
                quads = self.crowd_buffers(d)?;
                params[..4].copy_from_slice(&d.params);
                crowd = Some(d);
                (SHADOW_CROWD, &quads, d.vertices)
            }
        };
        if program == SHADOW_QUADS {
            let eye = stand(&self.view);
            params[0] = eye.x;
            params[1] = eye.z;
            params[3] = f32::from_bits(self.material_table.len() as u32);
        }
        let uniforms = [
            bytemuck::cast_slice(&rows[..]),
            bytemuck::cast_slice(&params),
            crowd.map_or(&[], |d| bytemuck::bytes_of(&d.uniform)),
        ];
        let program = match program {
            _ if !kept => program,
            SHADOW_CROWD => KEPT + 3,
            quads_or_mesh => KEPT + quads_or_mesh - SHADOW_QUADS,
        };
        pass.bind_program(
            self.pipeline(program, SHADOW_FORMAT)?,
            &Bindings {
                vertex: StageBindings {
                    storage_buffers: storage,
                    uniforms: &uniforms[..if crowd.is_some() { 3 } else { 2 }],
                    ..Default::default()
                },
                fragment: StageBindings {
                    storage_buffers: &fragment,
                    uniforms: &[bytemuck::cast_slice(&anchor)],
                    ..Default::default()
                },
            },
        )?;
        pass.draw(vertices, crowd.map_or(1, |d| d.count), 0, 0)
    }
}
