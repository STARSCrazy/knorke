//! Compare the original renderer and GPU-selected geometry on identical camera paths.
#![allow(clippy::disallowed_methods)]
#[path = "../geometry_scene.rs"]
mod scene;
use knorke_gpu::test_support::{half_to_f32, read_texture};
use knorke_math::linear_to_srgb;
use scene::*;
use std::time::Instant;

fn rgb(data: &[u8]) -> Vec<u8> {
    static TABLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        (0..=u16::MAX)
            .map(|h| (linear_to_srgb(half_to_f32(h)).clamp(0., 1.) * 255.).round() as u8)
            .collect()
    });
    data.as_chunks::<8>()
        .0
        .iter()
        .flat_map(|p| {
            p[..6]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| table[usize::from(u16::from_le_bytes([c[0], c[1]]))])
        })
        .collect()
}

fn comparison(a: &[u8], b: &[u8], path: &std::path::Path) {
    let mut total = 0u64;
    let mut pixels = 0usize;
    let mut coverage = 0usize;
    let mut out = Vec::new();
    for (x, y) in a
        .as_chunks::<3840>()
        .0
        .iter()
        .zip(b.as_chunks::<3840>().0.iter())
    {
        out.extend_from_slice(x);
        out.extend_from_slice(y);
        for (u, v) in x.as_chunks::<3>().0.iter().zip(y.as_chunks::<3>().0.iter()) {
            let diff = u.iter().zip(v).map(|(&l, &r)| l.abs_diff(r)).max().unwrap();
            if *u != [0, 0, 0] || *v != [0, 0, 0] {
                coverage += 1;
                total += u64::from(diff);
                pixels += usize::from(diff > 16);
            }
        }
    }
    println!(
        "covered={coverage} mean_max_rgb={:.2} over16={:.2}%",
        total as f64 / coverage as f64,
        100. * pixels as f64 / coverage as f64
    );
    let mut encoder = png::Encoder::new(std::fs::File::create(path).unwrap(), 2560, 720);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&out)
        .unwrap();
}

#[path = "../courtyard.rs"]
mod courtyard;
fn main() {
    if std::env::var_os("KNORKE_COURTYARD").is_some() {
        return courtyard::run();
    }
    let n = std::env::var("KNORKE_WALL")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1024);
    let mesh = wall(n);
    let bytes = cook(&mesh).unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/geometry");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("wall-{n}.knvg"));
    std::fs::write(&file, &bytes).unwrap();
    println!(
        "triangles={} raw={} compressed={}",
        mesh.triangle_count(),
        mesh.vertices().len() * 20,
        bytes.len()
    );
    drop(bytes);
    on_each_backend(|gpu, packs| {
        let adapter = gpu.device().adapter();
        println!("{adapter:?}, {:?}", packs.format().unwrap());
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let mut scene = Scene3d::new();
        let target = target(gpu, 1280, 720);
        let full = scene.meshes.insert(mesh.clone());
        let geo = Geometry::open(std::fs::File::open(&file).unwrap()).unwrap();
        let bytes = std::env::var("KNORKE_GEOMETRY_MIB").map_or_else(
            |_| geo.page_bytes() * 127,
            |value| {
                value
                    .parse::<u32>()
                    .ok()
                    .and_then(|v| v.checked_mul(1 << 20))
                    .expect("KNORKE_GEOMETRY_MIB must fit a 32-bit byte count")
            },
        );
        let budget = GeometryBudget {
            bytes,
            loads: 8,
            pixels: 0.6,
        };
        println!(
            "budget={budget:?}, pages={}, root={}",
            geo.pages(),
            geo.proxy().triangle_count()
        );
        let streamed = r.insert_geometry(&mut scene, geo, budget).unwrap();
        // Host-side bounded handoff. No GPU objects cross the thread boundary.
        // The renderer never waits on the worker on the frame path.
        let (send, work) = std::sync::mpsc::sync_channel::<(
            Box<knorke_render3d::GeometryLoader>,
            knorke_render::camera::View,
        )>(1);
        let (done, receive) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            for (mut loader, view) in work {
                loader.prefetch(&view).unwrap();
                done.send(loader).unwrap();
            }
        });
        let tex = material(&mut scene);
        let mut first = Vec::new();
        for distance in [64., 4., 16., 64.] {
            let mut reference = Vec::new();
            for id in [full, streamed] {
                let list = list(id, tex);
                let mut times = Vec::new();
                let mut uploads = 0;
                for i in 0..110 {
                    let view = view(1280, 720, distance, ((i as f32) * 0.07).sin() * 1.5);
                    let start = Instant::now();
                    if id == streamed
                        && let Ok(loader) = receive.try_recv()
                    {
                        r.return_geometry_loader(id, loader).unwrap();
                    }
                    let prep = start.elapsed();
                    if id == streamed {
                        uploads += r.residency(id).unwrap().pending as u64;
                    }
                    let start = Instant::now();
                    draw(gpu, &mut r, &target, &scene, &list, view);
                    if id == streamed
                        && let Some(loader) = r.take_geometry_loader(id)
                    {
                        send.try_send((loader, view)).unwrap();
                    }
                    let t = (prep + start.elapsed()).as_secs_f64() * 1000.;
                    if i >= 10 {
                        times.push(t);
                    }
                    if id == streamed && first.len() < 10 {
                        first.push(t);
                    }
                }
                times.sort_by(f64::total_cmp);
                let triangles = if id == full {
                    mesh.triangle_count()
                } else {
                    count(gpu, &r, id)
                };
                println!(
                    "z={distance}, virtual={}, median={:.3}ms p95={:.3}ms last_triangles={triangles} uploads={uploads}",
                    id == streamed,
                    times[49],
                    times[94]
                );
                let image = rgb(&read_texture(gpu, target.texture_ref()));
                if id == streamed {
                    println!("cache {:?}", r.residency(id).unwrap());
                }
                if id == full {
                    reference = image;
                } else {
                    comparison(
                        &reference,
                        &image,
                        &dir.join(format!(
                            "wall-{n}-{distance}-{:?}.png",
                            packs.format().unwrap()
                        )),
                    );
                }
            }
        }
        println!("first virtual frames (ms) {first:.3?}");
        drop(send);
        worker.join().unwrap();
    });
}
