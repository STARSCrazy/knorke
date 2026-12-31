//! The GPU picture of the C API (`pr_set_gpu`, feature `gpu`) against the CPU picture of the
//! same calls: the Wizardry-style scene of `common` with light, shadows, fog, alpha blending
//! and palette, and with the switches of `parity.rs`. RGBA within `ParityBudget::LIT3D`, as
//! `knorke-render3d` against the CPU; palette indices may differ only where the colour does.
#![cfg(feature = "gpu")]

mod common;

use knorke_contract_tests::parity::{ParityBudget, compare_rgba8};
use knorke_gpu::test_support::{any_device, skip};

fn check(full: bool) {
    // the library opens its own; this one tells whether there is a GPU, and lets the tests take turns
    let Some(_device) = any_device() else {
        return;
    };
    let cpu = common::render(full, false).unwrap();
    let Some(gpu) = common::render(full, true) else {
        return skip("no GPU device for pr_set_gpu").unwrap_or(());
    };
    let (w, h) = (common::W as u32, common::H as u32);
    for (k, (c, g)) in cpu.iter().zip(&gpu).enumerate() {
        let report = compare_rgba8(&c.rgba, &g.rgba, w, h, &[], &ParityBudget::LIT3D).unwrap();
        report.print(&format!("frame {k} (full {full})"), "LIT3D");
        assert!(report.within(&ParityBudget::LIT3D), "frame {k}: {report:?}");
        // an index differs only where the colour does (the GPU's colour maps back to its index)
        let differing_index = c
            .indexed
            .iter()
            .zip(&g.indexed)
            .filter(|(a, b)| a != b)
            .count();
        assert!(differing_index as u64 <= report.differing, "frame {k}");
        // depth and picks are the CPU's
        assert_eq!(c.depth, g.depth, "frame {k}");
        assert_eq!(c.picks, g.picks, "frame {k}");
    }
}

#[test]
fn gpu_picture_matches_the_cpu_with_light_fog_and_blending() {
    check(true);
}

#[test]
fn gpu_picture_matches_the_cpu_with_the_parity_switches() {
    check(false);
}
