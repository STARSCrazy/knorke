//! What a texture brings beside its colour to the surfaces of the GPU 3D renderer (docs/3d/unreal/surface.md): the CPU
//! renderer has nothing of it, so the tests check what each must do and where it must do nothing.
//!
//! With `KNORKE_LOOK` set each feature writes a picture to look at into `target/look`.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![allow(clippy::disallowed_methods)] // pictures and their expectations, no simulation
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, on_each_backend, read_texture};
use knorke_gpu::{Gpu, ShaderPacks, TextureRef};
use knorke_lighting::PointLight;
use knorke_math::det::{cos, sin};
use knorke_math::{Srgba8, Vec3Ext};
use knorke_render::camera::View;
use knorke_render::grid::{NORTH, WEST};
use knorke_render::texture::Texture;
use knorke_render::{
    BLEND_ALPHA, BLEND_NONE, Camera, Cell, DrawItem, DrawList, GridMap, Mesh, MeshDraw, Scene3d,
    SceneGrid, Vec3, Vertex, Wall,
};
use knorke_render3d::{
    Environment, Fog, Frame3d, Glow, Options3d, Outlines, Probe, Renderer3d, Room, Surface,
};
use knorke_scene3d::light::Sun;

use common::render3d::{draw_hdr, encode, hdr_target};

const W: usize = 320;
const H: usize = 200;

/// What the surface under test belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Flat,
    Round,
    Glass,
    Grid,
}
const KINDS: [Kind; 4] = [Kind::Flat, Kind::Round, Kind::Glass, Kind::Grid];

fn texel(rgba: [u8; 4]) -> Texture {
    Texture::from_rgba(1, 1, &rgba).unwrap()
}

/// A quad with its texture once across it, clockwise from its top left corner.
fn quad(corners: [[f32; 3]; 4]) -> Mesh {
    let uv = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut k = 0;
    let [a, b, c, d] = corners.map(|[x, y, z]| {
        let (u, v) = uv[k];
        k += 1;
        Vertex { x, y, z, u, v }
    });
    Mesh::new(&[a, b, c, a, c, d])
}

/// A wall four units wide and three high at z = 0, x from 0, that shows `texture` to the south.
fn wall(scene: &mut Scene3d, list: &mut DrawList, kind: Kind, texture: i32) {
    if kind == Kind::Grid {
        let mut map = GridMap::new(4, 6, 1.0);
        for x in 0..4 {
            let cell = map.cell_mut(x, 0).unwrap();
            (cell.floor_height, cell.ceiling_height) = (0.0, 3.0);
            cell.walls[NORTH].texture = texture;
        }
        list.push(DrawItem::Grid(scene.grids.insert(SceneGrid::new(map))));
        scene.prepare();
        return;
    }
    let mut mesh = quad([
        [0.0, 3.0, 0.0],
        [4.0, 3.0, 0.0],
        [4.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
    ]);
    if kind == Kind::Round {
        mesh = mesh.with_vertex_normals(vec![Vec3::new(0.0, 0.0, 1.0); 6]);
    }
    let mut draw = MeshDraw::new(texture, 1.0, false);
    if kind == Kind::Glass {
        draw.blend = BLEND_ALPHA;
    }
    list.push(DrawItem::Mesh(scene.meshes.insert(mesh), draw));
}

fn lamp(pos: [f32; 3], strength: f32, radius: f32) -> PointLight {
    PointLight {
        pos: Vec3::new(pos[0], pos[1], pos[2]),
        color: Srgba8::WHITE,
        strength,
        radius,
        flicker: 0.0,
        seed: 0,
        shadows: false,
        cone: None,
        ..Default::default()
    }
}

fn lit() -> Options3d {
    Options3d {
        lighting: true,
        texture_lod: true,
        ..Options3d::default()
    }
}

/// Light from the upper right.
fn under_lamp_and_sun(scene: &mut Scene3d) {
    scene.lights.ambient = (Srgba8::WHITE, 0.05);
    scene.lights.create(lamp([6.0, 5.5, 3.0], 1.5, 20.0));
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(-1.0, -1.0, -1.0),
        color: Srgba8::WHITE,
        strength: 0.2,
        shadows: true,
        ..Default::default()
    });
}

fn ball(centre: Vec3, radius: f32) -> Mesh {
    let normal = |k: usize, j: usize| {
        let (a, b) = (k as f32 * 0.1309, j as f32 * 0.1309);
        Vec3::new(sin(b) * cos(a), cos(b), sin(b) * sin(a))
    };
    let mut normals = Vec::new();
    for (k, j) in (0..48 * 24).map(|n| (n % 48, n / 48)) {
        for (k, j) in [
            (k, j),
            (k + 1, j + 1),
            (k + 1, j),
            (k, j),
            (k, j + 1),
            (k + 1, j + 1),
        ] {
            normals.push(normal(k, j));
        }
    }
    let at = |&n: &Vec3| {
        let p = centre + n * radius;
        Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.0,
            v: 0.0,
        }
    };
    let vertices: Vec<Vertex> = normals.iter().map(at).collect();
    Mesh::new(&vertices).with_vertex_normals(normals)
}

/// Straight at the middle of the wall from three units away.
fn before_the_wall() -> Camera {
    Camera {
        position: Vec3::new(2.0, 1.5, 3.0),
        ..Camera::default()
    }
}

/// One picture, linear half floats, by a renderer of its own, which knows the textures of one scene.
fn raw(
    gpu: Gpu<'_>,
    packs: &ShaderPacks,
    scene: &Scene3d,
    list: &DrawList,
    camera: &Camera,
    options: Options3d,
    (w, h): (usize, usize),
) -> Vec<u8> {
    let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
    let frame = Frame3d {
        scene,
        list,
        view: View::new(camera, w, h, 0.0),
        time: 0.0,
        options,
        palette: None,
    };
    let target = hdr_target(gpu, w, h);
    draw_hdr(gpu, &mut r, &frame, &target);
    read_texture(gpu, target.texture_ref())
}

/// [`raw`] as sRGB bytes.
fn shot(
    gpu: Gpu<'_>,
    packs: &ShaderPacks,
    scene: &Scene3d,
    list: &DrawList,
    camera: &Camera,
    options: Options3d,
    size: (usize, usize),
) -> Vec<u8> {
    encode(&raw(gpu, packs, scene, list, camera, options, size))
}

/// The linear colour of the pixel `x`, `y` of the width and height (0..1) of a [`raw`] picture.
fn linear(raw: &[u8], x: f32, y: f32) -> [f32; 3] {
    let k = 8 * ((y * H as f32) as usize * W + (x * W as f32) as usize);
    std::array::from_fn(|c| half_to_f32(u16::from_le_bytes([raw[k + 2 * c], raw[k + 2 * c + 1]])))
}

/// The green of the pixel `x`, `y` of the picture's width and height (0..1).
fn green(picture: &[u8], x: f32, y: f32) -> i32 {
    let (x, y) = ((x * W as f32) as usize, (y * H as f32) as usize);
    i32::from(picture[4 * (y * W + x) + 1])
}

/// Draws a scene for `target/look/<name>.png` on Vulkan, if `KNORKE_LOOK` is set.
fn look(
    gpu: Gpu<'_>,
    packs: &ShaderPacks,
    name: &str,
    camera: &Camera,
    options: Options3d,
    fill: impl FnOnce(&mut Scene3d, &mut DrawList),
) {
    if packs.format() != Some(knorke_gpu::kpak::ShaderFormat::Spirv) {
        return;
    }
    let size = (960, 540);
    save_look(name, size.0, size.1, || {
        let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
        fill(&mut scene, &mut list);
        shot(gpu, packs, &scene, &list, camera, options, size)
    });
}

/// Writes `target/look/<name>.png` if `KNORKE_LOOK` is set.
fn save_look(name: &str, w: usize, h: usize, picture: impl FnOnce() -> Vec<u8>) {
    if std::env::var_os("KNORKE_LOOK").is_none() {
        return;
    }
    let picture = picture();
    let dir = knorke_gpu::test_support::workspace_root().join("target/look");
    std::fs::create_dir_all(&dir).unwrap();
    common::save_png(&dir.join(format!("{name}.png")), w, h, &picture, 1);
}

/// Bricks, `n` texels a side: their colour, and their normal map with the height in alpha.
fn bricks(n: usize) -> [Texture; 2] {
    let height = |x: i64, y: i64| {
        let at = |k: i64| (k.rem_euclid(n as i64) as f32 + 0.5) / n as f32;
        let row = (at(y) * 4.0).floor();
        let u = (at(x) * 2.0 + 0.5 * (row % 2.0)).fract();
        let v = (at(y) * 4.0).fract();
        // to the nearest joint, in brick heights
        let edge = (2.0 * u.min(1.0 - u)).min(v.min(1.0 - v));
        ((edge - 0.06) / 0.1).clamp(0.0, 1.0)
    };
    let (mut color, mut relief) = (Vec::new(), Vec::new());
    for k in 0..(n * n) as i64 {
        let (x, y) = (k % n as i64, k / n as i64);
        let h = height(x, y);
        let rough = 0.8 + 0.2 * knorke_types::unit_f32(knorke_types::splitmix64(k as u64));
        for (joint, brick) in [(120.0, 165.0), (115.0, 80.0), (105.0, 60.0)] {
            color.push((rough * (joint + (brick - joint) * h)) as u8);
        }
        color.push(255);
        let slope = n as f32 / 32.0 * 0.5;
        let lean = Vec3::new(
            slope * (height(x - 1, y) - height(x + 1, y)),
            slope * (height(x, y + 1) - height(x, y - 1)),
            1.0,
        )
        .normalized();
        relief.extend([lean.x, lean.y, lean.z].map(|c| (127.5 * c + 128.0) as u8));
        relief.push((255.0 * h) as u8);
    }
    [color, relief].map(|t| Texture::from_rgba(n, n, &t).unwrap())
}

/// A room of brick by lamp light: a grid in pixel art on the left, a smooth board before it on the right.
fn brick_room(scene: &mut Scene3d, list: &mut DrawList, depth: f32) {
    let mut ids = Vec::new();
    for smooth in [false, true] {
        let [color, relief] = bricks(if smooth { 256 } else { 32 });
        let of = |t: Texture| if smooth { t.smoothed() } else { t };
        let color = scene.textures.add(of(color));
        let relief = scene.textures.add(of(relief));
        assert!(scene.textures.set_relief(color, Some((relief, 1))));
        assert!(scene.textures.set_depth(color, depth));
        ids.push(color);
    }
    let mut map = GridMap::new(7, 6, 1.0);
    for (x, z) in (0..42).map(|k| (k % 7, k / 7)) {
        let wall = |there: bool| Wall {
            texture: if there { ids[0] } else { -1 },
            ..Wall::default()
        };
        let mut walls = [Wall::default(); 4];
        walls[NORTH] = wall(z == 0);
        walls[WEST] = wall(x == 0);
        *map.cell_mut(x, z).unwrap() = Cell {
            floor_height: 0.0,
            ceiling_height: 3.0,
            floor_texture: ids[0],
            walls,
            ..Cell::default()
        };
    }
    list.push(DrawItem::Grid(scene.grids.insert(SceneGrid::new(map))));
    scene.prepare();
    let board = quad([
        [4.2, 2.2, 1.0],
        [6.6, 2.2, 2.4],
        [6.6, 0.0, 2.4],
        [4.2, 0.0, 1.0],
    ]);
    let board = scene.meshes.insert(board);
    list.push(DrawItem::Mesh(board, MeshDraw::new(ids[1], 1.0, false)));
    scene.lights.ambient = (Srgba8::WHITE, 0.12);
    scene.lights.create(PointLight {
        color: Srgba8::from_rgb_u32(0xffe0b0),
        shadows: true,
        ..lamp([2.6, 1.6, 2.2], 1.3, 9.0)
    });
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(0.7, -0.8, -0.45),
        color: Srgba8::from_rgb_u32(0xc0d0ff),
        strength: 0.35,
        shadows: true,
        ..Default::default()
    });
}

fn into_the_room() -> Camera {
    Camera {
        position: Vec3::new(3.6, 1.5, 5.4),
        pitch: -0.2,
        ..Camera::default()
    }
}

/// Lit from the upper right, a normal map that leans right or up makes a surface brighter, whatever it belongs to and
/// however its texture is read; the others in its scene keep their picture.
#[test]
fn a_normal_map_leans_every_surface() {
    on_each_backend(|gpu, packs| {
        for (kind, smooth) in KINDS.iter().flat_map(|&k| [(k, false), (k, true)]) {
            let of = |t: Texture| if smooth { t.smoothed() } else { t };
            // the map's left and right texel, or another texture has it
            let wall_with = |leans: [[u8; 2]; 2], own: bool| {
                let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
                let gray = scene.textures.add(of(texel([128, 128, 128, 255])));
                let other = scene.textures.add(texel([128, 128, 128, 255]));
                let texels = leans.map(|[r, g]| [r, g, 230, 255]);
                let map = Texture::from_rgba(2, 1, texels.as_flattened()).unwrap();
                let map = scene.textures.add(of(map));
                let to = if own { gray } else { other };
                assert!(scene.textures.set_relief(to, Some((map, 1))));
                wall(&mut scene, &mut list, kind, gray);
                under_lamp_and_sun(&mut scene);
                shot(gpu, packs, &scene, &list, &before_the_wall(), lit(), (W, H))
            };
            let level = [128, 128];
            let flat = wall_with([level; 2], true);
            // the wall of a grid shows the texture once a unit, the mesh once in all
            let [left, right] = if kind == Kind::Grid {
                [0.56, 0.63]
            } else {
                [0.4, 0.6]
            };
            let at = |p: &[u8], x: f32| green(p, x, 0.45);
            assert!(at(&flat, left) > 30, "{kind:?}: the lamp reaches the wall");
            let sides = wall_with([[200, 128], [56, 128]], true);
            let ups = wall_with([[128, 200], [128, 56]], true);
            for (name, p) in [("right", &sides), ("up", &ups)] {
                let [more, less] = [left, right].map(|x| at(p, x) - at(&flat, x));
                assert!(
                    more > 4 && less < -4,
                    "{kind:?}, smooth {smooth}: leaned {name} {more}, or not {less}"
                );
            }
            // one texel of the map is as good as another within, and the next begins at once
            if !smooth && kind != Kind::Grid {
                let [a, b] = [0.49, 0.51].map(|x| at(&sides, x) - at(&flat, x));
                assert!(a > 4 && b < -4, "{kind:?}: a hard step, {a} {b}");
            }
            let plain = {
                let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
                let gray = scene.textures.add(of(texel([128, 128, 128, 255])));
                wall(&mut scene, &mut list, kind, gray);
                under_lamp_and_sun(&mut scene);
                shot(gpu, packs, &scene, &list, &before_the_wall(), lit(), (W, H))
            };
            let none = wall_with([[200, 200]; 2], false);
            assert!(none == plain, "{kind:?}: without a map bit for bit");
        }
        look(
            gpu,
            packs,
            "surface_relief",
            &into_the_room(),
            Options3d {
                shadow_half: 8.0,
                shadow_soft: 0.05,
                ..lit()
            },
            |scene, list| brick_room(scene, list, 0.0),
        );
    });
}

/// In the dark a texture with a glow shows the colours of its map, brighter than white if it is told to, less in fog;
/// lit or not, on whatever it lies.
#[test]
fn a_texture_shines_by_itself() {
    on_each_backend(|gpu, packs| {
        for (kind, smooth) in KINDS.iter().flat_map(|&k| [(k, false), (k, true)]) {
            let of = |t: Texture| if smooth { t.smoothed() } else { t };
            // which of the two textures shines, by the map or by itself
            let picture = |glow: Option<(usize, bool)>, options: Options3d, ambient: f32| {
                let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
                let paint = scene.textures.add(of(texel([188, 188, 0, 255])));
                let map = [[0, 188, 255, 255], [0, 0, 0, 255]];
                let map = Texture::from_rgba(2, 1, map.as_flattened()).unwrap();
                let map = scene.textures.add(of(map));
                if let Some((which, own)) = glow {
                    let glow = Glow {
                        map: (!own).then_some(map),
                        strength: 3.0,
                    };
                    assert!(scene.textures.set_glow([paint, map][which], Some(glow)));
                }
                wall(&mut scene, &mut list, kind, paint);
                scene.lights.ambient = (Srgba8::WHITE, ambient);
                raw(
                    gpu,
                    packs,
                    &scene,
                    &list,
                    &before_the_wall(),
                    options,
                    (W, H),
                )
            };
            let near = |got: [f32; 3], want: [f32; 3]| {
                let off = got.iter().zip(want).any(|(g, w)| (g - w).abs() > 0.02);
                assert!(!off, "{kind:?}, smooth {smooth}: {got:?} for {want:?}");
            };
            // the middles of the map's texels
            let [left, right] = if kind == Kind::Grid {
                [0.545, 0.635]
            } else {
                [0.32, 0.68]
            };
            let dark = picture(Some((0, false)), lit(), 0.0);
            near(linear(&dark, left, 0.45), [0.0, 1.51, 3.0]);
            near(linear(&dark, right, 0.45), [0.0; 3]);
            near(
                linear(&picture(Some((0, true)), lit(), 0.0), left, 0.45),
                [1.51, 1.51, 0.0],
            );
            let dim = picture(Some((0, false)), lit(), 0.2);
            near(linear(&dim, left, 0.45), [0.1, 1.61, 3.0]);
            let foggy = Options3d {
                fog: Fog {
                    start: 0.0,
                    end: 6.0,
                    color: Srgba8::from_rgb_u32(0xff0000),
                    ..Fog::default()
                },
                ..lit()
            };
            near(
                linear(&picture(Some((0, false)), foggy, 0.0), left, 0.45),
                [0.5, 0.75, 1.5],
            );
            let unlit = Options3d {
                lighting: false,
                ..lit()
            };
            near(
                linear(&picture(Some((0, false)), unlit, 0.0), left, 0.45),
                [0.5, 2.01, 3.0],
            );
            let none = picture(None, lit(), 0.2);
            near(linear(&none, left, 0.45), [0.1, 0.1, 0.0]);
            assert!(
                none == picture(Some((1, true)), lit(), 0.2),
                "{kind:?}: the glow of another"
            );
        }
        look(
            gpu,
            packs,
            "surface_glow",
            &into_the_room(),
            Options3d {
                shadow_half: 8.0,
                ..lit()
            },
            |scene, list| {
                brick_room(scene, list, 0.0);
                scene.lights.sun = None;
                let sign: Vec<u8> = (0..64 * 24)
                    .flat_map(|k| {
                        let (x, y) = ((k % 64) as f32 - 31.5, (k / 64) as f32 - 11.5);
                        let wave = (y - 6.0 * (x * 0.25).sin()).abs() < 1.8 && x.abs() < 28.0;
                        let c = if wave { [40, 255, 190] } else { [0; 3] };
                        [c[0], c[1], c[2], 255]
                    })
                    .collect();
                let sign = Texture::from_rgba(64, 24, &sign).unwrap().smoothed();
                let sign = scene.textures.add(sign);
                let plate = scene.textures.add(texel([30, 30, 34, 255]));
                let glow = Glow {
                    map: Some(sign),
                    strength: 2.0,
                };
                assert!(scene.textures.set_glow(plate, Some(glow)));
                let mesh = quad([
                    [1.0, 2.4, 0.05],
                    [3.4, 2.4, 0.05],
                    [3.4, 1.5, 0.05],
                    [1.0, 1.5, 0.05],
                ]);
                let mesh = scene.meshes.insert(mesh);
                list.push(DrawItem::Mesh(mesh, MeshDraw::new(plate, 1.0, false)));
            },
        );
    });
}

/// Stripes, high ones red and low ones green: which of the two a pixel shows, and whether the sun reaches the low one,
/// is where a ray from the eye goes in the real thing.
#[test]
fn a_deep_relief_hides_what_lies_low() {
    on_each_backend(|gpu, packs| {
        for (kind, smooth) in KINDS.iter().flat_map(|&k| [(k, false), (k, true)]) {
            // the texture's width in the world, that of a stripe and how deep the low ones lie
            let wide = if kind == Kind::Grid { 1.0 } else { 4.0 };
            let (stripe, deep) = (wide / 4.0, wide / 8.0);
            let picture = |depth: f32, camera: &Camera| {
                let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
                let of = |f: fn(bool) -> [u8; 4]| {
                    let texels: Vec<u8> = (0..64).flat_map(|k| f(k / 16 % 2 == 0)).collect();
                    let t = Texture::from_rgba(64, 1, &texels).unwrap();
                    if smooth { t.smoothed() } else { t }
                };
                let paint = of(|high| {
                    if high {
                        [255, 0, 0, 255]
                    } else {
                        [0, 255, 0, 255]
                    }
                });
                let paint = scene.textures.add(paint);
                let relief = scene
                    .textures
                    .add(of(|high| [128, 128, 255, 255 * u8::from(high)]));
                assert!(scene.textures.set_relief(paint, Some((relief, 1))));
                assert!(scene.textures.set_depth(paint, depth));
                wall(&mut scene, &mut list, kind, paint);
                scene.lights.ambient = (Srgba8::WHITE, 0.1);
                scene.lights.sun = Some(Sun {
                    dir: Vec3::new(1.0, 0.0, -1.0),
                    color: Srgba8::WHITE,
                    strength: 1.0,
                    shadows: true,
                    ..Default::default()
                });
                let options = Options3d {
                    shadow_half: 8.0,
                    ..lit()
                };
                raw(gpu, packs, &scene, &list, camera, options, (W, H))
            };
            let beside = Camera {
                position: Vec3::new(0.0, 1.5, 1.2),
                yaw: 0.9,
                ..Camera::default()
            };
            let (mut seen, mut sides) = ([0; 3], 0);
            for camera in [before_the_wall(), beside] {
                let got = picture(1.0 / 8.0, &camera);
                let view = View::new(&camera, W, H, 0.0);
                for x in 0..W {
                    let ray = view.ray(x, H / 2);
                    if ray.z > -0.25 {
                        continue; // flatter where the eye grazes it
                    }
                    let at = view.eye.x - ray.x / ray.z * view.eye.z;
                    let slide = -ray.x / ray.z * deep;
                    if !(0.3..3.7).contains(&at) {
                        continue;
                    }
                    let low = |x: f32| (x / stripe).rem_euclid(2.0) >= 1.0;
                    // 0 = high, 1 = low in the sun, 2 = low in the shade of the high one on its left
                    let want = |at: f32| {
                        let same = (at / stripe).floor() == ((at + slide) / stripe).floor();
                        if !low(at) || !same {
                            0
                        } else {
                            1 + usize::from((at + slide).rem_euclid(stripe) < deep)
                        }
                    };
                    // the sides of a smooth one lean over a texel, a sixteenth of a stripe
                    let rim = if smooth { 0.2 } else { 0.1 } * stripe;
                    let around = [at - rim, at, at + rim];
                    let want = around.map(want);
                    let side = want[0] == 0 && low(at);
                    // and there its colour is a mix
                    let edge = want != [want[0]; 3] || around.map(low) != [low(at); 3];
                    if edge || smooth && side {
                        continue;
                    }
                    let [red, green, _] = linear(&got, (x as f32 + 0.5) / W as f32, 0.5);
                    let have = if red > green {
                        0
                    } else {
                        1 + usize::from(green < 0.3)
                    };
                    assert_eq!(
                        have, want[0],
                        "{kind:?}, smooth {smooth}: {at}, {red} {green}"
                    );
                    seen[have] += 1;
                    sides += usize::from(side);
                }
            }
            assert!(
                seen.iter().all(|&n| n > 2) && (smooth || sides > 10),
                "{seen:?} {sides}"
            );
            let far = Camera {
                position: Vec3::new(2.0, 1.5, 100.0),
                ..Camera::default()
            };
            let behind = Camera {
                position: Vec3::new(2.0, 1.5, -3.0),
                yaw: std::f32::consts::PI,
                ..Camera::default()
            };
            for camera in [far, behind] {
                assert!(
                    picture(1.0 / 8.0, &camera) == picture(0.0, &camera),
                    "{kind:?}: flat from far away and from behind"
                );
            }
        }
        let options = Options3d {
            shadow_half: 8.0,
            shadow_soft: 0.05,
            ..lit()
        };
        look(
            gpu,
            packs,
            "surface_depth",
            &into_the_room(),
            options,
            |scene, list| {
                brick_room(scene, list, 0.06);
            },
        );
        let low = Camera {
            position: Vec3::new(5.6, 0.9, 2.9),
            yaw: 0.35,
            pitch: -0.25,
            ..Camera::default()
        };
        look(
            gpu,
            packs,
            "surface_depth_near",
            &low,
            options,
            |scene, list| {
                brick_room(scene, list, 0.06);
            },
        );
    });
}

/// A map of a surface says the same as the numbers it stands for, from place to place, and keeps light out of creases.
#[test]
fn a_map_says_how_a_surface_shines() {
    on_each_backend(|gpu, packs| {
        for kind in KINDS {
            let picture = |surface: [f32; 2], map: Option<&[[u8; 4]]>, sun: bool| {
                let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
                let paint = scene.textures.add(texel([150, 90, 60, 255]));
                let [roughness, metallic] = surface;
                let surface = Surface {
                    roughness,
                    metallic,
                    ..Surface::default()
                };
                assert!(scene.textures.set_surface(paint, Some(surface)));
                if let Some(map) = map {
                    let map = Texture::from_rgba(map.len(), 1, map.as_flattened()).unwrap();
                    let map = scene.textures.add(map);
                    assert!(scene.textures.set_surface_map(paint, Some(map)));
                }
                wall(&mut scene, &mut list, kind, paint);
                scene.lights.ambient = (Srgba8::WHITE, 0.3);
                if sun {
                    scene.lights.create(lamp([3.0, 1.5, 3.0], 0.8, 20.0));
                }
                raw(gpu, packs, &scene, &list, &before_the_wall(), lit(), (W, H))
            };
            let row = |p: &[u8]| -> Vec<[f32; 3]> {
                let at = |x| linear(p, (x as f32 + 0.5) / W as f32, 0.5);
                (0..W).map(at).collect()
            };
            let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 2e-3);
            let (half, quarter) = (128.0 / 255.0, 64.0 / 255.0);
            let dull = row(&picture([0.8, quarter], None, true));
            let shiny = row(&picture([0.8 * half, 1.0], None, true));
            assert!(dull != shiny);
            let maps: [[u8; 4]; 2] = [[255, 255, 64, 255], [255, 128, 255, 255]];
            for (map, want) in maps.iter().zip([&dull, &shiny]) {
                let got = row(&picture([0.8, 1.0], Some(std::slice::from_ref(map)), true));
                let same = got.iter().zip(want).all(|(&a, &b)| near(a, b));
                assert!(same, "{kind:?}: {map:?}");
            }
            let mixed = row(&picture([0.8, 1.0], Some(&maps), true));
            let mut seen = [0; 2];
            for (x, &c) in mixed.iter().enumerate() {
                let is = [&dull, &shiny].map(|w| near(c, w[x]));
                assert!(is[0] || is[1], "{kind:?}: {c:?} at {x}");
                seen[0] += usize::from(is[0]);
                seen[1] += usize::from(is[1]);
            }
            assert!(seen.iter().all(|&n| n > W / 8), "{kind:?}: {seen:?}");
            // only the light from all around stays out
            let shut: &[[u8; 4]] = &[[0, 255, 255, 255]];
            for metallic in [0.0, 1.0] {
                let dark = row(&picture([0.5, metallic], Some(shut), false));
                assert!(dark.iter().all(|&c| c == [0.0; 3]), "{kind:?}");
                let lit = row(&picture([0.5, metallic], Some(shut), true));
                assert!(lit[W / 2][0] > 0.0, "{kind:?}");
            }
        }
    });
}

/// Varnish over a rough wall mirrors the lamp in one sharp spot, over a relief too, and darkens the rest a little.
#[test]
fn varnish_mirrors_by_itself() {
    on_each_backend(|gpu, packs| {
        for kind in KINDS {
            let picture = |coat: [f32; 2], relief: bool| {
                let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
                let ids = [0, 1].map(|_| scene.textures.add(texel([150, 90, 60, 255])));
                for (id, coat) in ids.into_iter().zip(coat) {
                    let surface = Surface {
                        roughness: 0.8,
                        coat,
                        ..Surface::default()
                    };
                    assert!(scene.textures.set_surface(id, Some(surface)));
                }
                // leans to all sides from texel to texel
                let lean = [[190, 128], [128, 190], [66, 128], [128, 66]];
                let lean: Vec<u8> = lean.iter().flat_map(|&[r, g]| [r, g, 220, 255]).collect();
                let map = scene.textures.add(Texture::from_rgba(2, 2, &lean).unwrap());
                if relief {
                    assert!(scene.textures.set_relief(ids[0], Some((map, 32))));
                }
                wall(&mut scene, &mut list, kind, ids[0]);
                // nothing around that it could mirror as well
                scene.lights.ambient = (Srgba8::WHITE, 0.0);
                // its mirror image lies half a unit right of the middle
                scene.lights.create(lamp([3.0, 1.5, 3.0], 0.8, 20.0));
                raw(gpu, packs, &scene, &list, &before_the_wall(), lit(), (W, H))
            };
            let bare = picture([0.0; 2], false);
            assert!(
                bare == picture([0.0, 1.0], false),
                "{kind:?}: the coat of another"
            );
            // the greatest green of the middle row, and the middle of where it is: the spot is cut off at white
            let spot = |p: &[u8]| {
                let row: Vec<f32> = (0..W)
                    .map(|x| linear(p, (x as f32 + 0.5) / W as f32, 0.5)[1])
                    .collect();
                let top = row.iter().copied().fold(0.0, f32::max);
                let bright = |&g: &f32| g > 0.9 * top;
                let (first, last) = (row.iter().position(bright), row.iter().rposition(bright));
                (top, (first.unwrap() + last.unwrap()) / 2)
            };
            let at = |p: &[u8], x: f32| linear(p, x, 0.5)[1];
            for relief in [false, true] {
                let (dull, coated) = (picture([0.0; 2], relief), picture([1.0, 0.0], relief));
                let (light, x) = spot(&coated);
                assert!(
                    (x as f32 / W as f32 - 0.59).abs() < 0.012,
                    "{kind:?}, relief {relief}: the spot is at {x}"
                );
                assert!(light > at(&dull, 0.59) + 0.3, "{kind:?}: {light}");
                for beside in [0.45, 0.72] {
                    let (was, is) = (at(&dull, beside), at(&coated, beside));
                    assert!(
                        is < was && is > 0.9 * was,
                        "{kind:?}: {was} to {is} beside it"
                    );
                }
            }
        }
        let options = Options3d {
            shadow_half: 8.0,
            environment: Some(Environment {
                zenith: Srgba8::from_rgb_u32(0x6080b0),
                horizon: Srgba8::from_rgb_u32(0xd0d0d0),
                ground: Srgba8::from_rgb_u32(0x403830),
                strength: 0.5,
            }),
            ..lit()
        };
        for (name, coat) in [("surface_coat_none", 0.0), ("surface_coat", 1.0)] {
            look(
                gpu,
                packs,
                name,
                &into_the_room(),
                options,
                |scene, list| {
                    brick_room(scene, list, 0.0);
                    for id in [0, 2] {
                        let surface = Surface {
                            roughness: 0.7,
                            coat,
                            ..Surface::default()
                        };
                        assert!(scene.textures.set_surface(id, Some(surface)));
                    }
                },
            );
        }
    });
}

/// A pane bends what stands behind it as Snell says, in its colour, and blurs it if it is rough; what stands before it
/// and what is beside it stay as they are.
#[test]
fn glass_bends_what_is_behind_it() {
    on_each_backend(|gpu, packs| {
        let stripe = 0.25;
        let camera = before_the_wall();
        let view = View::new(&camera, W, H, 0.0);
        let unlit = Options3d {
            lighting: false,
            ..lit()
        };
        let picture = |pane: Option<(f32, i32, f32)>, options: Options3d| {
            let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
            let stripes: Vec<u8> = (0..16)
                .flat_map(|k| if k % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] })
                .collect();
            let stripes = scene
                .textures
                .add(Texture::from_rgba(16, 1, &stripes).unwrap());
            wall(&mut scene, &mut list, Kind::Flat, stripes);
            // a red post before the pane's left part
            let red = scene.textures.add(texel([255, 0, 0, 255]));
            let post = quad([
                [1.6, 3.0, 1.5],
                [1.7, 3.0, 1.5],
                [1.7, 0.0, 1.5],
                [1.6, 0.0, 1.5],
            ]);
            let post = scene.meshes.insert(post);
            list.push(DrawItem::Mesh(post, MeshDraw::new(red, 1.0, false)));
            if let Some((bend, blend, roughness)) = pane {
                let green = scene.textures.add(texel([0, 255, 0, 255]));
                let surface = Surface {
                    roughness,
                    ..Surface::default()
                };
                assert!(scene.textures.set_surface(green, Some(surface)));
                let pane = quad([
                    [1.0, 2.5, 1.0],
                    [3.0, 2.5, 1.0],
                    [3.0, 0.5, 1.0],
                    [1.0, 0.5, 1.0],
                ]);
                let pane = scene.meshes.insert(pane);
                let draw = MeshDraw {
                    bend,
                    blend,
                    alpha: 0.0,
                    ..MeshDraw::new(green, 1.0, false)
                };
                list.push(DrawItem::Mesh(pane, draw));
            }
            raw(gpu, packs, &scene, &list, &camera, options, (W, H))
        };
        let plain = picture(None, unlit);
        let bent = picture(Some((0.5, BLEND_ALPHA, 0.0)), unlit);
        let rough = picture(Some((0.5, BLEND_ALPHA, 0.9)), unlit);
        let (mut told, mut moved) = (0, 0);
        for y in 0..H {
            for x in 0..W {
                let ray = view.ray(x, y);
                let at = |z: f32| view.eye + ray * ((z - view.eye.z) / ray.z);
                let pane = at(1.0);
                let place = [(x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32];
                let [was, is] = [&plain, &bent].map(|p| linear(p, place[0], place[1]));
                let inside = (pane.x - 2.0).abs().max((pane.y - 1.5).abs());
                let post = (at(1.5).x - 1.65).abs() < 0.06;
                if inside > 1.02 || (at(1.5).x - 1.65).abs() < 0.04 {
                    assert_eq!(was, is, "beside and before the pane, {x} {y}");
                    continue;
                }
                if inside > 0.98 || post {
                    continue;
                }
                // Snell: the part along the pane is shorter by the index
                let d = ray.normalized();
                let (dx, dy) = (d.x / 1.5, d.y / 1.5);
                let deep = 1.0 / (1.0 - dx * dx - dy * dy).sqrt();
                let there = pane.x + dx * deep;
                let share = (there / stripe).rem_euclid(1.0);
                let white = |x: f32| (x / stripe).rem_euclid(2.0) < 1.0;
                assert!(is[0] == 0.0 && is[2] == 0.0, "{x} {y}: {is:?}, red smears");
                // the ray may pass behind the post: what is there nobody has seen
                let hidden = view.to_view(Vec3::new(there, pane.y + dy * deep, 0.0));
                let beside = hidden.x / hidden.z - (1.65 - view.eye.x) / (view.eye.z - 1.5);
                if (0.12..0.88).contains(&share) && beside.abs() > 0.06 {
                    assert_eq!(is[1] > 0.5, white(there), "{x} {y}: {is:?} at {there}");
                    told += 1;
                    moved += usize::from(white(at(0.0).x) != white(there));
                }
            }
        }
        assert!(told > 8000 && moved > 1000, "{told} {moved}");
        // a rough one mixes white and black
        let range = |p: &[u8]| {
            let row = (0..40).map(|k| linear(p, 0.5 + 0.003 * k as f32, 0.5)[1]);
            row.fold((1.0f32, 0.0f32), |(lo, hi), g| (lo.min(g), hi.max(g)))
        };
        let ((dark, bright), (lo, hi)) = (range(&bent), range(&rough));
        assert!(
            dark < 0.01 && bright > 0.99 && lo > 0.25 && hi < 0.75,
            "{lo} {hi}"
        );
        // also where outlines are drawn after it
        let lined = Options3d {
            outlines: Some(Outlines::default()),
            ..unlit
        };
        let lined = picture(Some((0.5, BLEND_ALPHA, 0.0)), lined);
        assert_eq!(range(&lined), range(&bent));
        // an opaque one does not bend
        let [some, none] = [0.5, 0.0].map(|bend| picture(Some((bend, BLEND_NONE, 0.0)), lit()));
        assert!(some == none, "opaque");
        let glass = |scene: &mut Scene3d, list: &mut DrawList| {
            brick_room(scene, list, 0.0);
            let clear = scene.textures.add(texel([225, 245, 240, 255]));
            let frosted = scene.textures.add(texel([245, 245, 245, 255]));
            for (id, roughness) in [(clear, 0.08), (frosted, 0.5)] {
                let surface = Surface {
                    roughness,
                    ..Surface::default()
                };
                assert!(scene.textures.set_surface(id, Some(surface)));
            }
            let draw = |id| MeshDraw {
                bend: 0.5,
                blend: BLEND_ALPHA,
                alpha: 0.05,
                ..MeshDraw::new(id, 1.0, true)
            };
            let ball = scene.meshes.insert(ball(Vec3::new(3.4, 1.2, 2.6), 0.6));
            list.push(DrawItem::Mesh(ball, draw(clear)));
            let pane = quad([
                [1.2, 1.9, 2.2],
                [2.3, 1.9, 2.2],
                [2.3, 0.6, 2.2],
                [1.2, 0.6, 2.2],
            ]);
            let pane = scene.meshes.insert(pane);
            list.push(DrawItem::Mesh(pane, draw(frosted)));
        };
        let options = Options3d {
            shadow_half: 8.0,
            ..lit()
        };
        look(
            gpu,
            packs,
            "surface_glass",
            &into_the_room(),
            options,
            glass,
        );
    });
}

/// A picture in a texture shows on whatever has it, each texel the mean of what it covers, also in the small levels;
/// it outlasts an upload of the textures but not another size of its own.
#[test]
fn a_texture_shows_a_picture() {
    on_each_backend(|gpu, packs| {
        let unlit = Options3d {
            lighting: false,
            ..lit()
        };
        // a picture to show: the bricks
        let (mut bricked, mut list) = (Scene3d::new(), DrawList::new());
        brick_room(&mut bricked, &mut list, 0.0);
        let mut other = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let source = hdr_target(gpu, W, H);
        let into_room = Frame3d {
            scene: &bricked,
            list: &list,
            view: View::new(&into_the_room(), W, H, 0.0),
            time: 0.0,
            options: lit(),
            palette: None,
        };
        draw_hdr(gpu, &mut other, &into_room, &source);
        let shown = read_texture(gpu, source.texture_ref());
        // the mean of the pixels that texel x, y of a texture of w x h covers
        let mean = |x: usize, y: usize, w: usize, h: usize| {
            let (bw, bh) = (W / w, H / h);
            let mut sum = [0.0; 3];
            for k in 0..bw * bh {
                let at = [x * bw + k % bw, y * bh + k / bw];
                let c = linear(
                    &shown,
                    (at[0] as f32 + 0.5) / W as f32,
                    (at[1] as f32 + 0.5) / H as f32,
                );
                sum = std::array::from_fn(|i| sum[i] + c[i].min(1.0) / (bw * bh) as f32);
            }
            sum
        };
        let near = |got: [f32; 3], want: [f32; 3], what: &str| {
            let off = got
                .iter()
                .zip(want)
                .any(|(g, w)| (g - w).abs() > 0.006 + 0.01 * w);
            assert!(!off, "{what}: {got:?} for {want:?}");
        };
        let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
        let blank = |w: usize, h: usize| Texture::from_rgba(w, h, &vec![255; 4 * w * h]).unwrap();
        // 9 wide: the pool's texels behind it are out of step with the storage's rows
        scene.textures.add(blank(9, 1));
        let screen = scene.textures.add(blank(40, 25));
        let grey = scene.textures.add(texel([90, 90, 90, 255]));
        wall(&mut scene, &mut list, Kind::Flat, screen);
        let beside = quad([
            [-1.0, 3.0, 0.0],
            [0.0, 3.0, 0.0],
            [0.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
        ]);
        let beside = scene.meshes.insert(beside);
        list.push(DrawItem::Mesh(beside, MeshDraw::new(grey, 1.0, false)));
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let target = hdr_target(gpu, W, H);
        let mut picture =
            |scene: &Scene3d, show: Option<(i32, TextureRef<'_>)>, camera: &Camera| {
                let frame = Frame3d {
                    scene,
                    list: &list,
                    view: View::new(camera, W, H, 0.0),
                    time: 0.0,
                    options: unlit,
                    palette: None,
                };
                if let Some((id, source)) = show {
                    let device = gpu.device();
                    let mut cmd = knorke_gpu::CommandBuffer::acquire(device).unwrap();
                    r.draw_into_texture(&mut cmd, id, source)?;
                    cmd.submit().unwrap();
                }
                draw_hdr(gpu, &mut r, &frame, &target);
                Ok::<_, knorke_types::Diagnostic>(read_texture(gpu, target.texture_ref()))
            };
        let camera = before_the_wall();
        let room = source.texture_ref();
        let early = picture(&scene, Some((screen, room)), &camera).unwrap_err();
        assert_eq!(early.code, knorke_render3d::RENDER3D_NOT_PREPARED);
        let before = picture(&scene, None, &camera).unwrap();
        for wrong in [-1, 3] {
            assert!(picture(&scene, Some((wrong, room)), &camera).is_err());
        }
        // what cannot be sampled leaves nothing behind, also when the textures go up again
        let format = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT;
        let usage = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET;
        let unread = knorke_gpu::test_support::texture(gpu, (8, 8), format, usage, None);
        assert!(picture(&scene, Some((screen, unread.texture_ref())), &camera).is_err());
        scene.textures.add(texel([1, 2, 3, 255]));
        assert!(
            picture(&scene, None, &camera).unwrap() == before,
            "no picture"
        );
        let after = picture(&scene, Some((screen, room)), &camera).unwrap();
        let view = View::new(&camera, W, H, 0.0);
        let mut seen = 0;
        for k in 0..W * H {
            let (x, y) = (k % W, k / W);
            let ray = view.ray(x, y);
            let at = view.eye - ray * (view.eye.z / ray.z);
            let place = [(x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32];
            let [was, is] = [&before, &after].map(|p| linear(p, place[0], place[1]));
            let (u, v) = (at.x / 4.0 * 40.0, (1.0 - at.y / 3.0) * 25.0);
            if !(-0.02..40.02).contains(&u) || !(-0.02..25.02).contains(&v) {
                assert_eq!(was, is, "beside it, {x} {y}");
            } else if [u.fract(), v.fract()]
                .iter()
                .all(|f| (0.1..0.9).contains(f))
            {
                near(is, mean(u as usize, v as usize, 40, 25), "a texel");
                seen += 1;
            }
        }
        assert!(seen > 20_000, "{seen}");
        // from far away its small levels, all in all as bright as the picture
        let far = Camera {
            position: Vec3::new(2.0, 1.5, 60.0),
            ..Camera::default()
        };
        let small = picture(&scene, None, &far).unwrap();
        let mut sum = [0.0; 3];
        for (x, y) in (0..80).map(|k| (W / 2 - 5 + k % 10, H / 2 - 4 + k / 10)) {
            let c = linear(
                &small,
                (x as f32 + 0.5) / W as f32,
                (y as f32 + 0.5) / H as f32,
            );
            sum = std::array::from_fn(|i| sum[i] + c[i] / 80.0);
        }
        let whole = mean(0, 0, 1, 1);
        let off = sum.iter().zip(whole).any(|(g, w)| (g - w).abs() > 0.15 * w);
        assert!(!off, "from far {sum:?} for {whole:?}");
        // the textures go up again
        let new = scene.textures.add(texel([1, 2, 3, 255]));
        assert!(picture(&scene, None, &camera).unwrap() == after, "it stays");
        assert!(scene.textures.replace(screen, blank(40, 25)));
        assert!(
            picture(&scene, None, &camera).unwrap() == after,
            "and there"
        );
        assert!(scene.textures.replace(new, texel([5, 5, 5, 255])));
        assert!(scene.textures.replace(screen, blank(20, 25)));
        assert!(
            picture(&scene, None, &camera).unwrap() == before,
            "its own again"
        );
        // a screen in the room that shows the room
        if packs.format() == Some(knorke_gpu::kpak::ShaderFormat::Spirv) {
            let (mut scene, mut list) = (Scene3d::new(), DrawList::new());
            brick_room(&mut scene, &mut list, 0.0);
            let screen = scene.textures.add(blank(320, 180).smoothed());
            let shine = Glow {
                map: None,
                strength: 1.0,
            };
            assert!(scene.textures.set_glow(screen, Some(shine)));
            let mesh = quad([
                [0.6, 2.5, 0.3],
                [3.8, 2.5, 0.3],
                [3.8, 0.7, 0.3],
                [0.6, 0.7, 0.3],
            ]);
            let mesh = scene.meshes.insert(mesh);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(screen, 0.2, false)));
            let (w, h) = (960, 540);
            let target = hdr_target(gpu, w, h);
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&into_the_room(), w, h, 0.0),
                ..into_room
            };
            for _ in 0..4 {
                draw_hdr(gpu, &mut r, &frame, &target);
                let mut cmd = knorke_gpu::CommandBuffer::acquire(gpu.device()).unwrap();
                r.draw_into_texture(&mut cmd, screen, target.texture_ref())
                    .unwrap();
                cmd.submit().unwrap();
            }
            save_look("surface_screen", w, h, || {
                encode(&read_texture(gpu, target.texture_ref()))
            });
        }
    });
}

/// Six walls around a box, each in four shades of `rgb`.
fn chamber(scene: &mut Scene3d, [lo, hi]: [[f32; 3]; 2], rgb: [u8; 3]) -> DrawList {
    let shades: Vec<u8> = [255u16, 140, 200, 90]
        .iter()
        .flat_map(|s| {
            let [r, g, b] = rgb.map(|c| (u16::from(c) * s / 255) as u8);
            [r, g, b, 255]
        })
        .collect();
    let paint = scene
        .textures
        .add(Texture::from_rgba(2, 2, &shades).unwrap());
    let mut list = DrawList::new();
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        for end in [lo, hi] {
            let corner = |i: bool, j: bool| {
                let mut p = end;
                p[a] = if i { hi[a] } else { lo[a] };
                p[b] = if j { hi[b] } else { lo[b] };
                p
            };
            let side = quad([
                corner(false, false),
                corner(true, false),
                corner(true, true),
                corner(false, true),
            ]);
            let side = scene.meshes.insert(side);
            list.push(DrawItem::Mesh(side, MeshDraw::new(paint, 1.0, false)));
        }
    }
    list
}

/// The pictures around the eye of `frame`: the probe's, or those of a room.
fn take<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    frame: &Frame3d<'_>,
    room: Option<(usize, Room)>,
) -> Result<(), knorke_types::Diagnostic> {
    let mut cmd = knorke_gpu::CommandBuffer::acquire(gpu.device()).unwrap();
    let taken = match room {
        None => r.take_probe(&mut cmd, frame, 64),
        Some((slot, room)) => r.take_room(&mut cmd, frame, slot, room),
    };
    cmd.submit_and_wait().unwrap();
    taken
}

/// `frame` by `r`, as [`raw`].
fn picture<'d>(gpu: Gpu<'d>, r: &mut Renderer3d<'d>, frame: &Frame3d<'_>) -> Vec<u8> {
    let target = hdr_target(gpu, W, H);
    draw_hdr(gpu, r, frame, &target);
    read_texture(gpu, target.texture_ref())
}

/// A floor through two rooms and out: in each it is lit by that room's pictures and mirrors them as if they were the
/// probe's own, between them it goes over without a step, and elsewhere it keeps the probe's.
#[test]
fn every_room_has_its_own_pictures() {
    on_each_backend(|gpu, packs| {
        const RED: [[f32; 3]; 2] = [[-4.0, 0.0, -4.0], [0.0, 3.0, 4.0]];
        const BLUE: [[f32; 3]; 2] = [[0.0, 0.0, -4.0], [4.0, 3.0, 4.0]];
        const SOFT: f32 = 0.5;
        let corner = |[x, y, z]: [f32; 3]| Vec3::new(x, y, z);
        let camera = Camera {
            position: Vec3::new(0.0, 5.0, 7.0),
            pitch: -0.75,
            ..Camera::default()
        };
        let view = View::new(&camera, W, H, 0.0);
        for roughness in [0.0, 0.1, 0.6] {
            let mut scene = Scene3d::new();
            scene.lights.ambient = (Srgba8::WHITE, 1.0);
            let floor = scene.textures.add(texel([255; 4]));
            let metal = Surface {
                roughness,
                metallic: 1.0,
                ..Surface::default()
            };
            if roughness > 0.0 {
                assert!(scene.textures.set_surface(floor, Some(metal)));
            }
            let red = chamber(&mut scene, RED, [255, 20, 20]);
            let blue = chamber(&mut scene, BLUE, [20, 20, 255]);
            let far = chamber(&mut scene, [[-30.0; 3], [30.0; 3]], [20, 255, 20]);
            let mesh = quad([
                [-8.0, 0.0, -5.0],
                [8.0, 0.0, -5.0],
                [8.0, 0.0, 5.0],
                [-8.0, 0.0, 5.0],
            ]);
            let mesh = scene.meshes.insert(mesh);
            let mut list = DrawList::new();
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(floor, 1.0, false)));
            let frame = |list, at: Vec3, room| Frame3d {
                scene: &scene,
                list,
                view: View::new(
                    &Camera {
                        position: at,
                        ..camera
                    },
                    W,
                    H,
                    0.0,
                ),
                time: 0.0,
                options: Options3d {
                    probe: Some(Probe {
                        room,
                        strength: 1.0,
                    }),
                    ..lit()
                },
                palette: None,
            };
            let (mid_red, mid_blue) = (Vec3::new(-2.0, 1.4, 0.0), Vec3::new(2.0, 1.4, 0.0));
            let boxed = |[lo, hi]: [[f32; 3]; 2]| Room {
                lo: corner(lo),
                hi: corner(hi),
                soft: SOFT,
            };
            let above = |own: Option<[[f32; 3]; 2]>| {
                let own = own.map(|[lo, hi]| (corner(lo), corner(hi)));
                frame(&list, camera.position, own)
            };
            let from = |list, at| frame(list, at, None);
            let alone = |list, at, own| {
                let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
                take(gpu, &mut r, &from(list, at), None).unwrap();
                picture(gpu, &mut r, &above(own))
            };
            let outside = alone(&far, Vec3::new(0.0, 5.0, 0.0), None);
            let in_red = alone(&red, mid_red, Some(RED));
            let in_blue = alone(&blue, mid_blue, Some(BLUE));

            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            let early = take(gpu, &mut r, &from(&red, mid_red), Some((0, boxed(RED)))).unwrap_err();
            assert_eq!(early.code, knorke_render3d::RENDER3D_PROBE_SIZE);
            take(gpu, &mut r, &from(&far, Vec3::new(0.0, 5.0, 0.0)), None).unwrap();
            assert!(
                picture(gpu, &mut r, &above(None)) == outside,
                "no rooms yet"
            );
            // the last slot, and one that is taken twice
            take(gpu, &mut r, &from(&red, mid_red), Some((7, boxed(RED)))).unwrap();
            take(gpu, &mut r, &from(&red, mid_red), Some((2, boxed(BLUE)))).unwrap();
            take(gpu, &mut r, &from(&blue, mid_blue), Some((2, boxed(BLUE)))).unwrap();
            assert!(take(gpu, &mut r, &from(&blue, mid_blue), Some((8, boxed(BLUE)))).is_err());
            let all = picture(gpu, &mut r, &above(None));
            // the probe's pictures again: the rooms keep theirs
            take(gpu, &mut r, &from(&far, Vec3::new(0.0, 5.0, 0.0)), None).unwrap();
            assert!(
                picture(gpu, &mut r, &above(None)) == all,
                "{roughness}: the probe anew"
            );

            let mut seen = [0; 4];
            let mut middle = Vec::new();
            for k in 0..W * H {
                let (x, y) = (k % W, k / W);
                let ray = view.ray(x, y);
                let at = view.eye - ray * (view.eye.y / ray.y);
                if ray.y >= 0.0 || at.x.abs() > 7.9 || at.z.abs() > 4.9 {
                    continue;
                }
                let pixel = |p: &[u8]| {
                    let place = [(x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32];
                    linear(p, place[0], place[1])
                };
                let is = pixel(&all);
                let deep = at.z.abs() < 3.98;
                let beside = (at.x.abs() - 4.0).max(at.z.abs() - 4.0);
                if deep && at.x > -3.98 && at.x < -SOFT - 0.02 {
                    assert_eq!(is, pixel(&in_red), "{roughness}: red room at {at:?}");
                    seen[0] += 1;
                } else if deep && at.x < 3.98 && at.x > SOFT + 0.02 {
                    assert_eq!(is, pixel(&in_blue), "{roughness}: blue room at {at:?}");
                    seen[1] += 1;
                } else if beside > SOFT + 0.02 {
                    assert_eq!(is, pixel(&outside), "{roughness}: outside at {at:?}");
                    seen[2] += 1;
                } else if deep && at.x.abs() < 0.02 {
                    let (a, b) = (pixel(&in_red), pixel(&in_blue));
                    let half: [f32; 3] = std::array::from_fn(|c| 0.5 * (a[c] + b[c]));
                    let off = is.iter().zip(half).any(|(g, w)| (g - w).abs() > 0.05);
                    assert!(!off, "{roughness}: {is:?} for {half:?} in the doorway");
                    seen[3] += 1;
                }
                if y == H / 2 {
                    middle.push(is);
                }
            }
            assert!(seen.iter().all(|&n| n > 20), "{seen:?}");
            if roughness == 0.0 {
                // no step anywhere along the floor, though its colour changes three times
                let step = middle
                    .windows(2)
                    .map(|w| (0..3).map(|c| (w[0][c] - w[1][c]).abs()));
                let step = step.flatten().fold(0.0, f32::max);
                assert!(step < 0.06, "{step}");
            }
            // a frame that still counts on the rooms does not read past the probe's table
            let target = hdr_target(gpu, W, H);
            r.prepare(&above(None), target.texture_ref()).unwrap();
            r.clear_rooms();
            let mut cmd = knorke_gpu::CommandBuffer::acquire(gpu.device()).unwrap();
            let late = r.record(&mut cmd, target.texture_ref()).unwrap_err();
            assert_eq!(late.code, knorke_render3d::RENDER3D_NOT_PREPARED);
            drop(cmd);
            assert!(
                picture(gpu, &mut r, &above(None)) == outside,
                "{roughness}: without rooms again"
            );
        }
        if packs.format() != Some(knorke_gpu::kpak::ShaderFormat::Spirv) {
            return;
        }
        // two rooms with a doorway, their front walls away, and in each a ball
        for (name, rooms) in [("surface_rooms_none", false), ("surface_rooms", true)] {
            save_look(name, 960, 540, || {
                let mut scene = Scene3d::new();
                scene.lights.ambient = (Srgba8::WHITE, 0.8);
                let mut list = DrawList::new();
                for (room, rgb) in [(RED, [230, 90, 60]), (BLUE, [70, 110, 230])] {
                    let walls = chamber(&mut scene, room, rgb);
                    // without floor, front and the wall between
                    let between = if room == RED { 1 } else { 0 };
                    let keep = |k: usize| k != between && k != 2 && k != 5;
                    let walls = walls.items().iter().enumerate();
                    walls
                        .filter(|(k, _)| keep(*k))
                        .for_each(|(_, i)| list.push(*i));
                }
                let metal = scene.textures.add(texel([230, 230, 230, 255]));
                let floor = scene.textures.add(texel([190, 190, 190, 255]));
                for (id, roughness) in [(metal, 0.05), (floor, 0.25)] {
                    let surface = Surface {
                        roughness,
                        metallic: 1.0,
                        ..Surface::default()
                    };
                    assert!(scene.textures.set_surface(id, Some(surface)));
                }
                let plaster = scene.textures.add(texel([200, 200, 190, 255]));
                let quads = [
                    (
                        plaster,
                        [
                            [0.0, 3.0, -4.0],
                            [0.0, 3.0, -1.0],
                            [0.0, 0.0, -1.0],
                            [0.0, 0.0, -4.0],
                        ],
                    ),
                    (
                        plaster,
                        [
                            [0.0, 3.0, -1.0],
                            [0.0, 3.0, 1.0],
                            [0.0, 2.2, 1.0],
                            [0.0, 2.2, -1.0],
                        ],
                    ),
                    (
                        plaster,
                        [
                            [0.0, 3.0, 1.0],
                            [0.0, 3.0, 4.0],
                            [0.0, 0.0, 4.0],
                            [0.0, 0.0, 1.0],
                        ],
                    ),
                    (
                        floor,
                        [
                            [-4.0, 0.0, -4.0],
                            [4.0, 0.0, -4.0],
                            [4.0, 0.0, 4.0],
                            [-4.0, 0.0, 4.0],
                        ],
                    ),
                ];
                for (paint, corners) in quads {
                    let mesh = scene.meshes.insert(quad(corners));
                    list.push(DrawItem::Mesh(mesh, MeshDraw::new(paint, 1.0, false)));
                }
                let still = list.clone();
                for x in [-2.0, 2.0] {
                    let ball = scene.meshes.insert(ball(Vec3::new(x, 0.9, 0.5), 0.8));
                    list.push(DrawItem::Mesh(ball, MeshDraw::new(metal, 1.0, true)));
                }
                let shot = |list, at: Vec3| Frame3d {
                    scene: &scene,
                    list,
                    view: View::new(
                        &Camera {
                            position: at,
                            pitch: -0.25,
                            ..camera
                        },
                        960,
                        540,
                        0.0,
                    ),
                    time: 0.0,
                    options: Options3d {
                        probe: Some(Probe {
                            room: Some((corner(RED[0]), corner(BLUE[1]))),
                            strength: 1.0,
                        }),
                        ..lit()
                    },
                    palette: None,
                };
                let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
                take(gpu, &mut r, &shot(&still, Vec3::new(-2.0, 1.4, 0.0)), None).unwrap();
                for (slot, (x, [lo, hi])) in [(-2.0, RED), (2.0, BLUE)].into_iter().enumerate() {
                    let room = Room {
                        lo: corner(lo),
                        hi: corner(hi),
                        soft: 0.5,
                    };
                    if rooms {
                        let at = Vec3::new(x, 1.4, 0.0);
                        take(gpu, &mut r, &shot(&still, at), Some((slot, room))).unwrap();
                    }
                }
                let target = hdr_target(gpu, 960, 540);
                draw_hdr(gpu, &mut r, &shot(&list, Vec3::new(0.0, 2.2, 7.5)), &target);
                encode(&read_texture(gpu, target.texture_ref()))
            });
        }
    });
}
