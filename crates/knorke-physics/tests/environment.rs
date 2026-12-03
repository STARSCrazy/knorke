//! Gameplay checks for environmental effects.

use knorke_math::Vec3;
use knorke_physics::{
    BodyDesc, D3, Explosion, Laser, QueryFilter, Settings, Shape3, ThermalBody, Wind, World,
};

#[test]
fn directional_wind_pushes_only_inside_its_stream() {
    let mut world = World::<D3>::new(Settings::new(Vec3::ZERO));
    let inside = world
        .insert(&BodyDesc::dynamic(Shape3::Sphere { radius: 0.5 }).at(Vec3::new(2.0, 0.0, 0.0)))
        .unwrap();
    let outside = world
        .insert(&BodyDesc::dynamic(Shape3::Sphere { radius: 0.5 }).at(Vec3::new(2.0, 4.0, 0.0)))
        .unwrap();
    let wind = Wind::jet(Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), 5.0, 1.0, 2.0);
    assert_eq!(world.apply_wind(&wind, 0.1), 1);
    assert!(world.body(inside).unwrap().linear_velocity().x > 0.0);
    assert_eq!(world.body(outside).unwrap().linear_velocity(), Vec3::ZERO);
}

#[test]
fn laser_stops_at_first_body_and_deposits_heat() {
    let mut world = World::<D3>::new(Settings::new(Vec3::ZERO));
    let front = world
        .insert(&BodyDesc::dynamic(Shape3::Sphere { radius: 0.5 }).at(Vec3::new(2.0, 0.0, 0.0)))
        .unwrap();
    world
        .insert(&BodyDesc::dynamic(Shape3::Sphere { radius: 0.5 }).at(Vec3::new(4.0, 0.0, 0.0)))
        .unwrap();
    let laser = Laser {
        origin: Vec3::ZERO,
        direction: Vec3::new(2.0, 0.0, 0.0),
        range: 6.0,
        power: 100.0,
    };
    let hit = laser.trace(&world, &QueryFilter::all(), 1.0).unwrap();
    assert_eq!(hit.contact.body, front);
    let mut body = ThermalBody::new(300.0, 10.0).unwrap();
    body.add_energy(hit.incident_energy * 0.5);
    assert_eq!(body.kelvin(), 305.0);
    body.exchange(270.0, 10.0, 1.0);
    assert!(body.kelvin() < 305.0 && body.kelvin() > 270.0);
    body.exchange(340.0, 10.0, 1.0);
    assert!(body.kelvin() > 280.0);
}

#[test]
fn pressure_blast_pushes_a_wider_surface_harder() {
    let speed = |radius| {
        let mut world = World::<D3>::new(Settings::new(Vec3::ZERO));
        let mut desc =
            BodyDesc::dynamic(Shape3::Sphere { radius }).at(Vec3::new(3.0 + radius, 0.0, 0.0));
        desc.density = 1.0 / (radius * radius * radius);
        let body = world.insert(&desc).unwrap();
        assert_eq!(
            world.explode_pressure(&Explosion::new(Vec3::ZERO, 10.0, 2.0)),
            1
        );
        world.body(body).unwrap().linear_velocity().x
    };
    assert!(speed(1.0) > speed(0.5));
}

#[test]
fn pressure_front_arrives_later_at_distant_bodies_and_respects_cover() {
    let mut world = World::<D3>::new(Settings::new(Vec3::ZERO));
    let near = world
        .insert(&BodyDesc::dynamic(Shape3::sphere(0.5)).at(Vec3::new(1.5, 0.0, 0.0)))
        .unwrap();
    let far = world
        .insert(&BodyDesc::dynamic(Shape3::sphere(0.5)).at(Vec3::new(3.5, 0.0, 0.0)))
        .unwrap();
    let shielded = world
        .insert(&BodyDesc::dynamic(Shape3::sphere(0.5)).at(Vec3::new(0.0, 3.5, 0.0)))
        .unwrap();
    world
        .insert(&BodyDesc::fixed(Shape3::cuboid(Vec3::splat(0.4))).at(Vec3::new(0.0, 2.0, 0.0)))
        .unwrap();
    let wave = knorke_physics::PressureWave {
        pulse: Explosion::new(Vec3::ZERO, 5.0, 1.0).occluded(),
        speed: 2.0,
    };
    assert_eq!(world.apply_pressure_wave(&wave, 0.0, 0.5), 1);
    let near_velocity = world.body(near).unwrap().linear_velocity();
    assert!(near_velocity.x > 0.0);
    assert_eq!(world.body(far).unwrap().linear_velocity(), Vec3::ZERO);
    assert_eq!(world.apply_pressure_wave(&wave, 0.5, 1.5), 1);
    assert_eq!(world.body(near).unwrap().linear_velocity(), near_velocity);
    assert!(world.body(far).unwrap().linear_velocity().x > 0.0);
    assert_eq!(world.body(shielded).unwrap().linear_velocity(), Vec3::ZERO);
    assert_eq!(world.apply_pressure_wave(&wave, 1.5, 1.5), 0);
    assert_eq!(world.apply_pressure_wave(&wave, 2.5, 3.0), 0);
}
