//! Three-dimensional flow under roofs and around solid cells.

use knorke_math::{GridFrame, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{Drop, Liquid3, Material, Optics, Options, Reservoir};
use knorke_physics::{BodyDesc, Settings, Shape3, World3};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_types::{EventQueue, Reader, Seed, Serial, SnapshotBuf, SnapshotError, Tick, restore};

#[test]
fn viscosity_slows_three_dimensional_flow_independently_of_lubrication() {
    let run = |viscosity, friction_ratio, enabled| {
        let material = Material {
            viscosity,
            friction_ratio,
            ..Material::WATER
        };
        let options = Options {
            viscosity: enabled,
            ..Options::default()
        };
        let mut liquid = Liquid3::new(
            GridFrame::UNIT,
            0.0,
            [2, 1, 2],
            [true, true, false, false],
            material,
            options,
        )
        .unwrap();
        liquid.pour([0, 0, 1], 0.8).unwrap();
        for _ in 0..45 {
            liquid.step(1.0 / 60.0, 9.81).unwrap();
        }
        assert!((liquid.volume() - 0.8).abs() < 1e-6);
        liquid.fill([1, 0, 1]).unwrap()
    };
    assert!(run(0.001, 0.9, true) > run(50.0, 0.02, true) + 0.08);
    assert_eq!(run(0.001, 0.9, true), run(0.001, 0.02, true));
    assert_eq!(run(0.001, 0.9, false), run(50.0, 0.02, false));
}

#[test]
fn wetted_voxels_change_three_dimensional_rigid_contact_friction() {
    let run = |friction_ratio, wet, wetting| {
        let material = Material {
            friction_ratio,
            adhesion: 0.01,
            ..Material::WATER
        };
        let options = Options {
            flow: false,
            viscosity: false,
            wetting,
            ..Options::default()
        };
        let mut liquid = Liquid3::new(
            GridFrame::UNIT,
            -1.0,
            [4, 1, 2],
            [true, true, true, true, false, false, false, false],
            material,
            options,
        )
        .unwrap();
        if wet {
            for x in 0..4 {
                liquid.pour([x, 0, 1], 0.01).unwrap();
            }
        }
        let mut world = World3::default();
        world
            .insert(
                &BodyDesc::fixed(Shape3::cuboid(Vec3::new(2.0, 0.5, 0.5)))
                    .at(Vec3::new(2.0, 0.5, -0.5))
                    .material(1.0, 0.8, 0.0),
            )
            .unwrap();
        let cube = world
            .insert(
                &BodyDesc::dynamic(Shape3::cuboid(Vec3::new(0.2, 0.2, 0.2)))
                    .at(Vec3::new(1.0, 0.5, 0.2))
                    .material(1000.0, 0.8, 0.0)
                    .fixed_rotation()
                    .moving(Vec3::new(2.0, 0.0, 0.0), Vec3::ZERO),
            )
            .unwrap();
        let mut events = EventQueue::new();
        for tick in 0..16 {
            world
                .step_with_liquid_volume(
                    &mut liquid,
                    Tick(tick),
                    &Serial,
                    &mut NoProbe,
                    &mut events,
                )
                .unwrap();
        }
        world.body(cube).unwrap().linear_velocity().x
    };
    let dry = run(0.04, false, true);
    assert!(run(0.04, true, true) > dry + 0.75);
    assert!((run(0.04, true, false) - dry).abs() < 1e-5);
    assert!((run(1.0, true, true) - dry).abs() < 1e-5);
}

#[test]
fn stacked_water_levels_share_the_same_horizontal_coordinates() {
    // Two stacked floors. The centre of each floor holds the water above it.
    let mut solid = [false; 12];
    solid[3] = true;
    solid[7] = true;
    let mut water = Liquid3::new(
        GridFrame::UNIT,
        0.0,
        [3, 1, 4],
        solid,
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    water.pour([0, 0, 0], 0.25).unwrap();
    water.pour([0, 0, 2], 0.75).unwrap();
    water.step(1.0 / 60.0, 9.81).unwrap();
    assert!(water.fill_at(Vec3::new(0.5, 0.5, 0.1)) > 0.0);
    assert!(water.fill_at(Vec3::new(0.5, 0.5, 2.1)) > 0.0);
    assert_eq!(water.fill([0, 0, 1]), None);
    assert!((water.volume() - 1.0).abs() < 1e-6);
}

#[test]
fn rain_collects_on_a_roof_and_snapshot_preserves_layers() {
    let make = || {
        Liquid3::new(
            GridFrame::UNIT,
            0.0,
            [1, 1, 5],
            [true, false, true, false, false],
            Material::WATER,
            Options::default(),
        )
        .unwrap()
    };
    let mut water = make();
    assert!((water.rain(0.5, [0.4]).unwrap() - 0.2).abs() < 1e-6);
    for _ in 0..90 {
        water.step(1.0 / 60.0, 9.81).unwrap();
    }
    assert_eq!(water.fill([0, 0, 1]), Some(0.0));
    assert!(water.fill([0, 0, 3]).unwrap() > 0.19);
    let mut snapshot = SnapshotBuf::new();
    snapshot.save(&water);
    let mut restored = make();
    restore(&mut Reader::new(snapshot.bytes()), &mut restored).unwrap();
    assert_eq!(restored.fill([0, 0, 3]), water.fill([0, 0, 3]));
    assert_eq!(restored.volume(), water.volume());
}

#[test]
fn moving_outlet_preserves_rejected_volume_and_rigid_body_floats() {
    let mut water = Liquid3::new(
        GridFrame::UNIT,
        0.0,
        [1, 1, 2],
        [true, false],
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    let mut cup = Reservoir::new(1.5, 1.5).unwrap();
    assert_eq!(
        cup.release_into_volume(&mut water, Vec3::new(0.5, 0.5, 1.5), 1.5)
            .unwrap(),
        1.0
    );
    assert_eq!(cup.volume(), 0.5);
    let mut world = World3::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
    let handle = world
        .insert(
            &BodyDesc::dynamic(Shape3::sphere(0.2))
                .at(Vec3::new(0.5, 0.5, 1.5))
                .material(500.0, 0.5, 0.0),
        )
        .unwrap();
    world
        .step_with_liquid_volume(
            &mut water,
            Tick(0),
            &Serial,
            &mut NoProbe,
            &mut EventQueue::new(),
        )
        .unwrap();
    assert!(world.body(handle).unwrap().linear_velocity().z > 0.0);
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
    let options = Optics {
        caustics: true,
        ..Optics::default()
    };
    assert_eq!(
        Material::WATER
            .optical
            .projected_caustic_gain(surface, -normal, receiver, options),
        1.0
    );
}

struct DropScene(Liquid3);

#[test]
fn drop_on_a_full_voxel_joins_the_free_volume_above_it() {
    let options = Options {
        flow: false,
        ..Options::default()
    };
    let mut liquid = Liquid3::new(
        GridFrame::UNIT,
        0.0,
        [1, 1, 3],
        [true, false, false],
        Material::WATER,
        options,
    )
    .unwrap()
    .with_drop_capacity(1);
    liquid.pour([0, 0, 1], 1.0).unwrap();
    liquid
        .emit(Drop {
            position: Vec3::new(0.5, 0.5, 2.1),
            velocity: Vec3::new(0.0, 0.0, -1.0),
            volume: 0.125,
        })
        .unwrap();
    for _ in 0..16 {
        liquid.step(1.0 / 60.0, 9.81).unwrap();
    }
    assert!(liquid.drops().is_empty());
    assert_eq!(liquid.fill([0, 0, 2]), Some(0.125));
    assert_eq!(liquid.volume(), 1.125);
}

impl DropScene {
    fn new() -> Self {
        Self(
            Liquid3::new(
                GridFrame::UNIT,
                0.0,
                [1, 1, 4],
                [true, false, false, false],
                Material::WATER,
                Options::default(),
            )
            .unwrap()
            .with_drop_capacity(8),
        )
    }

    fn snapshot(&self) -> SnapshotBuf {
        let mut bytes = SnapshotBuf::new();
        self.save(&mut bytes);
        bytes
    }
}

impl Simulation for DropScene {
    type Command = f32;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.0);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut reader = Reader::new(bytes);
        restore(&mut reader, &mut self.0)?;
        reader.finish("test.liquid3")
    }

    fn step(&mut self, _: Tick, volumes: &[f32]) {
        for &volume in volumes {
            self.0
                .emit(Drop {
                    position: Vec3::new(0.5, 0.5, 2.5),
                    velocity: Vec3::ZERO,
                    volume,
                })
                .unwrap();
        }
        self.0.step(1.0 / 60.0, 9.81).unwrap();
    }
}

#[test]
fn airborne_parcels_deposit_conservatively_and_replay_through_impact() {
    let mut scene = DropScene::new();
    let mut recorder = Recorder::start(
        &scene,
        Tick(0),
        ReplayHeader {
            app: "volumetric liquid".into(),
            seed: Seed(0),
        },
        RecordOptions {
            checksum_every: 1,
            keyframe_every: 5,
            window: None,
        },
    );
    for tick in 0..52 {
        let sources = if tick == 0 { &[0.25][..] } else { &[][..] };
        recorder.step(&mut scene, Tick(tick), sources);
    }
    assert!(scene.0.drops().is_empty());
    assert_eq!(scene.0.fill([0, 0, 1]), Some(0.25));
    let log = recorder.into_log();
    assert_eq!(verify(&mut DropScene::new(), &log).unwrap().ticks, 52);
    let mut restored = DropScene::new();
    seek(&mut restored, &log, Tick(17)).unwrap();
    assert_eq!(restored.0.drops().len(), 1);
    seek(&mut restored, &log, Tick(52)).unwrap();
    assert_eq!(scene.snapshot().bytes(), restored.snapshot().bytes());
}
