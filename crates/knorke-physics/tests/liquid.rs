//! Liquid heightfield volume, coupling and replay contracts.

use knorke_math::{At, GridFrame, IVec2, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{LiquidHeightfield, Material, Options, Parcel, Reservoir};
use knorke_physics::{BodyDesc, D3, Settings, Shape3, World};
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
        let mut liquid = LiquidHeightfield::new(
            GridFrame::UNIT,
            2,
            &[0.0, 0.0],
            material,
            Options::default(),
        )
        .unwrap()
        .with_parcel_capacity(1);
        liquid.pour(left, 1.0).unwrap();
        liquid
            .emit(Parcel {
                position: Vec3::new(0.5, 0.5, 0.2),
                velocity: Vec3::ZERO,
                volume: 0.25,
            })
            .unwrap();
        for _ in 0..30 {
            liquid.step(1.0 / 60.0, 9.81).unwrap();
        }
        assert!(liquid.parcels().is_empty());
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
    let mut liquid =
        LiquidHeightfield::new(GridFrame::UNIT, 1, &[0.0], Material::WATER, options).unwrap();
    let ground = At::new(Vec3::new(0.5, 0.5, 0.0));
    assert_eq!(0.8 * liquid.friction_ratio_at(ground), 0.8);
    liquid.pour(At::new(IVec2::ZERO), 1.0).unwrap();
    assert!((0.8 * liquid.friction_ratio_at(ground) - 0.52).abs() < 1e-6);
    let mut world = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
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
fn rejected_drop_keeps_water_in_the_container() {
    let mut liquid = LiquidHeightfield::new(
        GridFrame::UNIT,
        1,
        &[0.0],
        Material::WATER,
        Options::default(),
    )
    .unwrap()
    .with_parcel_capacity(1);
    let mut cup = Reservoir::new(1.0, 0.75).unwrap();
    let drip = Parcel {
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
        let mut liquid =
            LiquidHeightfield::new(frame, 1, &[0.0], material, Options::default()).unwrap();
        if wet {
            liquid.pour(At::new(IVec2::ZERO), 2.0).unwrap();
        }
        let mut world = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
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

struct Sim(LiquidHeightfield);

#[test]
fn rain_respects_cover_and_invalid_input_is_atomic() {
    let mut liquid = LiquidHeightfield::new(
        GridFrame::UNIT,
        2,
        &[0.0; 2],
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    assert!(liquid.rain(0.5, [0.002, f32::NAN]).is_err());
    assert_eq!(liquid.volume(), 0.0);
    liquid.rain(0.5, [0.002, 0.0]).unwrap();
    assert_eq!(liquid.depth(At::new(IVec2::ZERO)), Some(0.001));
    assert_eq!(liquid.wetness(At::new(IVec2::new(1, 0))), Some(0.0));
    assert!(liquid.parcels().is_empty());
}

impl Sim {
    fn new() -> Self {
        Self(
            LiquidHeightfield::new(
                GridFrame::UNIT,
                2,
                &[0.0, -0.5],
                Material::WATER,
                Options::default(),
            )
            .unwrap()
            .with_parcel_capacity(16),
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
                .emit(Parcel {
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

#[test]
fn coupling_rejects_upward_gravity_and_accepts_a_tilted_frame() {
    let mut liquid = LiquidHeightfield::new(
        GridFrame::UNIT,
        1,
        &[0.0],
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    let mut events = EventQueue::new();
    let mut up = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, 9.81)));
    let error = up
        .step_with_liquid(&mut liquid, Tick(0), &Serial, &mut NoProbe, &mut events)
        .unwrap_err();
    assert_eq!(error.code, knorke_physics::liquid::UNSUPPORTED_GRAVITY);
    let mut tilted = World::<D3>::new(Settings::new(Vec3::new(3.2, 0.0, -9.27)));
    tilted
        .step_with_liquid(&mut liquid, Tick(0), &Serial, &mut NoProbe, &mut events)
        .unwrap();
}
