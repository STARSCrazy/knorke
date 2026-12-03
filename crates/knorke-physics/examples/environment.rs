//! Runs four wind setups, heat exchange, an opaque laser hit and a shielded pressure pulse.

use knorke_math::Vec3;
use knorke_physics::{
    BodyDesc, D3, Explosion, Laser, PressureWave, QueryFilter, Settings, Shape3, ThermalBody,
    ThermalZone, Wind, World,
};

fn main() {
    let origin = Vec3::ZERO;
    let aim = Vec3::new(1.0, 0.0, 0.0);
    let sample = Vec3::new(1.0, 0.2, 0.0);
    let settings = Settings::new(Vec3::ZERO);
    let dt = settings.dt;
    for (name, wind) in [
        ("Sturm", Wind::uniform(aim * 22.0)),
        ("Pusten", Wind::jet(origin, aim * 5.0, 1.8, 0.08, 0.65)),
        ("Ventilator", Wind::jet(origin, aim * 14.0, 7.0, 0.55, 1.75)),
        ("Jetstream", Wind::jet(origin, aim * 45.0, 40.0, 0.5, 0.5)),
    ] {
        let mut world = World::<D3>::new(settings);
        let marker = world
            .insert(&BodyDesc::dynamic(Shape3::sphere(0.25)).at(sample))
            .unwrap();
        world.apply_wind(&wind, dt);
        let velocity = world.body(marker).unwrap().linear_velocity();
        println!(
            "{name:>10}  Geschwindigkeit nach einem Tick: {:.3} m/s",
            velocity.x
        );
    }

    let mut target = ThermalBody::new(293.15, 20.0).unwrap();
    let mut zone = ThermalZone::<knorke_physics::D3> {
        center: origin,
        radius: 3.0,
        kelvin: 360.0,
        conductance: 20.0,
    };
    zone.exchange_at(sample, &mut target, 1.0);
    println!("Heißzone     {:.2} K", target.kelvin());
    zone.kelvin = 250.0;
    zone.exchange_at(sample, &mut target, 1.0);
    println!("Kältezone    {:.2} K", target.kelvin());

    let mut world = World::<D3>::new(settings);
    let shield = world
        .insert(&BodyDesc::fixed(Shape3::cuboid(Vec3::splat(0.4))).at(aim * 2.0))
        .unwrap();
    let behind = world
        .insert(&BodyDesc::dynamic(Shape3::sphere(0.25)).at(aim * 4.0))
        .unwrap();
    let unshielded = world
        .insert(&BodyDesc::dynamic(Shape3::sphere(0.25)).at(sample + Vec3::new(0.0, 1.0, 0.0)))
        .unwrap();
    let beam = Laser {
        origin,
        direction: aim,
        range: 6.0,
        power: 80.0,
    };
    let hit = beam.trace(&world, &QueryFilter::all(), 1.0).unwrap();
    assert_eq!(hit.contact.body, shield);
    target.add_energy(hit.incident_energy * 0.75);
    println!(
        "Laser        Treffer bei {:.2} m, Absorber bei {:.2} K",
        hit.contact.t,
        target.kelvin()
    );

    let wave = PressureWave {
        pulse: Explosion::new(origin, 6.0, 10.0).occluded(),
        speed: 10.0,
    };
    assert_eq!(world.apply_pressure_wave(&wave, 0.0, 0.1), 0);
    let hits = world.apply_pressure_wave(&wave, 0.1, 0.4);
    assert_eq!(hits, 1);
    assert_eq!(world.body(behind).unwrap().linear_velocity(), Vec3::ZERO);
    println!(
        "Druckwelle   Freier Körper {:.2} m/s, abgeschirmter Körper 0 m/s",
        world.body(unshielded).unwrap().linear_velocity().length()
    );
}
