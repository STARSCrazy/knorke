//! Queries, sensors, continuous collision, character movement, joints, poses, grid walls and
//! shielded explosions (ADR 0034).

use knorke_math::{GridFrame, Quat, Rot2, Vec2, Vec3, det};
use knorke_observe::NoProbe;
use knorke_physics::{
    Axis3, BodyDesc, BodyHandle, CharacterSettings, D2, D3, Event, Explosion, JointDesc, Pose,
    QueryFilter, Settings, Shape2, Shape3, World,
};
use knorke_types::{EventQueue, Serial, Tick};

const G2: Vec2 = Vec2::new(0.0, -10.0);
const G3: Vec3 = Vec3::new(0.0, 0.0, -10.0);
const UP3: Vec3 = Vec3::new(0.0, 0.0, 1.0);

struct Run<D: knorke_physics::Dim> {
    events: EventQueue<Event<D>>,
    tick: u64,
}

impl<D: knorke_physics::Dim> Run<D> {
    fn new() -> Self {
        Self {
            events: EventQueue::default(),
            tick: 0,
        }
    }
    fn steps(&mut self, w: &mut World<D>, n: u64) {
        for _ in 0..n {
            w.step(Tick(self.tick), &Serial, &mut NoProbe, &mut self.events);
            self.tick += 1;
        }
    }
}

fn floor2(w: &mut World<D2>) -> BodyHandle<D2> {
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(20.0, 0.5))).at(Vec2::new(0.0, -0.5)))
        .unwrap()
}

fn floor3(w: &mut World) -> BodyHandle<D3> {
    w.insert(
        &BodyDesc::fixed(Shape3::cuboid(Vec3::new(20.0, 20.0, 0.5))).at(Vec3::new(0.0, 0.0, -0.5)),
    )
    .unwrap()
}

#[test]
fn raycast_finds_the_nearest_body_and_its_normal() {
    let mut w = World::<D2>::new(Settings::new(G2));
    let near = w
        .insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::splat(0.5))).at(Vec2::new(3.0, 0.0)))
        .unwrap();
    let far = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.5)).at(Vec2::new(6.0, 0.0)))
        .unwrap();
    let hit = w
        .raycast(Vec2::ZERO, Vec2::X, 10.0, &QueryFilter::all())
        .unwrap();
    assert_eq!(hit.body, near);
    assert!((hit.t - 2.5).abs() < 1e-3, "{hit:?}");
    assert!(hit.normal.abs_diff_eq(-Vec2::X, 1e-3), "{hit:?}");
    let hit = w
        .raycast(Vec2::ZERO, Vec2::X, 10.0, &QueryFilter::excluding(near))
        .unwrap();
    assert_eq!(hit.body, far);
    assert!((hit.t - 5.5).abs() < 1e-3, "{hit:?}");
    assert!(
        w.raycast(Vec2::ZERO, Vec2::Y, 10.0, &QueryFilter::all())
            .is_none()
    );
    assert!(
        w.raycast(Vec2::ZERO, Vec2::X, 2.0, &QueryFilter::all())
            .is_none()
    );
    // Starting inside: t = 0.
    let inside = w
        .raycast(Vec2::new(3.0, 0.0), Vec2::X, 1.0, &QueryFilter::all())
        .unwrap();
    assert_eq!((inside.body, inside.t), (near, 0.0));

    let mut w3 = World::<D3>::new(Settings::new(G3));
    let q = Quat::from_axis_angle(UP3, core::f32::consts::FRAC_PI_4);
    let cube = w3
        .insert(
            &BodyDesc::fixed(Shape3::cuboid(Vec3::splat(0.5)))
                .at(Vec3::new(4.0, 0.0, 0.0))
                .rotated(q),
        )
        .unwrap();
    let hit = w3
        .raycast(
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            10.0,
            &QueryFilter::all(),
        )
        .unwrap();
    assert_eq!(hit.body, cube);
    // Rotated 45°: the ray meets the edge at 4 - 0.5·√2.
    assert!(
        (hit.t - (4.0 - core::f32::consts::FRAC_1_SQRT_2)).abs() < 2e-3,
        "{hit:?}"
    );
    let cap = w3
        .insert(&BodyDesc::fixed(Shape3::capsule(Axis3::Z, 1.0, 0.3)).at(Vec3::new(0.0, 5.0, 0.5)))
        .unwrap();
    let hit = w3
        .raycast(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            10.0,
            &QueryFilter::all(),
        )
        .unwrap();
    assert_eq!(hit.body, cap);
    assert!((hit.t - 4.7).abs() < 1e-3, "{hit:?}");
}

#[test]
fn shape_cast_and_overlap() {
    let mut w = World::<D2>::new(Settings::new(G2));
    let wall = w
        .insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.5, 3.0))).at(Vec2::new(5.0, 0.0)))
        .unwrap();
    let ball = Shape2::circle(0.5);
    let hit = w
        .shape_cast(
            &ball,
            Vec2::ZERO,
            Rot2::IDENTITY,
            Vec2::X,
            10.0,
            &QueryFilter::all(),
        )
        .unwrap();
    assert_eq!(hit.body, wall);
    assert!((hit.t - 4.0).abs() < 1e-3, "{hit:?}");
    assert!(hit.point.abs_diff_eq(Vec2::new(4.5, 0.0), 1e-3), "{hit:?}");

    let mut w3 = World::<D3>::new(Settings::new(G3));
    let mut boxes = Vec::new();
    for x in [0.0, 1.5, 3.0] {
        boxes.push(
            w3.insert(
                &BodyDesc::dynamic(Shape3::cuboid(Vec3::splat(0.5))).at(Vec3::new(x, 0.0, 0.0)),
            )
            .unwrap(),
        );
    }
    let mut out = Vec::new();
    w3.overlap(
        &Shape3::sphere(1.0),
        Vec3::new(1.0, 0.0, 0.0),
        Quat::IDENTITY,
        &QueryFilter::all(),
        &mut out,
    );
    assert_eq!(out, vec![boxes[0], boxes[1]]);
    // Only touching (gap 0) does not count.
    w3.overlap(
        &Shape3::cuboid(Vec3::splat(0.25)),
        Vec3::new(0.75, 0.0, 0.0),
        Quat::IDENTITY,
        &QueryFilter::all(),
        &mut out,
    );
    assert!(out.is_empty(), "{out:?}");
}

#[test]
fn sensor_reports_entering_and_leaving_without_stopping() {
    let mut w = World::<D2>::new(Settings::new(G2));
    floor2(&mut w);
    let zone = w
        .insert(
            &BodyDesc::fixed(Shape2::cuboid(Vec2::new(2.0, 0.5)))
                .at(Vec2::new(0.0, 5.0))
                .sensor(),
        )
        .unwrap();
    let crate_ = w
        .insert(&BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.3))).at(Vec2::new(0.0, 8.0)))
        .unwrap();
    let mut run = Run::new();
    let mut c = run.events.cursor_at_end();
    run.steps(&mut w, 120);
    let seen: Vec<_> = run
        .events
        .read(&mut c)
        .since()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, Event::Entered { .. } | Event::Left { .. }))
        .copied()
        .collect();
    assert_eq!(
        seen,
        vec![
            Event::Entered {
                sensor: zone,
                visitor: crate_
            },
            Event::Left {
                sensor: zone,
                visitor: crate_
            }
        ]
    );
    assert!(
        (w.body(crate_).unwrap().position().y - 0.3).abs() < 0.02,
        "fell through"
    );
    // Queries skip sensors unless asked.
    assert!(
        w.raycast(Vec2::new(0.0, 10.0), -Vec2::Y, 4.9, &QueryFilter::all())
            .is_none()
    );
    let with = QueryFilter {
        sensors: true,
        ..QueryFilter::all()
    };
    assert_eq!(
        w.raycast(Vec2::new(0.0, 10.0), -Vec2::Y, 10.0, &with)
            .unwrap()
            .body,
        zone
    );
}

#[test]
fn bullet_fast_ball_stops_at_a_thin_plate_in_3d() {
    let mut w = World::<D3>::new(Settings::new(Vec3::ZERO));
    w.insert(
        &BodyDesc::fixed(Shape3::cuboid(Vec3::new(0.01, 3.0, 3.0))).at(Vec3::new(10.0, 0.0, 0.0)),
    )
    .unwrap();
    let ball = w
        .insert(
            &BodyDesc::dynamic(Shape3::sphere(0.05))
                .moving(Vec3::new(400.0, 0.0, 0.0), Vec3::ZERO)
                .damping(0.0, 0.0),
        )
        .unwrap();
    let mut run = Run::new();
    run.steps(&mut w, 10);
    let x = w.body(ball).unwrap().position().x;
    assert!(x < 9.99, "tunnelled to {x}");
}

#[test]
fn character_walks_slides_and_steps() {
    let mut w = World::<D2>::new(Settings::new(G2));
    floor2(&mut w);
    // A wall at x = 5 and a low step at x = -3 (0.2 high).
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.5, 2.0))).at(Vec2::new(5.5, 2.0)))
        .unwrap();
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(1.0, 0.1))).at(Vec2::new(-4.0, 0.1)))
        .unwrap();
    let hero = w
        .insert(
            &BodyDesc::kinematic(Shape2::capsule(0.4, 0.3))
                .at(Vec2::new(0.0, 0.71))
                .rotated(Rot2::from_angle(core::f32::consts::FRAC_PI_2)),
        )
        .unwrap();
    let up = Vec2::Y;
    let s = CharacterSettings::default();
    let filter = QueryFilter::all();
    // Walk right into the wall, a bit downward (gravity).
    let mut run = Run::new();
    for _ in 0..120 {
        let m = w
            .drive_character(hero, Vec2::new(0.1, -0.05), up, &s, &filter)
            .unwrap();
        run.steps(&mut w, 1);
        assert!(m.grounded, "stays on the floor");
    }
    let p = w.body(hero).unwrap().position();
    assert!(
        p.x < 5.0 - 0.3 + 1e-3 && p.x > 4.6,
        "stops at the wall: {p:?}"
    );
    assert!((p.y - 0.71).abs() < 0.02, "{p:?}");
    // Back left: without step height the step blocks, with it the hero climbs.
    w.teleport(
        hero,
        Vec2::new(-2.0, 0.71),
        Rot2::from_angle(core::f32::consts::FRAC_PI_2),
    )
    .unwrap();
    let blocked = w
        .move_character(hero, Vec2::new(-1.0, 0.0), up, &s, &filter)
        .unwrap();
    // The round bottom meets the step's top edge at x = -3 + sqrt(0.3² - 0.11²) ≈ -2.721.
    assert!(blocked.blocked && blocked.position.x > -2.73, "{blocked:?}");
    let stepper = CharacterSettings {
        step_height: 0.3,
        ..s
    };
    let climbed = w
        .move_character(hero, Vec2::new(-1.0, 0.0), up, &stepper, &filter)
        .unwrap();
    assert!(climbed.position.y > 0.85, "{climbed:?}");
    assert!(climbed.grounded);
}

#[test]
fn character_slides_along_a_wall_in_3d() {
    let mut w = World::<D3>::new(Settings::new(G3));
    floor3(&mut w);
    w.insert(
        &BodyDesc::fixed(Shape3::cuboid(Vec3::new(0.5, 10.0, 2.0))).at(Vec3::new(2.5, 0.0, 2.0)),
    )
    .unwrap();
    let hero = w
        .insert(
            &BodyDesc::kinematic(Shape3::capsule(Axis3::Z, 0.5, 0.3)).at(Vec3::new(0.0, 0.0, 0.81)),
        )
        .unwrap();
    let m = w
        .move_character(
            hero,
            Vec3::new(3.0, 3.0, 0.0),
            UP3,
            &CharacterSettings::default(),
            &QueryFilter::all(),
        )
        .unwrap();
    assert!(m.blocked);
    assert!(m.position.x < 1.7 && m.position.x > 1.6, "{m:?}");
    assert!(m.position.y > 2.5, "slid along the wall: {m:?}");
    assert!(m.grounded);
}

#[test]
fn grab_carries_and_throws_a_crate() {
    let mut w = World::<D3>::new(Settings::new(G3));
    floor3(&mut w);
    let crate_ = w
        .insert(&BodyDesc::dynamic(Shape3::cuboid(Vec3::splat(0.25))).at(Vec3::new(0.0, 0.0, 0.25)))
        .unwrap();
    let mass = w.body(crate_).unwrap().mass();
    let mut run = Run::new();
    run.steps(&mut w, 30);
    let hand = w
        .insert_joint(&JointDesc::grab(
            crate_,
            Vec3::new(0.0, 0.0, 0.5),
            Vec3::new(0.0, 0.0, 0.5),
            20.0 * mass * 10.0,
        ))
        .unwrap();
    // Lift to 1.5 m and carry 2 m sideways over one second.
    for i in 1..=60 {
        let t = i as f32 / 60.0;
        w.set_grab_target(hand, Vec3::new(2.0 * t, 0.0, 0.5 + t))
            .unwrap();
        run.steps(&mut w, 1);
    }
    run.steps(&mut w, 30);
    // The held point (top centre) is at the hand; the crate may still swing below it.
    let b = w.body(crate_).unwrap();
    let held = b.position() + b.rotation().rotate(Vec3::new(0.0, 0.0, 0.25));
    assert!(
        held.abs_diff_eq(Vec3::new(2.0, 0.0, 1.5), 0.05),
        "held at {held:?}"
    );
    // Swing the hand fast, let go: the crate flies on.
    for i in 1..=6 {
        w.set_grab_target(hand, Vec3::new(2.0 + 0.15 * i as f32, 0.0, 1.5))
            .unwrap();
        run.steps(&mut w, 1);
    }
    w.remove_joint(hand).unwrap();
    let v = w.body(crate_).unwrap().linear_velocity();
    // The 5 Hz spring lags the 9 m/s hand: about a third of its speed after 0.1 s.
    assert!(v.x > 2.5, "thrown: {v:?}");
    run.steps(&mut w, 120);
    assert!(w.body(crate_).unwrap().position().x > 3.5);
}

#[test]
fn rope_rod_and_spring() {
    let mut w = World::<D2>::new(Settings::new(G2));
    let anchor = Vec2::new(0.0, 5.0);
    let bob = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.2)).at(Vec2::new(2.0, 5.0)))
        .unwrap();
    w.insert_joint(&JointDesc::rope(
        bob,
        None,
        Vec2::new(2.0, 5.0),
        anchor,
        2.0,
    ))
    .unwrap();
    let rod_a = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.2)).at(Vec2::new(10.0, 5.0)))
        .unwrap();
    let rod_b = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.2)).at(Vec2::new(11.5, 5.0)))
        .unwrap();
    w.insert_joint(&JointDesc::rod(
        rod_a,
        Some(rod_b),
        Vec2::new(10.0, 5.0),
        Vec2::new(11.5, 5.0),
    ))
    .unwrap();
    let mut run = Run::new();
    let mut lowest = f32::MAX;
    let mut max_len = 0.0f32;
    let mut rod_err = 0.0f32;
    for _ in 0..240 {
        run.steps(&mut w, 1);
        let p = w.body(bob).unwrap().position();
        max_len = det::max(max_len, (p - anchor).length());
        lowest = det::min(lowest, p.y);
        let d = (w.body(rod_b).unwrap().position() - w.body(rod_a).unwrap().position()).length();
        rod_err = det::max(rod_err, (d - 1.5).abs());
    }
    assert!(max_len < 2.02, "rope stretched to {max_len}");
    assert!((lowest - 3.0).abs() < 0.05, "swings down to {lowest}");
    assert!(rod_err < 0.01, "rod changed length by {rod_err}");
}

#[test]
fn pose_interpolation_and_grid_walls() {
    let a = Pose::<D2> {
        position: Vec2::ZERO,
        rotation: Rot2::IDENTITY,
    };
    let b = Pose::<D2> {
        position: Vec2::new(2.0, 0.0),
        rotation: Rot2::from_angle(1.0),
    };
    let m = Pose::lerp(&a, &b, 0.5);
    assert!(m.position.abs_diff_eq(Vec2::new(1.0, 0.0), 1e-6));
    assert!((m.rotation.angle() - 0.5).abs() < 1e-5);

    // An L of walls: 6 cells wide bottom row, 3 cells high left column.
    let mut w = World::<D2>::new(Settings::new(G2));
    let solid = |[x, y]: [i32; 2]| y == 0 || (x == 0 && y < 3);
    let mut out = Vec::new();
    w.insert_cells(
        [6, 4],
        &GridFrame::UNIT,
        solid,
        &BodyDesc::fixed(Shape2::circle(1.0)),
        &mut out,
    )
    .unwrap();
    assert_eq!(out.len(), 2, "one box for the row, one for the column");
    let ball = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.25)).at(Vec2::new(3.0, 3.0)))
        .unwrap();
    let mut run = Run::new();
    run.steps(&mut w, 120);
    assert!((w.body(ball).unwrap().position().y - 1.25).abs() < 0.02);
}

#[test]
fn wall_shields_from_a_blast_when_occlusion_is_on() {
    let mut w = World::<D2>::new(Settings::new(Vec2::ZERO));
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.2, 2.0))).at(Vec2::new(2.0, 0.0)))
        .unwrap();
    let behind = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.3)).at(Vec2::new(3.0, 0.0)))
        .unwrap();
    let open = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.3)).at(Vec2::new(-1.5, 0.0)))
        .unwrap();
    let blast = Explosion::new(Vec2::ZERO, 5.0, 2.0);
    assert_eq!(w.explode(&blast.occluded()), 1);
    assert_eq!(w.body(behind).unwrap().linear_velocity(), Vec2::ZERO);
    assert!(w.body(open).unwrap().linear_velocity().x < 0.0);
    assert_eq!(w.explode(&blast), 2);
}
