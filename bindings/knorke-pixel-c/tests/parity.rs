//! Pixel parity with pixelraum @ 81927d8 (ADR 0024): the Wizardry-style scene of `common`, driven
//! through the C API, gives the same bytes (RGBA, palette indices, depth, four picks, three
//! frames) as pixelraum's own C API did. The hash was taken from a scratch build of pixelraum
//! with the identical scene (same calls, same order).
//!
//! Lighting, fog and alpha blending are left out on purpose: since ADR 0013 §6 Knorke computes
//! them in linear light, so those pixels differ from pixelraum by design.
#![allow(unsafe_code, unsafe_op_in_unsafe_fn, missing_docs)]

mod common;

use std::io::Write;

fn fnv1a(d: &[u8]) -> u64 {
    d.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ b as u64).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn same_bytes_as_pixelraum_without_light_fog_and_blending() {
    let mut out = Vec::new();
    for f in common::render(false, false).unwrap() {
        out.write_all(&f.rgba).unwrap();
        out.write_all(&f.indexed).unwrap();
        for d in &f.depth {
            out.write_all(&d.to_le_bytes()).unwrap();
        }
        out.write_all(f.picks.as_bytes()).unwrap();
    }
    assert_eq!(out.len(), 432_784);
    assert_eq!(fnv1a(&out), 0xa713_6e0e_6fff_7175);
}
