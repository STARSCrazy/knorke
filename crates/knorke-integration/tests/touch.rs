//! Contact routing from rigid bodies and animated surfaces.
#![cfg(feature = "touch")]

use knorke_animation::{Joint, Limbs, Skeleton, Xform};
use knorke_integration::touch::{Contacts, Feeling, Region, Touch, Zone};
use knorke_math::Vec3;
use knorke_observe::NoProbe;
use knorke_physics::{BodyDesc, Settings, Shape3, World};
use knorke_scene3d::{Mesh, Skin, Vertex};
use knorke_touch::Person;
use knorke_types::{EventQueue, Seed, Serial, Tick};

fn triangle() -> Mesh {
    Mesh::new(&[(-1., -1.), (1., -1.), (0., 1.)].map(|(x, y)| Vertex {
        x,
        y,
        ..Vertex::default()
    }))
}

#[test]
fn rigid_places_compete_and_an_unmapped_surface_is_transparent() {
    let mut c = Contacts::default();
    let mesh = triangle();
    let point = Vec3::new(4., 0., 0.);
    c.add(point, 0.2, Touch::hand(Region::Chest));
    c.add(Vec3::new(9., 0., 0.), 0.2, Touch::hand(Region::Chest));
    for (z, region) in [
        (0.15, Some(Region::Neck)),
        (0.05, Some(Region::Back)),
        (0., None),
    ] {
        c.mesh(&mesh, Xform::at(Vec3::new(4., 0., z)), &[], |_| {
            region.map(Zone::new)
        });
    }
    let hits: Vec<_> = c.matches().collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0.joint, None);
    assert_eq!(hits[0].1.region, Region::Back);
    let mut feeling = Feeling::new(Person::relaxed(), Seed(7));
    assert_eq!(
        c.step(&mut feeling, &[], 1. / 60.).unwrap().region,
        Some(Region::Back)
    );
    assert_eq!(c.step(&mut feeling, &[], 1. / 60.).unwrap().region, None);
}

#[test]
fn posed_hand_uses_interpolated_weights_and_inherits_its_side() {
    let limbs = Limbs {
        pelvis: 0,
        chest: 1,
        neck: 2,
        head: 3,
        arms: [[4, 5, 6], [7, 8, 9]],
        legs: [[10, 11, 12], [13, 14, 15]],
        fingers: [16, 17],
        toes: [18, 19],
    };
    let skeleton = Skeleton::new(
        (0..21)
            .map(|i| Joint {
                parent: (i == 20).then_some(6),
                rest: Xform::IDENTITY,
            })
            .collect(),
    )
    .unwrap();
    let mesh = triangle().with_skin(Skin::new(
        vec![[1, 0, 0, 0], [1, 0, 0, 0], [20, 0, 0, 0]],
        vec![[1., 0., 0., 0.]; 3],
    ));
    let mut pose = [Xform::IDENTITY; 21];
    pose[20] = Xform::at(Vec3::new(0., 0., 2.));
    let mut c = Contacts::default();
    for at in [
        Vec3::new(0., 0.5, 1.5),
        Vec3::new(0., -0.5, 0.5),
        Vec3::new(0., 0.5, 0.),
    ] {
        c.add(at, 0.01, Touch::hand(Region::Sole));
    }
    let zone = |hit: knorke_integration::touch::Hit| Zone::humanoid(&limbs, &skeleton, hit.joint?);
    c.mesh(&mesh, Xform::IDENTITY, &pose[..10], zone);
    assert_eq!(c.matches().count(), 0);
    c.mesh(&mesh, Xform::IDENTITY, &pose, zone);
    let hits: Vec<_> = c.matches().collect();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].0.rest, Vec3::new(0., 0.5, 0.));
    assert_eq!(
        (hits[0].1.region, hits[0].1.left),
        (Region::Palm, Some(true))
    );
    assert_eq!(hits[1].1.region, Region::Chest);
}

#[test]
fn unused_joint_slots_do_not_require_a_pose() {
    let mut c = Contacts::default();
    let mesh = triangle().with_skin(Skin::new(
        vec![[u16::MAX, 0, 0, 0]; 3],
        vec![[0., 1., 0., 0.]; 3],
    ));
    c.add(Vec3::splat(0.), 0.01, Touch::hand(Region::Chest));
    c.mesh(&mesh, Xform::IDENTITY, &[Xform::IDENTITY], |_| {
        Some(Zone::new(Region::Neck))
    });
    assert_eq!(c.matches().next().unwrap().0.joint, Some(0));
}

#[test]
fn sustained_load_from_either_side_then_release_and_no_sensor_load() {
    let mut world = World::new(Settings::new(Vec3::new(0., 0., -10.)));
    let floor = world
        .insert(
            &BodyDesc::fixed(Shape3::cuboid(Vec3::new(3., 3., 0.5))).at(Vec3::new(0., 0., -0.5)),
        )
        .unwrap();
    let sensor = world
        .insert(&BodyDesc::fixed(Shape3::sphere(1.)).sensor())
        .unwrap();
    let ball = world
        .insert(&BodyDesc::dynamic(Shape3::sphere(0.25)).at(Vec3::new(0., 0., 0.5)))
        .unwrap();
    let mut events = EventQueue::default();
    let mesh = triangle();
    let mut c = Contacts::default();
    let mut feeling = Feeling::new(Person::relaxed(), Seed(42));
    for t in 0..120 {
        world.step(Tick(t), &Serial, &mut NoProbe, &mut events);
        assert_eq!(world.contact_loads(sensor).count(), 0);
        c.physics(&world, floor, 0.05, |other, at, force| {
            assert_eq!(other, ball);
            assert!(force > 0.);
            let mut touch = Touch::hand(Region::Palm);
            touch.force = f64::from(force);
            Some((at, touch))
        });
        c.mesh(&mesh, Xform::IDENTITY, &[], |_| {
            Some(Zone::new(Region::Sole))
        });
        let r = c.step(&mut feeling, &[], 1. / 60.).unwrap();
        if t == 0 {
            assert_eq!(r.region, None);
        }
        if t > 90 {
            assert_eq!(r.region, Some(Region::Sole));
            assert_eq!(world.contact_loads(ball).next().unwrap().0, floor);
        }
    }
    world.remove(ball);
    assert_eq!(world.contact_loads(floor).count(), 0);
    assert_eq!(world.contact_loads(ball).count(), 0);
}
