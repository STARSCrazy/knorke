//! Ambient occlusion of the GPU 3D renderer (3D-3 C10): shade from the frame's depth where
//! little of the light around reaches. The CPU renderer has none, so the test checks the shade
//! against the scene itself, a white floor with a white wall and a box on it under plain
//! ambient light, seen from above:
//! the floor and the wall keep about half their light right at their crease and all of it a
//! radius away, the shade grows towards the crease, open faces and the sky stay as they are bit
//! for bit, a transparent draw in front is not shaded, fog covers the shade, and both backends
//! agree. Off, and at strength 0, the picture is the one without, bit for bit.
//!
//! Needs a Vulkan device and the packs of `cargo xtask shaders`; skips without them (a failure
//! with `KNORKE_REQUIRE_GPU=1`). `KNORKE_SAVE=1` writes the pictures to the target's tmp folder.
#![cfg(all(feature = "gpu", feature = "pixel"))]

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::on_each_backend;
use knorke_math::{Srgba8, det, srgb_to_linear};
use knorke_render::camera::View;
use knorke_render::texture::Texture;
use knorke_render::{
    BLEND_ALPHA, Camera, DrawItem, DrawList, Mesh, MeshDraw, Scene3d, Vec3, Vertex,
};
use knorke_render3d::{AmbientOcclusion, Fog, Frame3d, Options3d, Outlines, Renderer3d};

use common::render3d::{draw, hdr_target};

const W: usize = 320;
const H: usize = 200;
/// Floor and wall reach from x = WEST to EAST; west of them the picture shows the sky.
const WEST: f32 = -2.5;
const EAST: f32 = 4.0;
/// The wall stands at z = WALL across the floor, which reaches from it south to z = SOUTH.
const WALL: f32 = -2.0;
const SOUTH: f32 = 2.0;
const WALL_TOP: f32 = 4.0;
/// The box on the floor: lower and upper corner.
const BOX: (Vec3, Vec3) = (Vec3::new(1.0, 0.0, -1.2), Vec3::new(2.0, 0.6, -0.2));
/// The pane of grey glass in front of the crease, at z = PANE: x from and to, height.
const PANE: f32 = -1.0;
const PANE_X: (f32, f32) = (-2.0, -1.0);
const PANE_TOP: f32 = 1.2;
const RADIUS: f32 = 0.8;

struct Yard {
    scene: Scene3d,
    /// Floor, wall and box, and the same with the pane.
    list: DrawList,
    glazed: DrawList,
}

/// A flat quad from `origin` along `du` and `dv`, the texture once across it.
fn quad(scene: &mut Scene3d, origin: Vec3, du: Vec3, dv: Vec3) -> knorke_types::Handle<Mesh> {
    let v = |p: Vec3, u: f32, v: f32| Vertex {
        x: p.x,
        y: p.y,
        z: p.z,
        u,
        v,
    };
    let (a, b) = (v(origin, 0.0, 0.0), v(origin + du, 1.0, 0.0));
    let (c, d) = (v(origin + du + dv, 1.0, 1.0), v(origin + dv, 0.0, 1.0));
    scene.meshes.insert(Mesh::new(&[a, b, c, a, c, d]))
}

fn yard() -> Yard {
    let mut scene = Scene3d::new();
    scene.lights.ambient = (Srgba8::WHITE, 1.0);
    let white = scene
        .textures
        .add(Texture::from_rgba(1, 1, &[255; 4]).unwrap());
    let grey = scene
        .textures
        .add(Texture::from_rgba(1, 1, &[128, 128, 128, 255]).unwrap());
    let (x, y, z) = (
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    );
    let (lo, hi) = BOX;
    let size = hi - lo;
    let quads = [
        // floor and wall
        (
            Vec3::new(WEST, 0.0, WALL),
            x * (EAST - WEST),
            z * (SOUTH - WALL),
        ),
        (Vec3::new(WEST, 0.0, WALL), x * (EAST - WEST), y * WALL_TOP),
        // the box: top, the sides at its lower and upper z, at its lower and upper x
        (Vec3::new(lo.x, hi.y, lo.z), x * size.x, z * size.z),
        (lo, x * size.x, y * size.y),
        (Vec3::new(lo.x, lo.y, hi.z), x * size.x, y * size.y),
        (lo, z * size.z, y * size.y),
        (Vec3::new(hi.x, lo.y, lo.z), z * size.z, y * size.y),
    ];
    let mut list = DrawList::new();
    for (origin, du, dv) in quads {
        let mesh = quad(&mut scene, origin, du, dv);
        list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
    }
    let mut glazed = list.clone();
    let pane = quad(
        &mut scene,
        Vec3::new(PANE_X.0, 0.0, PANE),
        x * (PANE_X.1 - PANE_X.0),
        y * PANE_TOP,
    );
    glazed.push(DrawItem::Mesh(
        pane,
        MeshDraw {
            blend: BLEND_ALPHA,
            ..MeshDraw::new(grey, 1.0, false)
        },
    ));
    Yard {
        scene,
        list,
        glazed,
    }
}

/// Looks down on the crease of floor and wall from above the floor.
fn camera() -> Camera {
    Camera {
        position: Vec3::new(0.0, 2.5, 1.0),
        pitch: -0.7,
        ..Camera::default()
    }
}

/// What a pixel shows.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Seen {
    Nothing,
    /// The floor, this far from the wall and from the box's footprint.
    Floor {
        wall: f32,
        boxed: f32,
    },
    /// The wall, this high above the floor.
    Wall {
        up: f32,
    },
    /// The box: its top, this far inside its rim, or a side.
    Top {
        inside: f32,
    },
    Side,
}

/// What the `w` x `h` pixels of the camera's picture show, and how far inside the pane's
/// outline each lies (negative = outside it).
fn seen(w: usize, h: usize) -> (Vec<Seen>, Vec<f32>) {
    let view = View::new(&camera(), w, h, 0.0);
    let (lo, hi) = BOX;
    let eye = view.eye;
    let mut pane = vec![f32::MIN; w * h];
    let all = (0..w * h)
        .map(|k| {
            let ray = view.ray(k % w, k / w);
            let at = |t: f32| eye + ray * t;
            let mut near = (f32::MAX, Seen::Nothing);
            let mut hit = |t: f32, what: Seen| {
                if t > 0.0 && t < near.0 {
                    near = (t, what);
                }
            };
            if ray.y < 0.0 {
                let t = -eye.y / ray.y;
                let p = at(t);
                if p.z > WALL && p.z < SOUTH && p.x > WEST && p.x < EAST {
                    let dx = det::max(det::max(lo.x - p.x, p.x - hi.x), 0.0);
                    let dz = det::max(det::max(lo.z - p.z, p.z - hi.z), 0.0);
                    hit(
                        t,
                        Seen::Floor {
                            wall: p.z - WALL,
                            boxed: (dx * dx + dz * dz).sqrt(),
                        },
                    );
                }
            }
            if ray.z < 0.0 {
                let t = (WALL - eye.z) / ray.z;
                let p = at(t);
                if p.y > 0.0 && p.y < WALL_TOP && p.x > WEST && p.x < EAST {
                    hit(t, Seen::Wall { up: p.y });
                }
                let p = at((PANE - eye.z) / ray.z);
                pane[k] = det::min(
                    det::min(p.x - PANE_X.0, PANE_X.1 - p.x),
                    det::min(p.y, PANE_TOP - p.y),
                );
            }
            // the box: where the ray enters it
            let (mut t0, mut t1, mut axis) = (0.0f32, f32::MAX, 0);
            for (a, (o, d, l, h)) in [
                (eye.x, ray.x, lo.x, hi.x),
                (eye.y, ray.y, lo.y, hi.y),
                (eye.z, ray.z, lo.z, hi.z),
            ]
            .into_iter()
            .enumerate()
            {
                let (a0, a1) = ((l - o) / d, (h - o) / d);
                let (a0, a1) = (det::min(a0, a1), det::max(a0, a1));
                if a0 > t0 {
                    (t0, axis) = (a0, a);
                }
                t1 = det::min(t1, a1);
            }
            if t0 < t1 {
                let p = at(t0);
                let inside = det::min(
                    det::min(p.x - lo.x, hi.x - p.x),
                    det::min(p.z - lo.z, hi.z - p.z),
                );
                hit(
                    t0,
                    if axis == 1 {
                        Seen::Top { inside }
                    } else {
                        Seen::Side
                    },
                );
            }
            near.1
        })
        .collect();
    (all, pane)
}

fn frame<'a>(yard: &'a Yard, list: &'a DrawList, options: Options3d) -> Frame3d<'a> {
    Frame3d {
        scene: &yard.scene,
        list,
        view: View::new(&camera(), W, H, 0.0),
        time: 0.0,
        options: Options3d {
            lighting: true,
            ..options
        },
        palette: None,
    }
}

fn save(name: &str, rgba: &[u8]) {
    if std::env::var_os("KNORKE_SAVE").is_some() {
        let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        common::save_png(&dir.join(format!("r3d_ao_{name}.png")), W, H, rgba, 2);
    }
}

/// The light pixel `k` keeps of what it has in `plain`, by its red channel in linear light.
fn kept(picture: &[u8], plain: &[u8], k: usize) -> f32 {
    let l = |p: &[u8]| srgb_to_linear(f32::from(p[4 * k]) / 255.0);
    l(picture) / l(plain)
}

/// Mean of [`kept`] over the pixels `which` picks, and how many they are.
fn mean_kept(
    picture: &[u8],
    plain: &[u8],
    seen: &[Seen],
    which: impl Fn(Seen) -> bool,
) -> (f32, usize) {
    let picked: Vec<f32> = (0..W * H)
        .filter(|&k| which(seen[k]))
        .map(|k| kept(picture, plain, k))
        .collect();
    (
        picked.iter().sum::<f32>() / picked.len().max(1) as f32,
        picked.len(),
    )
}

#[test]
fn creases_are_shaded_and_open_faces_are_not() {
    let on = Some(AmbientOcclusion {
        radius: RADIUS,
        strength: 1.0,
        ..AmbientOcclusion::default()
    });
    let with = |ambient_occlusion| Options3d {
        ambient_occlusion,
        ..Options3d::default()
    };
    let runs = on_each_backend(|gpu, packs| {
        let yard = yard();
        let target = hdr_target(gpu, W, H);
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let (seen_at, pane) = seen(W, H);
        let seen = &seen_at[..];
        let mut shot = |list: &DrawList, options: Options3d| {
            draw(gpu, &mut r, &frame(&yard, list, options), &target)
        };
        let px = |p: &[u8], k: usize| [p[4 * k], p[4 * k + 1], p[4 * k + 2], p[4 * k + 3]];

        let plain = shot(&yard.list, with(None));
        let none = Some(AmbientOcclusion {
            radius: RADIUS,
            strength: 0.0,
            ..AmbientOcclusion::default()
        });
        assert_eq!(shot(&yard.list, with(none)), plain, "strength 0 is off");
        let shaded = shot(&yard.list, with(on));
        save("plain", &plain);
        save("shaded", &shaded);

        // Nothing within the radius rises above an open face, and the sky has none: they stay
        // as they are, bit for bit.
        let far = RADIUS + 0.1;
        let open = |s: Seen| match s {
            Seen::Floor { wall, boxed } => wall > far && boxed > far,
            Seen::Wall { up } => up > far,
            Seen::Top { inside } => inside > 0.05,
            _ => false,
        };
        let sky = [0, 0, 0, 255];
        let mut count = [0; 4];
        for (k, &what) in seen.iter().enumerate() {
            if px(&plain, k) == sky {
                count[3] += 1;
            } else if open(what) {
                match what {
                    Seen::Floor { .. } => count[0] += 1,
                    Seen::Wall { .. } => count[1] += 1,
                    _ => count[2] += 1,
                }
            } else {
                continue;
            }
            assert_eq!(px(&shaded, k), px(&plain, k), "pixel {k}: {what:?}");
        }
        assert!(
            count.iter().all(|&n| n > 1000),
            "open floor, wall, box top and sky are in the picture: {count:?}"
        );

        // right at the crease floor and wall keep about half their light
        let floor = |from: f32, to: f32| move |s: Seen| matches!(s, Seen::Floor { wall, boxed } if wall >= from && wall < to && boxed > far);
        let wall = |from: f32, to: f32| move |s: Seen| matches!(s, Seen::Wall { up } if up >= from && up < to);
        let (at_wall, n) = mean_kept(&shaded, &plain, seen, floor(0.0, 0.05));
        let (wall_foot, m) = mean_kept(&shaded, &plain, seen, wall(0.0, 0.05));
        assert!(n > 100 && m > 100, "the crease is in the picture: {n} {m}");
        assert!(
            (0.55..0.8).contains(&at_wall) && (0.55..0.8).contains(&wall_foot),
            "the crease keeps {at_wall} on the floor, {wall_foot} on the wall"
        );
        // and more the farther from it, all of it well before the radius
        let steps = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
        let floor_rising: Vec<f32> = steps
            .iter()
            .map(|&from| mean_kept(&shaded, &plain, seen, floor(from, from + 0.1)).0)
            .collect();
        let wall_rising: Vec<f32> = steps
            .iter()
            .map(|&from| mean_kept(&shaded, &plain, seen, wall(from, from + 0.1)).0)
            .collect();
        for rising in [&floor_rising, &wall_rising] {
            assert!(
                rising.is_sorted() && rising[6..].iter().all(|&k| k == 1.0),
                "strips away from the crease keep {rising:?}"
            );
        }
        // the floor around the box is shaded, most at its foot
        let (at_box, n) = mean_kept(
            &shaded,
            &plain,
            seen,
            |s| matches!(s, Seen::Floor { wall, boxed } if boxed < 0.05 && wall > far),
        );
        assert!(
            n > 100 && at_box < 0.8,
            "the floor at the box keeps {at_box} ({n} pixels)"
        );

        // a transparent draw comes after the shade: it is not shaded, and around it the picture
        // is the one without it
        let glass = shot(&yard.glazed, with(None));
        let glass_shaded = shot(&yard.glazed, with(on));
        save("glass", &glass_shaded);
        let mut panes = 0;
        for (k, &inside) in pane.iter().enumerate() {
            if inside > 0.03 {
                panes += 1;
                assert_eq!(px(&glass_shaded, k), px(&glass, k), "pane pixel {k}");
            } else if inside < -0.03 {
                assert_eq!(px(&glass_shaded, k), px(&shaded, k), "pixel {k} beside it");
            }
        }
        assert!(panes > 1000, "the pane is in the picture: {panes}");

        // fog that hides the surfaces hides their shade
        let fog = |ambient_occlusion| Options3d {
            fog: Fog {
                start: 0.1,
                end: 1.0,
                min: 0.0,
                color: Srgba8::from_rgb_u32(0x8090a0),
            },
            ..with(ambient_occlusion)
        };
        let (misty, misty_shaded) = (shot(&yard.list, fog(None)), shot(&yard.list, fog(on)));
        let apart = misty
            .iter()
            .zip(&misty_shaded)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(apart <= 1, "full fog leaves a shade of {apart}");
        // and thin fog only weakens it
        let thin = |ambient_occlusion| Options3d {
            fog: Fog {
                start: 0.0,
                end: 8.0,
                min: 0.0,
                color: Srgba8::WHITE,
            },
            ..with(ambient_occlusion)
        };
        let (hazy, hazy_shaded) = (shot(&yard.list, thin(None)), shot(&yard.list, thin(on)));
        save("hazy", &hazy_shaded);
        let (in_haze, _) = mean_kept(&hazy_shaded, &hazy, seen, floor(0.0, 0.05));
        assert!(
            in_haze > at_wall && in_haze < 0.97,
            "in thin fog the crease keeps {in_haze}, without {at_wall}"
        );

        // with the look pass the shade lies under the outlines
        let outlined = |ambient_occlusion| Options3d {
            outlines: Some(Outlines::default()),
            ..with(ambient_occlusion)
        };
        let (lines, lines_shaded) = (
            shot(&yard.list, outlined(None)),
            shot(&yard.list, outlined(on)),
        );
        save("outlined", &lines_shaded);
        let mut outline = 0;
        for k in 0..W * H {
            if px(&lines, k) != px(&plain, k) {
                // an outline stays one
                outline += 1;
                assert_eq!(px(&lines_shaded, k), px(&lines, k), "outline pixel {k}");
            } else {
                assert_eq!(px(&lines_shaded, k), px(&shaded, k), "pixel {k}");
            }
        }
        assert!(outline > 300, "outlines are in the picture: {outline}");

        // another size, then the first again: the same picture
        let (w, h) = (96, 64);
        let small = hdr_target(gpu, w, h);
        let options = with(on);
        let little = Frame3d {
            view: View::new(&camera(), w, h, 0.0),
            ..frame(&yard, &yard.list, options)
        };
        let small_picture = draw(gpu, &mut r, &little, &small);
        let (small_seen, _) = self::seen(w, h);
        let shaded_small = (0..w * h)
            .filter(|&k| {
                matches!(small_seen[k], Seen::Floor { wall, .. } if wall < 0.1)
                    && small_picture[4 * k] < 240
            })
            .count();
        assert!(
            shaded_small > 40,
            "the small picture is shaded in {shaded_small} pixels"
        );
        let again = draw(gpu, &mut r, &frame(&yard, &yard.list, options), &target);
        assert_eq!(again, shaded, "after another size");
        (shaded, glass_shaded, hazy_shaded, lines_shaded)
    });
    if let [vulkan, d3d12] = &runs[..] {
        let pairs = [
            (&vulkan.0, &d3d12.0),
            (&vulkan.1, &d3d12.1),
            (&vulkan.2, &d3d12.2),
            (&vulkan.3, &d3d12.3),
        ];
        for (k, (a, b)) in pairs.into_iter().enumerate() {
            let report = compare_rgba8(a, b, W as u32, H as u32, &[], &ParityBudget::LIT3D);
            let report = report.expect("same size");
            assert!(
                report.within(&ParityBudget::LIT3D),
                "picture {k}: Vulkan and D3D12 differ: {report:?}"
            );
        }
    }
}

/// What hangs right before the eye, a sight or a number, shades nothing behind it.
#[test]
fn a_thing_before_the_eye_shades_no_wall() {
    on_each_backend(|gpu, packs| {
        let target = hdr_target(gpu, W, H);
        let shot = |hung: bool| {
            let mut scene = Scene3d::new();
            scene.lights.ambient = (Srgba8::WHITE, 1.0);
            let white = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
            let white = scene.textures.add(white);
            let mut list = DrawList::new();
            let sizes = [(8.0, -1.0), (0.03, -0.2)];
            for &(size, z) in &sizes[..1 + usize::from(hung)] {
                let low = Vec3::new(-0.5 * size, -0.5 * size, z);
                let (du, dv) = (Vec3::new(size, 0.0, 0.0), Vec3::new(0.0, size, 0.0));
                let mesh = quad(&mut scene, low, du, dv);
                list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
            }
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&Camera::default(), W, H, 0.0),
                time: 0.0,
                options: Options3d {
                    ambient_occlusion: Some(AmbientOcclusion::default()),
                    ..Options3d::default()
                },
                palette: None,
            };
            let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
            draw(gpu, &mut r, &frame, &target)
        };
        assert!(shot(true) == shot(false));
    });
}

/// A cheek beside hair: the shade on a round post out of flat sides, a board close before it, has no step from side to
/// side.
#[test]
fn a_round_thing_shows_no_sides_in_its_shade() {
    on_each_backend(|gpu, packs| {
        let (w, h) = (4 * W, 4 * H);
        let mut scene = Scene3d::new();
        scene.lights.ambient = (Srgba8::WHITE, 1.0);
        let white = Texture::from_rgba(1, 1, &[255; 4]).unwrap();
        let white = scene.textures.add(white);
        let up = Vec3::new(0.0, 4.0, 0.0);
        let rim = |k: i32| {
            let (sin, cos) = det::sin_cos((k as f32 * 20.0).to_radians());
            Vec3::new(sin, -2.0, cos - 1.7)
        };
        let mut faces = vec![(Vec3::new(0.05, -2.0, -0.66), Vec3::new(2.0, 0.0, 0.0))];
        faces.extend((-5..5).map(|k| (rim(k), rim(k + 1) - rim(k))));
        let mut list = DrawList::new();
        for (at, along) in faces {
            let mesh = quad(&mut scene, at, along, up);
            list.push(DrawItem::Mesh(mesh, MeshDraw::new(white, 1.0, false)));
        }
        let target = hdr_target(gpu, w, h);
        let frame = Frame3d {
            scene: &scene,
            list: &list,
            view: View::new(&Camera::default(), w, h, 0.0),
            time: 0.0,
            options: Options3d {
                ambient_occlusion: Some(AmbientOcclusion {
                    radius: 0.8,
                    strength: 1.0,
                    ..AmbientOcclusion::default()
                }),
                ..Options3d::default()
            },
            palette: None,
        };
        let mut r = Renderer3d::new(gpu, packs.clone()).expect("renderer");
        let picture = draw(gpu, &mut r, &frame, &target);
        // the means of the 4 x 4 blocks to the left of the board, across the edge between two sides in the middle
        let mean = |x: usize| {
            let block = (0..16).map(|k| u32::from(picture[4 * ((h / 2 + k / 4) * w + x + k % 4)]));
            block.sum::<u32>() as f32 / 16.0
        };
        let row: Vec<f32> = (0..5).map(|k| mean(w / 2 - 8 + 4 * k)).collect();
        assert!(row[4] < 250.0, "the board shades the post: {row:?}");
        assert!(
            row.windows(2).all(|w| (w[0] - w[1]).abs() < 4.0),
            "no step at the edge: {row:?}"
        );
    });
}
