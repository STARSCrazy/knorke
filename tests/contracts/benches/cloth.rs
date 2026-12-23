//! What a piece of cloth over skin costs per picture.
//! Run: `cargo bench -p knorke-contract-tests --bench cloth`.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use knorke_contract_tests::cloth_scene::Sheet;
use knorke_exec::Rayon;
use knorke_types::{Parallel, Serial};
use std::time::Instant;

fn measure(name: &str, pool: &impl Parallel) {
    let mut sheet = Sheet::default();
    let mut times: Vec<f64> = (0..600)
        .map(|_| {
            let start = Instant::now();
            sheet.step(pool);
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let at = |share: usize| times[times.len() * share / 100];
    println!(
        "{name:<10} a quarter under {:.2} ms, half under {:.2} ms",
        at(25),
        at(50)
    );
}

fn main() {
    measure("serial", &Serial);
    for threads in [4, 8] {
        let pool = Rayon::with_threads(threads).expect("threads");
        measure(&format!("rayon {threads}"), &pool);
    }
    measure("rayon all", &Rayon::global());
}
