//! Contract: a steady-state frame of the pixel renderer with the software light pass
//! (`knorke-integration::pixel`, serial) allocates nothing: G-buffer columns, light values,
//! shadow maps, fragment store and frame buffers are reused state (ADR 0013).
//!
//! Own test binary with a single test, so the process-wide allocation counter is not
//! disturbed by other tests running concurrently.

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_integration::pixel::prelude::*;
use knorke_render::grid::{NORTH, SOUTH};
use knorke_render::particles::{EMIT_SPARKS, Emitter};

#[global_allocator]
static GLOBAL: Counting = Counting;

fn checker(a: [u8; 3], b: [u8; 3]) -> Texture {
    let mut px = Vec::new();
    for y in 0..8 {
        for x in 0..8 {
            let c = if (x / 4 + y / 4) % 2 == 0 { a } else { b };
            px.extend_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    Texture::from_rgba(8, 8, &px).unwrap()
}

/// Lit room with walls, sky, outlines, a sun and shadowed torches, one cut-out and one blended
/// billboard, a spark emitter and a door rebuilt in the grid cache every frame (cached and fresh grid path);
/// the camera sways and the torches flicker, so every frame is lit and shaded anew.
#[test]
fn steady_state_lit_frame_allocates_nothing() {
    let mut r = Renderer::new(160, 100).unwrap();
    let floor = r.add_texture(checker([110, 110, 130], [60, 60, 80]));
    let wall = r.add_texture(checker([160, 70, 50], [90, 40, 30]));
    r.set_sky(wall, 3.0);
    r.options = Options {
        lighting: true,
        shadow_size: 8.0,
        threads: 1,
        outlines: true,
        ..Options::default()
    };
    r.create_emitter(Emitter {
        kind: EMIT_SPARKS,
        position: Vec3::new(3.0, 0.5, 4.0),
        box_size: Vec3::new(0.2, 0.2, 0.2),
        rate: 40.0,
        speed: 0.0,
        size: 0.0,
        color: Srgba8::rgb(0xff, 0xa0, 0x40),
        texture: -1,
        wind: [0.0, 0.0],
        seed: 7,
    });
    r.set_sun(Some(Sun {
        dir: Vec3::new(0.5, -0.5, 1.0),
        color: Srgba8::rgb(0xff, 0xf0, 0xd0),
        strength: 0.8,
        shadows: true,
        ..Default::default()
    }));
    r.set_ambient(Srgba8::rgb(0x80, 0x90, 0xb0), 0.3);
    for (x, z) in [(1.5, 4.5), (4.5, 1.5)] {
        r.create_light(PointLight {
            pos: Vec3::new(x, 1.0, z),
            color: Srgba8::rgb(0xff, 0xc0, 0x80),
            strength: 1.5,
            radius: 4.0,
            flicker: 0.5,
            seed: 3,
            shadows: true,
            ..Default::default()
        });
    }
    let mut g = GridMap::new(7, 7, 1.0);
    for z in 0..7 {
        for x in 0..7 {
            let c = g.cell_mut(x, z).unwrap();
            c.floor_texture = floor;
            c.ceiling_texture = -1;
            c.ceiling_height = 2.0;
        }
    }
    for x in 2..5 {
        g.cell_mut(x, 3).unwrap().walls[NORTH] = Wall {
            texture: wall,
            open: 0.0,
            alpha: 1.0,
            ..Wall::default()
        };
        g.cell_mut(x, 2).unwrap().walls[SOUTH] = Wall {
            texture: wall,
            open: 0.0,
            alpha: 1.0,
            ..Wall::default()
        };
    }
    // a half-open door, rebuilt in the grid cache every frame
    g.cell_mut(1, 1).unwrap().walls[NORTH] = Wall {
        texture: wall,
        leaf_texture: floor,
        leaf_u0: 0.2,
        leaf_u1: 0.8,
        leaf_top: 0.8,
        ..Wall::default()
    };
    // the same grid in the scene, drawn from its cache through a draw list
    let scene_grid = r.scene_mut().grids.insert(SceneGrid::new(g.clone()));
    // a small tent drawn from its cached normals
    let v = |x: f32, y: f32, z: f32| Vertex {
        x,
        y,
        z,
        u: x,
        v: y,
    };
    let tent = Mesh::new(&[
        v(4.0, 0.0, 4.0),
        v(4.5, 0.8, 4.3),
        v(5.0, 0.0, 4.0),
        v(4.0, 0.0, 4.6),
        v(5.0, 0.0, 4.6),
        v(4.5, 0.8, 4.3),
    ]);
    let tent = r.scene_mut().meshes.insert(tent);
    let mut list = DrawList::new();
    let sprite = |alpha: f32, blend: i32, x: f32| Sprite {
        position: Vec3::new(x, 0.0, 4.5),
        width: 0.5,
        height: 1.0,
        texture: floor,
        flags: SPRITE_BILLBOARD,
        yaw: 0.0,
        light: 1.0,
        tag: 0,
        alpha,
        blend,
    };
    let mut frame = |f: u32| {
        let cam = Camera {
            position: Vec3::new(3.5 + 0.02 * (f % 5) as f32, 1.6, 6.5),
            pitch: -0.35,
            ..Camera::default()
        };
        r.set_time(f64::from(f) / 30.0);
        // touching the cell marks its 3x3 neighbourhood for rebuild (a moving door allocates in
        // the light pass today, see docs/3d/3d-1-szenenmodell.md "Umsetzung")
        r.scene_mut()
            .grids
            .get_mut(scene_grid)
            .unwrap()
            .map
            .cell_mut(1, 1)
            .unwrap()
            .walls[NORTH]
            .open = 0.5;
        r.begin(&cam);
        list.clear();
        list.push(DrawItem::Grid(scene_grid));
        list.push(DrawItem::Mesh(tent, MeshDraw::new(wall, 1.0, false)));
        r.draw_list(&list);
        r.draw_grid(&g);
        r.draw_sprite(&sprite(1.0, BLEND_NONE, 3.0));
        r.draw_sprite(&sprite(0.5, BLEND_ALPHA, 2.0));
        r.draw_emitters(Some(&g));
        r.end();
    };
    // Warm-up: buffers, shadow maps and caches grow to their frame size.
    for f in 0..10 {
        frame(f);
    }
    let before = allocations();
    for f in 10..40 {
        frame(f);
    }
    let allocated = allocations() - before;
    assert_eq!(allocated, 0, "allocations in 30 steady-state frames");
}
