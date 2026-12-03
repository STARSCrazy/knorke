//! Liquid volume, coupling, optics and replay contracts.

use knorke_math::{At, GridFrame, IVec2, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{Drop, Liquid, Material, Optics, Options, Reservoir, Transport};
use knorke_physics::{BodyDesc, Settings, Shape3, World3};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_types::{EventQueue, Reader, Seed, Serial, SnapshotBuf, SnapshotError, Tick, restore};

#[test]
fn closed_domain_conserves_volume_and_viscosity_slows_flow() {
    let left = At::new(IVec2::ZERO);
    let right = At::new(IVec2::new(1, 0));
    let run = |viscosity| {
        let material = Material {
            viscosity,
            ..Material::WATER
        };
        let mut liquid = Liquid::new(
            GridFrame::UNIT,
            2,
            &[0.0, 0.0],
            1,
            material,
            Options::default(),
        )
        .unwrap();
        liquid.pour(left, 1.0).unwrap();
        liquid
            .emit(Drop {
                position: Vec3::new(0.5, 0.5, 0.2),
                velocity: Vec3::ZERO,
                volume: 0.25,
            })
            .unwrap();
        for _ in 0..30 {
            liquid.step(1.0 / 60.0, 9.81).unwrap();
        }
        assert!(liquid.drops().is_empty());
        assert!((liquid.volume() - 1.25).abs() < 0.00001);
        liquid.depth(right).unwrap()
    };
    assert!(run(0.001) > run(100.0));
}

#[test]
fn wetting_lubricates_and_buoyancy_lifts_a_light_body() {
    let options = Options {
        flow: false,
        ..Options::default()
    };
    let mut liquid = Liquid::new(GridFrame::UNIT, 1, &[0.0], 0, Material::WATER, options).unwrap();
    let centre = GridFrame::UNIT.center(At::new(IVec2::ZERO));
    assert_eq!(liquid.friction_at(centre, 0.8), 0.8);
    liquid.pour(At::new(IVec2::ZERO), 1.0).unwrap();
    assert!((liquid.friction_at(centre, 0.8) - 0.52).abs() < 1e-6);
    let mut world = World3::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
    let body = world
        .insert(
            &BodyDesc::dynamic(Shape3::Sphere { radius: 0.2 })
                .at(Vec3::new(0.5, 0.5, 0.6))
                .material(500.0, 0.8, 0.0),
        )
        .unwrap();
    world
        .step_with_liquid(
            &mut liquid,
            Tick(0),
            &Serial,
            &mut NoProbe,
            &mut EventQueue::new(),
        )
        .unwrap();
    assert!(world.body(body).unwrap().linear_velocity().z > 0.0);
}

#[test]
fn optics_handles_total_reflection_attenuation_and_flat_caustics() {
    let optics = Optics {
        caustics: true,
        ..Optics::default()
    };
    let water = Material::WATER.optical;
    let normal = Vec3::new(0.0, 0.0, 1.0);
    let down = water.interface(-normal, normal, optics);
    assert!((down.reflectance - 0.0204).abs() < 0.0001);
    let grazing = water.interface(Vec3::new(0.96, 0.0, 0.28), normal, optics);
    assert_eq!(grazing.reflectance, 1.0);
    assert!(grazing.transmission.is_none());
    let transport = water.transport(1.0, optics);
    assert!(transport.transmittance.x < transport.transmittance.z);
    assert!(transport.in_scatter.z > 0.0);
    let mut liquid = Liquid::new(
        GridFrame::UNIT,
        2,
        &[0.0; 4],
        0,
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    for (x, y) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        liquid.pour(At::new(IVec2::new(x, y)), 1.0).unwrap();
    }
    assert_eq!(
        liquid.caustic_gain(At::new(IVec2::ZERO), -normal, 0.0, optics),
        1.0
    );

    let mut lens = Liquid::new(
        GridFrame::UNIT,
        3,
        &[0.0; 9],
        0,
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    for y in 0i32..3 {
        for x in 0i32..3 {
            let depth = 2.0 - 0.3 * ((x - 1).pow(2) + (y - 1).pow(2)) as f32;
            lens.pour(At::new(IVec2::new(x, y)), depth).unwrap();
        }
    }
    let centre = At::new(IVec2::new(1, 1));
    assert!(lens.caustic_gain(centre, -normal, 0.0, optics) > 1.0);
    assert_eq!(
        lens.caustic_gain(centre, -normal, 0.0, Optics::default()),
        1.0
    );
}

#[test]
fn rejected_drop_keeps_water_in_the_container() {
    let mut liquid = Liquid::new(
        GridFrame::UNIT,
        1,
        &[0.0],
        1,
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    let mut cup = Reservoir::new(1.0, 0.75).unwrap();
    let drip = Drop {
        position: Vec3::new(0.5, 0.5, 0.1),
        velocity: Vec3::ZERO,
        volume: 0.25,
    };
    assert_eq!(cup.release(&mut liquid, drip).unwrap(), 0.25);
    assert!(cup.release(&mut liquid, drip).is_err());
    assert_eq!(cup.volume(), 0.5);
    assert_eq!(liquid.volume() + f64::from(cup.volume()), 0.75);
}

#[test]
fn wet_terrain_changes_rigid_body_contact_friction() {
    let slide = |wet| {
        let frame = GridFrame::square(knorke_math::Vec2::ZERO, 10.0);
        let material = Material {
            friction_ratio: 0.0,
            adhesion: 0.02,
            ..Material::WATER
        };
        let mut liquid = Liquid::new(frame, 1, &[0.0], 0, material, Options::default()).unwrap();
        if wet {
            liquid.pour(At::new(IVec2::ZERO), 2.0).unwrap();
        }
        let mut world = World3::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
        world
            .insert(
                &BodyDesc::fixed(Shape3::cuboid(Vec3::new(5.0, 5.0, 0.5)))
                    .at(Vec3::new(5.0, 5.0, -0.5))
                    .material(1.0, 0.8, 0.0),
            )
            .unwrap();
        let slider = world
            .insert(
                &BodyDesc::dynamic(Shape3::cuboid(Vec3::new(0.25, 0.25, 0.25)))
                    .at(Vec3::new(5.0, 5.0, 0.25))
                    .material(500.0, 0.8, 0.0)
                    .moving(Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO)
                    .fixed_rotation(),
            )
            .unwrap();
        let mut events = EventQueue::new();
        for tick in 0..15 {
            world
                .step_with_liquid(&mut liquid, Tick(tick), &Serial, &mut NoProbe, &mut events)
                .unwrap();
        }
        world.body(slider).unwrap().linear_velocity().x
    };
    assert!(slide(true) > slide(false) + 0.5);
}

struct Sim(Liquid);

#[test]
fn rain_respects_cover_and_invalid_input_is_atomic() {
    let mut liquid = Liquid::new(
        GridFrame::UNIT,
        2,
        &[0.0; 2],
        0,
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    assert!(liquid.rain(0.5, [0.002, f32::NAN]).is_err());
    assert_eq!(liquid.volume(), 0.0);
    liquid.rain(0.5, [0.002, 0.0]).unwrap();
    assert_eq!(liquid.depth(At::new(IVec2::ZERO)), Some(0.001));
    assert_eq!(liquid.wetness(At::new(IVec2::new(1, 0))), Some(0.0));
    assert!(liquid.drops().is_empty());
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

impl Sim {
    fn new() -> Self {
        Self(
            Liquid::new(
                GridFrame::UNIT,
                2,
                &[0.0, -0.5],
                16,
                Material::WATER,
                Options::default(),
            )
            .unwrap(),
        )
    }

    fn bytes(&self) -> SnapshotBuf {
        let mut bytes = SnapshotBuf::new();
        self.save(&mut bytes);
        bytes
    }
}

impl Simulation for Sim {
    type Command = f32;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.0);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut reader = Reader::new(bytes);
        restore(&mut reader, &mut self.0)?;
        reader.finish("test.liquid")
    }

    fn step(&mut self, _: Tick, volumes: &[f32]) {
        for &volume in volumes {
            self.0
                .emit(Drop {
                    position: Vec3::new(0.5, 0.5, 0.1),
                    velocity: Vec3::ZERO,
                    volume,
                })
                .unwrap();
        }
        self.0.step(1.0 / 60.0, 9.81).unwrap();
    }
}

#[test]
fn airborne_and_settled_liquid_replay_and_seek() {
    let mut sim = Sim::new();
    let mut recorder = Recorder::start(
        &sim,
        Tick(0),
        ReplayHeader {
            app: "liquid".into(),
            seed: Seed(0),
        },
        RecordOptions {
            checksum_every: 1,
            keyframe_every: 5,
            window: None,
        },
    );
    for step in 0..24 {
        let commands = if step % 3 == 0 { &[0.03][..] } else { &[][..] };
        recorder.step(&mut sim, Tick(step), commands);
    }
    let log = recorder.into_log();
    assert_eq!(verify(&mut Sim::new(), &log).unwrap().ticks, 24);
    let mut sought = Sim::new();
    seek(&mut sought, &log, Tick(24)).unwrap();
    assert_eq!(sought.bytes().bytes(), sim.bytes().bytes());
}
