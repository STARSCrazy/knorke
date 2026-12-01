//! Contract: the physics scenes give frozen checksums on every platform and with every
//! executor (ADR 0011, ADR 0033). The chain covers the world snapshot of every tick.
//!
//! If this fails on one platform only, physics code uses a platform-dependent operation.
//! If it fails everywhere after an intended change to the physics, update the constants and
//! say so in the commit message – recorded replays with physics become invalid.

use knorke_contract_tests::physics_scene::{pile_2d, shake_2d, shake_3d, yard_3d};
use knorke_observe::NoProbe;
use knorke_types::{Checksum, EventQueue, Parallel, Serial, SnapshotBuf, StableHasher, Tick};
use std::hash::Hasher;

const TICKS: u64 = 480;
const GOLDEN_2D: Checksum = Checksum(0x617B_08C1_608C_8E83);
const GOLDEN_3D: Checksum = Checksum(0x7A23_525D_B257_494E);

fn run_2d<P: Parallel>(par: &P) -> Checksum {
    let mut w = pile_2d(120);
    let mut ev = EventQueue::default();
    let mut buf = SnapshotBuf::new();
    let mut chain = StableHasher::default();
    for t in 0..TICKS {
        shake_2d(&mut w, t);
        w.step(Tick(t), par, &mut NoProbe, &mut ev);
        buf.clear();
        buf.save(&w);
        chain.write_u64(buf.checksum().0);
    }
    Checksum(chain.finish())
}

fn run_3d<P: Parallel>(par: &P) -> Checksum {
    let mut w = yard_3d(96);
    let mut ev = EventQueue::default();
    let mut buf = SnapshotBuf::new();
    let mut chain = StableHasher::default();
    for t in 0..TICKS {
        shake_3d(&mut w, t);
        w.step(Tick(t), par, &mut NoProbe, &mut ev);
        buf.clear();
        buf.save(&w);
        chain.write_u64(buf.checksum().0);
    }
    Checksum(chain.finish())
}

#[test]
fn physics_fingerprint_is_frozen() {
    let (a, b) = (run_2d(&Serial), run_3d(&Serial));
    println!("physics fingerprint 2d = {:#018X}, 3d = {:#018X}", a.0, b.0);
    assert_eq!(
        a, GOLDEN_2D,
        "2d physics fingerprint changed: {:#018X}",
        a.0
    );
    assert_eq!(
        b, GOLDEN_3D,
        "3d physics fingerprint changed: {:#018X}",
        b.0
    );
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn physics_fingerprint_is_executor_independent() {
    use knorke_exec::{Rayon, ScopedThreads};
    let pool = Rayon::with_threads(3).unwrap();
    let scoped = ScopedThreads::available();
    assert_eq!(pool.install(|| run_2d(&pool)), run_2d(&Serial));
    assert_eq!(run_3d(&scoped), run_3d(&Serial));
}
