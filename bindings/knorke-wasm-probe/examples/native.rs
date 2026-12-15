//! The native side of the browser probe: same run, same method (best of 5 batches of 200
//! repetitions of 600 ticks minus the run of 0 ticks), so the numbers can be set side by side.
//! `cargo run -p knorke-wasm-probe --release --example native`
// A host-side measuring tool: it reads the clock (ADR 0003) and compares timings, not state.
#![allow(clippy::disallowed_methods)]

use std::time::Instant;

fn best_ms(ticks: u64) -> f64 {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..200 {
                let _ = knorke_wasm_probe::run(ticks).expect("run");
            }
            t.elapsed().as_secs_f64() * 1000.0 / 200.0
        })
        .fold(f64::MAX, f64::min)
}

fn main() {
    let (sum, _) = knorke_wasm_probe::run(600).expect("run");
    let (base, run) = (best_ms(0), best_ms(600));
    println!("native checksum(600) {sum:016x}");
    println!(
        "native build+0 ticks {base:.3} ms, 600 ticks {run:.3} ms, per tick {:.4} ms",
        (run - base) / 600.0
    );
}
