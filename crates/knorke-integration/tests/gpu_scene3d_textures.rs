//! Photos as hardware textures in the GPU 3D renderer (docs/3d/unreal/textures.md).
//!
//! With `KNORKE_LOOK` set each feature writes a picture to look at into `target/look`.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure with
//! `KNORKE_REQUIRE_GPU=1`).
#![allow(clippy::disallowed_methods)] // pictures and their expectations, no simulation
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_contract_tests::counting_alloc::{Counting, thread_allocations};
use knorke_gpu::test_support::on_each_backend;
use knorke_gpu::{CommandBuffer, Gpu, TextureRef};
use knorke_lighting::PointLight;
use knorke_math::{Srgba8, linear_to_srgb, srgb_to_linear};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex};
use knorke_render3d::{Frame3d, Options3d, Photos, Renderer3d, Surface};
use knorke_scene3d::Photo;
use knorke_types::splitmix64;

use common::render3d::{draw, hdr_target, look};

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const W: usize = 320;
const H: usize = 200;

fn options(photos: Option<Photos>) -> Options3d {
    Options3d {
        texture_lod: true,
        photos,
        ..Options3d::default()
    }
}

/// A picture of `side` texels a side.
fn painted(side: usize, texel: impl Fn(usize, usize) -> [u8; 4]) -> Texture {
    let texels = (0..side * side).map(|k| texel(k % side, k / side));
    let texels: Vec<[u8; 4]> = texels.collect();
    Texture::from_rgba(side, side, texels.as_flattened()).unwrap()
}

/// A quad, clockwise from its top left corner, with its texture `often` times across it.
fn quad(corners: [[f32; 3]; 4], often: f32) -> Mesh {
    let uv = [(0.0, 0.0), (often, 0.0), (often, often), (0.0, often)];
    let mut uv = uv.into_iter();
    let [a, b, c, d] = corners.map(|[x, y, z]| {
        let (u, v) = uv.next().unwrap();
        Vertex { x, y, z, u, v }
    });
    Mesh::new(&[a, b, c, a, c, d])
}

/// The ground, 64 units a side around x = 0 and away from the eye to the north, 32 times the texture.
fn ground(texture: Texture) -> (Scene3d, DrawList) {
    let (mut scene, mut list) = (Scene3d::default(), DrawList::default());
    let texture = scene.textures.add(texture);
    let corners = [
        [-32.0, 0.0, -64.0],
        [32.0, 0.0, -64.0],
        [32.0, 0.0, 0.0],
        [-32.0, 0.0, 0.0],
    ];
    let mesh = scene.meshes.insert(quad(corners, 32.0));
    let draw = MeshDraw::new(texture, 1.0, false);
    list.push(DrawItem::Mesh(mesh, draw));
    (scene, list)
}

fn frame<'a>(scene: &'a Scene3d, list: &'a DrawList, camera: &Camera, o: Options3d) -> Frame3d<'a> {
    Frame3d {
        scene,
        list,
        view: View::new(camera, W, H, 0.0),
        time: 0.0,
        options: o,
        palette: None,
    }
}

fn over_ground() -> Camera {
    Camera {
        position: Vec3::new(0.3, 1.5, -1.0),
        yaw: 0.0,
        pitch: -0.12,
        fov_y: 50.0,
        near: 0.1,
        ..Camera::default()
    }
}

/// Draws frames until every photo is there.
fn settled<'d>(gpu: Gpu<'d>, r: &mut Renderer3d<'d>, f: &Frame3d<'_>) -> Vec<u8> {
    let target = hdr_target(gpu, W, H);
    for _ in 0..200 {
        let picture = draw(gpu, r, f, &target);
        if r.stats().photos_waiting == 0 {
            return picture;
        }
    }
    panic!("photos never came: {:?}", r.stats());
}

/// Root of the mean square difference of the colours of `rows`, in codes.
fn error(a: &[u8], b: &[u8], rows: std::ops::Range<usize>) -> f64 {
    let part = rows.start * W * 4..rows.end * W * 4;
    let pairs = a[part.clone()].iter().zip(&b[part]);
    let (mut sum, mut n) = (0.0, 0);
    for (k, (&a, &b)) in pairs.enumerate() {
        if k % 4 != 3 {
            sum += (f64::from(a) - f64::from(b)).powi(2);
            n += 1;
        }
    }
    (sum / f64::from(n)).sqrt()
}

/// How much of what changes along each row of `want` (green) changes in `a` as well: 1 = all, 0 = nothing.
fn kept(a: &[u8], want: &[u8], rows: std::ops::Range<usize>) -> f64 {
    let (mut both, mut all) = (0.0, 0.0);
    for y in rows {
        let row = |p: &[u8]| -> Vec<f64> {
            let green = p[y * W * 4..(y + 1) * W * 4].iter().skip(1).step_by(4);
            let row: Vec<f64> = green.map(|&g| f64::from(g)).collect();
            let mean = row.iter().sum::<f64>() / W as f64;
            row.iter().map(|g| g - mean).collect()
        };
        for (a, w) in row(a).iter().zip(row(want)) {
            both += a * w;
            all += w * w;
        }
    }
    both / all
}

/// Mortar between stones of many greys and browns: lines along the view and across it.
fn paving() -> Texture {
    painted(1024, |x, y| {
        if x % 64 < 6 || y % 64 < 6 {
            return [235, 230, 215, 255];
        }
        let stone = splitmix64((x / 64 + 16 * (y / 64)) as u64);
        let tone = 40 + (stone & 63) as u8;
        [tone + 20, tone + 8, tone, 255]
    })
}

/// What the ground looks like: the mean light of 16 x 16 rays a pixel.
fn truth(texture: &Texture, view: &View) -> Vec<u8> {
    let mut out = Vec::with_capacity(W * H * 4);
    for k in 0..W * H {
        let (x, y) = ((k % W) as f32, (k / W) as f32);
        let mut sum = [0.0f32; 3];
        for s in 0..256 {
            let (dx, dy) = (
                (s % 16) as f32 / 16.0 + 1.0 / 32.0,
                (s / 16) as f32 / 16.0 + 1.0 / 32.0,
            );
            let ray = ray(view, x + dx, y + dy);
            if ray.y >= 0.0 {
                continue;
            }
            let at = view.eye - ray * (view.eye.y / ray.y);
            let inside = at.x.abs() < 32.0 && (-64.0..0.0).contains(&at.z);
            if inside {
                let (u, v) = ((at.x + 32.0) / 2.0, (at.z + 64.0) / 2.0);
                let t = texture.sample(u, v);
                for (sum, t) in sum.iter_mut().zip(t) {
                    *sum += srgb_to_linear(f32::from(t) / 255.0) / 256.0;
                }
            }
        }
        out.extend(sum.map(|c| (linear_to_srgb(c) * 255.0).round() as u8));
        out.push(255);
    }
    out
}

/// The way through the picture at (`x`, `y`) in pixels.
fn ray(view: &View, x: f32, y: f32) -> Vec3 {
    view.forward * view.focal + view.right * (x - view.cx) - view.up * (y - view.cy)
}

#[test]
fn ground_at_a_flat_angle_stays_sharp() {
    let (camera, texture) = (over_ground(), paving());
    let want = truth(&texture, &View::new(&camera, W, H, 0.0));
    // from three metres before the eye to twenty
    let rows = 90..150;
    let (plain, photo) = (texture.clone().smoothed(), texture.as_photo(Photo::Color));
    on_each_backend(|gpu, packs| {
        // a renderer of its own for each scene, as in a game
        let shown = |texture, photos| {
            let (scene, list) = ground(texture);
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            settled(gpu, &mut r, &frame(&scene, &list, &camera, options(photos)))
        };
        let old = shown(plain.clone(), None);
        let off = shown(photo.clone(), None);
        assert!(off == old, "without the option a photo is a smooth texture");
        let none = shown(plain.clone(), Some(Photos::default()));
        assert!(none == old, "without photos the option does nothing");
        let new = shown(photo.clone(), Some(Photos::default()));
        let round = Photos {
            anisotropy: 1.0,
            ..Photos::default()
        };
        let round = shown(photo.clone(), Some(round));
        look("photo_ground", &[&want[..], &old, &new].concat(), W);
        let [old, round, new] = [&old, &round, &new]
            .map(|p| (error(p, &want, rows.clone()), kept(p, &want, rows.clone())));
        println!(
            "codes off and share of the lines kept: {old:.2?}, anisotropy 1 {round:.2?}, 8 {new:.2?}"
        );
        assert!(old.1 < 0.3 && round.1 < 0.3 && new.1 > 0.6);
        assert!(new.0 < 0.75 * old.0);
    });
}

/// Squares before the eye, `n` beside each other, each its own texture, which it shows clamped.
fn squares(textures: Vec<Texture>) -> (Scene3d, DrawList) {
    let (mut scene, mut list) = (Scene3d::default(), DrawList::default());
    let step = 4.0 / textures.len() as f32;
    for (k, texture) in textures.into_iter().enumerate() {
        let texture = scene.textures.add(texture);
        let (x0, x1) = (-2.0 + step * k as f32, -2.0 + step * (k + 1) as f32);
        let corners = [
            [x0, 1.0, 0.0],
            [x1, 1.0, 0.0],
            [x1, -1.0, 0.0],
            [x0, -1.0, 0.0],
        ];
        let mesh = scene.meshes.insert(quad(corners, 1.0));
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
    }
    (scene, list)
}

fn before_squares(z: f32) -> Camera {
    Camera {
        position: Vec3::new(0.0, 0.0, z),
        fov_y: 60.0,
        near: 0.01,
        ..Camera::default()
    }
}

#[test]
fn layers_and_levels_keep_their_colours() {
    // two layers of one size next to each other, and the other sizes; none has a hole
    let colours = [
        [255, 255, 255, 255],
        [0, 0, 0, 255],
        [188, 64, 12, 255],
        [3, 90, 200, 255],
    ];
    let sides = [512, 512, 1024, 2048];
    let textures = colours.iter().zip(sides);
    let textures = textures.map(|(&c, side)| painted(side, |_, _| c).as_photo(Photo::Color));
    let (scene, list) = squares(textures.collect());
    on_each_backend(|gpu, packs| {
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        // near, far, and so far that a texture is a few pixels wide
        for z in [1.2, 8.0, 40.0] {
            let camera = before_squares(z);
            let view = View::new(&camera, W, H, 0.0);
            let f = frame(&scene, &list, &camera, options(Some(Photos::default())));
            let picture = settled(gpu, &mut r, &f);
            let mut seen = [0; 4];
            for (k, pixel) in picture.as_chunks::<4>().0.iter().enumerate() {
                let at = |c: usize, centre: f32| (c as f32 + 0.5 - centre) / view.focal * z;
                let (x, y) = (at(k % W, view.cx), at(k / W, view.cy));
                if x.abs() < 2.0 && y.abs() < 1.0 {
                    let which = (x + 2.0) as usize;
                    let want = colours[which];
                    let off = pixel.iter().zip(want).map(|(&a, b)| a.abs_diff(b)).max();
                    assert!(
                        off <= Some(1),
                        "{pixel:?} is not {want:?} at {x} {y} from {z}"
                    );
                    seen[which] += 1;
                }
            }
            assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
        }
    });
}

/// Specks of all colours, four texels wide.
fn noise(side: usize, seed: u64) -> Texture {
    painted(side, |x, y| {
        let n = splitmix64(seed ^ (x / 4 + side * (y / 4)) as u64).to_le_bytes();
        [n[0], n[1], n[2], 255]
    })
}

/// Prepares and records a frame; the allocations of both.
fn allocations<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    f: &Frame3d<'_>,
    target: TextureRef<'_>,
) -> u64 {
    let before = thread_allocations();
    r.prepare(f, target).unwrap();
    let prepared = thread_allocations() - before;
    // record holds the command buffer of the host, whose own is outside
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    let before = thread_allocations();
    r.record(&mut cmd, target).unwrap();
    let recorded = thread_allocations() - before;
    cmd.submit_and_wait().unwrap();
    prepared + recorded
}

#[test]
fn photos_come_in_steps_and_then_cost_nothing() {
    let textures = (0..4).map(|k| noise([512, 1024, 512, 512][k], k as u64));
    let textures: Vec<_> = textures.map(|t| t.as_photo(Photo::Color)).collect();
    let another = noise(1024, 9).as_photo(Photo::Color);
    let camera = before_squares(1.8);
    on_each_backend(|gpu, packs| {
        let (mut scene, list) = squares(textures.clone());
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let at_once = options(Some(Photos::default()));
        let want = settled(gpu, &mut r, &frame(&scene, &list, &camera, at_once));

        // a step at a time, never without a picture
        let slow = Photos {
            upload: 512 << 10,
            ..Photos::default()
        };
        let slow = options(Some(slow));
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let target = hdr_target(gpu, W, H);
        let f = frame(&scene, &list, &camera, slow);
        let (mut left, mut off, mut frames) = (4, f64::MAX, 0);
        while left > 0 {
            let picture = draw(gpu, &mut r, &f, &target);
            let now = error(&picture, &want, 0..H);
            assert!(now <= off, "frame {frames}: {now} after {off}");
            assert!(r.stats().photos_waiting <= left);
            (left, off, frames) = (r.stats().photos_waiting, now, frames + 1);
        }
        assert_eq!(off, 0.0, "all there");
        // 2.5 MB in steps of a half
        assert!((5..=6).contains(&frames), "{frames} frames");

        let steady = (0..4).map(|_| allocations(gpu, &mut r, &f, target.texture_ref()));
        assert_eq!(steady.last(), Some(0), "allocations in the steady state");

        // another texture instead of one: the others stay
        scene.textures.replace(1, another.clone());
        let f = frame(&scene, &list, &camera, slow);
        r.prepare(&f, target.texture_ref()).unwrap();
        assert_eq!(r.stats().photos_waiting, 1);
    });
}

/// Bytes of the arrays photos lie in.
fn held(r: &Renderer3d<'_>) -> u64 {
    let all = r.memory();
    let photos = all.iter().filter(|m| m.name == "photos");
    photos.map(|m| m.bytes).sum()
}

#[test]
fn blocks_look_like_texels_and_take_a_quarter() {
    let texels = Photos {
        compressed: false,
        ..Photos::default()
    };
    let (camera, texture) = (before_squares(1.4), paving().as_photo(Photo::Color));
    on_each_backend(|gpu, packs| {
        let shown = |photos| {
            let (scene, list) = squares(vec![texture.clone()]);
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            let f = frame(&scene, &list, &camera, options(Some(photos)));
            (settled(gpu, &mut r, &f), held(&r))
        };
        let ((exact, all), (blocks, quarter)) = (shown(texels), shown(Photos::default()));
        let off = error(&exact, &blocks, 0..H);
        println!("blocks off by {off:.2}, {quarter} bytes of {all}");
        assert!(off < 1.0, "{off}");
        // but for the empty arrays
        assert!((all / 4..all / 4 + 1024).contains(&quarter));
    });
}

/// A wall with a relief under a lamp from the side.
fn relief(map: Texture, depth: f32) -> (Scene3d, DrawList) {
    let grey = painted(512, |_, _| [180, 180, 180, 255]).as_photo(Photo::Color);
    let (mut scene, list) = squares(vec![grey]);
    let map = scene.textures.add(map);
    scene.textures.set_relief(0, Some((map, 1)));
    scene.textures.set_depth(0, depth);
    scene.lights.ambient = (Srgba8::WHITE, 0.05);
    scene.lights.create(PointLight {
        pos: Vec3::new(-2.5, 1.5, 1.2),
        color: Srgba8::WHITE,
        strength: 1.5,
        radius: 12.0,
        ..Default::default()
    });
    (scene, list)
}

#[test]
fn a_normal_map_stands_for_the_same_relief() {
    let bumps = || {
        painted(512, |x, y| {
            let wave = |k: usize| (k as f32 / 512.0 * std::f32::consts::TAU * 6.0).sin_cos();
            let ((sx, cx), (sy, cy)) = (wave(x), wave(y));
            let n = Vec3::new(-0.5 * cx * sy, 0.5 * sx * cy, 1.0).normalize_or_zero();
            [n.x, n.y, n.z, sx * sy].map(|c| ((c * 0.5 + 0.5) * 255.0).round() as u8)
        })
    };
    let camera = before_squares(1.6);
    on_each_backend(|gpu, packs| {
        let of = |kind, depth, photos| {
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            let (scene, list) = relief(bumps().as_photo(kind), depth);
            let o = Options3d {
                lighting: true,
                ..options(photos)
            };
            settled(gpu, &mut r, &frame(&scene, &list, &camera, o))
        };
        let on = Some(Photos::default());
        let exact = Some(Photos {
            compressed: false,
            ..Photos::default()
        });
        for depth in [0.0, 0.05] {
            let old = of(Photo::Data, depth, None);
            let texels = of(Photo::Data, depth, exact);
            let blocks = of(Photo::Data, depth, on);
            look(
                &format!("photo_relief_{depth}"),
                &[&old[..], &texels, &blocks].concat(),
                W,
            );
            let [texels, blocks] = [texels, blocks].map(|p| error(&old, &p, 0..H));
            println!("depth {depth}: numbers off by {texels:.2}, in blocks {blocks:.2}");
            assert!(texels < 1.5 && blocks < 1.5);
        }
        let old = of(Photo::Data, 0.0, None);
        for photos in [exact, on] {
            let off = error(&old, &of(Photo::Normal, 0.0, photos), 0..H);
            println!("normals off by {off:.2}");
            assert!(off < 1.5, "{off}");
        }
        // a colour is no relief, so that one is read from the pool
        let off = error(&old, &of(Photo::Color, 0.0, on), 0..H);
        println!("colour off by {off:.2}");
        assert!(off < 1.5, "{off}");
    });
}

#[test]
fn a_map_of_the_shine_is_as_sharp_as_the_colour() {
    // lines of one texel, gone in the level of 256 texels
    let lines = || {
        painted(512, |x, _| {
            if x % 2 == 0 {
                [255, 60, 255, 255]
            } else {
                [255, 255, 0, 255]
            }
        })
    };
    let camera = before_squares(0.5);
    on_each_backend(|gpu, packs| {
        let of = |kind, photos| {
            let (mut scene, list) = relief(painted(1, |_, _| [128, 128, 255, 255]), 0.0);
            scene.textures.set_relief(0, None);
            let map = scene.textures.add(lines().as_photo(kind));
            let metal = Surface {
                roughness: 1.0,
                metallic: 1.0,
                ..Surface::default()
            };
            scene.textures.set_surface(0, Some(metal));
            scene.textures.set_surface_map(0, Some(map));
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            let o = Options3d {
                lighting: true,
                ..options(photos)
            };
            settled(gpu, &mut r, &frame(&scene, &list, &camera, o))
        };
        let on = Some(Photos::default());
        let old = of(Photo::Data, None);
        // a colour is no map of numbers, so that one is read from the pool
        let [fine, coarse] = [Photo::Data, Photo::Color].map(|k| error(&old, &of(k, on), 0..H));
        println!("shine off by {fine:.2}, from the pool {coarse:.2}");
        assert!(fine < 1.5 && coarse > 3.0 * fine, "{fine} {coarse}");
    });
}

#[test]
fn a_budget_holds_what_the_picture_needs() {
    // walls of eight metres in a row, each its own photo of 1024 texels; there is room for one like that (1.3 MiB)
    // beside all of them at 512 (0.3)
    let photos: Vec<_> = (0..6)
        .map(|k| noise(1024, k).as_photo(Photo::Color))
        .collect();
    let (mut scene, mut list) = (Scene3d::default(), DrawList::default());
    for (k, photo) in photos.into_iter().enumerate() {
        let texture = scene.textures.add(photo);
        let (x0, x1) = (8.0 * k as f32 - 4.0, 8.0 * k as f32 + 4.0);
        let corners = [[x0, 4.0], [x1, 4.0], [x1, -4.0], [x0, -4.0]];
        let mesh = quad(corners.map(|[x, y]| [x, y, 0.0]), 1.0);
        let mesh = scene.meshes.insert(mesh);
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, false)));
    }
    let before_wall = |k: usize| Camera {
        position: Vec3::new(8.0 * k as f32, 0.0, 2.0),
        ..before_squares(0.0)
    };
    let tight = Photos {
        budget: 4 << 20,
        upload: 256 << 10,
        ..Photos::default()
    };
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let [mut all, mut some] = [0; 2].map(|_| Renderer3d::new(gpu, packs.clone()).unwrap());
        for wall in [0, 3, 1] {
            let camera = before_wall(wall);
            let whole = options(Some(Photos::default()));
            let want = settled(gpu, &mut all, &frame(&scene, &list, &camera, whole));
            let f = frame(&scene, &list, &camera, options(Some(tight)));
            let first = error(&draw(gpu, &mut some, &f, &target), &want, 0..H);
            let (mut frames, mut brought) = (1, some.stats().photo_bytes);
            while some.stats().photo_bytes > 0 {
                let new = allocations(gpu, &mut some, &f, target.texture_ref());
                assert!(new == 0 || wall == 0, "{new} allocations on the way");
                assert!(some.stats().photo_bytes <= tight.upload);
                assert!(held(&some) <= tight.budget + 1024);
                (frames, brought) = (frames + 1, brought + some.stats().photo_bytes);
            }
            let picture = draw(gpu, &mut some, &f, &target);
            look(
                &format!("photo_budget_{wall}"),
                &[&want[..], &picture].concat(),
                W,
            );
            let off = error(&picture, &want, 0..H);
            println!(
                "wall {wall}: off by {first:.2}, after {frames} frames and {brought} bytes by {off:.2}; {} of {} bytes",
                held(&some),
                held(&all)
            );
            assert_eq!(some.stats().photos_waiting, 0);
            assert!(off < 1.0 && first > 2.0 * off, "{first} {off}");
        }
    });
}
