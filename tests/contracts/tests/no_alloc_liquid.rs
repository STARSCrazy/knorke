//! Contract for the preallocated liquid grid, drop pool and snapshot restore.

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_math::{At, GridFrame, IVec2, Vec3};
use knorke_physics::liquid::{Drop, JetPulse, Liquid, Liquid3, Material, Options};
use knorke_types::{Reader, SnapshotBuf, Tick, restore};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn liquid_tick_and_restore_do_not_allocate() {
    let mut liquid = Liquid::new(
        GridFrame::UNIT,
        3,
        &[0.0; 9],
        16,
        Material::WATER,
        Options::default(),
    )
    .unwrap();
    let centre = At::new(IVec2::new(1, 1));
    liquid.pour(centre, 0.5).unwrap();
    liquid
        .emit(Drop {
            position: Vec3::new(1.5, 1.5, 0.4),
            velocity: Vec3::ZERO,
            volume: 0.005,
        })
        .unwrap();
    let mut initial = SnapshotBuf::new();
    initial.save(&liquid);
    let drop = Drop {
        position: Vec3::new(1.5, 1.5, 0.8),
        velocity: Vec3::ZERO,
        volume: 0.01,
    };
    let mut volume = Liquid3::new(
        GridFrame::UNIT,
        0.0,
        [1, 1, 3],
        [true, false, false],
        Material::WATER,
        Options::default(),
    )
    .unwrap()
    .with_inertial_flow()
    .with_drying(0.002)
    .unwrap()
    .with_drop_capacity(4);
    let mut initial_volume = SnapshotBuf::new();
    initial_volume.save(&volume);
    let airborne = Drop {
        position: Vec3::new(0.5, 0.5, 1.05),
        ..drop
    };
    let before = allocations();
    for _ in 0..100 {
        restore(&mut Reader::new(initial.bytes()), &mut liquid).unwrap();
        liquid.rain(1.0 / 60.0, [0.00006; 9]).unwrap();
        liquid.pump(centre, drop).unwrap();
        for _ in 0..12 {
            liquid.step(1.0 / 60.0, 9.81).unwrap();
        }
        restore(&mut Reader::new(initial_volume.bytes()), &mut volume).unwrap();
        volume.emit(airborne).unwrap();
        volume
            .emit_jet(
                JetPulse {
                    volume: 0.001,
                    speed: 0.8,
                    spread: 0.2,
                    parcels: 2,
                },
                Vec3::new(0.5, 0.5, 1.8),
                Vec3::new(0.0, 0.0, -1.0),
                Tick(2),
            )
            .unwrap();
        volume.rain(1.0 / 60.0, [0.002]).unwrap();
        for _ in 0..12 {
            volume.step(1.0 / 60.0, 9.81).unwrap();
        }
    }
    assert_eq!(allocations() - before, 0);
}
