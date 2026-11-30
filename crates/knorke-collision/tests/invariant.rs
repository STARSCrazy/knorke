//! ADR 0026 step 3: the invariant "no body in a wall" (`knorke.collision.in_wall`).

use knorke_collision::{Body, GridWorld, IN_WALL, Shape, check_in_wall};
use knorke_math::{Circle, GridFrame, Vec2};
use knorke_observe::Invariants;
use knorke_types::{Diagnostic, Tick};

#[test]
fn reports_bodies_in_walls_of_the_checked_layers() {
    let mut w = GridWorld::new(4, 4, GridFrame::UNIT);
    w.set_wall([1, 1], true);
    w.insert(
        Body(1),
        Shape::Circle(Circle::new(Vec2::new(0.5, 0.5), 0.4)),
        2,
    );
    w.insert(
        Body(2),
        Shape::Circle(Circle::new(Vec2::new(1.5, 1.5), 0.4)),
        2,
    );
    // Layer 4 is not checked.
    w.insert(
        Body(3),
        Shape::Circle(Circle::new(Vec2::new(1.5, 1.2), 0.4)),
        4,
    );

    let mut inv = Invariants::<GridWorld>::new();
    inv.add(IN_WALL, 1, |w, _, v| check_in_wall(w, 2, v));
    let mut found: Vec<Diagnostic> = Vec::new();
    inv.run(&w, Tick(1), &mut found);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].code, IN_WALL);
    assert!(found[0].message.contains("body 2"), "{}", found[0].message);

    // Moved out: green.
    w.clear_bodies();
    w.insert(
        Body(2),
        Shape::Circle(Circle::new(Vec2::new(2.5, 1.5), 0.4)),
        2,
    );
    found.clear();
    inv.run(&w, Tick(2), &mut found);
    assert!(found.is_empty(), "{found:?}");
}
