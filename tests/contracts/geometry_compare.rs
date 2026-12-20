//! Portable static inputs and the Knorke side of C5.
use super::*;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

fn save(path: &Path, w: u32, h: u32, rgba: bool, data: &[u8]) {
    let mut enc = png::Encoder::new(BufWriter::new(File::create(path).unwrap()), w, h);
    enc.set_color(if rgba {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(data).unwrap();
}

fn export(dir: &Path, items: &[GeometryInstance], route: &[Camera]) {
    save(&dir.join("atlas.png"), 512, 128, true, &atlas());
    for grid in [32, 64] {
        for (i, m) in tessellate(grid).iter().enumerate() {
            let mut out =
                BufWriter::new(File::create(dir.join(format!("grid{grid}-{i}.obj"))).unwrap());
            for v in m.vertices() {
                writeln!(out, "v {} {} {}\nvt {} {}", v.x, v.y, v.z, v.u, 1. - v.v).unwrap();
            }
            for a in (1..=m.vertices().len()).step_by(3) {
                writeln!(out, "f {0}/{0} {1}/{1} {2}/{2}", a, a + 1, a + 2).unwrap();
            }
            out.flush().unwrap();
        }
    }
    let mut out = File::create(dir.join("instances-cm.csv")).unwrap();
    writeln!(out, "index,model,X,Y,Z").unwrap();
    for (i, item) in items.iter().enumerate() {
        let p = item.offset;
        writeln!(
            out,
            "{i},{},{},{},{}",
            item.model,
            -100. * p.z,
            100. * p.x,
            100. * p.y
        )
        .unwrap();
    }
    let mut out = File::create(dir.join("cameras-cm.csv")).unwrap();
    writeln!(
        out,
        "step,X,Y,Z,yaw_deg,pitch_deg,horizontal_fov_deg,near_cm"
    )
    .unwrap();
    for (step, c) in route.iter().enumerate() {
        let p = c.position;
        let fov = 2.
            * ((c.fov_y.to_radians() * 0.5).tan() * 16. / 9.)
                .atan()
                .to_degrees();
        writeln!(
            out,
            "{step},{},{},{},{},{},{fov},{}",
            -100. * p.z,
            100. * p.x,
            100. * p.y,
            c.yaw.to_degrees(),
            c.pitch.to_degrees(),
            View::new(c, 1280, 720, 0.).near * 100.
        )
        .unwrap();
    }
}

pub(super) fn run(
    dir: &Path,
    items: &[GeometryInstance],
    route: &[Camera],
    budget: GeometryBudget,
) {
    export(dir, items, route);
    let runs = on_each_backend(|gpu, packs| {
        let api = packs.format().unwrap();
        println!("{api:?} {:?}", gpu.device().adapter());
        let mut raw =
            BufWriter::new(File::create(dir.join(format!("frames-{api:?}.csv"))).unwrap());
        writeln!(raw,"width,height,instances,grid,texture_lod,step,frame,cpu_ms,wait_inclusive_ms,upload_bytes").unwrap();
        let mut csv = File::create(dir.join(format!("measure-{api:?}.csv"))).unwrap();
        writeln!(csv,"width,height,instances,grid,texture_lod,step,setup_ms,first_ms,cpu_p50_ms,cpu_p95_ms,wait_inclusive_p50_ms,wait_inclusive_p95_ms,pool_bytes,upload_bytes,evictions,triangles,mean_max_rgb").unwrap();
        for (w, h, n, grid, lod) in [
            (1280, 720, 1, 64, true),
            (1280, 720, 100, 64, true),
            (1280, 720, 1000, 64, true),
            (1280, 720, 1000, 32, true),
            (1280, 720, 1000, 64, false),
            (1920, 1080, 1000, 64, true),
            (3840, 2160, 1000, 64, true),
        ] {
            let meshes = tessellate(grid);
            let used = items[..n].iter().map(|i| i.model).max().unwrap() + 1;
            let data: Vec<_> = meshes[..used].iter().map(|m| cook(m).unwrap()).collect();
            let assets = || {
                data.iter()
                    .map(|b| Geometry::open(Cursor::new(b.clone())).unwrap())
            };
            let start = Instant::now();
            let target = target(gpu, w, h);
            let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
            let mut scene = Scene3d::new();
            let tex = material(&mut scene);
            let id = r
                .insert_geometry_scene(&mut scene, assets(), &items[..n], budget)
                .unwrap();
            let draws = list(id, tex);
            let setup = start.elapsed().as_secs_f64() * 1000.;
            let mut samples = Vec::new();
            for (step, c) in route.iter().enumerate() {
                let view = View::new(c, w as usize, h as usize, 0.);
                let mut f = frame(&scene, &draws, view);
                f.options.texture_lod = lod;
                let mut cpu = [0.; 20];
                let mut total = [0.; 20];
                let mut first = 0.;
                let mut upload = 0u64;
                let mut timings = [(0., 0., 0); 30];
                for (i, timing) in timings.iter_mut().enumerate() {
                    let start = Instant::now();
                    r.prefetch_geometry(id, &view).unwrap();
                    let pending = r.residency(id).unwrap().pending;
                    upload += u64::from(pending);
                    r.prepare(&f, target.texture_ref()).unwrap();
                    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
                    r.record(&mut cmd, target.texture_ref()).unwrap();
                    let prep = start.elapsed().as_secs_f64() * 1000.;
                    cmd.submit_and_wait().unwrap();
                    let ms = start.elapsed().as_secs_f64() * 1000.;
                    *timing = (prep, ms, pending);
                    if i == 0 {
                        first = ms;
                    }
                    if i >= 10 {
                        cpu[i - 10] = prep;
                        total[i - 10] = ms;
                    }
                }
                for (i, (prep, ms, pending)) in timings.into_iter().enumerate() {
                    writeln!(
                        raw,
                        "{w},{h},{n},{grid},{lod},{step},{i},{prep:.6},{ms:.6},{pending}"
                    )
                    .unwrap();
                }
                cpu.sort_by(f64::total_cmp);
                total.sort_by(f64::total_cmp);
                let info = r.residency(id).unwrap();
                assert!(info.bytes <= budget.bytes);
                let tris = commands(gpu, &r, id).iter().map(|v| v / 3).sum::<u32>();
                let row = format!(
                    "{w},{h},{n},{grid},{lod},{step},{setup:.5},{first:.5},{:.5},{:.5},{:.5},{:.5},{},{upload},{},{tris}",
                    (cpu[9] + cpu[10]) / 2.,
                    cpu[18],
                    (total[9] + total[10]) / 2.,
                    total[18],
                    info.bytes,
                    info.evictions
                );
                samples.push((view, row, rgb(&read_texture(gpu, target.texture_ref()))));
            }
            let full = r
                .insert_geometry_scene(
                    &mut scene,
                    assets(),
                    &items[..n],
                    GeometryBudget {
                        bytes: u32::MAX,
                        loads: 1000,
                        pixels: 0.,
                    },
                )
                .unwrap();
            let original = list(full, tex);
            for (step, (view, row, image)) in samples.into_iter().enumerate() {
                r.prefetch_geometry(full, &view).unwrap();
                assert_eq!(r.residency(full).unwrap().deferred, 0);
                let mut f = frame(&scene, &original, view);
                f.options.texture_lod = lod;
                r.prepare(&f, target.texture_ref()).unwrap();
                let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
                r.record(&mut cmd, target.texture_ref()).unwrap();
                cmd.submit_and_wait().unwrap();
                let reference = rgb(&read_texture(gpu, target.texture_ref()));
                assert_eq!(reference.len(), (w * h * 3) as usize);
                assert_eq!(image.len(), reference.len());
                writeln!(csv, "{row},{:.6}", rgb_error(&reference, &image)).unwrap();
                if n == 1000 && grid == 64 && lod {
                    for (kind, data) in [("full", &reference), ("stream", &image)] {
                        save(
                            &dir.join(format!("{api:?}-{h}-{step}-{kind}.png")),
                            w,
                            h,
                            false,
                            data,
                        );
                    }
                }
            }
            println!("{api:?} {w}x{h} n={n} grid={grid} lod={lod}");
        }
        raw.flush().unwrap();
    });
    assert!(!runs.is_empty());
}
