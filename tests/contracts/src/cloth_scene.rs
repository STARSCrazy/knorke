//! A sheet over a rough board that rocks below it, as fine as a skirt over skin: shared by the
//! contract that clothes hang the same on every executor and by the benchmark.

use knorke_animation::{
    Around, Binding, Capsule, Cloth, Fabric, Garment, Joint, Skeleton, Tight, Xform,
};
use knorke_math::{Quat, Vec3, det};
use knorke_types::Parallel;

pub struct Sheet {
    skeleton: Skeleton,
    garment: Garment,
    skin: Tight,
    below: [Cloth; 1],
    pub cloth: Cloth,
    frame: u32,
}

/// The corners of a square metre in `n` by `n` cells.
fn square(n: i32, height: impl Fn(i32, i32) -> f32) -> Vec<Vec3> {
    let side = 1.0 / n as f32;
    let at = |u: i32, v: i32| Vec3::new(side * u as f32, height(u, v), side * v as f32);
    let cells = (0..n * n).map(|i| (i % n, i / n));
    let corners = [(0, 0), (1, 1), (1, 0), (0, 0), (0, 1), (1, 1)];
    cells
        .flat_map(|(u, v)| corners.map(|(a, b)| at(u + a, v + b)))
        .collect()
}

impl Default for Sheet {
    /// 1800 points of cloth over 10000 of skin.
    fn default() -> Self {
        let root = Joint {
            parent: None,
            rest: Xform::IDENTITY,
        };
        let skeleton = Skeleton::new(vec![root]).expect("one joint");
        let corners = square(42, |_, _| 1.0);
        let freedom: Vec<f32> = (corners.iter())
            .map(|p| if p.x < 0.01 { 0.0 } else { 0.5 })
            .collect();
        let rigid = |corners: &[Vec3]| vec![Binding::rigid(0); corners.len()];
        let limb = |i: u8| {
            let a = Vec3::new(0.1 + 0.1 * f32::from(i), 0.8, 0.0);
            Capsule {
                joint: 0,
                a,
                b: a + Vec3::new(0.0, 0.0, 1.0),
                radius: 0.16,
            }
        };
        let limbs = (0..9).map(limb).collect();
        let bindings = rigid(&corners);
        let fabric = Fabric::default();
        let garment = Garment::new(&skeleton, &corners, &bindings, &freedom, limbs, fabric);
        let skin = square(100, |u, v| 0.96 + 0.006 * ((u * v) % 3) as f32);
        Self {
            skeleton,
            garment: garment.expect("held along one side"),
            skin: Tight::new(&skin, &rigid(&skin), Tight::FINE),
            below: [Cloth::default()],
            cloth: Cloth::default(),
            frame: 0,
        }
    }
}

impl Sheet {
    /// One picture, 1/60 s.
    pub fn step(&mut self, pool: &impl Parallel) {
        self.frame += 1;
        let angle = 0.2 * det::sin(self.frame as f32 * 0.1);
        let turn = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle);
        let palette = [Xform::new(Vec3::default(), turn)];
        self.below[0].lie(&self.skin, &palette);
        let around = Around {
            wind: Vec3::new(3.0, 1.0, 0.5),
            floor: -5.0,
            ..Around::default()
        };
        let (garment, dt) = (&self.garment, 1.0 / 60.0);
        (self.cloth).step_over(
            pool,
            garment,
            &self.skeleton,
            &palette,
            dt,
            &around,
            &self.below,
        );
    }

    /// Its corners, to the last bit.
    pub fn bits(&self) -> Vec<[u32; 3]> {
        let corners = self.cloth.corners(&self.garment);
        corners
            .map(|(p, _)| p.to_array().map(f32::to_bits))
            .collect()
    }
}
