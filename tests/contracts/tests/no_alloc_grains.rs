//! Contact history, spatial index, fractures and restore must fit the declared budget.
use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_math::Vec3;
use knorke_observe::NoProbe;
use knorke_physics::grains::*;
use knorke_types::{Reader, SnapshotBuf, Tick, restore};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn bounded_grains() {
    let mut g = Grains::new(
        0.1,
        Capacity {
            grains: 64,
            bonds: 640,
            bridges: 512,
        },
    )
    .unwrap();
    for i in 0..64 {
        let at = Vec3::new((i % 8) as f32, (i / 8) as f32, 1.) * 0.199;
        g.add(Grain::new(at, Material::WET)).unwrap();
    }
    g.lattice(0, [8, 8, 1], Elastic::GLASS).unwrap();
    let mut buf = SnapshotBuf::new();
    g.step(Tick(0), 1. / 60., 4, Vec3::ZERO, &mut [], &mut NoProbe)
        .unwrap();
    buf.save(&g);
    assert!(g.bridge_count() > 0);
    let start = allocations();
    for i in 1..16 {
        g.kick(63, Vec3::new(5., 5., 0.)).unwrap();
        g.step(Tick(i), 1. / 60., 4, Vec3::ZERO, &mut [], &mut NoProbe)
            .unwrap();
        assert!(!g.fractures().is_empty());
        restore(&mut Reader::new(buf.bytes()), &mut g).unwrap();
        buf.clear();
        buf.save(&g);
    }
    assert_eq!(allocations(), start);
}
