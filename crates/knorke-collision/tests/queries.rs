//! ADR 0026 step 2: raycast, shape cast and overlap against grid walls and bodies, with edge
//! and corner cases.

use knorke_collision::{Body, Filter, GridWorld, Query, Shape, Target, WALLS};
use knorke_math::{Aabb2, Circle, GridFrame, Ray2, Vec2};

fn v(x: f32, y: f32) -> Vec2 {
    Vec2::new(x, y)
}

/// 10 × 10, one wall column at x = 5 (y 0..=7), one wall cell at (2, 2).
fn world() -> GridWorld {
    let mut w = GridWorld::new(10, 10, GridFrame::UNIT);
    for y in 0..=7 {
        w.set_wall([5, y], true);
    }
    w.set_wall([2, 2], true);
    w
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn raycast_hits_first_wall_with_normal() {
    let w = world();
    let hit = w
        .raycast(&Ray2::new(v(0.5, 3.5), v(1.0, 0.0)), 100.0, &Filter::ALL)
        .unwrap();
    assert_eq!(hit.target, Target::Wall([5, 3]));
    assert!(close(hit.t, 4.5) && hit.point == v(5.0, 3.5) && hit.normal == v(-1.0, 0.0));
    // Below the column the ray passes and stops at the grid's edge (outside = wall).
    let hit = w
        .raycast(
            &Ray2::new(v(0.5, 8.5), v(1.0, 0.0)),
            f32::INFINITY,
            &Filter::ALL,
        )
        .unwrap();
    assert_eq!(hit.target, Target::Wall([10, 8]));
    // Too short: nothing.
    assert!(
        w.raycast(&Ray2::new(v(0.5, 3.5), v(1.0, 0.0)), 4.0, &Filter::ALL)
            .is_none()
    );
}

#[test]
fn ray_exactly_through_a_corner_and_starting_inside() {
    let w = world();
    // Diagonal through the corner (2, 2) of wall cell (2, 2): touches it at t = 1.5.
    let hit = w
        .raycast(&Ray2::new(v(0.5, 0.5), v(1.0, 1.0)), 10.0, &Filter::ALL)
        .unwrap();
    assert_eq!(hit.target, Target::Wall([2, 2]));
    assert!(close(hit.t, 1.5));
    // Starting inside a wall: t = 0, the normal points out of the nearest face.
    let hit = w
        .raycast(&Ray2::new(v(5.9, 3.5), v(1.0, 0.0)), 10.0, &Filter::ALL)
        .unwrap();
    assert_eq!(
        (hit.target, hit.t, hit.normal),
        (Target::Wall([5, 3]), 0.0, v(1.0, 0.0))
    );
    // Zero length: only what the origin is in.
    assert!(
        w.raycast(&Ray2::new(v(0.5, 0.5), v(1.0, 0.0)), 0.0, &Filter::ALL)
            .is_none()
    );
}

#[test]
fn bodies_layers_ignore_and_tie_order() {
    let mut w = world();
    w.insert(Body(7), Shape::Circle(Circle::new(v(3.5, 3.5), 0.4)), 2);
    w.insert(
        Body(3),
        Shape::Aabb(Aabb2 {
            min: v(3.1, 4.1),
            max: v(3.9, 4.9),
        }),
        4,
    );
    let ray = Ray2::new(v(0.5, 3.5), v(1.0, 0.0));
    let hit = w.raycast(&ray, 100.0, &Filter::ALL).unwrap();
    assert_eq!(hit.target, Target::Body(Body(7)));
    assert!(close(hit.t, 2.6) && hit.normal == v(-1.0, 0.0));
    // The asker ignores itself; a layer mask without the body's bit ignores it too.
    let past = w.raycast(&ray, 100.0, &Filter::all_but(Body(7))).unwrap();
    assert_eq!(past.target, Target::Wall([5, 3]));
    let walls_only = Filter {
        mask: WALLS,
        ignore: None,
    };
    assert_eq!(
        w.raycast(&ray, 100.0, &walls_only).unwrap().target,
        Target::Wall([5, 3])
    );

    // Two bodies at the same distance: the smaller handle wins, whatever the insert order.
    for order in [[1u32, 9], [9, 1]] {
        let mut w = world();
        for id in order {
            w.insert(Body(id), Shape::Circle(Circle::new(v(3.5, 3.5), 0.4)), 2);
        }
        assert_eq!(
            w.raycast(&ray, 100.0, &Filter::ALL).unwrap().target,
            Target::Body(Body(1))
        );
    }
}

#[test]
fn shape_cast_stops_a_circle_and_a_box_before_the_wall() {
    let w = world();
    let circle = Shape::Circle(Circle::new(v(0.5, 3.5), 0.4));
    let hit = w
        .shape_cast(&circle, v(1.0, 0.0), 100.0, &Filter::ALL)
        .unwrap();
    assert_eq!(hit.target, Target::Wall([5, 3]));
    assert!(close(hit.t, 4.1) && close(hit.point.x, 4.6));
    let square = Shape::Aabb(Aabb2 {
        min: v(0.25, 3.25),
        max: v(0.75, 3.75),
    });
    let hit = w
        .shape_cast(&square, v(1.0, 0.0), 100.0, &Filter::ALL)
        .unwrap();
    assert!(close(hit.t, 4.25) && hit.normal == v(-1.0, 0.0));
    // A circle whose edge just overlaps wall cell (2, 2) sideways (x 1.65..2.15) falls onto
    // its corner (2, 2): contact where |centre - corner| = 0.25, i.e. y = 2 - sqrt(0.0525).
    // A plain grown box would answer t = 1.25.
    let c = Shape::Circle(Circle::new(v(1.9, 0.5), 0.25));
    let hit = w.shape_cast(&c, v(0.0, 1.0), 10.0, &Filter::ALL).unwrap();
    assert_eq!(hit.target, Target::Wall([2, 2]));
    let t = 1.5 - 0.0525f32.sqrt();
    assert!(close(hit.t, t), "t {}", hit.t);
    assert!(close(hit.normal.x, -0.4) && close(hit.normal.y, -(0.0525f32.sqrt()) / 0.25));
    // 0.05 further left the edge stops short of x = 2 and the circle passes the cell.
    let beside = Shape::Circle(Circle::new(v(1.7, 0.5), 0.25));
    let hit = w
        .shape_cast(&beside, v(0.0, 1.0), 10.0, &Filter::ALL)
        .unwrap();
    assert_eq!(hit.target, Target::Wall([1, 10]));
}

#[test]
fn overlap_touching_does_not_count_and_is_sorted() {
    let mut w = world();
    let mut out = Vec::new();
    // A cell-sized box exactly beside the wall column touches it: no overlap.
    let beside = Shape::Aabb(Aabb2 {
        min: v(4.0, 3.0),
        max: v(5.0, 4.0),
    });
    w.overlap(&beside, &Filter::ALL, &mut out);
    assert!(out.is_empty(), "{out:?}");
    // Over the column's end it overlaps the last wall cell and both bodies.
    w.insert(Body(9), Shape::Circle(Circle::new(v(5.5, 7.5), 0.3)), 2);
    w.insert(Body(4), Shape::Circle(Circle::new(v(5.0, 8.2), 0.3)), 2);
    let big = Shape::Circle(Circle::new(v(5.0, 7.9), 0.6));
    w.overlap(&big, &Filter::ALL, &mut out);
    assert_eq!(
        out,
        [
            Target::Wall([5, 7]),
            Target::Body(Body(4)),
            Target::Body(Body(9))
        ]
    );
    // Outside the grid counts as wall.
    w.overlap(
        &Shape::Circle(Circle::new(v(0.1, 5.5), 0.3)),
        &Filter::ALL,
        &mut out,
    );
    assert_eq!(out, [Target::Wall([-1, 5])]);
}
