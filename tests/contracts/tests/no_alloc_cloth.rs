//! Hair, clothes and face of a figure in motion allocate nothing after the first frames.

use knorke_animation::{
    Around, Ball, Binding, Capsule, Chain, Cloth, FACE, Fabric, Face, Form, Garment, Gaze,
    Interest, Joint, Look, Mood, Morph, Skeleton, Swing, Tight, Xform,
};
use knorke_contract_tests::counting_alloc::{Counting, thread_allocations};
use knorke_math::{Vec3, det};
use knorke_types::{Seed, Serial};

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
    let behind: Vec<Vec3> = (corners.iter())
        .map(|&p| p - Vec3::new(0.0, 0.0, 0.02))
        .collect();
    let tight = Tight::new(&behind, &bindings, Tight::FINE);
    let mut below = [Cloth::default()];
    let form = Form {
        name: "jawOpen".into(),
        moves: (0..60).map(|c| (c, Vec3::new(0.0, 0.0, 0.1))).collect(),
    };
    let normals = vec![Vec3::new(0.0, 0.0, 1.0); corners.len()];
    let morph = Morph::new(&corners, &normals, &bindings, &[form], &FACE).unwrap();
    let look = Look {
        head: 0,
        turning: vec![(0, 1.0)],
        eyes: [1, 2],
    };
    let (mut gaze, mut face) = (Gaze::new(Seed(1)), Face::new(Seed(2)));
    face.say("Achtung, Wache!");
    let mut skin = Vec::new();
    let mut pose = Vec::new();
    let mut frame = |k: u32| {
        skeleton.rest_pose(&mut pose);
        let place = Xform::at(Vec3::new(0.0, 0.0, 0.3 * det::sin(k as f32 * 0.1)));
        let around = Around::default();
        let seen = Interest {
            id: 1,
            at: Vec3::new(det::sin(k as f32 * 0.05), 1.0, 3.0),
            pull: 1.0,
        };
        let eyes = gaze.step(
            &look,
            &skeleton,
            &mut pose,
            place,
            Some(&[seen]),
            1.0 / 60.0,
        );
        face.feel(if k % 90 < 45 { Mood::Pain } else { Mood::Happy });
        face.step(1.0 / 60.0, eyes);
        swing.step(&skeleton, &mut pose, place, 1.0 / 60.0, &around);
        skeleton.palette(&mut pose);
        pose.iter_mut().for_each(|x| *x = place.then(*x));
        morph.bend(face.weights(), &pose, &mut skin);
        below[0].lie(&tight, &pose);
        let at = Vec3::new(0.0, 1.5, 0.2 * det::cos(k as f32 * 0.1));
        let around = Around {
            balls: &[Ball {
                at: [at; 2],
                radius: 0.1,
            }],
            ..around
        };
        cloth.step_over(
            &Serial,
            &garment,
            &skeleton,
            &pose,
            1.0 / 60.0,
            &around,
            &below,
        );
        cloth.corners(&garment).map(|(p, _)| p.z).sum::<f32>()
    };
    let warm: f32 = (0..180).map(&mut frame).sum();
    // this thread's only: after a minute the test harness prints a notice from its own
    let before = thread_allocations();
    let sum: f32 = (180..300).map(&mut frame).sum();
    assert_eq!(thread_allocations(), before);
    assert!((warm + sum).is_finite());
}
