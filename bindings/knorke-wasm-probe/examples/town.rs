//! Native headless check of the town: 2 game days, N residents, scripted roadblock 08:00-12:00.
//! `cargo run -p knorke-wasm-probe --release --example town -- [N] [days]`
// A host-side measuring tool: it reads the clock (ADR 0003) and reports timings, not state.
#![allow(clippy::disallowed_methods)]

use knorke_wasm_probe::town::{SEED, Town};
use std::time::Instant;

fn main() {
    let mut args = std::env::args().skip(1);
    let n: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(500);
    let days: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(2);
    let mut town = Town::new(n, SEED, true);
    let (mut total, mut max) = (0.0f64, 0.0f64);
    for _ in 0..days * 1440 {
        let t = Instant::now();
        town.tick();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        total += ms;
        max = if ms > max { ms } else { max };
    }
    println!(
        "N={n} days={days} checksum={:016x} avg={:.4} ms max={:.4} ms stats={:?}",
        town.checksum(),
        total / (days * 1440) as f64,
        max,
        town.counts()
    );
}
