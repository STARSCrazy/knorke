//! Static courtyard and reproducible host-side measurements for C2.
use super::{comparison, rgb, scene::*};
use knorke_gpu::{CommandBuffer, test_support::read_texture};
use knorke_math::Srgba8;
use knorke_render::{Camera, DrawList, Mesh, Vec3, Vertex, camera::View};
use knorke_render3d::{Frame3d, GeometryInstance, Options3d};
use std::{
    f32::consts::{PI, TAU},
    io::Cursor,
    time::Instant,
};

fn surface(tile: usize, n: usize, point: impl Fn(f32, f32) -> [f32; 3]) -> Mesh {
    let at = |i: usize, j: usize| {
        let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
        let [x, y, z] = point(u, v);
        Vertex {
            x,
            y,
            z,
            u: (tile as f32 + (1. + 126. * u) / 128.) / 4.,
            v,
        }
    };
    let mut vertices = Vec::new();
    for j in 0..n {
        for i in 0..n {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            vertices.extend([a, c, b, a, d, c]);
        }
    }
    Mesh::new(&vertices)
}

fn atlas() -> Vec<u8> {
    let mut pixels = Vec::new();
    for y in 0..128 {
        for x in 0..512 {
            let grain = ((x * 213 + y * 97 + x * y * 7) % 13) as u8;
            let brick = (x + 16 * (y / 16 % 2)) % 32;
            let color = match x / 128 {
                0 if y % 16 == 0 || brick == 0 => [125, 92, 67],
                0 => [192 + grain, 130 + grain, 88 + grain],
                1 if y % 32 < 2 => [118, 82, 45],
                1 => [227 + grain, 210 + grain, 173 + grain],
                _ if y % 64 < 2 || x % 64 < 2 => [74, 77, 80],
                _ => [134 + grain, 145 + grain, 151 + grain],
            };
            pixels.extend(color);
            pixels.push(255);
        }
    }
    pixels
}

fn material(scene: &mut Scene3d) -> i32 {
    scene
        .textures
        .add(knorke_render::Texture::from_rgba(512, 128, &atlas()).unwrap())
}

fn models() -> [Mesh; 4] {
    tessellate(64)
}

fn tessellate(n: usize) -> [Mesh; 4] {
    let relief = |u: f32, v: f32| {
        let rim = u.min(1. - u).min(v.min(1. - v));
        let r = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt();
        0.06 * (rim * 30.).min(1.) * (1. + (r * 50.).cos()) + 0.12 * (-r * r * 16.).exp()
    };
    [
        surface(0, n, |u, v| [4. * u - 2., 4. * v, relief(u, v)]),
        surface(0, n, |u, v| [relief(u, v), 4. * v, 2. - 4. * u]),
        surface(1, n, |u, v| {
            let angle = u * TAU;
            let radius = 0.36
                + 0.035 * (angle * 16.).cos()
                + 0.28 * (2. * v - 1.).powi(16)
                + 0.06 * (v * TAU * 8.).cos();
            [radius * angle.sin(), 6. * v, radius * angle.cos()]
        }),
        surface(2, n / 2, |u, v| {
            [
                2. * u - 1.,
                0.018 * (u * PI).sin() * (v * PI).sin(),
                1. - 2. * v,
            ]
        }),
    ]
}

fn layout() -> Vec<GeometryInstance> {
    let mut out = Vec::new();
    let mut add = |model, x, y, z| {
        out.push(GeometryInstance {
            model,
            offset: Vec3::new(x, y, z),
        })
    };
    for level in 0..3 {
        for i in 0..14 {
            let t = 4. * i as f32 - 26.;
            if level == 0 && t.abs() < 4. {
                continue;
            }
            for side in [-1., 1.] {
                add(0, t, 4. * level as f32, 28. * side);
                add(1, 28. * side, 4. * level as f32, t);
            }
        }
    }
    for i in 0..14 {
        let t = 3. * i as f32 - 19.5;
        for side in [-1., 1.] {
            add(2, t, 0., side * 23.);
            add(2, side * 23., 0., t);
        }
    }
    for i in 0..28 {
        for j in 0..28 {
            add(3, 2. * i as f32 - 27., 0., 2. * j as f32 - 27.);
        }
    }
    // Keep the first panel in front of the camera even for the one-instance run.
    out.swap(0, 20);
    assert_eq!(out.len(), 1000);
    out
}

fn frame<'a>(scene: &'a Scene3d, list: &'a DrawList, view: View) -> Frame3d<'a> {
    Frame3d {
        scene,
        list,
        view,
        time: 0.,
        palette: None,
        options: Options3d {
            background: Srgba8::from_rgb_u32(0x99c3dc),
            texture_lod: true,
            sun_dir: [0.5, -0.7, -0.5],
            sun_strength: 0.65,
            ..Default::default()
        },
    }
}

fn camera(x: f32, z: f32, yaw: f32) -> Camera {
    Camera {
        position: Vec3::new(x, 1.7, z),
        yaw,
        pitch: 0.10,
        ..Default::default()
    }
}

fn relief_door(z: f32) -> Mesh {
    surface(2, 128, |u, v| {
        [
            -10. + 8. * u,
            5. * v,
            z + 0.12 * (u * 45.).sin() * (v * 35.).cos(),
        ]
    })
}

fn panel(l: f32, h: f32) -> Mesh {
    surface(2, 1, |u, v| [l + (h - l) * u, 5. * v, -20.5])
}

fn walk(data: &[Vec<u8>], instances: &[GeometryInstance], budget: GeometryBudget) {
    use knorke_host::{Host, HostConfig, ShaderPackSpec};
    use knorke_input::{Button, InputState, Scancode as K};
    let host = Host::new(&HostConfig {
        title: "Knorke | C3 | WASD + arrows | E: door".into(),
        shader_packs: vec![ShaderPackSpec {
            name: "knorke-render3d",
            source_checksum: u64::from_str_radix(
                include_str!("../../crates/knorke-render3d/shaders/compiled/sources.sum").trim(),
                16,
            )
            .unwrap(),
        }],
        ..Default::default()
    })
    .unwrap();
    let mut r = Renderer3d::new(host.gpu(), host.shader_packs().clone()).unwrap();
    let mut scene = Scene3d::new();
    let id = r
        .insert_geometry_scene(
            &mut scene,
            data.iter()
                .map(|b| Geometry::open(Cursor::new(b.clone())).unwrap()),
            instances,
            budget,
        )
        .unwrap();
    let tex = material(&mut scene);
    let open = list(id, tex);
    let door = r
        .insert_geometry(
            &mut scene,
            Geometry::open(Cursor::new(cook(&relief_door(-20.5)).unwrap())).unwrap(),
            budget,
        )
        .unwrap();
    let mut closed = list(door, tex);
    closed.push(knorke_render::DrawItem::Mesh(
        id,
        knorke_render::MeshDraw::new(tex, 1., false),
    ));
    for h in [id, door] {
        r.set_geometry_fade(h, true).unwrap();
        r.set_geometry_detail(
            h,
            knorke_render3d::GeometryDetail {
                shadow_texels: Some(0.75),
                stable: true,
            },
        )
        .unwrap();
    }
    scene.lights.ambient = (Srgba8::WHITE, 0.35);
    scene.lights.sun = Some(knorke_scene3d::light::Sun {
        dir: Vec3::new(0.55, -0.75, -0.45),
        color: Srgba8::from_rgb_u32(0xffecc9),
        strength: 1.15,
        shadows: true,
        ..Default::default()
    });
    let mut shut = false;
    let mut input = InputState::new();
    let mut cam = camera(-6., -18., 0.);
    let limit = std::env::var("KNORKE_WALK_FRAMES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(u64::MAX);
    for index in 0..limit {
        // Exercise both transitions in the bounded window smoke run.
        if limit != u64::MAX && (index == limit / 3 || index == 2 * (limit / 3)) {
            shut = !shut;
        }
        let mut f = host.begin_frame().unwrap();
        for &e in f.input() {
            input.apply(e);
        }
        if input.pressed(Button::Key(K::E)) {
            shut = !shut;
        }
        let key = |k| u8::from(input.held(Button::Key(k))) as f32;
        let quit = f.quit() || key(K::ESCAPE) > 0.;
        let dt = f.elapsed_nanos() as f32 * 1e-9;
        cam.yaw += (key(K::RIGHT) - key(K::LEFT)) * dt * 2.;
        cam.pitch = (cam.pitch + (key(K::UP) - key(K::DOWN)) * dt).clamp(-1.5, 1.5);
        let (s, c) = cam.yaw.sin_cos();
        cam.position += (Vec3::new(s, 0., -c) * (key(K::W) - key(K::S))
            + Vec3::new(c, 0., s) * (key(K::D) - key(K::A)))
            * (dt * 6.);
        if let Some(target) = f.target() {
            let view = View::new(&cam, target.width() as usize, target.height() as usize, 0.);
            let draws = if shut { &closed } else { &open };
            let mut lit = frame(&scene, draws, view);
            lit.options.lighting = true;
            lit.options.shadow_res = 2048;
            lit.options.shadow_half = 32.;
            lit.options.shadow_soft = 0.035;
            r.prefetch_geometry_lit(id, &lit).unwrap();
            if shut {
                r.prefetch_geometry_lit(door, &lit).unwrap();
            }
            r.prepare_depth_occluded(&lit, target).unwrap();
            r.record(f.commands(), target).unwrap();
        }
        host.end_frame(f).unwrap();
        input.end_tick();
        if quit {
            break;
        }
    }
}

// Windows reports cumulative engine running time in 100 ns units. Sample
// outside the timed loop so CIM startup does not enter the frame measurements.
#[cfg(windows)]
fn gpu_ticks() -> u64 {
    let query = format!(
        "(Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter \"Name LIKE 'pid_{}[_]%engtype_3D'\" | Measure-Object RunningTime -Sum).Sum",
        std::process::id()
    );
    let result = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-Command", &query])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout)
        .unwrap()
        .trim()
        .parse()
        .expect("missing Windows 3D counter")
}

#[path = "geometry_compare.rs"]
mod compare;

pub fn run() {
    use std::fmt::Write;
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/geometry/courtyard");
    std::fs::create_dir_all(&dir).unwrap();
    if std::env::var("KNORKE_COURTYARD").as_deref() == Ok("light") {
        return light_checks(&dir);
    }
    if std::env::var("KNORKE_COURTYARD").as_deref() == Ok("motion") {
        return motion();
    }
    let instances = layout();
    let data: Vec<_> = models().iter().map(|m| cook(m).unwrap()).collect();
    let budget = GeometryBudget {
        bytes: 2 * 1024 * 1024,
        loads: 8,
        pixels: 1.,
    };
    if std::env::var("KNORKE_COURTYARD").as_deref() == Ok("walk") {
        return walk(&data, &instances, budget);
    }
    if matches!(
        std::env::var("KNORKE_COURTYARD").as_deref(),
        Ok("occlusion" | "depth")
    ) {
        return occlusion(&data, &instances, budget, &dir);
    }
    let mut csv = String::from("model,x,y,z\n");
    for i in &instances {
        let p = i.offset;
        writeln!(csv, "{},{},{},{}", i.model, p.x, p.y, p.z).unwrap();
    }
    std::fs::write(dir.join("placements.csv"), csv).unwrap();
    for (i, b) in data.iter().enumerate() {
        std::fs::write(dir.join(format!("model-{i}.knvg")), b).unwrap();
    }
    let route = [
        camera(-6., -18., 0.),
        camera(-6., -25., 0.),
        camera(-6., -25., 1.57),
        camera(25., 8., 1.57),
        camera(-6., -18., 0.),
    ];
    let mut path = String::from("x,y,z,yaw,pitch\n");
    for c in route {
        let p = c.position;
        writeln!(path, "{},{},{},{},{}", p.x, p.y, p.z, c.yaw, c.pitch).unwrap();
    }
    std::fs::write(dir.join("route.csv"), path).unwrap();
    if std::env::var("KNORKE_COURTYARD").as_deref() == Ok("compare") {
        return compare::run(&dir, &instances, &route, budget);
    }
    let backends = on_each_backend(|gpu, packs| {
        let api = packs.format().unwrap();
        println!("{:?} {api:?}", gpu.device().adapter());
        let target = target(gpu, 1280, 720);
        for n in [1, 100, 1000] {
            let items = &instances[..n];
            let used = items.iter().map(|i| i.model).max().unwrap() + 1;
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            let mut scene = Scene3d::new();
            let tex = material(&mut scene);
            let assets = || {
                data[..used]
                    .iter()
                    .map(|b| Geometry::open(Cursor::new(b.clone())).unwrap())
            };
            let start = Instant::now();
            let id = r
                .insert_geometry_scene(&mut scene, assets(), items, budget)
                .unwrap();
            let draws = list(id, tex);
            println!(
                "instances={n} setup_ms={:.3}",
                start.elapsed().as_secs_f64() * 1000.
            );
            let mut cpu = Vec::new();
            let mut total = Vec::new();
            for (step, cam) in route.iter().enumerate() {
                let view = View::new(cam, 1280, 720, 0.);
                let mut uploads = 0u64;
                let mut load = 0.;
                let mut elapsed = 0.;
                let mut refined = None;
                for i in 0..30 {
                    let start = Instant::now();
                    r.prefetch_geometry(id, &view).unwrap();
                    load += start.elapsed().as_secs_f64() * 1000.;
                    uploads += u64::from(r.residency(id).unwrap().pending);
                    r.prepare(&frame(&scene, &draws, view), target.texture_ref())
                        .unwrap();
                    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
                    r.record(&mut cmd, target.texture_ref()).unwrap();
                    let prep = start.elapsed().as_secs_f64() * 1000.;
                    cmd.submit_and_wait().unwrap();
                    let ms = start.elapsed().as_secs_f64() * 1000.;
                    elapsed += ms;
                    if refined.is_none() && r.residency(id).unwrap().deferred == 0 {
                        refined = Some((i + 1, elapsed));
                    }
                    if i == 0 {
                        print!("step={step} first_ms={ms:.3} ");
                    }
                    if i >= 10 {
                        cpu.push(prep);
                        total.push(ms);
                    }
                }
                let info = r.residency(id).unwrap();
                assert!(info.bytes <= budget.bytes && info.pages <= info.capacity);
                let cmd = commands(gpu, &r, id);
                println!(
                    "refined_frame_ms={refined:?} load_ms={load:.3} uploads={uploads} draws={} triangles={} {info:?}",
                    cmd.iter().filter(|&&c| c > 0).count(),
                    cmd.iter().map(|c| c / 3).sum::<u32>()
                );
                #[cfg(windows)]
                if step == 0 && std::env::var_os("KNORKE_GPU_COUNTERS").is_some() {
                    let before = gpu_ticks();
                    let start = Instant::now();
                    for _ in 0..500 {
                        r.prefetch_geometry(id, &view).unwrap();
                        r.prepare(&frame(&scene, &draws, view), target.texture_ref())
                            .unwrap();
                        let mut cb = CommandBuffer::acquire(gpu.device()).unwrap();
                        r.record(&mut cb, target.texture_ref()).unwrap();
                        cb.submit_and_wait().unwrap();
                    }
                    let elapsed = start.elapsed().as_secs_f64() * 1000.;
                    let active = (gpu_ticks() - before) as f64 / 10000.;
                    assert!(active > 0.);
                    println!(
                        "3D engine n={n} ms/frame={:.4} busy={:.2}%",
                        active / 500.,
                        100. * active / elapsed
                    );
                }
                if n == 1000 && step == 0 {
                    let image = rgb(&read_texture(gpu, target.texture_ref()));
                    let mut overlay = image.clone();
                    for c in &mut overlay {
                        *c /= 3;
                    }
                    for ((pos, level, page), vertices) in
                        r.geometry_candidates(id).unwrap().zip(cmd)
                    {
                        if vertices == 0 {
                            continue;
                        }
                        let d = pos - view.eye;
                        let z = d.dot(view.forward);
                        if z < view.near {
                            continue;
                        }
                        let x = (view.cx + view.focal * d.dot(view.right) / z) as i32;
                        let y = (view.cy - view.focal * d.dot(view.up) / z) as i32;
                        for j in -5..=5 {
                            for i in -5..=5 {
                                if (0..1280).contains(&(x + i)) && (0..720).contains(&(y + j)) {
                                    let at = ((y + j) * 1280 + x + i) as usize * 3;
                                    let color = if j < 2 {
                                        [
                                            [88, 170, 255],
                                            [54, 234, 160],
                                            [255, 208, 55],
                                            [255, 97, 64],
                                            [245, 129, 255],
                                        ][level as usize]
                                    } else {
                                        let h = page.wrapping_mul(2654435761).to_be_bytes();
                                        [h[0], h[1], h[2]]
                                    };
                                    overlay[at..at + 3].copy_from_slice(&color);
                                }
                            }
                        }
                    }
                    print!("diagnostic overlay ");
                    comparison(&image, &overlay, &dir.join(format!("levels-{api:?}.png")));
                    let full = r
                        .insert_geometry_scene(
                            &mut scene,
                            assets(),
                            items,
                            GeometryBudget {
                                bytes: u32::MAX,
                                loads: 1000,
                                pixels: 0.,
                            },
                        )
                        .unwrap();
                    let original = list(full, tex);
                    r.prefetch_geometry(full, &view).unwrap();
                    assert_eq!(r.residency(full).unwrap().deferred, 0);
                    r.prepare(&frame(&scene, &original, view), target.texture_ref())
                        .unwrap();
                    let mut cb = CommandBuffer::acquire(gpu.device()).unwrap();
                    r.record(&mut cb, target.texture_ref()).unwrap();
                    cb.submit_and_wait().unwrap();
                    let reference = rgb(&read_texture(gpu, target.texture_ref()));
                    comparison(
                        &reference,
                        &image,
                        &dir.join(format!("quality-{api:?}.png")),
                    );
                }
            }
            cpu.sort_by(f64::total_cmp);
            total.sort_by(f64::total_cmp);
            println!(
                "n={n} cpu_ms={:.3} median_ms={:.3} p95_ms={:.3}",
                cpu[49], total[49], total[94]
            );
        }
    });
    assert!(!backends.is_empty());
}

fn occlusion(
    data: &[Vec<u8>],
    instances: &[GeometryInstance],
    budget: GeometryBudget,
    dir: &std::path::Path,
) {
    use knorke_render::{DrawItem, MeshDraw, Texture};
    let gpu_depth = std::env::var("KNORKE_COURTYARD").as_deref() == Ok("depth");
    let results = on_each_backend(|gpu, packs| {
        let api = packs.format().unwrap();
        println!("{:?} {api:?}", gpu.device().adapter());
        let target = target(gpu, 1280, 720);
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let mut scene = Scene3d::new();
        let tex = material(&mut scene);
        let mask = scene
            .textures
            .add(Texture::from_rgba(2, 1, &[128, 80, 40, 255, 0, 0, 0, 0]).unwrap());
        let id = r
            .insert_geometry_scene(
                &mut scene,
                data.iter()
                    .map(|b| Geometry::open(Cursor::new(b.clone())).unwrap()),
                instances,
                budget,
            )
            .unwrap();
        let door = scene.meshes.insert(panel(-10., -2.));
        let mut bars = Vec::new();
        for x in [-10., -8., -6., -4.] {
            bars.extend_from_slice(panel(x, x + 1.4).vertices());
        }
        let grille = scene.meshes.insert(Mesh::new(&bars));
        let mut cutout = panel(-10., -2.).vertices().to_vec();
        for v in &mut cutout {
            v.u = (v.x + 10.) / 8.;
        }
        let masked = scene.meshes.insert(Mesh::new(&cutout));
        let relief = relief_door(-20.5);
        let rear = scene.meshes.insert(relief_door(-15.5));
        let plain = scene.meshes.insert(relief.clone());
        let virtual_door = r
            .insert_geometry(
                &mut scene,
                Geometry::open(Cursor::new(cook(&relief).unwrap())).unwrap(),
                budget,
            )
            .unwrap();
        let front = camera(-6., -18., 0.);
        for (case, cam, blocker) in [
            ("closed", front, Some((door, tex))),
            ("open", front, None),
            ("relief", front, Some((plain, tex))),
            ("virtual", front, Some((virtual_door, tex))),
            ("grille", front, Some((grille, tex))),
            ("masked", front, Some((masked, mask))),
            (
                "edge",
                Camera {
                    shift_x: 0.21,
                    ..camera(-3., -18., -0.35)
                },
                Some((door, tex)),
            ),
            ("turn", camera(-6., -18., PI), Some((door, tex))),
            ("across", camera(-6., -18., PI), Some((rear, tex))),
            ("jump", camera(25., 8., 1.57), Some((door, tex))),
            ("near", camera(-6., -20.48, 0.), Some((door, tex))),
        ] {
            let view = View::new(&cam, 1280, 720, 0.);
            let mut draws = DrawList::new();
            if !gpu_depth {
                draws.push(DrawItem::Mesh(id, MeshDraw::new(tex, 1., false)));
            }
            if let Some((h, t)) = blocker {
                draws.push(DrawItem::Mesh(h, MeshDraw::new(t, 1., false)));
            }
            if gpu_depth {
                draws.push(DrawItem::Mesh(id, MeshDraw::new(tex, 1., false)));
            }
            let frame = frame(&scene, &draws, view);
            let mut times = [Vec::new(), Vec::new()];
            let mut images = [Vec::new(), Vec::new()];
            let mut triangles = [0; 2];
            for i in 0..110 {
                if i < 10 {
                    r.prefetch_geometry(id, &view).unwrap();
                    if case == "virtual" {
                        r.prefetch_geometry(virtual_door, &view).unwrap();
                    }
                }
                for mode in [i % 2, 1 - i % 2] {
                    let start = Instant::now();
                    if mode == 1 && gpu_depth {
                        r.prepare_depth_occluded(&frame, target.texture_ref())
                            .unwrap();
                    } else if mode == 1 {
                        r.prepare_occluded(&frame, target.texture_ref()).unwrap();
                    } else {
                        r.prepare(&frame, target.texture_ref()).unwrap();
                    }
                    let mut cb = CommandBuffer::acquire(gpu.device()).unwrap();
                    r.record(&mut cb, target.texture_ref()).unwrap();
                    cb.submit_and_wait().unwrap();
                    if i >= 10 {
                        times[mode].push(start.elapsed().as_secs_f64() * 1000.);
                    }
                    if i == 0 || i == 109 {
                        triangles[mode] = count(gpu, &r, id);
                        images[mode] = read_texture(gpu, target.texture_ref());
                    }
                }
                if i == 0 || i == 109 {
                    assert!(images[0] == images[1], "pixel mismatch {case} frame {i}");
                }
            }
            for t in &mut times {
                t.sort_by(f64::total_cmp);
            }
            println!(
                "{case} triangles={triangles:?} median={:.3}/{:.3} p95={:.3}/{:.3}",
                times[0][49], times[1][49], times[0][94], times[1][94]
            );
            if case == "closed" || (gpu_depth && matches!(case, "relief" | "virtual" | "across")) {
                assert!(triangles[1] < triangles[0]);
            }
            if gpu_depth && case == "masked" {
                assert!(triangles[1] > 0 && triangles[1] < triangles[0]);
            }
            if matches!(case, "open" | "near") || (!gpu_depth && case == "masked") {
                assert_eq!(triangles[0], triangles[1]);
            }
            if matches!(
                case,
                "closed" | "grille" | "edge" | "masked" | "virtual" | "relief"
            ) {
                let prefix = if gpu_depth { "depth-" } else { "" };
                comparison(
                    &rgb(&images[0]),
                    &rgb(&images[1]),
                    &dir.join(format!("{prefix}{case}-{api:?}.png")),
                );
            }
        }
    });
    assert!(!results.is_empty());
}

fn rgb_error(a: &[u8], b: &[u8]) -> f64 {
    a.as_chunks::<3>()
        .0
        .iter()
        .zip(b.as_chunks::<3>().0)
        .map(|(x, y)| f64::from(x.iter().zip(y).map(|(&l, &r)| l.abs_diff(r)).max().unwrap()))
        .sum::<f64>()
        / (a.len() / 3) as f64
}

fn light_checks(dir: &std::path::Path) {
    use knorke_render::{DrawItem, MeshDraw};
    use knorke_render3d::GeometryDetail;
    use knorke_scene3d::light::{PointLight, Sun};
    let cloth = surface(1, 128, |u, v| {
        let wave = (u * 32.).sin() * (v * 18.).sin();
        [u * 4. - 2., 3. + wave * 0.55, 5. - v * 10.]
    });
    let place = Vec3::new(-16., 0., 0.);
    let translated: Vec<_> = cloth
        .vertices()
        .iter()
        .map(|&v| Vertex {
            x: v.x + place.x,
            ..v
        })
        .collect();
    let data = cook(&cloth).unwrap();
    let runs = on_each_backend(|gpu, packs| {
        let api = packs.format().unwrap();
        println!("{:?} {api:?}", gpu.device().adapter());
        let target = target(gpu, 1280, 720);
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let mut scene = Scene3d::new();
        let tex = material(&mut scene);
        let ground = scene
            .meshes
            .insert(surface(2, 1, |u, v| [40. * u - 20., 0., 10. - v * 32.]));
        let original = scene.meshes.insert(Mesh::new(&translated));
        let asset = || Geometry::open(Cursor::new(data.clone())).unwrap();
        let budget = GeometryBudget {
            bytes: 8 * 1024 * 1024,
            loads: 256,
            pixels: 1.,
        };
        let cam = Camera {
            position: Vec3::new(0., 5., 6.),
            pitch: -0.68,
            ..Default::default()
        };
        let view = View::new(&cam, 1280, 720, 0.);
        scene.lights.ambient = (Srgba8::WHITE, 0.12);
        for point in [false, true] {
            let id = r
                .insert_geometry_scene(
                    &mut scene,
                    [asset()],
                    &[GeometryInstance {
                        model: 0,
                        offset: place,
                    }],
                    budget,
                )
                .unwrap();
            let kind = if point { "point" } else { "sun" };
            let mut sum = [0.; 2];
            let mut times = [0.; 3];
            let mut lamp = None;
            for step in 0..12 {
                let t = step as f32 / 11. - 0.5;
                if point {
                    scene.lights.sun = None;
                    let light = PointLight {
                        pos: Vec3::new(-24., 4.7 + t, 2. * t),
                        color: Srgba8::WHITE,
                        strength: 14.,
                        radius: 50.,
                        shadows: true,
                        flicker: 0.,
                        seed: 0,
                        ..Default::default()
                    };
                    if let Some(key) = lamp {
                        assert!(scene.lights.set(key, light));
                    } else {
                        lamp = Some(scene.lights.create(light));
                    }
                } else {
                    scene.lights.sun = Some(Sun {
                        dir: Vec3::new(1., -0.18 + t * 0.07, t * 0.25),
                        color: Srgba8::WHITE,
                        strength: 4.,
                        shadows: true,
                        ..Default::default()
                    });
                }
                let mut images = Vec::new();
                for (mode, h) in [original, id, id].into_iter().enumerate() {
                    let mut draws = list(h, tex);
                    let mut floor = MeshDraw::new(tex, 1., false);
                    floor.cast = false;
                    draws.push(DrawItem::Mesh(ground, floor));
                    let mut f = frame(&scene, &draws, view);
                    f.options.lighting = true;
                    f.options.shadow_half = 24.;
                    f.options.shadow_res = 1024;
                    f.options.point_shadow_res = 512;
                    if mode != 0 {
                        r.set_geometry_detail(
                            id,
                            GeometryDetail {
                                shadow_texels: (mode == 2).then_some(0.5),
                                stable: true,
                            },
                        )
                        .unwrap();
                        r.prefetch_geometry_lit(id, &f).unwrap();
                    }
                    let start = Instant::now();
                    r.prepare(&f, target.texture_ref()).unwrap();
                    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
                    r.record(&mut cmd, target.texture_ref()).unwrap();
                    cmd.submit_and_wait().unwrap();
                    if step > 0 {
                        times[mode] += start.elapsed().as_secs_f64() * 1000. / 11.;
                    }
                    if mode != 0 {
                        assert_eq!(count(gpu, &r, id), 0);
                    }
                    images.push(rgb(&read_texture(gpu, target.texture_ref())));
                    if mode == 2 {
                        r.prepare(&f, target.texture_ref()).unwrap();
                        assert_eq!(r.stats().shadow_maps_rebuilt, 0);
                    }
                }
                for i in 0..2 {
                    sum[i] += rgb_error(&images[0], &images[i + 1]) / 12.;
                }
                if step == 6 {
                    comparison(
                        &images[1],
                        &images[2],
                        &dir.join(format!("shadow-{kind}-{api:?}.png")),
                    );
                }
            }
            println!(
                "{kind} mean_error={sum:.5?} mean_ms={times:.3?} cache={:?}",
                r.residency(id).unwrap()
            );
            assert!(sum[1] < sum[0]);
        }

        // Repeated movement across a split threshold, with a fully resident tree.
        let mesh = wall(128);
        let encoded = cook(&mesh).unwrap();
        let full = scene.meshes.insert(mesh);
        let mut make = || {
            r.insert_geometry(
                &mut scene,
                Geometry::open(Cursor::new(encoded.clone())).unwrap(),
                budget,
            )
            .unwrap()
        };
        let ids = [full, make(), make()];
        r.set_geometry_detail(
            ids[2],
            GeometryDetail {
                stable: true,
                shadow_texels: None,
            },
        )
        .unwrap();
        // Find the first change with the whole wall in view rather than
        // assuming a particular simplifier revision puts one at a fixed depth.
        let mut distance = 12.;
        let mut initial = 0;
        for i in 0..120 {
            let v = super::scene::view(1280, 720, distance, 0.);
            r.prefetch_geometry(ids[1], &v).unwrap();
            draw(gpu, &mut r, &target, &scene, &list(ids[1], tex), v);
            let n = count(gpu, &r, ids[1]);
            if i == 0 {
                initial = n;
            } else if n != initial {
                break;
            }
            distance *= 1.04;
        }
        let mut changes = [0; 2];
        let mut previous = [Vec::new(), Vec::new()];
        let mut errors = [0.; 2];
        for i in 0..40 {
            let z = distance * (1. - 0.08 * (i as f32 * TAU / 8.).cos());
            let view = super::scene::view(1280, 720, z, 0.);
            let mut reference = Vec::new();
            for (mode, h) in ids.into_iter().enumerate() {
                if mode != 0 {
                    r.prefetch_geometry(h, &view).unwrap();
                }
                draw(gpu, &mut r, &target, &scene, &list(h, tex), view);
                let image = rgb(&read_texture(gpu, target.texture_ref()));
                if mode == 0 {
                    reference = image;
                    continue;
                }
                let k = mode - 1;
                errors[k] += rgb_error(&reference, &image) / 40.;
                let selected: Vec<_> = r
                    .geometry_candidates(h)
                    .unwrap()
                    .zip(commands(gpu, &r, h))
                    .filter_map(|((_, _, page), n)| (n > 0).then_some(page))
                    .collect();
                if i > 0 && previous[k] != selected {
                    changes[k] += 1;
                }
                previous[k] = selected;
            }
        }
        println!("motion distance={distance:.3} changed_frames={changes:?} errors={errors:.4?}");
        assert!(changes[1] < changes[0]);
    });
    assert!(!runs.is_empty());
}

fn motion() {
    let encoded = cook(&wall(128)).unwrap();
    let runs = on_each_backend(|gpu, packs| {
        let api = packs.format().unwrap();
        let target = target(gpu, 384, 216);
        for bytes in [8 * 1024 * 1024, 1536 * 1024, 512 * 1024] {
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            let mut scene = Scene3d::new();
            let tex = material(&mut scene);
            let full = scene.meshes.insert(wall(128));
            let mut make = |fade| {
                let h = r
                    .insert_geometry(
                        &mut scene,
                        Geometry::open(Cursor::new(encoded.clone())).unwrap(),
                        GeometryBudget {
                            bytes,
                            loads: 8,
                            pixels: 1.,
                        },
                    )
                    .unwrap();
                r.set_geometry_detail(
                    h,
                    knorke_render3d::GeometryDetail {
                        stable: true,
                        shadow_texels: None,
                    },
                )
                .unwrap();
                r.set_geometry_fade(h, fade).unwrap();
                h
            };
            let ids = [full, make(false), make(true)];
            let mut previous = [Vec::new(), Vec::new()];
            let mut peak = [0f64; 2];
            let mut mae = [0.; 2];
            let mut uploads = 0u64;
            let mut different = 0;
            let mut misses = [0usize; 2];
            for i in 0..96 {
                let t = i as f32 * TAU / 96.;
                let v = view(
                    384,
                    216,
                    6. + 3.5 * t.cos(),
                    if bytes < 2048 * 1024 {
                        5. * (3. * t).sin()
                    } else {
                        0.
                    },
                );
                let mut reference = Vec::new();
                let mut discrete = Vec::new();
                for (j, h) in ids.into_iter().enumerate() {
                    if j != 0 {
                        r.prefetch_geometry(h, &v).unwrap();
                        let info = r.residency(h).unwrap();
                        assert!(info.bytes <= bytes && info.pages <= info.capacity);
                        if j == 2 {
                            uploads += u64::from(info.pending);
                        }
                    }
                    draw(gpu, &mut r, &target, &scene, &list(h, tex), v);
                    let image = rgb(&read_texture(gpu, target.texture_ref()));
                    if j == 0 {
                        reference = image;
                        continue;
                    }
                    let k = j - 1;
                    mae[k] += rgb_error(&reference, &image) / 96.;
                    misses[k] += reference
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .zip(image.as_chunks::<3>().0.iter())
                        .filter(|(a, b)| **a != [0, 0, 0] && **b == [0, 0, 0])
                        .count();
                    let delta: Vec<i16> = image
                        .iter()
                        .zip(&reference)
                        .map(|(&a, &b)| i16::from(a) - i16::from(b))
                        .collect();
                    if i > 0 {
                        let change = delta
                            .iter()
                            .zip(&previous[k])
                            .map(|(&a, &b)| u64::from(a.abs_diff(b)))
                            .sum::<u64>() as f64
                            / delta.len() as f64;
                        peak[k] = peak[k].max(change);
                    }
                    previous[k] = delta;
                    if j == 1 {
                        discrete = image;
                    } else if image != discrete {
                        different += 1;
                    }
                }
            }
            println!(
                "{api:?} bytes={bytes} uploads={uploads} different={different} mae={mae:.5?} peak={peak:.5?} misses={misses:?}"
            );
            let info = r.residency(ids[2]).unwrap();
            println!("{info:?}");
            if bytes < 2048 * 1024 {
                assert!(info.evictions > 0);
            }
            if bytes >= 1536 * 1024 {
                assert!(different > 0);
            }
            assert_eq!(misses, [0, 0]);
        }
    });
    assert!(!runs.is_empty());
}
