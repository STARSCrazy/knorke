//! Contract: once warm, stepping a physics world allocates nothing – contacts appearing and
//! ending, islands waking and sleeping, an explosion, events, sensors, joints, ray and shape
//! casts, overlaps, a character move and a snapshot save + restore every tick (ADR 0033,
//! ADR 0034, ADR 0006, ADR 0010). Own test binary with a single test, so the
//! process-wide allocation counter is not disturbed.

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_contract_tests::physics_scene::{pile_2d, shake_2d, shake_3d, yard_3d};
use knorke_math::{Rot2, Vec2, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::{BodyDesc, CharacterSettings, Explosion, QueryFilter, Shape2};
use knorke_types::{EventQueue, Reader, Serial, SnapshotBuf, Tick, restore};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn physics_steady_state_allocates_nothing() {
    let mut w2 = pile_2d(150);
    let hero = w2
        .insert(&BodyDesc::kinematic(Shape2::circle(0.4)).at(Vec2::new(18.0, 0.41)))
        .unwrap();
    let mut found = Vec::with_capacity(512);
    let mut hits = 0usize;
    let mut w3 = yard_3d(128);
    let mut ev2 = EventQueue::with_capacity(4096);
    let mut ev3 = EventQueue::with_capacity(4096);
    let mut buf = SnapshotBuf::new();
    let blast = Explosion::new(Vec2::new(0.0, 0.5), 6.0, 3.0);
    let mut tick = 0u64;
    let mut run = |w2: &mut knorke_physics::World2,
                   w3: &mut knorke_physics::World3,
                   buf: &mut SnapshotBuf,
                   ticks: u64| {
        for _ in 0..ticks {
            if tick % 120 == 60 {
                w2.explode(&blast);
                shake_3d(w3, 200);
            }
            shake_2d(w2, tick % 400 + 400);
            let all = QueryFilter::all();
            hits += usize::from(
                w2.raycast(Vec2::new(-19.0, 1.0), Vec2::X, 40.0, &all)
                    .is_some(),
            );
            hits += usize::from(
                w2.shape_cast(
                    &Shape2::circle(0.5),
                    Vec2::new(0.0, 20.0),
                    Rot2::IDENTITY,
                    -Vec2::Y,
                    20.0,
                    &all,
                )
                .is_some(),
            );
            w2.overlap(
                &Shape2::circle(4.0),
                Vec2::new(0.0, 2.0),
                Rot2::IDENTITY,
                &all,
                &mut found,
            );
            hits += found.len();
            let dir = if tick % 200 < 100 { -0.05 } else { 0.05 };
            w2.drive_character(
                hero,
                Vec2::new(dir, -0.02),
                Vec2::Y,
                &CharacterSettings::default(),
                &all,
            )
            .unwrap();
            hits += usize::from(
                w3.raycast(
                    Vec3::new(0.0, 0.0, 10.0),
                    Vec3::new(0.0, 0.0, -1.0),
                    20.0,
                    &QueryFilter::all(),
                )
                .is_some(),
            );
            w2.step(Tick(tick), &Serial, &mut NoProbe, &mut ev2);
            w3.step(Tick(tick), &Serial, &mut NoProbe, &mut ev3);
            ev2.keep_ticks(Tick(tick), 4);
            ev3.keep_ticks(Tick(tick), 4);
            buf.clear();
            buf.save(&*w2);
            buf.save(&*w3);
            let mut r = Reader::new(buf.bytes());
            restore(&mut r, w2).unwrap();
            restore(&mut r, w3).unwrap();
            tick += 1;
        }
    };
    // Warm up: everything falls, piles up, sleeps, gets blown up; the hero walks both ways
    // and the hand circles. The last capacity peaks come at about tick 660.
    run(&mut w2, &mut w3, &mut buf, 1200);
    let before = allocations();
    run(&mut w2, &mut w3, &mut buf, 600);
    assert_eq!(allocations() - before, 0);
    assert!(hits > 0);
}
