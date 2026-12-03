//! Physics scenes shared by the physics contracts (allocation, determinism) and the benchmark
//! (ADR 0033): a 2D pile with walls and a 3D crate yard, both filled at once, then shaken by
//! an explosion and a throw so that waking, sleeping, warm starting and slot reuse all run.
//! A sensor watches the middle and joints (rope, carried crate) hang in it (ADR 0034).

use knorke_math::{Quat, Rot2, Vec2, Vec3};
use knorke_physics::{
    BodyDesc, D2, D3, Explosion, JointDesc, JointHandle, Settings, Shape2, Shape3, World,
};

/// 2D: ground, two walls, `n` mixed bodies in a grid above.
pub fn pile_2d(n: usize) -> World<D2> {
    let mut w = World::<D2>::new(Settings::new(Vec2::new(0.0, -10.0)));
    w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(40.0, 0.5))).at(Vec2::new(0.0, -0.5)))
        .unwrap();
    for x in [-20.5, 20.5] {
        w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.5, 30.0))).at(Vec2::new(x, 30.0)))
            .unwrap();
    }
    for i in 0..n {
        let (col, row) = ((i % 30) as f32, (i / 30) as f32);
        let shape = match i % 3 {
            0 => Shape2::cuboid(Vec2::new(0.4, 0.3)),
            1 => Shape2::circle(0.35),
            _ => Shape2::capsule(0.25, 0.2),
        };
        w.insert(
            &BodyDesc::dynamic(shape)
                .at(Vec2::new(-17.4 + 1.2 * col, 1.0 + 1.0 * row))
                .rotated(Rot2::from_angle(0.1 * i as f32))
                .rolling_resistance(0.05),
        )
        .unwrap();
    }
    w.insert(
        &BodyDesc::fixed(Shape2::cuboid(Vec2::new(4.0, 1.0)))
            .at(Vec2::new(0.0, 2.0))
            .sensor(),
    )
    .unwrap();
    let bob = w
        .insert(&BodyDesc::dynamic(Shape2::circle(0.3)).at(Vec2::new(-12.0, 14.0)))
        .unwrap();
    w.insert_joint(&JointDesc::rope(
        bob,
        None,
        Vec2::new(-12.0, 14.0),
        Vec2::new(-15.0, 18.0),
        5.0,
    ))
    .unwrap();
    let held = w
        .insert(&BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.3))).at(Vec2::new(12.0, 14.0)))
        .unwrap();
    w.insert_joint(&JointDesc::grab(
        held,
        Vec2::new(12.0, 14.0),
        Vec2::new(12.0, 14.0),
        100.0,
    ))
    .unwrap();
    w
}

/// 3D: ground and `n` crates and balls in a 3D grid above.
pub fn yard_3d(n: usize) -> World {
    let mut w = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, -10.0)));
    w.insert(
        &BodyDesc::fixed(Shape3::cuboid(Vec3::new(30.0, 30.0, 0.5))).at(Vec3::new(0.0, 0.0, -0.5)),
    )
    .unwrap();
    for i in 0..n {
        let (x, y, z) = ((i % 8) as f32, (i / 8 % 8) as f32, (i / 64) as f32);
        let shape = if i % 4 == 3 {
            Shape3::sphere(0.35)
        } else {
            Shape3::cuboid(Vec3::new(0.4, 0.35, 0.3))
        };
        w.insert(
            &BodyDesc::dynamic(shape)
                .at(Vec3::new(-4.2 + 1.2 * x, -4.2 + 1.2 * y, 0.6 + 1.0 * z))
                .rotated(Quat::from_axis_angle(
                    Vec3::new(0.0, 0.0, 1.0),
                    0.07 * i as f32,
                ))
                .rolling_resistance(0.05),
        )
        .unwrap();
    }
    w
}

/// The grab joint of [`pile_2d`].
pub fn hand_2d(w: &World<D2>) -> JointHandle<D2> {
    w.joints()
        .nth(1)
        .map(|(h, _)| h)
        .expect("pile_2d has two joints")
}

/// The 2D disturbance at `tick` (none on most ticks); the hand circles every tick.
pub fn shake_2d(w: &mut World<D2>, tick: u64) {
    let a = tick as f32 * 0.05;
    let target = Vec2::new(
        12.0 + 2.0 * knorke_math::det::cos(a),
        14.0 + knorke_math::det::sin(a),
    );
    w.set_grab_target(hand_2d(w), target).unwrap();
    match tick {
        200 => {
            w.explode(&Explosion::new(Vec2::new(0.0, 0.5), 6.0, 3.0));
        }
        300 => {
            let h = w
                .insert(
                    &BodyDesc::dynamic(Shape2::circle(0.2))
                        .at(Vec2::new(-18.0, 4.0))
                        .moving(Vec2::new(20.0, 3.0), 0.0),
                )
                .unwrap();
            let _ = h;
        }
        _ => {}
    }
}

/// The 3D disturbance at `tick`.
pub fn shake_3d(w: &mut World, tick: u64) {
    if tick == 200 {
        w.explode(&Explosion::new(Vec3::new(0.0, 0.0, 0.2), 5.0, 3.0));
    }
}
