//! Open cup collisions and pose-driven water transfer.

use knorke_math::{Quat, Vec3};
use knorke_physics::CupWater;
use knorke_physics::{BodyDesc, CupShape, D3, QueryFilter, Shape3, World};

#[test]
fn ray_enters_the_open_cup_and_hits_its_inside_bottom() {
    let geometry = CupShape::new(0.25, 0.4, 0.04).unwrap();
    let mut world = World::<D3>::default();
    world
        .insert(&BodyDesc::fixed(Shape3::Cup(geometry)))
        .unwrap();
    let origin = Vec3::new(0.0, 0.0, geometry.rim_z() + 0.2);
    let hit = world
        .raycast(origin, Vec3::new(0.0, 0.0, -1.0), 1.0, &QueryFilter::all())
        .unwrap();
    assert!(
        (hit.t - (origin.z - geometry.floor_z())).abs() < 0.002,
        "{hit:?}"
    );
    assert_eq!(geometry.lowest_lip(Quat::IDENTITY).z, geometry.rim_z());
}

#[test]
fn pose_drives_spill_and_an_open_receiver_conserves_the_parcel() {
    let geometry = CupShape::new(0.25, 0.4, 0.04).unwrap();
    let mut world = World::<D3>::default();
    let source = world
        .insert(&BodyDesc::dynamic(Shape3::Cup(geometry)).at(Vec3::new(0.0, 0.0, 1.0)))
        .unwrap();
    let receiver = world
        .insert(&BodyDesc::fixed(Shape3::Cup(geometry)))
        .unwrap();
    let gravity = world.settings().gravity;
    let initial = 0.60 * geometry.capacity();
    let mut upper = CupWater::new(geometry, initial).unwrap();
    let mut lower = CupWater::new(geometry, 0.0).unwrap();
    world.set_cup_load(source, 750.0, 1000.0, initial).unwrap();
    let mass = world.body(source).unwrap().mass();
    assert!(
        upper
            .spill(world.body(source).unwrap(), gravity, 1.0 / 60.0, initial)
            .is_none()
    );
    world
        .teleport(
            source,
            Vec3::new(0.0, 0.0, 1.0),
            Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 1.25),
        )
        .unwrap();
    let parcel = upper
        .spill(world.body(source).unwrap(), gravity, 1.0 / 60.0, initial)
        .unwrap();
    assert!(parcel.volume > 0.4 * initial);
    world
        .set_cup_load(source, 750.0, 1000.0, upper.volume())
        .unwrap();
    assert!(world.body(source).unwrap().mass() < mass);
    let receiver = world.body(receiver).unwrap();
    let from = Vec3::new(0.0, 0.0, geometry.rim_z() + 0.1);
    let to = Vec3::new(0.0, 0.0, geometry.rim_z() - 0.1);
    assert_eq!(lower.catch(receiver, to, from, parcel.volume), 0.0);
    assert_eq!(
        lower.catch(receiver, from, to, parcel.volume),
        parcel.volume
    );
    assert!((initial - lower.volume() - upper.volume()).abs() < 1e-7);
}
