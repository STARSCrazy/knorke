//! Momentum transport, liquid jets and rigid-body displacement.

use knorke_math::{At, GridFrame3, IVec3, Vec3, Voxel, det};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{BodyFilm, JetPulse, Liquid, Material, Nozzle, Options};
use knorke_physics::{BodyDesc, D3, Settings, Shape3, World};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_types::{EventQueue, Reader, Seed, Serial, SnapshotBuf, SnapshotError, Tick, restore};

#[test]
fn steady_moisture_feeds_the_surface_before_any_drop_is_emitted() {
    let material = Material {
        adhesion: 0.002,
        friction_ratio: 0.2,
        ..Material::WATER
    };
    let mut film = BodyFilm::new(0.5).unwrap();
    assert_eq!(film.friction_ratio(material), 1.0);
    for _ in 0..60 {
        film.seep(material, 0.001, 1.0 / 60.0).unwrap();
    }
    assert!((film.volume() - 0.0005).abs() < 1e-8);
    assert!((film.friction_ratio(material) - 0.6).abs() < 1e-6);
    let accepted = film.seep(material, 0.1, 0.5).unwrap();
    assert!((accepted - 0.0005).abs() < 1e-8);
    assert!((film.friction_ratio(material) - 0.2).abs() < 1e-6);
    assert_eq!(film.seep(material, 0.1, 0.5).unwrap(), 0.0);
    let full = film.volume();
    assert!(film.seep(material, f32::NAN, 1.0 / 60.0).is_err());
    assert_eq!(film.volume(), full);
    let lost = film.dry(0.002, 0.5).unwrap();
    assert!((film.seep(material, 0.002, 0.5).unwrap() - lost).abs() < 1e-8);
    let mut water = basin(material);
    assert!(water.parcels().is_empty());
    let dripped = film
        .drip(
            &mut water,
            At::new(Vec3::new(2.5, 0.5, 1.4)),
            Vec3::ZERO,
            0.0002,
        )
        .unwrap();
    assert_eq!(water.parcels().len(), 1);
    assert!((film.volume() + dripped - full).abs() < 1e-8);
}

fn basin(material: Material) -> Liquid {
    let mut solid = [false; 48];
    solid[..16].fill(true);
    Liquid::new(
        GridFrame3::cube(Vec3::new(0.0, 0.0, -1.0), 1.0),
        [8, 2, 3],
        solid,
        material,
        Options::default(),
    )
    .unwrap()
    .with_inertial_flow()
    .with_parcel_capacity(128)
}

#[test]
fn pressure_head_drives_flow_and_inertia_carries_it_across_the_basin() {
    let mut water = basin(Material::WATER);
    for x in 0..8 {
        water.pour(voxel(x, 0, 1), 0.45).unwrap();
    }
    water.pour(voxel(1, 0, 1), 0.4).unwrap();
    let initial = water.volume();
    for _ in 0..90 {
        water.step(1.0 / 60.0, 9.81).unwrap();
    }
    assert!(water.velocity_at(At::new(Vec3::new(4.5, 0.5, 0.2))).x.abs() > 0.001);
    assert!((water.volume() - initial).abs() < 1e-5);
}

#[test]
fn connected_tanks_equalize_through_a_submerged_covered_passage() {
    let solid = [
        true, true, true, false, false, false, false, true, false, false, true, false,
    ];
    let mut water = Liquid::new(
        GridFrame3::cube(Vec3::new(0.0, 0.0, -1.0), 1.0),
        [3, 1, 4],
        solid,
        Material::WATER,
        Options::default(),
    )
    .unwrap()
    .with_inertial_flow();
    for x in 0..3 {
        water.pour(voxel(x, 0, 1), 1.0).unwrap();
    }
    water.pour(voxel(0, 0, 2), 0.8).unwrap();
    let initial = water.volume();
    for _ in 0..420 {
        water.step(1.0 / 60.0, 9.81).unwrap();
    }
    let left = water.fill(voxel(0, 0, 2)).unwrap();
    let right = water.fill(voxel(2, 0, 2)).unwrap();
    assert!(
        right > 0.35 && (left - right).abs() < 0.06,
        "{left} {right}"
    );
    assert!((water.volume() - initial).abs() < 1e-5);
}

#[test]
fn raised_body_keeps_a_film_and_optional_drying_accounts_for_the_water() {
    let point = Vec3::new(0.5, 0.5, 0.005);
    let material = Material {
        adhesion: 0.01,
        ..Material::WATER
    };
    let mut wet = basin(material).with_drying(0.01).unwrap();
    wet.pour(voxel(0, 0, 1), 0.02).unwrap();
    let mut film = BodyFilm::new(1.0).unwrap();
    film.wet_on(&mut wet, At::new(point)).unwrap();
    assert!(film.volume() > 0.0 && (wet.volume() + f64::from(film.volume()) - 0.02).abs() < 1e-6);
    film.drip(
        &mut wet,
        At::new(Vec3::new(2.5, 0.5, 1.4)),
        Vec3::ZERO,
        0.002,
    )
    .unwrap();
    assert!(wet.parcels()[0].position.z > 1.0 && film.volume() > 0.0);
    for _ in 0..60 {
        wet.step(1.0 / 60.0, 0.0).unwrap();
    }
    assert!(wet.evaporated() > 0.0);
    assert!((wet.volume() + wet.evaporated() + f64::from(film.volume()) - 0.02).abs() < 1e-6);
}

#[test]
fn impact_breakup_obeys_viscosity_and_is_conservative_at_full_capacity() {
    let run = |viscosity, capacity| {
        let material = Material {
            viscosity,
            ..Material::WATER
        };
        let mut water = basin(material);
        water.pour(voxel(3, 0, 1), 0.6).unwrap();
        for _ in 0..capacity {
            water
                .emit(knorke_physics::liquid::Parcel {
                    position: Vec3::new(0.5, 0.5, 1.4),
                    velocity: Vec3::ZERO,
                    volume: 0.001,
                })
                .unwrap();
        }
        let before = water.volume();
        let spray = water.splash(
            At::new(Vec3::new(3.5, 0.5, 0.63)),
            Vec3::new(0.0, 0.0, -4.0),
            0.05,
        );
        assert!((water.volume() - before).abs() < 1e-6);
        spray
    };
    assert!(run(0.001, 0) > 4.0 * run(5.0, 0));
    assert_eq!(run(0.001, 128), 0.0);
}

#[test]
fn gravity_is_a_scene_parameter_for_both_water_flow_and_falling_drops() {
    let run = |gravity| {
        let mut water = basin(Material::WATER);
        water
            .emit(knorke_physics::liquid::Parcel {
                position: Vec3::new(0.5, 0.5, 1.4),
                velocity: Vec3::ZERO,
                volume: 0.01,
            })
            .unwrap();
        water.step(0.2, gravity).unwrap();
        water.parcels()[0].position.z
    };
    assert_eq!(run(0.0), 1.4);
    assert!(run(9.81) < run(1.62));
}

#[test]
fn narrow_jet_is_slower_and_breaks_up_less_in_viscous_liquid() {
    let nozzle = Nozzle {
        diameter: 0.005,
        length: 0.025,
        pressure: 30_000.0,
        spread: 0.12,
    };
    let launch = |material| {
        let mut liquid = basin(material);
        let amount = liquid
            .spray(
                nozzle,
                At::new(Vec3::new(0.5, 0.5, 1.0)),
                Vec3::new(0.0, 1.0, 0.0),
                0.1,
                0.05,
                Tick(0),
            )
            .unwrap();
        let speed = liquid.parcels()[0].velocity.length();
        assert!((liquid.volume() - f64::from(amount)).abs() < 1e-7);
        (amount, speed, liquid.parcels().len())
    };
    let water = launch(Material::WATER);
    let oil = launch(Material {
        viscosity: 0.85,
        ..Material::WATER
    });
    assert!(water.0 > oil.0 && water.1 > oil.1 && water.2 > oil.2);
}

#[test]
fn prescribed_pulse_keeps_the_unemitted_part_with_its_source() {
    let mut liquid = Liquid::new(
        GridFrame3::cube(Vec3::new(0.0, 0.0, 0.0), 1.0),
        [1, 1, 2],
        [false; 2],
        Material::WATER,
        Options::default(),
    )
    .unwrap()
    .with_parcel_capacity(2);
    let pulse = JetPulse {
        volume: 0.025,
        speed: 2.5,
        spread: 0.05,
        parcels: 5,
    };
    let amount = liquid
        .emit_jet(
            pulse,
            At::new(Vec3::new(0.5, 0.5, 0.8)),
            Vec3::new(1.0, 0.0, 0.0),
            Tick(2),
        )
        .unwrap();
    assert!((amount - 0.01).abs() < 1e-7);
    assert_eq!(liquid.parcels().len(), 2);
    assert!((liquid.volume() - f64::from(amount)).abs() < 1e-7);
}

#[test]
fn falling_body_displaces_water_and_sheds_airborne_spray() {
    let mut water = basin(Material::WATER);
    for x in 0..8 {
        for y in 0..2 {
            water.pour(voxel(x, y, 1), 0.68).unwrap();
        }
    }
    let before = water.volume();
    let mut world = World::<D3>::default();
    world
        .insert(
            &BodyDesc::dynamic(Shape3::sphere(0.48))
                .at(Vec3::new(3.5, 0.55, 1.43))
                .moving(Vec3::new(0.0, 0.0, -3.1), Vec3::ZERO)
                .material(1400.0, 0.4, 0.0),
        )
        .unwrap();
    let mut events = EventQueue::new();
    for tick in 0..28 {
        world
            .step_with_liquid(&mut water, Tick(tick), &Serial, &mut NoProbe, &mut events)
            .unwrap();
    }
    assert!(
        water
            .velocity_at(At::new(Vec3::new(4.5, 0.5, 0.2)))
            .length()
            > 0.001
    );
    assert!(!water.parcels().is_empty());
    assert!((water.volume() - before).abs() < 1e-5);
}

#[test]
fn a_light_body_floats_in_the_water_it_displaces() {
    let size = [10, 10, 5];
    let edge = 0.2;
    let frame = GridFrame3::cube(Vec3::ZERO, edge);
    let options = Options::default();
    let mut liquid = Liquid::new(frame, size, &[false; 500][..], Material::WATER, options)
        .unwrap()
        .with_inertial_flow();
    for (z, full) in [(0, 1.0), (1, 1.0), (2, 0.5)] {
        for i in 0..100 {
            let cell = At::new(IVec3::new(i % 10, i / 10, z));
            liquid.pour(cell, full * edge * edge * edge).unwrap();
        }
    }
    let mut world = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
    for (at, half) in [
        (Vec3::new(1.0, 1.0, -0.5), Vec3::new(2.0, 2.0, 0.5)),
        (Vec3::new(-0.5, 1.0, 1.0), Vec3::new(0.5, 2.0, 1.0)),
        (Vec3::new(2.5, 1.0, 1.0), Vec3::new(0.5, 2.0, 1.0)),
        (Vec3::new(1.0, -0.5, 1.0), Vec3::new(2.0, 0.5, 1.0)),
        (Vec3::new(1.0, 2.5, 1.0), Vec3::new(2.0, 0.5, 1.0)),
    ] {
        let side = BodyDesc::fixed(Shape3::cuboid(half)).at(at);
        world.insert(&side).unwrap();
    }
    let light = Shape3::cuboid(Vec3::new(0.25, 0.25, 0.2));
    let light = BodyDesc::dynamic(light)
        .at(Vec3::new(1.0, 1.0, 0.25))
        .material(280.0, 0.5, 0.0);
    let light = world.insert(&light).unwrap();
    let mut events = EventQueue::new();
    let (mut lowest, mut highest) = (f32::MAX, 0.0_f32);
    for tick in 0..600 {
        world
            .step_with_liquid(&mut liquid, Tick(tick), &Serial, &mut NoProbe, &mut events)
            .unwrap();
        if tick > 300 {
            let z = world.body(light).unwrap().position().z;
            (lowest, highest) = (det::min(lowest, z), det::max(highest, z));
        }
    }
    println!("its middle stays between {lowest} and {highest}");
    assert!(lowest > 0.45 && highest < 0.95, "{lowest} {highest}");
}

#[test]
fn sub_voxel_cup_walls_still_displace_water() {
    let mut water = basin(Material::WATER);
    for x in 0..8 {
        for y in 0..2 {
            water.pour(voxel(x, y, 1), 1.0).unwrap();
        }
    }
    let before = water.volume();
    let mut world = World::<D3>::default();
    let shape = knorke_physics::CupShape::new(0.15, 0.18, 0.02).unwrap();
    world
        .insert(&BodyDesc::kinematic(Shape3::Cup(shape)).at(Vec3::new(3.5, 0.5, 0.52)))
        .unwrap();
    world
        .step_with_liquid(
            &mut water,
            Tick(0),
            &Serial,
            &mut NoProbe,
            &mut EventQueue::new(),
        )
        .unwrap();
    assert!(water.fill(voxel(3, 0, 2)).unwrap() > 0.001);
    assert!((water.volume() - before).abs() < 1e-5);
}

struct PressureScene(Liquid);

impl PressureScene {
    fn new() -> Self {
        Self(basin(Material::WATER).with_drying(0.001).unwrap())
    }

    fn bytes(&self) -> SnapshotBuf {
        let mut bytes = SnapshotBuf::new();
        self.save(&mut bytes);
        bytes
    }
}

impl Simulation for PressureScene {
    type Command = f32;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.0);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut reader = Reader::new(bytes);
        restore(&mut reader, &mut self.0)?;
        reader.finish("test.liquid_inertial")
    }

    fn step(&mut self, _: Tick, volumes: &[f32]) {
        for &volume in volumes {
            self.0.pour(voxel(1, 0, 1), volume).unwrap();
        }
        self.0.step(1.0 / 60.0, 9.81).unwrap();
    }
}

#[test]
fn inertial_and_drying_state_replays() {
    let mut scene = PressureScene::new();
    scene.0.pour(voxel(1, 0, 1), 0.3).unwrap();
    let mut recorder = Recorder::start(
        &scene,
        Tick(0),
        ReplayHeader {
            app: "inertial liquid".into(),
            seed: Seed(0),
        },
        RecordOptions {
            checksum_every: 1,
            keyframe_every: 8,
            window: None,
        },
    );
    for tick in 0..65 {
        let commands = if tick == 16 { &[0.2][..] } else { &[][..] };
        recorder.step(&mut scene, Tick(tick), commands);
    }
    assert!(scene.0.evaporated() > 0.0);
    let log = recorder.into_log();
    let mut restored = PressureScene::new();
    assert_eq!(verify(&mut restored, &log).unwrap().ticks, 65);
    seek(&mut restored, &log, Tick(65)).unwrap();
    assert_eq!(scene.bytes().bytes(), restored.bytes().bytes());
}

fn voxel(x: i32, y: i32, z: i32) -> At<Voxel, IVec3> {
    At::new(IVec3::new(x, y, z))
}
