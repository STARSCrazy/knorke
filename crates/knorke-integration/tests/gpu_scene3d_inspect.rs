//! The views for finding mistakes in a frame (3D-3 C11): a grey floor under a sun, a wall that
//! casts its shadow on it and a pane of glass. Depth and normals are those of the scene, the
//! light is the picture of the same scene in white, the counters count its draws, the sun's
//! map can be read back, and after all of them the picture is the one before.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`).
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_gpu::Gpu;
use knorke_gpu::test_support::{on_each_backend, read_texture};
use knorke_lighting::Sun;
use knorke_math::{Srgba8, linear_to_srgb};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{
    BLEND_ADD, BLEND_ALPHA, Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex,
};
use knorke_render3d::{
    AmbientOcclusion, Fog, Frame3d, Inspect, Map, Options3d, Renderer3d, Surface,
};
use knorke_scene3d::{Births, Cone, Particle, PointLight, Swarm, falloff};

use common::render3d::{draw, hdr_target};

const W: usize = 160;
const H: usize = 100;
/// The wall stands across the floor at this z.
const WALL: f32 = -3.0;

/// Floor, wall and pane, the first two with a texture of `shade`.
fn yard(shade: u8) -> (Scene3d, DrawList) {
    let mut scene = Scene3d::new();
    scene.lights.ambient = (Srgba8::WHITE, 0.25);
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(0.3, -1.0, 0.8),
        color: Srgba8::WHITE,
        strength: 0.6,
        shadows: true,
        ..Default::default()
    });
    let mut list = DrawList::new();
    let mut quad = |origin: Vec3, du: Vec3, dv: Vec3, shade: u8, blend: bool| {
        let texture = Texture::from_rgba(1, 1, &[shade, shade, shade, 255]).unwrap();
        let texture = scene.textures.add(texture);
        let v = |p: Vec3| Vertex {
            x: p.x,
            y: p.y,
            z: p.z,
            u: 0.5,
            v: 0.5,
        };
        let (a, b, c, d) = (
            v(origin),
            v(origin + du),
            v(origin + du + dv),
            v(origin + dv),
        );
        let mesh = scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]));
        let mut draw = MeshDraw::new(texture, 1.0, false);
        if blend {
            (draw.blend, draw.alpha, draw.cast) = (BLEND_ALPHA, 0.5, false);
        }
        list.push(DrawItem::Mesh(mesh, draw));
    };
    let at = Vec3::new;
    let wide = at(8.0, 0.0, 0.0);
    quad(at(-4.0, 0.0, WALL), wide, at(0.0, 0.0, 6.0), shade, false);
    quad(at(-4.0, 0.0, WALL), wide, at(0.0, 1.0, 0.0), shade, false);
    quad(at(-1.0, 0.0, -1.0), wide, at(0.0, 1.0, 0.0), 200, true);
    (scene, list)
}

/// View depth and normal of what a pixel shows of floor and wall.
fn seen(view: &View, k: usize) -> Option<(f32, Vec3)> {
    let ray = view.ray(k % W, k / W);
    let hit = |t: f32| (t > 0.0).then(|| view.eye + ray * t);
    let across = |p: &Vec3| p.x.abs() < 4.0;
    let wall = hit((WALL - view.eye.z) / ray.z).filter(|p| across(p) && (0.0..1.0).contains(&p.y));
    let floor = hit(-view.eye.y / ray.y).filter(|p| across(p) && (WALL..3.0).contains(&p.z));
    let (p, n) = match (wall, floor) {
        // its corners run the other way round than the floor's: the front is behind
        (Some(p), _) => (p, Vec3::new(0.0, 0.0, -1.0)),
        (None, Some(p)) => (p, Vec3::new(0.0, 1.0, 0.0)),
        _ => return None,
    };
    Some((view.to_view(p).z, n))
}

fn view() -> View {
    let camera = Camera {
        position: Vec3::new(0.0, 2.0, 3.0),
        pitch: -0.4,
        ..Camera::default()
    };
    View::new(&camera, W, H, 0.0)
}

fn shot<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    target: &knorke_gpu::Texture<'d>,
    (scene, list): &(Scene3d, DrawList),
    options: Options3d,
) -> Vec<u8> {
    let frame = Frame3d {
        scene,
        list,
        view: view(),
        time: 0.0,
        options,
        palette: None,
    };
    draw(gpu, r, &frame, target)
}

#[test]
fn views_show_the_parts_of_a_frame() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        // a renderer keeps the textures of its scene: one for each
        let renderer = || Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let (mut r, mut other) = (renderer(), renderer());
        let view = view();
        // all that an inspected frame leaves out is on
        let options = Options3d {
            background: Srgba8::rgb(200, 30, 90),
            lighting: true,
            fog: Fog {
                start: 1.0,
                end: 9.0,
                min: 0.2,
                color: Srgba8::rgb(20, 200, 40),
            },
            ambient_occlusion: Some(AmbientOcclusion::default()),
            mist: Some(knorke_render3d::Mist::default()),
            ..Options3d::default()
        };
        let (grey, white) = (yard(90), yard(255));
        let inspect = |i| Options3d {
            inspect: Some(i),
            ..options
        };
        let picture = shot(gpu, &mut r, &target, &grey, options);
        let depth = shot(gpu, &mut r, &target, &grey, inspect(Inspect::Depth));
        let normals = shot(gpu, &mut r, &target, &grey, inspect(Inspect::Normals));
        let light = shot(gpu, &mut r, &target, &grey, inspect(Inspect::Light));
        let bare = Options3d {
            background: Srgba8::BLACK,
            fog: Fog::default(),
            ambient_occlusion: None,
            mist: None,
            ..options
        };
        let mut opaque = white;
        let items = opaque.1.items()[..2].to_vec();
        opaque.1.clear();
        for item in items {
            opaque.1.push(item);
        }
        let in_white = shot(gpu, &mut other, &target, &opaque, bare);
        let levels = shot(gpu, &mut r, &target, &grey, inspect(Inspect::TextureLevels));

        assert!(light == in_white, "the light is the picture in white");
        let near = |a: u8, b: f32| (f32::from(a) - b * 255.0).abs() <= 1.5;
        let (mut count, mut edges) = (0, 0);
        for k in 0..W * H {
            let px = |p: &[u8]| [p[4 * k], p[4 * k + 1], p[4 * k + 2]];
            let Some((z, n)) = seen(&view, k) else {
                edges += usize::from(px(&depth) != [0; 3]);
                continue;
            };
            let (d, m) = (px(&depth), px(&normals));
            let same = d.iter().all(|&c| near(c, linear_to_srgb(1.0 / (1.0 + z))))
                && [n.x, n.y, n.z]
                    .iter()
                    .zip(m)
                    .all(|(&n, c)| near(c, 0.5 * n + 0.5))
                && px(&levels).iter().all(|&c| near(c, linear_to_srgb(0.5)));
            edges += usize::from(!same);
            count += 1;
        }
        assert!(count > W * H / 3, "floor and wall fill {count} pixels");
        // the raster places vertices on 1/16 pixels: a pixel on an edge may show the other side
        assert!(edges < 3 * W, "{edges} pixels are not as the scene");

        // the picture again: three draws, the pane is the transparent one, both others cast
        assert!(
            shot(gpu, &mut r, &target, &grey, options) == picture,
            "inspecting leaves no trace"
        );
        let s = r.stats();
        assert_eq!(
            (s.draws, s.transparent, s.vertices, s.lights),
            (3, 1, 18, 0)
        );
        assert!(r.map(Map::PointShadows).is_none(), "no lamp casts");
        assert!(r.map(Map::Occlusion).is_some());
        let sun = r.map(Map::SunShadow).expect("the sun casts");
        let bytes = read_texture(gpu, sun);
        let first = &bytes[..4];
        assert!(
            bytes.as_chunks::<4>().0.iter().any(|t| t != first),
            "casters are in the sun's map"
        );
    });
    println!("backends: {}", runs.len());
}

#[test]
fn views_count_lamps_and_layers_and_show_surfaces() {
    let runs = on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let view = view();
        let (mut scene, mut list) = yard(90);
        // the floor has a surface, the wall none
        let surface = Surface {
            roughness: 0.5,
            metallic: 1.0,
            ..Surface::default()
        };
        assert!(scene.textures.set_surface(0, Some(surface)));
        let lamp = |x: f32, radius: f32, cone| PointLight {
            pos: Vec3::new(x, 0.8, -1.0),
            color: Srgba8::WHITE,
            strength: 1.0,
            radius,
            flicker: 0.0,
            seed: 0,
            shadows: true,
            cone,
            ..Default::default()
        };
        let down = Cone {
            dir: Vec3::new(0.0, -1.0, 0.0),
            inner: 20.0,
            outer: 50.0,
        };
        let lamps = [
            lamp(-1.5, 2.2, None),
            lamp(-0.5, 2.0, None),
            lamp(0.5, 3.0, None),
            lamp(0.0, 4.0, Some(down)),
        ];
        for lamp in lamps {
            scene.lights.create(lamp);
        }
        // the pane three times: as it is, additive, and all hole
        let hole = scene
            .textures
            .add(Texture::from_rgba(1, 1, &[0; 4]).unwrap());
        let DrawItem::Mesh(pane, how) = list.items()[2] else {
            unreachable!()
        };
        for (texture, blend) in [(how.texture, BLEND_ADD), (hole, BLEND_ALPHA)] {
            let draw = MeshDraw {
                texture,
                blend,
                ..how
            };
            list.push(DrawItem::Mesh(pane, draw));
        }
        let yard = (scene, list);
        let mut show = |inspect| {
            let options = Options3d {
                lighting: true,
                inspect: Some(inspect),
                ..Options3d::default()
            };
            shot(gpu, &mut r, &target, &yard, options)
        };
        let [counts, surfaces, layers, geometry] = [
            Inspect::Lamps,
            Inspect::Surfaces,
            Inspect::Overdraw,
            Inspect::Geometry,
        ]
        .map(&mut show);

        let ramp = [
            [0.5; 3],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 0.25, 0.0],
            [1.0, 0.0, 0.0],
        ];
        let (mut wrong, mut found) = ([0; 4], [0; 5]);
        for k in 0..W * H {
            let Some((z, n)) = seen(&view, k) else {
                continue;
            };
            let ray = view.ray(k % W, k / W);
            let at = view.eye + ray * (z / ray.dot(view.forward));
            let reached = |l: &&PointLight| {
                let (to, cone) = (l.pos - at, l.cone.map(|c| c.shape()));
                let d = to.length();
                falloff(d, l.radius) * cone.map_or(1.0, |c| c.factor(to, d)) > 0.0
            };
            let count = lamps.iter().filter(reached).count();
            found[count] += 1;
            let t = (-1.0 - view.eye.z) / ray.z;
            let on = view.eye + ray * t;
            let behind = t > 0.0 && view.to_view(on).z < z;
            let pane = behind && (-1.0..7.0).contains(&on.x) && (0.0..1.0).contains(&on.y);
            let of = 3.0 * f32::from(u8::from(pane));
            let floor = n.y > 0.5;
            for (i, (picture, want)) in [
                (&counts, ramp[count]),
                (
                    &surfaces,
                    if floor {
                        [0.0, 0.5, 1.0]
                    } else {
                        [0.25, 0.0, 0.0]
                    },
                ),
                (&layers, [of / 4.0, of / 16.0, of / 64.0]),
                (&geometry, [0.5; 3]),
            ]
            .into_iter()
            .enumerate()
            {
                let same = (0..3).all(|c| {
                    let is = f32::from(picture[4 * k + c]);
                    (is - linear_to_srgb(want[c]) * 255.0).abs() <= 1.5
                });
                wrong[i] += usize::from(!same);
            }
        }
        assert!(found.iter().all(|&n| n > 50), "lamps that reach: {found:?}");
        // on edges, as above
        assert!(wrong.iter().all(|&n| n < 3 * W), "{wrong:?}");
        println!("pixels by lamps {found:?}, wrong {wrong:?}");

        // a particle and a swarm count as the panes do: the fourth and fifth layer in the middle
        let (mut scene, mut list) = yard;
        let swarm = scene.swarms.insert(Swarm {
            count: 1,
            at: view.eye + view.forward,
            half: Vec3::default(),
            births: Births::Once(-1.0, 0.0),
            life: 8.0,
            eddies: (0.0, 1.0),
            velocity: Vec3::default(),
            gravity: Vec3::default(),
            size: (0.1, 0.1),
            ..Swarm::default()
        });
        list.push(DrawItem::Swarm(swarm));
        list.push(DrawItem::Particle(Particle {
            position: view.eye + view.forward,
            size: 0.1,
            color: Srgba8::WHITE,
            texture: -1,
            flags: 0,
            alpha: 0.5,
        }));
        let options = Options3d {
            inspect: Some(Inspect::Overdraw),
            ..Options3d::default()
        };
        let picture = shot(gpu, &mut r, &target, &(scene, list), options);
        for (c, want) in [1.0, 5.0 / 16.0, 5.0 / 64.0].into_iter().enumerate() {
            let is = f32::from(picture[4 * (H / 2 * W + W / 2) + c]);
            assert!(
                (is - linear_to_srgb(want) * 255.0).abs() <= 1.5,
                "{c}: {is}"
            );
        }
    });
    println!("backends: {}", runs.len());
}
