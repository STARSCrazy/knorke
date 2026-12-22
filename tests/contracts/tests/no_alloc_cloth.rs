//! Hair and clothes of a figure in motion allocate nothing after the first frames.

use knorke_animation::{
    Around, Binding, Capsule, Chain, Cloth, Fabric, Garment, Joint, Skeleton, Swing, Xform,
};
use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_math::{Vec3, det};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn swinging_and_clothes_do_not_allocate() {
    let joint = |parent, y| Joint {
        parent,
        rest: Xform::at(Vec3::new(0.0, y, 0.0)),
    };
    let skeleton = Skeleton::new(vec![
        joint(None, 2.0),
        joint(Some(0), -0.1),
        joint(Some(1), -0.2),
        joint(Some(2), -0.2),
    ])
    .unwrap();
    let ball = Capsule {
        joint: 0,
        a: Vec3::new(0.0, -0.5, 0.15),
        b: Vec3::new(0.0, -0.5, 0.15),
        radius: 0.1,
    };
    let chain = Chain {
        joints: vec![1, 2, 3],
        link: None,
        stiffness: 1.0,
        damping: 1.0,
        air: 0.5,
    };
    let mut swing = Swing::new(&skeleton, vec![chain], vec![ball], 0.01).unwrap();
    let at = |u: i32, v: i32| Vec3::new(0.05 * u as f32, 2.0 - 0.05 * v as f32, 0.0);
    let corners: Vec<Vec3> = (0..400)
        .map(|i| (i % 20 - 10, i / 20))
        .flat_map(|(u, v)| {
            [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)].map(|(a, b)| at(u + a, v + b))
        })
        .collect();
    let freedom: Vec<f32> = corners
        .iter()
        .map(|p| if p.y > 1.999 { 0.0 } else { f32::INFINITY })
        .collect();
    let bindings = vec![Binding::rigid(0); corners.len()];
    let fabric = Fabric::default();
    let garment =
        Garment::new(&skeleton, &corners, &bindings, &freedom, vec![ball], fabric).unwrap();
    let mut cloth = Cloth::default();
    let mut pose = Vec::new();
    let mut frame = |k: u32| {
        skeleton.rest_pose(&mut pose);
        let place = Xform::at(Vec3::new(0.0, 0.0, 0.3 * det::sin(k as f32 * 0.1)));
        let around = Around::default();
        swing.step(&skeleton, &mut pose, place, 1.0 / 60.0, &around);
        skeleton.palette(&mut pose);
        pose.iter_mut().for_each(|x| *x = place.then(*x));
        cloth.step(&garment, &skeleton, &pose, 1.0 / 60.0, &around);
        cloth.corners(&garment).map(|(p, _)| p.z).sum::<f32>()
    };
    let warm: f32 = (0..180).map(&mut frame).sum();
    let before = allocations();
    let sum: f32 = (180..300).map(&mut frame).sum();
    assert_eq!(allocations(), before);
    assert!((warm + sum).is_finite());
}
