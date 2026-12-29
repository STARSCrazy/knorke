//! Physics step cost (ADR 0033). Run: `cargo bench -p knorke-contract-tests --bench physics`.
//! Plain `Instant` timing over whole phases of the shared scenes: falling (all awake),
//! settled (mostly asleep) and after an explosion; serial and on a rayon pool.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use knorke_contract_tests::physics_scene::{pile_2d, shake_2d, shake_3d, yard_3d};
use knorke_exec::Rayon;
use knorke_observe::NoProbe;
use knorke_physics::Dim;
use knorke_types::{EventQueue, Parallel, Serial, Tick};
use std::time::Instant;

#[path = "../../../crates/knorke-integration/examples/grain_lab/scenes.rs"]
mod scenes;

fn materials() {
    for scene in scenes::ALL {
        let mut lab = scenes::Lab::new(scene);
        let mut samples = [0.; scenes::TICKS as usize];
        for (i, sample) in samples.iter_mut().enumerate() {
            let start = Instant::now();
            lab.step(i as u32, None);
            *sample = start.elapsed().as_secs_f64() * 1e3;
        }
        if scene == scenes::Scene::Vessel {
            assert!(lab.cracks > 0);
            assert_eq!(lab.broken_glass().count(), lab.cracks);
        }
        samples.sort_unstable_by(f64::total_cmp);
        println!(
            "{}: {} particles, median {:.3} ms, p95 {:.3} ms",
            scene.info().0,
            lab.g.particles().len(),
            samples[samples.len() / 2],
            samples[95 * samples.len() / 100],
        );
    }
}

fn phases<D: Dim, P: Parallel>(
    name: &str,
    mut world: knorke_physics::World<D>,
    shake: impl Fn(&mut knorke_physics::World<D>, u64),
    par: &P,
) {
    let mut ev = EventQueue::default();
    let mut t = 0u64;
    let mut phase = |label: &str, ticks: u64, world: &mut knorke_physics::World<D>| {
        let start = Instant::now();
        let mut awake = 0;
        for _ in 0..ticks {
            shake(world, t);
            world.step(Tick(t), par, &mut NoProbe, &mut ev);
            ev.keep_ticks(Tick(t), 2);
            awake += world.awake_count();
            t += 1;
        }
        let per = start.elapsed().as_secs_f64() * 1e3 / ticks as f64;
        println!(
            "{name:<10} {label:<16} {:>8.3} ms/step   awake ⌀ {:>6.1}",
            per,
            awake as f64 / ticks as f64
        );
    };
    phase("falling", 120, &mut world);
    phase("settling", 80, &mut world);
    phase("blast", 120, &mut world);
    phase("settled", 400, &mut world);
}

fn main() {
    materials();
    println!(
        "{} logical cores, rayon threads: {}\n",
        std::thread::available_parallelism().map_or(1, |c| c.get()),
        Rayon::global().threads()
    );
    let pool = Rayon::global();
    for n in [300usize, 1000] {
        println!("-- 2D pile, {n} bodies");
        phases("serial", pile_2d(n), shake_2d, &Serial);
        pool.install(|| phases("rayon", pile_2d(n), shake_2d, &pool));
    }
    for n in [256usize, 512] {
        println!("-- 3D yard, {n} bodies");
        phases("serial", yard_3d(n), shake_3d, &Serial);
        pool.install(|| phases("rayon", yard_3d(n), shake_3d, &pool));
    }
}
