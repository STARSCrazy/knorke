//! 3D and 2.5D (top-down with height): drops, stacks, rolling, throws in an arc, explosions.

use knorke_math::{Quat, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::{Axis3, BodyDesc, BodyHandle, D3, Event, Explosion, Settings, Shape3, World};
use knorke_types::{EventQueue, Serial, Tick};

/// 2.5D and the shooter use z as height here; the solver does not care.
const G: Vec3 = Vec3::new(0.0, 0.0, -10.0);

#[derive(Default)]
struct Out {
    queue: EventQueue<Event<D3>>,
    tick: u64,
}

fn run(w: &mut World, ticks: u64, out: &mut Out) {
    for _ in 0..ticks {
        w.step(Tick(out.tick), &Serial, &mut NoProbe, &mut out.queue);
        out.tick += 1;
    }
}

fn ground(w: &mut World) -> BodyHandle<D3> {
    w.insert(
        &BodyDesc::fixed(Shape3::cuboid(Vec3::new(50.0, 50.0, 0.5))).at(Vec3::new(0.0, 0.0, -0.5)),
    )
    .unwrap()
}

#[test]
fn dropped_crate_lands_flat_and_sleeps() {
    let mut w = World::<D3>::new(Settings::new(G));
    ground(&mut w);
    let tilt = Quat::from_axis_angle(Vec3::new(1.0, 1.0, 0.0) * (1.0 / 2f32.sqrt()), 0.3);
    let b = w
        .insert(
            &BodyDesc::dynamic(Shape3::cuboid(Vec3::splat(0.5)))
                .at(Vec3::new(0.0, 0.0, 3.0))
                .rotated(tilt),
        )
        .unwrap();
    let mut out = Out::default();
    run(&mut w, 300, &mut out);
    let body = w.body(b).unwrap();
    assert!(
        (body.position().z - 0.5).abs() < 0.02,
        "{:?}",
        body.position()
    );
    // Lands on a face: the local z axis is (anti)parallel to world z or lies flat.
    let up = body.rotation().rotate(Vec3::new(0.0, 0.0, 1.0));
    let aligned = up.z.abs() > 0.999 || up.z.abs() < 0.01;
    assert!(aligned, "resting on a face, up = {up:?}");
    assert!(body.is_asleep());
}

#[test]
fn stack_of_five_cubes_stands() {
    let mut w = World::<D3>::new(Settings::new(G));
    ground(&mut w);
    let mut cubes = Vec::new();
    for i in 0..5 {
        cubes.push(
            w.insert(
                &BodyDesc::dynamic(Shape3::cuboid(Vec3::splat(0.5))).at(Vec3::new(
                    0.0,
                    0.0,
                    0.5 + i as f32,
                )),
            )
            .unwrap(),
        );
    }
    let mut out = Out::default();
    run(&mut w, 600, &mut out);
    let top = w.body(*cubes.last().unwrap()).unwrap().position();
    assert!(top.x.abs() < 0.02 && top.y.abs() < 0.02, "drift {top:?}");
    assert!((top.z - 4.5).abs() < 0.1, "sink {top:?}");
    assert_eq!(w.awake_count(), 0);
}

#[test]
fn ball_rolls_down_and_on() {
    let mut w = World::<D3>::new(Settings::new(G));
    ground(&mut w);
    let ball = w
        .insert(
            &BodyDesc::dynamic(Shape3::sphere(0.5))
                .at(Vec3::new(0.0, 0.0, 0.5))
                .moving(Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO)
                .damping(0.0, 0.0),
        )
        .unwrap();
    let mut out = Out::default();
    run(&mut w, 60, &mut out);
    let b = w.body(ball).unwrap();
    // Sliding turns into rolling: ω·r ≈ v about the y axis (rolling +x needs ω_y > 0).
    let v = b.linear_velocity().x;
    let w_y = b.angular_velocity().y;
    assert!((w_y * 0.5 - v).abs() < 0.05, "v {v}, ω {w_y}");
    // A solid sphere keeps 5/7 of its speed when sliding becomes rolling.
    assert!((v - 3.0 * 5.0 / 7.0).abs() < 0.1, "v {v}");
}

#[test]
fn stone_thrown_in_an_arc_lands_at_the_ballistic_range() {
    // 2.5D: the yard from above, z is height. Thrown at 45° with 10 m/s, the stone's
    // bottom 0.4 m above the ground.
    let mut w = World::<D3>::new(Settings::new(G));
    ground(&mut w);
    let v0 = 10.0 / 2f32.sqrt();
    let stone = w
        .insert(
            &BodyDesc::dynamic(Shape3::sphere(0.1))
                .at(Vec3::new(0.0, 0.0, 0.5))
                .moving(Vec3::new(v0, 0.0, v0), Vec3::ZERO)
                .material(2.5, 0.8, 0.1)
                .damping(0.0, 0.0),
        )
        .unwrap();
    let mut out = Out::default();
    let mut c = out.queue.cursor_at_end();
    let mut landing = None;
    for _ in 0..180 {
        run(&mut w, 1, &mut out);
        if landing.is_none()
            && let Some(events) = out.queue.read(&mut c).since()
            && let Some(Event::Began { point, speed, .. }) = events.first()
        {
            landing = Some((*point, *speed));
        }
    }
    let (point, speed) = landing.expect("stone lands");
    // Range v_x (v_z + sqrt(v_z² + 2 g h)) / g with h = 0.4; impact speed along the
    // normal = the vertical speed sqrt(v_z² + 2 g h).
    let vz_hit = (v0 * v0 + 2.0 * 10.0 * 0.4f32).sqrt();
    let range = v0 * (v0 + vz_hit) / 10.0;
    assert!(
        (point.x - range).abs() < 0.3,
        "landed at {point:?}, expected {range}"
    );
    assert!(
        (speed - vz_hit).abs() < 0.5,
        "impact {speed}, expected {vz_hit}"
    );
    let end = w.body(stone).unwrap();
    assert!(end.position().x > point.x, "rolls on after landing");
}

#[test]
fn grenade_blows_crates_apart() {
    let mut w = World::<D3>::new(Settings::new(G));
    ground(&mut w);
    let mut crates = Vec::new();
    for (x, y) in [(1.5, 0.0), (-1.5, 0.0), (0.0, 1.5), (0.0, -1.5)] {
        crates.push(
            w.insert(&BodyDesc::dynamic(Shape3::cuboid(Vec3::splat(0.4))).at(Vec3::new(x, y, 0.4)))
                .unwrap(),
        );
    }
    let mut out = Out::default();
    run(&mut w, 120, &mut out);
    assert_eq!(w.awake_count(), 0);
    let n = w.explode(&Explosion::new(Vec3::new(0.0, 0.0, 0.1), 4.0, 15.0));
    assert_eq!(n, 4);
    run(&mut w, 60, &mut out);
    for c in &crates {
        let p = w.body(*c).unwrap().position();
        assert!(Vec3::new(p.x, p.y, 0.0).length() > 2.0, "{p:?}");
    }
}

#[test]
fn capsule_lies_down_and_rests() {
    let mut w = World::<D3>::new(Settings::new(G));
    ground(&mut w);
    let cap = w
        .insert(
            &BodyDesc::dynamic(Shape3::capsule(Axis3::X, 0.5, 0.2))
                .at(Vec3::new(0.0, 0.0, 1.0))
                .rotated(Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 0.2)),
        )
        .unwrap();
    let mut out = Out::default();
    run(&mut w, 300, &mut out);
    let b = w.body(cap).unwrap();
    assert!((b.position().z - 0.2).abs() < 0.02, "{:?}", b.position());
    assert!(b.is_asleep());
}
