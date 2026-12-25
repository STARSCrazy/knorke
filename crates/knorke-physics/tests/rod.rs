//! The elastic rod: how it hangs, when it buckles, what a hole and slime do to it.

use knorke_math::{Vec3, Vec3Ext, det};
use knorke_physics::rod::{Hole, Rod, RodMaterial};
use knorke_physics::{BodyDesc, D3, Fluid, Jets, QueryFilter, Settings, Shape3, World};
use knorke_types::{Reader, SnapshotBuf, restore};

const DT: f32 = 1.0 / 60.0;
const LANCE: RodMaterial = RodMaterial {
    radius: 0.022,
    mass: 0.3,
    stiff: 6.0,
    long: 1500.0,
    soft: 1.75e5,
    friction: 0.9,
};

fn world() -> World<D3> {
    let mut world = World::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
    // a wall from x = 2 on
    let wall = BodyDesc::fixed(Shape3::cuboid(Vec3::new(0.15, 1.0, 1.0)));
    let wall = wall.at(Vec3::new(2.15, 0.0, 1.0)).material(1.0, 0.8, 0.0);
    world.insert(&wall).unwrap();
    let floor = BodyDesc::fixed(Shape3::cuboid(Vec3::new(9.0, 9.0, 0.5)));
    world.insert(&floor.at(Vec3::new(0.0, 0.0, -0.5))).unwrap();
    world
}

fn hole(radius: f32) -> Hole {
    Hole {
        at: Vec3::new(2.0, 0.0, 1.0),
        way: Vec3::new(1.0, 0.0, 0.0),
        deep: 0.3,
        wide: 0.03,
        radius: [radius, 0.06],
        soft: 1.75e5,
        film: 0.0,
    }
}

const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);

#[test]
fn it_hangs_as_a_beam_does() {
    let world = world();
    let from = Vec3::new(0.0, 0.0, 1.5);
    let stiff = RodMaterial {
        stiff: 10.0,
        ..LANCE
    };
    let mut rod = Rod::new([from, from + X * 1.2], 12, stiff);
    for _ in 0..600 {
        rod.step(
            &world,
            &QueryFilter::all(),
            &[],
            |_| 1.0,
            Some([from, X]),
            DT,
        );
    }
    // held up to its second point: w l^4 / (8 E I)
    let should = rod.sags(9.81);
    let sags = 1.5 - rod.points()[12].z;
    println!("{sags} m, a beam {should}");
    assert!((sags / should - 1.0).abs() < 0.15);
}

/// Pushes it at the hole; how far it got in and how far it bowed.
fn push(hole: Hole, grip: f32, aside: f32) -> (f32, f32, Rod) {
    let world = world();
    let way = (X + Vec3::new(0.0, 0.0, 0.1)).normalized();
    let mut high = 1.0;
    let from = |x: f32, high: f32| Vec3::new(x, aside, high);
    let mut rod = Rod::new([from(0.4, 1.0), from(0.4, 1.0) + way * 1.2], 12, LANCE);
    let mut bowed = 0.0;
    for t in 0..600 {
        let x = det::min(0.4 + 0.4 * (t as f32 - 300.0) * DT, 1.5);
        if t == 150 {
            // it sags: held as much higher
            high += 1.0 - rod.points()[12].z;
        }
        let hand = Some([from(det::max(x, 0.4), high), way]);
        rod.step(&world, &QueryFilter::all(), &[hole], |_| grip, hand, DT);
        let off = |p: &Vec3| det::max((p.z - 1.0).abs(), p.y.abs());
        bowed = rod.points().iter().map(off).fold(bowed, det::max);
    }
    let far = rod.inside(&[hole]).map_or(0.0, |i| i.1);
    (far, bowed, rod)
}

#[test]
fn a_tight_hole_bends_it_dry_and_lets_it_in_with_slime() {
    let (dry, bow, _) = push(hole(0.015), 1.0, 0.0);
    let (slimy, straight, rod) = push(hole(0.015), 0.1, 0.0);
    println!("dry {dry} m in, bowed {bow} m; slimy {slimy} m in, bowed {straight} m");
    assert!(dry < 0.15 && bow > 0.2);
    assert!(slimy > 0.5 && straight < 0.15);
    let long: f32 = rod
        .points()
        .windows(2)
        .map(|p| (p[1] - p[0]).length())
        .sum();
    assert!((1.1..1.21).contains(&long), "{long}");
    // a wide one lets it in dry
    let (wide, _, _) = push(hole(0.0212), 1.0, 0.0);
    println!("a wide one: {wide}");
    assert!(wide > 0.5);
    // and beside the hole it stays out
    assert!(push(hole(0.015), 0.1, 0.3).0 == 0.0);
}

#[test]
fn let_go_it_falls_and_a_snapshot_goes_on_the_same() {
    let world = world();
    let from = Vec3::new(0.0, 0.0, 0.8);
    let mut rod = Rod::new([from, from + X * 1.2], 12, LANCE);
    let step = |rod: &mut Rod| {
        rod.step(
            &world,
            &QueryFilter::all(),
            &[hole(0.015)],
            |_| 1.0,
            None,
            DT,
        );
    };
    (0..20).for_each(|_| step(&mut rod));
    let mut buf = SnapshotBuf::new();
    buf.save(&rod);
    let mut other = Rod::new([from, from + X * 1.2], 12, LANCE);
    restore(&mut Reader::new(buf.bytes()), &mut other).unwrap();
    for _ in 0..300 {
        step(&mut rod);
        step(&mut other);
    }
    assert_eq!(rod.points(), other.points());
    let high = rod.points().iter().map(|p| p.z).fold(0.0, det::max);
    println!("lies at most {high} m high");
    assert!(high < 0.03 && rod.points().iter().all(|p| p.z > 0.0));
}

#[test]
fn rod_and_hole_both_give_way() {
    let tight = hole(0.015).fit(&LANCE);
    println!("{tight:?}");
    // the hole is stretched, the rod squeezed, and they meet in between
    assert!(tight.radius > 0.015 && tight.radius < LANCE.radius);
    // thinner than the hole it touches nothing
    assert!(hole(0.03).fit(&LANCE).pressure == 0.0);
    // a steel shaft is not squeezed
    let steel = RodMaterial {
        soft: 2.0e11,
        ..LANCE
    };
    assert!((hole(0.015).fit(&steel).radius - LANCE.radius).abs() < 1e-6);
}

#[test]
fn slime_sticks_to_it_and_gets_through_the_hole_with_it() {
    let world = world();
    let mut hole = hole(0.015);
    let mut slime = Jets::new(Fluid::SLIME);
    slime.pour(hole.at, X * -1.0, 2.0e-4);
    let area = |r: f32, long: f32| core::f32::consts::TAU * r * long;
    let all = |rod: &Rod, hole: &Hole, slime: &Jets| {
        let on: f32 = rod.film().iter().map(|f| f * area(LANCE.radius, 0.1)).sum();
        let lies: f32 = slime.puddles().iter().map(|p| p.volume).sum();
        on + hole.film * area(0.015, hole.deep) + lies
    };
    let mut rod = Rod::new([hole.at - X * 1.21, hole.at - X * 0.01], 12, LANCE);
    // in and half out again; nothing dries, as the slime itself does not step
    for t in 0..400 {
        let x = if t < 200 {
            0.005 * t as f32
        } else {
            1.0 - 0.002 * (t - 200) as f32
        };
        let hand = Some([hole.at + X * (x - 1.21), X]);
        rod.smear(&mut slime, core::slice::from_mut(&mut hole), DT);
        rod.step(&world, &QueryFilter::all(), &[hole], |_| 1.0, hand, DT);
    }
    println!("{:?} in the hole {}", rod.film(), hole.film);
    println!("{:?}", slime.puddles());
    assert!((all(&rod, &hole, &slime) - 2.0e-4).abs() < 1.0e-6);
    // on the lance beyond the wall, too, in the hole, and on the other side
    assert!(rod.film()[12] > 1.0e-4 && hole.film > 1.0e-4);
    assert!(rod.points()[12].x > hole.at.x + hole.deep);
    let mut buf = SnapshotBuf::new();
    buf.save(&rod);
    let mut other = Rod::new([Vec3::ZERO, X * 1.2], 12, LANCE);
    restore(&mut Reader::new(buf.bytes()), &mut other).unwrap();
    assert_eq!(rod.film(), other.film());
}
