//! Optics of transparent media: Fresnel, total reflection, Beer attenuation, fog, caustics.

use knorke_lighting::optics::{OpticalMaterial, Optics, Transport};
use knorke_math::Vec3;

fn caustics() -> Optics {
    Optics {
        caustics: true,
        ..Optics::default()
    }
}

#[test]
fn optics_handles_total_reflection_and_attenuation() {
    let optics = caustics();
    let water = OpticalMaterial::WATER;
    let normal = Vec3::new(0.0, 0.0, 1.0);
    let down = water.interface(-normal, normal, optics);
    assert!((down.reflectance - 0.0204).abs() < 0.0001);
    let grazing = water.interface(Vec3::new(0.96, 0.0, 0.28), normal, optics);
    assert_eq!(grazing.reflectance, 1.0);
    assert!(grazing.transmission.is_none());
    let transport = water.transport(1.0, optics);
    assert!(transport.transmittance.x < transport.transmittance.z);
    assert!(transport.in_scatter.z > 0.0);
}

#[test]
fn flat_surface_has_no_caustic_and_a_lens_focuses() {
    let water = OpticalMaterial::WATER;
    let light = Vec3::new(0.0, 0.0, -1.0);
    let receiver = (Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0));
    let up = Vec3::new(0.0, 0.0, 1.0);
    let flat = [
        (Vec3::new(0.5, 0.5, 1.0), up),
        (Vec3::new(1.5, 0.5, 1.0), up),
        (Vec3::new(0.5, 1.5, 1.0), up),
    ];
    assert_eq!(
        water.projected_caustic_gain(flat, light, receiver, caustics()),
        1.0
    );
    // A convex cap: normals tilt away from the centre sample.
    let tilt = |x: f32, y: f32| {
        let n = Vec3::new(x, y, 1.0);
        n * (1.0 / n.length())
    };
    let lens = [
        (Vec3::new(0.5, 0.5, 2.0), tilt(0.0, 0.0)),
        (Vec3::new(1.5, 0.5, 1.7), tilt(0.3, 0.0)),
        (Vec3::new(0.5, 1.5, 1.7), tilt(0.0, 0.3)),
    ];
    assert!(water.projected_caustic_gain(lens, light, receiver, caustics()) > 1.0);
    assert_eq!(
        water.projected_caustic_gain(lens, light, receiver, Optics::default()),
        1.0
    );
}

#[test]
fn optics_projects_caustics_onto_a_vertical_receiver() {
    let normal = Vec3::new(-1.0, 0.0, 0.0);
    let surface = [
        (Vec3::new(0.0, 0.0, 0.0), normal),
        (Vec3::new(0.0, 1.0, 0.0), normal),
        (Vec3::new(0.0, 0.0, 1.0), normal),
    ];
    let receiver = (Vec3::new(1.0, 0.0, 0.0), normal);
    assert_eq!(
        OpticalMaterial::WATER.projected_caustic_gain(surface, -normal, receiver, caustics()),
        1.0
    );
}

#[test]
fn fog_accumulates_along_the_ray() {
    let ground = Vec3::new(0.2, 0.3, 0.4);
    let sky = Vec3::new(0.6, 0.7, 0.8);
    assert_eq!(Transport::fog(0.0).through(ground, sky), ground);
    assert_eq!(Transport::fog(f32::INFINITY).through(ground, sky), sky);
    let near = Transport::fog(0.5).through(ground, sky);
    let far = Transport::fog(1.0).through(ground, sky);
    assert!(ground.x < near.x && near.x < far.x && far.x < sky.x);
}

#[test]
fn optical_material_validation() {
    assert!(OpticalMaterial::WATER.is_valid());
    let bad = OpticalMaterial {
        index_of_refraction: 0.0,
        ..OpticalMaterial::WATER
    };
    assert!(!bad.is_valid());
}
