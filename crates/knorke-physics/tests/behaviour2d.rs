//! What a game expects from 2D physics: things fall and rest, stacks stand, throws do not
//! tunnel, explosions scatter, bounces and top-down sliding behave.

use knorke_math::{Rot2, Vec2};
use knorke_observe::NoProbe;
use knorke_physics::{BodyDesc, BodyHandle, D2, Event, Explosion, Settings, Shape2, World};
use knorke_types::{EventQueue, Serial, Tick};

const G: Vec2 = Vec2::new(0.0, -10.0);

fn ground(w: &mut World<D2>) -> BodyHandle<D2> {
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(50.0, 0.5))).at(Vec2::new(0.0, -0.5)))
        .unwrap()
}

/// Events plus the next tick, so successive runs continue the clock.
#[derive(Default)]
struct Out {
    queue: EventQueue<Event<D2>>,
    tick: u64,
}

fn run(w: &mut World<D2>, ticks: u64, out: &mut Out) {
    for _ in 0..ticks {
        w.step(Tick(out.tick), &Serial, &mut NoProbe, &mut out.queue);
        out.tick += 1;
    }
}

#[test]
fn dropped_box_lands_rests_and_sleeps() {
    let mut w = World::<D2>::new(Settings::new(G));
    ground(&mut w);
    let b = w
        .insert(&BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.5))).at(Vec2::new(0.0, 4.0)))
        .unwrap();
    let mut ev = Out::default();
    let mut c = ev.queue.cursor_at_end();
    run(&mut w, 240, &mut ev);
    let body = w.body(b).unwrap();
    assert!(
        (body.position().y - 0.5).abs() < 0.02,
        "{:?}",
        body.position()
    );
    assert!(body.position().x.abs() < 1e-3);
    assert!(body.is_asleep(), "should sleep after 4 s at rest");
    // One landing, reported with roughly the fall speed sqrt(2 g h) = sqrt(70) ≈ 8.4.
    let began: Vec<_> = ev
        .queue
        .read(&mut c)
        .since()
        .unwrap_or(&[])
        .iter()
        .filter_map(|e| match e {
            Event::Began { speed, .. } => Some(*speed),
            _ => None,
        })
        .collect();
    assert_eq!(began.len(), 1, "{began:?}");
    assert!((began[0] - 8.37).abs() < 0.6, "{began:?}");
}

#[test]
fn stack_of_ten_boxes_stands() {
    let mut w = World::<D2>::new(Settings::new(G));
    ground(&mut w);
    let mut boxes = Vec::new();
    for i in 0..10 {
        boxes.push(
            w.insert(
                &BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.5)))
                    .at(Vec2::new(0.0, 0.5 + i as f32 * 1.0)),
            )
            .unwrap(),
        );
    }
    let mut ev = Out::default();
    run(&mut w, 600, &mut ev);
    let top = w.body(*boxes.last().unwrap()).unwrap();
    assert!(top.position().x.abs() < 0.02, "drift {:?}", top.position());
    assert!(
        (top.position().y - 9.5).abs() < 0.1,
        "sink {:?}",
        top.position()
    );
    assert_eq!(w.awake_count(), 0, "stack should fall asleep");
}

#[test]
fn fast_throw_does_not_tunnel_through_a_thin_wall() {
    let mut w = World::<D2>::new(Settings::new(Vec2::ZERO));
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.05, 5.0))).at(Vec2::new(5.0, 0.0)))
        .unwrap();
    // 120 m/s: 2 m per tick, the wall is 0.1 m thick.
    let ball = w
        .insert(
            &BodyDesc::dynamic(Shape2::circle(0.1))
                .at(Vec2::new(0.0, 0.0))
                .moving(Vec2::new(120.0, 0.0), 0.0),
        )
        .unwrap();
    let mut ev = Out::default();
    run(&mut w, 30, &mut ev);
    let p = w.body(ball).unwrap().position();
    assert!(p.x < 4.95, "tunnelled to {p:?}");
}

#[test]
fn explosion_scatters_a_stack_and_spins_boxes() {
    let mut w = World::<D2>::new(Settings::new(G));
    ground(&mut w);
    let mut boxes = Vec::new();
    for i in 0..6 {
        boxes.push(
            w.insert(
                &BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.5)))
                    .at(Vec2::new(1.0, 0.5 + i as f32)),
            )
            .unwrap(),
        );
    }
    let mut ev = Out::default();
    run(&mut w, 300, &mut ev);
    assert_eq!(w.awake_count(), 0);
    let hit = w.explode(&Explosion::new(Vec2::new(0.0, 1.0), 6.0, 20.0));
    assert_eq!(hit, 6);
    assert_eq!(w.awake_count(), 6);
    let spin = w.body(boxes[3]).unwrap().angular_velocity();
    assert!(spin.abs() > 0.1, "a box hit off-centre should spin: {spin}");
    run(&mut w, 120, &mut ev);
    for b in &boxes {
        assert!(
            w.body(*b).unwrap().position().x > 1.5,
            "pushed away from the blast"
        );
    }
}

#[test]
fn bouncy_ball_bounces_back_up() {
    let mut w = World::<D2>::new(Settings::new(G));
    ground(&mut w);
    let b = w
        .insert(
            &BodyDesc::dynamic(Shape2::circle(0.25))
                .at(Vec2::new(0.0, 5.25))
                .material(1.0, 0.3, 0.8),
        )
        .unwrap();
    let mut ev = Out::default();
    let mut landed = false;
    let mut peak = 0.0f32;
    for _ in 0..200 {
        run(&mut w, 1, &mut ev);
        let body = w.body(b).unwrap();
        if body.linear_velocity().y > 0.0 {
            landed = true;
        }
        if landed {
            peak = if body.position().y > peak {
                body.position().y
            } else {
                peak
            };
        }
    }
    // e = 0.8 → height 0.64 · 5 = 3.2 above the ground (+ radius).
    assert!((peak - 3.45).abs() < 0.35, "peak {peak}");
}

#[test]
fn top_down_slide_stops_by_damping() {
    let mut w = World::<D2>::new(Settings::new(Vec2::ZERO));
    let b = w
        .insert(
            &BodyDesc::dynamic(Shape2::circle(0.3))
                .moving(Vec2::new(6.0, 0.0), 0.0)
                .damping(2.0, 2.0),
        )
        .unwrap();
    let mut ev = Out::default();
    run(&mut w, 300, &mut ev);
    let body = w.body(b).unwrap();
    // v' = -c v → distance v0 / c = 3.
    assert!(
        (body.position().x - 3.0).abs() < 0.1,
        "{:?}",
        body.position()
    );
    assert!(body.is_asleep());
}

#[test]
fn kinematic_pusher_moves_a_box_and_removed_support_wakes_the_rest() {
    let mut w = World::<D2>::new(Settings::new(G));
    let floor = ground(&mut w);
    let base = w
        .insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::splat(0.5))).at(Vec2::new(10.0, 0.5)))
        .unwrap();
    let on_top = w
        .insert(&BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.5))).at(Vec2::new(10.0, 1.5)))
        .unwrap();
    let crate_ = w
        .insert(&BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.5))).at(Vec2::new(2.0, 0.5)))
        .unwrap();
    let pusher = w
        .insert(
            &BodyDesc::kinematic(Shape2::cuboid(Vec2::new(0.25, 1.0)))
                .at(Vec2::new(0.0, 1.0))
                .moving(Vec2::new(1.0, 0.0), 0.0),
        )
        .unwrap();
    let mut ev = Out::default();
    run(&mut w, 240, &mut ev);
    assert!(w.body(crate_).unwrap().position().x > 3.0, "pushed");
    assert!(w.body(on_top).unwrap().is_asleep());
    w.set_velocity(pusher, Vec2::ZERO, 0.0).unwrap();
    w.remove(base);
    assert!(
        !w.body(on_top).unwrap().is_asleep(),
        "loses its support and wakes"
    );
    run(&mut w, 120, &mut ev);
    assert!((w.body(on_top).unwrap().position().y - 0.5).abs() < 0.05);
    let _ = (floor, Rot2::IDENTITY);
}
