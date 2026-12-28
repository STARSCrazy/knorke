//! Real GPU draws, page pressure, revision invalidation and warm-frame contract.
#![cfg(feature = "virtual-geometry")]
#![allow(clippy::disallowed_methods)]
#[path = "../geometry_scene.rs"]
mod scene;
use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_gpu::test_support::{half_to_f32, read_texture};
use knorke_gpu::{CommandBuffer, Gpu, Texture};
use knorke_render::{DrawList, camera::View};
use knorke_render3d::{Frame3d, Inspect, Memory3d, Options3d};
use scene::*;
use std::io::Cursor;

#[global_allocator]
static GLOBAL: Counting = Counting;

fn occupied(px: &[u8; 8]) -> bool {
    px[..6].iter().any(|&v| v != 0)
}

/// The picture of `Inspect::Geometry`.
fn levels<'d>(
    gpu: Gpu<'d>,
    r: &mut Renderer3d<'d>,
    target: &Texture<'d>,
    scene: &Scene3d,
    list: &DrawList,
    view: View,
) -> Vec<u8> {
    let frame = Frame3d {
        scene,
        list,
        view,
        time: 0.,
        options: Options3d {
            inspect: Some(Inspect::Geometry),
            ..Default::default()
        },
        palette: None,
    };
    r.prepare(&frame, target.texture_ref()).unwrap();
    let mut cmd = CommandBuffer::acquire(gpu.device()).unwrap();
    r.record(&mut cmd, target.texture_ref()).unwrap();
    cmd.submit_and_wait().unwrap();
    read_texture(gpu, target.texture_ref())
}

#[test]
fn gpu_selection_streaming_and_baseline() {
    let mesh = wall(128);
    let bytes = cook(&mesh).unwrap();
    let results = on_each_backend(|gpu, packs| {
        let mut r = Renderer3d::new(gpu, packs.clone()).unwrap();
        let mut scene = Scene3d::new();
        let target = target(gpu, 384, 216);
        let full = scene.meshes.insert(mesh.clone());
        let tex = material(&mut scene);
        let original = list(full, tex);
        let near = view(384, 216, 12., 0.);
        draw(gpu, &mut r, &target, &scene, &original, near);
        let reference = read_texture(gpu, target.texture_ref());
        assert!(
            reference
                .as_chunks::<8>()
                .0
                .iter()
                .filter(|p| occupied(p))
                .count()
                > 30000
        );
        let open = || Geometry::open(Cursor::new(bytes.clone())).unwrap();
        let geo = open();
        let stride = geo.page_bytes();
        let pages = geo.pages() as u32;
        let root = geo.proxy().triangle_count();
        let budget = GeometryBudget {
            bytes: stride * pages,
            loads: pages,
            pixels: 0.,
        };
        assert!(
            r.insert_geometry(&mut scene, open(), GeometryBudget { bytes: 0, ..budget })
                .is_err()
        );
        let id = r.insert_geometry(&mut scene, geo, budget).unwrap();
        let exact = list(id, tex);
        r.prefetch_geometry(id, &near).unwrap();
        draw(gpu, &mut r, &target, &scene, &exact, near);
        assert_eq!(count(gpu, &r, id), mesh.triangle_count());
        let picture = read_texture(gpu, target.texture_ref());
        let diff = reference
            .as_chunks::<8>()
            .0
            .iter()
            .zip(picture.as_chunks::<8>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(diff, 0, "original triangles changed");
        assert_eq!(r.residency(id).unwrap().pending, 0);
        // `Inspect::Geometry`: the finest pages are red, the coarsest is blue
        for (pixels, full, none) in [(0., 0, 2), (1e6, 2, 0)] {
            // what `memory` lists and what exists grow by the same
            let unlisted = |r: &Renderer3d<'_>| {
                // the pages' transfer buffer has none on the GPU beside it
                let objects = |m: &Memory3d| i64::from(m.bytes > 0) + i64::from(m.staging > 0);
                i64::from(gpu.counter().live()) - r.memory().iter().map(objects).sum::<i64>()
            };
            let before = unlisted(&r);
            let shown = r
                .insert_geometry(&mut scene, open(), GeometryBudget { pixels, ..budget })
                .unwrap();
            assert_eq!(unlisted(&r), before);
            let draws = list(shown, tex);
            r.prefetch_geometry(shown, &near).unwrap();
            let levels = levels(gpu, &mut r, &target, &scene, &draws, near);
            let (mut seen, mut right) = (0, 0);
            for px in levels.as_chunks::<8>().0.iter().filter(|p| occupied(p)) {
                let c = |i: usize| half_to_f32(u16::from_le_bytes([px[2 * i], px[2 * i + 1]]));
                seen += 1;
                right += usize::from(c(full) >= 0.59 && c(none) == 0.);
            }
            assert!(
                seen > 30000 && right == seen,
                "{right} of {seen} at {pixels}"
            );
        }
        let away = view(384, 216, -2., 0.);
        draw(gpu, &mut r, &target, &scene, &exact, away);
        assert_eq!(count(gpu, &r, id), 0);
        let live = gpu.counter().live();
        let start = allocations();
        for x in [0., 1., -0.8] {
            let v = view(384, 216, 12., x);
            r.prefetch_geometry(id, &v).unwrap();
            draw(gpu, &mut r, &target, &scene, &exact, v);
        }
        assert_eq!(allocations() - start, 0);
        assert_eq!(gpu.counter().live(), live);
        // Both cuts cover the same wall. A transition must actually mix
        // samples and must restore discrete selection when disabled.
        let blended = r
            .insert_geometry(
                &mut scene,
                open(),
                GeometryBudget {
                    pixels: 1.,
                    ..budget
                },
            )
            .unwrap();
        let transition = list(blended, tex);
        let mut changed = false;
        for i in 0..32 {
            let v = view(384, 216, 3. + i as f32 * 0.2, 0.);
            r.prefetch_geometry(blended, &v).unwrap();
            draw(gpu, &mut r, &target, &scene, &transition, v);
            let before = read_texture(gpu, target.texture_ref());
            r.set_geometry_fade(blended, true).unwrap();
            let start = allocations();
            draw(gpu, &mut r, &target, &scene, &transition, v);
            assert_eq!(allocations() - start, 0);
            let after = read_texture(gpu, target.texture_ref());
            assert!(
                before
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .zip(after.as_chunks::<8>().0)
                    .all(|(a, b)| occupied(a) == occupied(b))
            );
            let shown = levels(gpu, &mut r, &target, &scene, &transition, v);
            r.set_geometry_fade(blended, false).unwrap();
            if before != after {
                changed = true;
                // only one of the two levels shows: whole pages, no pixels strewn over them
                let strewn = |row: &[[u8; 8]]| {
                    let odd = |p: &&[[u8; 8]]| p[0] == p[2] && p[1] != p[0];
                    row.windows(3).filter(odd).count()
                };
                let rows = shown.as_chunks::<8>().0.chunks(384);
                let strewn: usize = rows.map(strewn).sum();
                assert_eq!(strewn, 0);
                draw(gpu, &mut r, &target, &scene, &transition, v);
                assert_eq!(before, read_texture(gpu, target.texture_ref()));
                break;
            }
        }
        assert!(changed);
        // Deliberately allow an incomplete sibling pair for one frame.
        let small = r
            .insert_geometry(
                &mut scene,
                open(),
                GeometryBudget {
                    bytes: stride * 9,
                    loads: 1,
                    pixels: 0.,
                },
            )
            .unwrap();
        let partial = list(small, tex);
        for i in 0..28 {
            let x = if i < 10 {
                -4.
            } else if i < 20 {
                4.
            } else {
                -4.
            };
            let mut v = view(384, 216, 2., x);
            v.cx += 30.;
            v.tan_l += 30. / v.focal;
            v.tan_r -= 30. / v.focal;
            r.prefetch_geometry(small, &v).unwrap();
            draw(gpu, &mut r, &target, &scene, &partial, v);
            let info = r.residency(small).unwrap();
            assert!(info.pages <= info.capacity && info.bytes <= stride * 9);
            if i == 0 {
                assert_eq!(count(gpu, &r, small), root);
            }
            let image = read_texture(gpu, target.texture_ref());
            let missing = image
                .as_chunks::<8>()
                .0
                .iter()
                .filter(|p| !occupied(p))
                .count();
            assert_eq!(missing, 0, "hole while streaming at frame {i}");
        }
        let dynamic = r
            .insert_geometry(
                &mut scene,
                open(),
                GeometryBudget {
                    pixels: 0.5,
                    ..budget
                },
            )
            .unwrap();
        let lod = list(dynamic, tex);
        let close = view(384, 216, 2., 0.);
        assert!(r.take_geometry_loader(dynamic).is_none());
        draw(gpu, &mut r, &target, &scene, &lod, close);
        let mut loader = r.take_geometry_loader(dynamic).unwrap();
        assert!(r.take_geometry_loader(dynamic).is_none());
        let job = std::thread::spawn(move || {
            loader.prefetch(&close).unwrap();
            loader
        });
        draw(gpu, &mut r, &target, &scene, &lod, close);
        assert_eq!(count(gpu, &r, dynamic), root);
        let loader = r
            .return_geometry_loader(id, job.join().unwrap())
            .unwrap_err();
        r.return_geometry_loader(dynamic, loader).unwrap();
        draw(gpu, &mut r, &target, &scene, &lod, close);
        let detail = count(gpu, &r, dynamic);
        // The entire LOD change happens on the GPU without a prefetch call.
        draw(gpu, &mut r, &target, &scene, &lod, view(384, 216, 500., 0.));
        let distant = count(gpu, &r, dynamic);
        println!("root={root}, near={detail}, far={distant}");
        assert!(distant > 0 && distant < detail);
        // Compare coverage through a sequence of actual LOD changes. Geometry
        // differences may change the light, but must not open the opaque wall.
        let mut last = 0;
        let mut changes = 0;
        for z in [3., 5., 8., 12., 16., 22., 30., 48., 72., 120., 180., 250.] {
            let v = view(384, 216, z, 0.);
            r.prefetch_geometry(dynamic, &v).unwrap();
            draw(gpu, &mut r, &target, &scene, &lod, v);
            let a = read_texture(gpu, target.texture_ref());
            let triangles = count(gpu, &r, dynamic);
            changes += usize::from(last != 0 && triangles != last);
            last = triangles;
            draw(gpu, &mut r, &target, &scene, &original, v);
            let b = read_texture(gpu, target.texture_ref());
            let mismatch = a
                .as_chunks::<8>()
                .0
                .iter()
                .zip(b.as_chunks::<8>().0)
                .filter(|(p, q)| occupied(p) != occupied(q))
                .count();
            assert_eq!(mismatch, 0, "LOD silhouette at z={z}");
        }
        assert!(changes >= 2);
        // Full-detail comparison with the whole tree resident, including
        // shifted projection, an oblique angle and an intersection with near.
        let mut duplicate = exact.clone();
        duplicate.push(exact.items()[0]);
        for (z, yaw) in [(0.08, 0.1), (2., 0.45), (9., -0.2), (12., 0.)] {
            let v = knorke_render::camera::View::new(
                &knorke_render::Camera {
                    position: knorke_render::Vec3::new(0., 0., z),
                    yaw,
                    shift_x: 0.14,
                    shift_y: -0.08,
                    ..Default::default()
                },
                384,
                216,
                0.,
            );
            draw(gpu, &mut r, &target, &scene, &original, v);
            let a = read_texture(gpu, target.texture_ref());
            draw(gpu, &mut r, &target, &scene, &duplicate, v);
            let b = read_texture(gpu, target.texture_ref());
            assert!(a == b, "exact geometry coverage changed at depth {z}");
        }
        scene
            .meshes
            .get_mut(id)
            .unwrap()
            .set_vertices(mesh.vertices());
        draw(gpu, &mut r, &target, &scene, &exact, near);
        assert!(r.residency(id).is_none());
        scene.meshes.remove(small);
        let replacement = scene.meshes.insert(mesh.clone());
        draw(gpu, &mut r, &target, &scene, &list(replacement, tex), near);
        assert!(r.residency(small).is_none() && r.residency(replacement).is_none());
        // A much larger root than the regular detail pages. With the old fixed
        // stride this budget admitted just 32 pages. Exercise wrap-around while
        // the pinned upper levels still have to connect the visible branches.
        let varied = Geometry::open(Cursor::new(cook(&wall(256)).unwrap())).unwrap();
        let bytes = varied.page_bytes() * 32;
        let mixed = r
            .insert_geometry(
                &mut scene,
                varied,
                GeometryBudget {
                    bytes,
                    loads: 5,
                    pixels: 0.,
                },
            )
            .unwrap();
        let list = list(mixed, tex);
        let mut peak = 0;
        for i in 0..60 {
            let x = if (20..40).contains(&i) { 4. } else { -4. };
            let v = view(384, 216, 3., x);
            r.prefetch_geometry(mixed, &v).unwrap();
            draw(gpu, &mut r, &target, &scene, &list, v);
            let info = r.residency(mixed).unwrap();
            peak = peak.max(info.pages);
            assert!(info.bytes <= bytes && info.pages <= info.capacity);
            let image = read_texture(gpu, target.texture_ref());
            assert!(
                image.as_chunks::<8>().0.iter().all(occupied),
                "missing coverage on frame {i}"
            );
        }
        assert!(peak > 48, "only {peak} pages used");
        let v = view(384, 216, 3., -4.);
        let start = allocations();
        for _ in 0..4 {
            r.prefetch_geometry(mixed, &v).unwrap();
            assert_eq!(r.residency(mixed).unwrap().pending, 0);
            draw(gpu, &mut r, &target, &scene, &list, v);
        }
        assert_eq!(allocations() - start, 0);
        // Identical placement costs no extra pages. The far copy should use
        // a coarser cut, and a second model must keep its own root.
        use knorke_render::Vec3;
        use knorke_render3d::GeometryInstance;
        let placements = [
            GeometryInstance {
                model: 0,
                offset: Vec3::new(0., 0., 0.),
            },
            GeometryInstance {
                model: 0,
                offset: Vec3::new(0., 0., -2000.),
            },
            GeometryInstance {
                model: 1,
                offset: Vec3::new(0., 0., 20.),
            },
        ];
        let group_budget = GeometryBudget {
            pixels: 0.5,
            ..budget
        };
        let roots = root as u32 * 96 * 2;
        assert!(
            r.insert_geometry_scene(
                &mut scene,
                [open(), open()],
                &placements,
                GeometryBudget {
                    bytes: roots - 1,
                    ..group_budget
                }
            )
            .is_err()
        );
        let group = r
            .insert_geometry_scene(&mut scene, [open(), open()], &placements, group_budget)
            .unwrap();
        let draws = scene::list(group, tex);
        r.prefetch_geometry(group, &near).unwrap();
        draw(gpu, &mut r, &target, &scene, &draws, near);
        assert_eq!(r.stats().mesh_uploads, 0);
        let info = r.residency(group).unwrap();
        assert!(info.pages <= pages + 1 && info.bytes <= group_budget.bytes);
        let commands = commands(gpu, &r, group);
        let n = (commands.len() - 1) / 2;
        assert_eq!(commands[2 * n], 0);
        assert!(commands[..n].iter().sum::<u32>() > commands[n..2 * n].iter().sum::<u32>());
        assert_eq!(commands[n], root as u32 * 3);
        let candidates: Vec<_> = r.geometry_candidates(group).unwrap().collect();
        for i in 0..n {
            assert_eq!(candidates[i].2, candidates[n + i].2);
        }
        let start = allocations();
        r.prefetch_geometry(group, &near).unwrap();
        draw(gpu, &mut r, &target, &scene, &draws, near);
        assert_eq!(allocations() - start, 0);
        let tiny = r
            .insert_geometry_scene(
                &mut scene,
                [open(), open()],
                &placements,
                GeometryBudget {
                    bytes: roots,
                    ..group_budget
                },
            )
            .unwrap();
        let tiny_draws = scene::list(tiny, tex);
        // Jump between the two panels. A missing translation or a wrong command
        // range leaves the screen uncovered at the second camera position.
        for z in [3., 23., 3.] {
            let camera = view(384, 216, z, 0.);
            r.prefetch_geometry(tiny, &camera).unwrap();
            draw(gpu, &mut r, &target, &scene, &tiny_draws, camera);
            let info = r.residency(tiny).unwrap();
            assert_eq!(info.pages, 2);
            assert_eq!(info.bytes, roots);
            assert!(info.deferred > 0);
            assert!(
                read_texture(gpu, target.texture_ref())
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .all(occupied)
            );
        }
        // The two visible copies must reappear in the very first open frame.
        let mut panel = wall(1).vertices().to_vec();
        for v in &mut panel {
            v.z = 8.;
        }
        let door = scene.meshes.insert(knorke_render::Mesh::new(&panel));
        let mut closed = scene::list(group, tex);
        closed.push(knorke_render::DrawItem::Mesh(
            door,
            knorke_render::MeshDraw::new(tex, 1., false),
        ));
        for shut in [true, false, true, false] {
            let shown = if shut { &closed } else { &draws };
            draw(gpu, &mut r, &target, &scene, shown, near);
            let baseline = read_texture(gpu, target.texture_ref());
            let before = count(gpu, &r, group);
            assert!(before > 0);
            let frame = knorke_render3d::Frame3d {
                scene: &scene,
                list: shown,
                view: near,
                time: 0.,
                palette: None,
                options: knorke_render3d::Options3d {
                    sun_dir: [0.6, 0., -0.8],
                    sun_strength: 0.65,
                    ..Default::default()
                },
            };
            for i in 0..2 {
                let start = allocations();
                r.prepare_occluded(&frame, target.texture_ref()).unwrap();
                let mut cb = knorke_gpu::CommandBuffer::acquire(gpu.device()).unwrap();
                r.record(&mut cb, target.texture_ref()).unwrap();
                cb.submit_and_wait().unwrap();
                if i == 1 {
                    assert_eq!(allocations() - start, 0);
                }
            }
            assert_eq!(count(gpu, &r, group), if shut { 0 } else { before });
            assert!(read_texture(gpu, target.texture_ref()) == baseline);
        }
        // The odd dimensions put the central pixel on four tile boundaries.
        // Leave a slit just over one pixel wide. A reduction that skips any
        // samples can incorrectly cull the geometry behind it.
        let odd = scene::target(gpu, 385, 217);
        let camera = view(385, 217, 12., 0.);
        let mut halves = Vec::new();
        for sign in [-1., 1.] {
            for &v in &panel {
                let mut p = v;
                p.x = sign * if v.x < 0. { 0.012 } else { 8. };
                halves.push(p);
            }
        }
        let slit = scene.meshes.insert(knorke_render::Mesh::new(&halves));
        for blocker in [Some(door), Some(slit), None, Some(door), None] {
            let mut shown = knorke_render::DrawList::new();
            for mesh in blocker.into_iter().chain([group]) {
                shown.push(knorke_render::DrawItem::Mesh(
                    mesh,
                    knorke_render::MeshDraw::new(tex, 1., false),
                ));
            }
            draw(gpu, &mut r, &odd, &scene, &shown, camera);
            let baseline = read_texture(gpu, odd.texture_ref());
            let frame = knorke_render3d::Frame3d {
                scene: &scene,
                list: &shown,
                view: camera,
                time: 0.,
                palette: None,
                options: knorke_render3d::Options3d {
                    sun_dir: [0.6, 0., -0.8],
                    sun_strength: 0.65,
                    ..Default::default()
                },
            };
            for i in 0..2 {
                let start = allocations();
                r.prepare_depth_occluded(&frame, odd.texture_ref()).unwrap();
                let mut cb = knorke_gpu::CommandBuffer::acquire(gpu.device()).unwrap();
                r.record(&mut cb, odd.texture_ref()).unwrap();
                cb.submit_and_wait().unwrap();
                if i == 1 {
                    assert_eq!(allocations() - start, 0);
                }
                assert!(read_texture(gpu, odd.texture_ref()) == baseline);
                assert_eq!(count(gpu, &r, group) == 0, blocker == Some(door));
            }
        }
        // An off-screen caster must not steal even one of the visible model's
        // four spare slots. Compare identical pools, including the first load.
        scene.lights.sun = Some(knorke_scene3d::light::Sun {
            dir: Vec3::new(0.1, -0.5, -1.),
            color: knorke_math::Srgba8::WHITE,
            strength: 1.,
            shadows: true,
            ..Default::default()
        });
        let mut totals = [0; 2];
        for (lit, total) in totals.iter_mut().enumerate() {
            let limit = GeometryBudget {
                bytes: roots + 4 * stride,
                loads: 2,
                pixels: 0.,
            };
            let h = r
                .insert_geometry_scene(&mut scene, [open(), open()], &placements, limit)
                .unwrap();
            let shown = scene::list(h, tex);
            let f = knorke_render3d::Frame3d {
                scene: &scene,
                list: &shown,
                view: near,
                time: 0.,
                palette: None,
                options: knorke_render3d::Options3d {
                    lighting: true,
                    ..Default::default()
                },
            };
            r.set_geometry_detail(
                h,
                knorke_render3d::GeometryDetail {
                    shadow_texels: Some(0.),
                    stable: true,
                },
            )
            .unwrap();
            for i in 0..5 {
                let start = allocations();
                if lit == 1 {
                    r.prefetch_geometry_lit(h, &f).unwrap();
                } else {
                    r.prefetch_geometry(h, &near).unwrap();
                }
                r.prepare(&f, target.texture_ref()).unwrap();
                assert_eq!(r.stats().mesh_uploads, 0);
                let mut cb = knorke_gpu::CommandBuffer::acquire(gpu.device()).unwrap();
                r.record(&mut cb, target.texture_ref()).unwrap();
                cb.submit_and_wait().unwrap();
                if i == 4 {
                    assert_eq!(allocations() - start, 0);
                    assert_eq!(r.stats().shadow_maps_rebuilt, 0);
                }
                let info = r.residency(h).unwrap();
                assert!(info.bytes <= limit.bytes);
                if i < 2 {
                    assert_eq!(r.stats().shadow_maps_rebuilt, 1);
                }
            }
            *total = count(gpu, &r, h);
        }
        assert_eq!(totals[0], totals[1]);
        assert!(totals[0] > 2 * root);
        (detail, distant)
    });
    if results.len() == 2 {
        assert_eq!(results[0], results[1]);
    }
}
