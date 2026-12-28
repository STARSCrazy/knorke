//! Contract: the GPU 3D renderer (`knorke-render3d`, 3D-2 C3) allocates nothing on the heap in
//! the steady state: once warm, `Renderer3d::prepare` and `record` of a scene that did not change
//! make no Rust allocation (ADR 0006), also while the frame time moves animation, scroll and the
//! particles of an emitter (whose count changes a little from frame to frame), and with
//! transparent quads, sprites, meshes and particles sorted every frame (C6), and lit by a sun
//! and flickering point lights (3D-3 C1: the light table is built every frame). The sun casts its
//! shadow (C2) and the eye moves a little every frame, so the sun map is rebuilt in every frame;
//! one point light casts (C3) and moves a little every frame, so its cube is rebuilt too. Both
//! shadows have soft edges, and grid glass, an alpha blended mesh and billboard cast stippled
//! shadows (C4). Fog, a sky gradient, sky tint and a colour grade are on (C5). The look pass
//! (C6) quantizes to a palette with dither and draws outlines, so the scene draws into its own
//! picture in two passes; a particle of the host's rides in the list. A probe taken once before
//! (C9), and one of a room, lights every frame, and the ambient occlusion (C10) shades it, with contact shadows, a
//! capsule and bounced light (`docs/3d/unreal/shade.md`). A crowd sways in the wind among a swarm and a ribbon.
//! A mesh bends what is behind it, and a texture shows each picture in the next. Then the same with many frames
//! gathered to one picture, in place of the look pass (`docs/3d/unreal/temporal.md`).
//! Command buffer acquire and submit are the host's and stay outside.
//!
//! Needs the feature `gpu` of this crate, a Vulkan device and the shader pack of
//! `cargo xtask shaders`; skips without them (a failure with `KNORKE_REQUIRE_GPU=1`).
//!
//! Own test binary with a single test, so the process-wide allocation counter is not disturbed
//! by other tests running concurrently.
#![cfg(feature = "gpu")]

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_gpu::CommandBuffer;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    SDL_GPU_TEXTUREUSAGE_SAMPLER, SDL_GPUTextureUsageFlags,
};
use knorke_gpu::test_support::{texture, with_shader_packs};
use knorke_integration::pixel::prelude::{PointLight, Sun};
use knorke_math::Srgba8;
use knorke_render::camera::View;
use knorke_render::particles::{EMIT_SNOW, EMIT_SPARKS, Emitter, Particle};
use knorke_render::{
    BLEND_ADD, BLEND_ALPHA, BLEND_NONE, Camera, DrawItem, DrawList, GridMap, Mesh, MeshDraw,
    Palette, SPRITE_BILLBOARD, Scene3d, SceneGrid, Sprite, Texture, Vec3, Vertex,
};
use knorke_render3d::{
    AmbientOcclusion, Fog, Frame3d, Options3d, Outlines, Probe, Renderer3d, Room,
};
use knorke_scene3d::{Cone, Crowd, Placement, Ribbon, RibbonPoint, Swarm, Wind};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn steady_state_render3d_allocates_nothing() {
    with_shader_packs(|gpu, packs| {
        let mut scene = Scene3d::new();
        let px: Vec<u8> = (0..64u32)
            .flat_map(|i| [(i * 4) as u8, 90, 200, 255])
            .collect();
        let a = scene.textures.add(Texture::from_rgba(8, 8, &px).unwrap());
        let b = scene.textures.add(Texture::from_rgba(8, 8, &px).unwrap());
        let anim = scene.textures.add_anim(&[a, b], 3.0);
        scene.textures.set_scroll(b, 0.5, 0.0);
        scene.backdrops.set_sky(&scene.textures, anim, 2.0);
        scene.emitters.create(Emitter {
            kind: EMIT_SNOW,
            position: Vec3::new(6.0, 1.0, 6.0),
            box_size: Vec3::new(6.0, 2.0, 6.0),
            rate: 200.0,
            speed: 0.0,
            size: 0.05,
            color: Srgba8::WHITE,
            texture: -1,
            wind: [0.0, 0.0],
            seed: 1,
        });
        scene.emitters.create(Emitter {
            kind: EMIT_SPARKS,
            position: Vec3::new(6.0, 0.1, 5.0),
            box_size: Vec3::new(0.5, 0.0, 0.5),
            rate: 60.0,
            speed: 0.0,
            size: 0.0,
            color: Srgba8::rgb(0xff, 0xa0, 0x40),
            texture: -1,
            wind: [0.0, 0.0],
            seed: 2,
        });
        let mut g = GridMap::new(12, 12, 1.0);
        for (i, c) in g.cells_mut().iter_mut().enumerate() {
            c.floor_texture = if i % 2 == 0 { anim } else { b };
            c.ceiling_texture = a;
            c.walls[i % 4].texture = a;
            if i % 7 == 0 {
                c.walls[i % 4].alpha = 0.5; // glass
            }
        }
        let grid = scene.grids.insert(SceneGrid::new(g));
        scene.lights.ambient = (Srgba8::WHITE, 0.2);
        scene.lights.sky_tint = (Srgba8::rgb(0xc0, 0xa0, 0xff), 0.8);
        let mut look = Options3d::default().look;
        look.set_sky_gradient(Srgba8::rgb(0x20, 0x30, 0x80), 40.0);
        look.set_grade(Srgba8::rgb(0xff, 0xe8, 0xd0), 0.9, 0.7);
        scene.lights.sun = Some(Sun {
            dir: Vec3::new(0.3, -1.0, 0.2),
            color: Srgba8::WHITE,
            strength: 0.7,
            shadows: true,
            ..Default::default()
        });
        for k in 0..3 {
            scene.lights.create(PointLight {
                pos: Vec3::new(4.0 + k as f32, 0.6, 5.0),
                color: Srgba8::rgb(0xff, 0xc0, 0x80),
                strength: 1.2,
                radius: 3.0,
                flicker: 0.5,
                seed: k,
                shadows: k == 0,
                ..Default::default()
            });
        }
        // a lamp with a cone that turns: its one map is drawn anew every frame
        let spot = scene.lights.create(PointLight {
            pos: Vec3::new(6.0, 0.8, 8.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius: 5.0,
            flicker: 0.0,
            seed: 0,
            shadows: true,
            cone: Some(Cone {
                dir: Vec3::new(0.0, -0.2, -1.0),
                inner: 15.0,
                outer: 30.0,
            }),
            ..Default::default()
        });
        // farther from the eye than those: they come from the table of the many
        for k in 0..30 {
            scene.lights.create(PointLight {
                pos: Vec3::new(0.4 * k as f32, 0.5, 0.5),
                radius: 1.0,
                ..Default::default()
            });
        }
        let v = |x, y, z| Vertex {
            x,
            y,
            z,
            u: x,
            v: y,
        };
        let mut tri = [v(5.0, 0.2, 4.0), v(6.0, 0.9, 4.0), v(6.5, 0.2, 4.2)];
        let mesh = scene.meshes.insert(Mesh::new(&tri));
        scene.prepare();
        let mut list = DrawList::new();
        list.push(DrawItem::Grid(grid));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(b, 0.9, false)));
        list.push(DrawItem::Mesh(
            mesh,
            MeshDraw {
                alpha: 0.5,
                blend: BLEND_ADD,
                ..MeshDraw::new(a, 1.0, false)
            },
        ));
        list.push(DrawItem::Mesh(
            mesh,
            MeshDraw {
                alpha: 0.5,
                blend: BLEND_ALPHA,
                bend: 0.5,
                ..MeshDraw::new(a, 1.0, false)
            },
        ));
        let places = [4.0, 5.0, 6.0].map(|x| Placement::new(Vec3::new(x, 0.0, 1.0)));
        let mut crowd = Crowd::new(mesh, places);
        crowd.bend = 0.1;
        let crowd = scene.crowds.insert(crowd);
        list.push(DrawItem::Crowd(crowd, MeshDraw::new(b, 1.0, false)));
        scene.wind = Wind {
            velocity: Vec3::new(1.0, 0.0, 0.0),
            gusts: 0.5,
        };
        let swarm = scene.swarms.insert(Swarm {
            at: Vec3::new(6.0, 0.5, 6.0),
            ..Swarm::default()
        });
        list.push(DrawItem::Swarm(swarm));
        let points = [5.0, 6.0, 7.0].map(|x| RibbonPoint {
            at: Vec3::new(x, 0.5, 5.0),
            width: 0.1,
            color: Srgba8::WHITE,
        });
        let ribbon = scene.ribbons.insert(Ribbon {
            points: points.to_vec(),
            ..Ribbon::default()
        });
        list.push(DrawItem::Ribbon(ribbon));
        list.push(DrawItem::Emitters(Some(grid)));
        list.push(DrawItem::Particle(Particle {
            position: Vec3::new(6.5, 0.6, 6.0),
            size: 0.2,
            color: Srgba8::rgb(0xa0, 0xa0, 0xa0),
            texture: -1,
            flags: 0,
            alpha: 1.0,
        }));
        let palette = Palette::new(&[0, 0, 0, 90, 40, 30, 200, 190, 170, 60, 100, 200]).unwrap();
        // the sprite faces are written anew every frame
        list.push(DrawItem::Sprite(Sprite {
            position: Vec3::new(6.0, 0.0, 6.0),
            width: 0.5,
            height: 1.0,
            texture: anim,
            flags: SPRITE_BILLBOARD,
            yaw: 0.0,
            light: 1.0,
            tag: 0,
            alpha: 1.0,
            blend: BLEND_NONE,
        }));
        list.push(DrawItem::Sprite(Sprite {
            position: Vec3::new(5.5, 0.0, 6.5),
            width: 0.5,
            height: 1.0,
            texture: a,
            flags: SPRITE_BILLBOARD,
            yaw: 0.0,
            light: 1.0,
            tag: 0,
            alpha: 0.5,
            blend: BLEND_ALPHA,
        }));

        let target = texture(
            gpu,
            (64, 48),
            SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
            SDL_GPUTextureUsageFlags(
                SDL_GPU_TEXTUREUSAGE_COLOR_TARGET.0 | SDL_GPU_TEXTUREUSAGE_SAMPLER.0,
            ),
            None,
        );
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let mut cam = Camera {
            position: Vec3::new(6.0, 0.5, 9.0),
            ..Camera::default()
        };
        let effect = r.add_effect("scene3d_mirror.frag").unwrap();
        r.set_effect(effect, Some(&[0; 16])).unwrap();
        // the probe's pictures are the host's to take, once; the frames only read them
        let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
        let around = Frame3d {
            scene: &scene,
            list: &list,
            view: View::new(&cam, 64, 48, 0.0),
            time: 0.0,
            options: Options3d {
                lighting: true,
                ..Options3d::default()
            },
            palette: None,
        };
        r.take_probe(&mut cmd, &around, 16).unwrap();
        let room = Room {
            lo: Vec3::new(0.0, 0.0, 0.0),
            hi: Vec3::new(6.0, 1.0, 12.0),
            soft: 0.5,
        };
        r.take_room(&mut cmd, &around, 0, room).unwrap();
        cmd.submit_and_wait().unwrap();
        let mut time = 0.0;
        let mut frames = |n: u32, gathers: bool| -> u64 {
            let mut counted = 0;
            for _ in 0..n {
                time += 0.13;
                scene.capsules.clear();
                scene.capsules.push(knorke_scene3d::Capsule {
                    a: cam.position,
                    b: cam.position,
                    radius: 0.1,
                    soft: 0.2,
                });
                // the eye picks the casting columns: a new sun map every frame; the shadowing
                // light moves: a new cube
                cam.position.x += 0.01;
                let mut torch = *scene.lights.get(0).unwrap();
                torch.pos.x += 0.01;
                scene.lights.set(0, torch);
                let mut lamp = *scene.lights.get(spot).unwrap();
                if let Some(cone) = &mut lamp.cone {
                    cone.dir.x += 0.01;
                }
                scene.lights.set(spot, lamp);
                // a thing that moves by itself: its last vertices, and the maps of the ways
                tri[0].x += 0.01;
                scene.meshes.get_mut(mesh).unwrap().set_vertices(&tri);
                let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
                let before = allocations();
                let frame = Frame3d {
                    scene: &scene,
                    list: &list,
                    view: View::new(&cam, 64, 48, 0.0),
                    time,
                    // texture LOD reads the textures' far levels in the shader, the light table is a uniform:
                    // nothing per frame
                    options: Options3d {
                        texture_lod: true,
                        face_lod: true,
                        lighting: true,
                        light_levels: 6,
                        shadow_soft: 0.2,
                        point_shadow_soft: 0.2,
                        many_lights: true,
                        shadow_near: 2.0,
                        shadow_cascades: 2,
                        fog: Fog {
                            start: 1.0,
                            end: 6.0,
                            min: 0.3,
                            color: Srgba8::rgb(0x40, 0x50, 0x60),
                        },
                        look,
                        // hard pixels, or many frames to one picture
                        quantize: !gathers,
                        dither: true,
                        outlines: (!gathers).then(Outlines::default),
                        temporal: gathers.then_some(0.67),
                        motion_blur: 0.5,
                        flare: Some(knorke_render3d::Flare::default()),
                        ambient_occlusion: Some(AmbientOcclusion {
                            ambient_only: true,
                            half_size: true,
                            ..AmbientOcclusion::default()
                        }),
                        contact_shadows: Some(0.3),
                        bounce: Some(knorke_render3d::Bounce::default()),
                        mist: Some(knorke_render3d::Mist::default()),
                        sea: Some(knorke_render3d::Sea::default()),
                        sky: Some(knorke_render3d::Sky::default()),
                        exposure: Some(knorke_render3d::Exposure::default()),
                        focus: Some(knorke_render3d::Focus {
                            distance: 2.0,
                            blur: 0.02,
                            near: 1.0,
                        }),
                        probe: Some(Probe {
                            room: None,
                            strength: 1.0,
                        }),
                        ..Options3d::default()
                    },
                    palette: Some(&palette),
                };
                r.prepare(&frame, target.texture_ref()).unwrap();
                assert_eq!(
                    r.stats().shadow_maps_rebuilt,
                    3,
                    "the sun map, the cube and the cone's map are drawn"
                );
                r.record(&mut cmd, target.texture_ref()).unwrap();
                r.draw_into_texture(&mut cmd, a, target.texture_ref())
                    .unwrap();
                counted += allocations() - before;
                cmd.submit_and_wait().unwrap();
            }
            counted
        };
        for gathers in [false, true] {
            frames(3, gathers); // warm: pipelines, depth target, buffers, the renderer's tables
            let live = gpu.counter().live();
            assert_eq!(
                frames(5, gathers),
                0,
                "steady-state render3d frame allocated"
            );
            assert_eq!(gpu.counter().live(), live, "no GPU object per frame");
        }
    });
}
