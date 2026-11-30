//! Contract: once capacities are reached, rebuilding the bodies of a `GridWorld` and querying
//! it allocate nothing – a game does both every tick (ADR 0026, ADR 0006). Own test binary
//! with a single test, so the process-wide allocation counter is not disturbed.

use knorke_collision::{Body, Filter, GridWorld, Query, Shape};
use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_math::{Circle, GridFrame, Ray2, Vec2};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn collision_steady_state_allocates_nothing() {
    let mut w = GridWorld::new(32, 32, GridFrame::UNIT);
    for y in 4..28 {
        w.set_wall([16, y], true);
    }
    let mut out = Vec::with_capacity(64);
    let place = |w: &mut GridWorld, frame: usize| {
        w.clear_bodies();
        for i in 0..16u32 {
            let x = 2.0 + ((i as usize + frame) % 28) as f32;
            w.insert(
                Body(i),
                Shape::Circle(Circle::new(Vec2::new(x, 2.5 + i as f32), 0.4)),
                2,
            );
        }
    };
    place(&mut w, 0);

    let before = allocations();
    let mut hits = 0;
    for frame in 0..1000usize {
        place(&mut w, frame);
        let ray = Ray2::new(Vec2::new(0.5, 10.5), Vec2::new(1.0, 0.1));
        hits += usize::from(w.raycast(&ray, 100.0, &Filter::ALL).is_some());
        let s = Shape::Circle(Circle::new(Vec2::new(14.5, 10.5), 0.4));
        hits += usize::from(
            w.shape_cast(&s, Vec2::new(1.0, 0.0), 5.0, &Filter::ALL)
                .is_some(),
        );
        w.overlap(
            &Shape::Circle(Circle::new(Vec2::new(8.0, 8.0), 3.0)),
            &Filter::ALL,
            &mut out,
        );
        hits += out.len();
    }
    assert_eq!(allocations() - before, 0);
    assert!(hits > 0);
}
