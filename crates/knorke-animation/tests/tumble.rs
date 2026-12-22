//! A figure of sticks that is knocked over.

use knorke_animation::{Around, Block, Joint, Limbs, Limp, Skeleton, Tumble, Xform};
use knorke_math::{Vec3, det};

const FRAME: f32 = 1.0 / 60.0;
const LIMBS: Limbs = Limbs {
    pelvis: 0,
    chest: 1,
    neck: 2,
    head: 3,
    arms: [[4, 5, 6], [7, 8, 9]],
    legs: [[10, 11, 12], [13, 14, 15]],
};

/// Looks along +z, arms hanging, knees a little bent.
fn skeleton() -> Skeleton {
    let at = [
        (None, [0.0, 0.95, 0.0]),
        (Some(0), [0.0, 0.3, 0.0]),
        (Some(1), [0.0, 0.2, 0.0]),
        (Some(2), [0.0, 0.1, 0.0]),
        (Some(1), [0.17, 0.15, 0.0]),
        (Some(4), [0.03, -0.27, -0.02]),
        (Some(5), [0.0, -0.25, 0.04]),
        (Some(1), [-0.17, 0.15, 0.0]),
        (Some(7), [-0.03, -0.27, -0.02]),
        (Some(8), [0.0, -0.25, 0.04]),
        (Some(0), [0.1, 0.0, 0.0]),
        (Some(10), [0.0, -0.44, 0.03]),
        (Some(11), [0.0, -0.43, -0.04]),
        (Some(0), [-0.1, 0.0, 0.0]),
        (Some(13), [0.0, -0.44, 0.03]),
        (Some(14), [0.0, -0.43, -0.04]),
    ];
    let joint = |(parent, [x, y, z]): (Option<u16>, [f32; 3])| Joint {
        parent,
        rest: Xform::at(Vec3::new(x, y, z)),
    };
    Skeleton::new(at.map(joint).to_vec()).unwrap()
}

struct Fall {
    skeleton: Skeleton,
    tumble: Tumble,
    /// Every joint in the world.
    joints: Vec<Vec3>,
}

impl Fall {
    fn new() -> Self {
        let mut fall = Self {
            skeleton: skeleton(),
            tumble: Tumble::default(),
            joints: Vec::new(),
        };
        for _ in 0..2 {
            fall.step(None, &[]);
        }
        fall
    }

    fn step(&mut self, limp: Option<Limp>, blocks: &[Block]) {
        let mut pose = Vec::new();
        self.skeleton.rest_pose(&mut pose);
        let around = Around {
            blocks,
            ..Around::default()
        };
        let (s, place) = (&self.skeleton, Xform::IDENTITY);
        (self.tumble).step(&LIMBS, s, &mut pose, place, FRAME, &around, limp);
        let mut world: Vec<Xform> = Vec::new();
        for (x, j) in pose.iter().zip(s.joints()) {
            let parent = j.parent.map_or(place, |p| world[usize::from(p)]);
            world.push(parent.then(*x));
        }
        self.joints = world.iter().map(|x| x.translation).collect();
    }

    fn low(&self) -> f32 {
        self.joints.iter().map(|p| p.y).fold(f32::MAX, det::min)
    }
}

fn pushed(z: f32) -> Option<Limp> {
    Some(Limp {
        push: Vec3::new(0.0, 0.0, z),
        hold: 0.0,
    })
}

#[test]
fn the_hands_are_on_the_ground_before_the_chest() {
    for z in [3.0, -3.0] {
        let mut fall = Fall::new();
        let (mut hands, mut chest) = (None, None);
        for k in 0..240 {
            fall.step(pushed(z), &[]);
            assert!(fall.low() > -0.02, "{z} {k}: {}", fall.low());
            let near = |j: usize, high: f32| fall.joints[j].y < high;
            if near(6, 0.08) && near(9, 0.08) {
                hands = hands.or(Some(k));
            }
            if near(1, 0.2) {
                chest = chest.or(Some(k));
            }
        }
        println!(
            "{z}: hands {hands:?} chest {chest:?} {:.2?}",
            fall.joints[1]
        );
        assert!(hands.unwrap() < chest.unwrap(), "{z}: {hands:?} {chest:?}");
        // and it comes to rest, the way it was pushed
        let before = fall.joints.clone();
        for _ in 0..30 {
            fall.step(pushed(z), &[]);
        }
        for (a, b) in before.iter().zip(&fall.joints) {
            assert!((*a - *b).length() < 0.05, "{z}: still moves");
        }
        assert!(fall.joints[1].z * z > 0.0);
    }
}

#[test]
fn it_catches_itself_on_a_crate() {
    let block = Block {
        low: Vec3::new(-1.0, 0.0, 0.45),
        high: Vec3::new(1.0, 0.6, 2.0),
    };
    let mut fall = Fall::new();
    let mut on_top = false;
    for _ in 0..120 {
        fall.step(pushed(3.0), &[block]);
        on_top |= [6, 9]
            .iter()
            .all(|&h| (0.58..0.7).contains(&fall.joints[h].y));
        for p in &fall.joints {
            let inside = p.z > block.low.z + 0.03 && p.y < block.high.y - 0.03;
            assert!(!inside, "{p:?}");
        }
    }
    assert!(on_top, "{:?}", fall.joints);
}

#[test]
fn led_back_it_ends_in_the_clip() {
    let mut fall = Fall::new();
    for _ in 0..90 {
        fall.step(pushed(-3.0), &[]);
    }
    assert!(fall.tumble.falls());
    let mut last = fall.joints.clone();
    for k in 1..=60 {
        let hold = k as f32 / 60.0;
        let push = Vec3::default();
        fall.step(Some(Limp { push, hold }), &[]);
        for (a, b) in last.iter().zip(&fall.joints) {
            assert!((*a - *b).length() < 0.2, "{k}: jumps from {a:?} to {b:?}");
        }
        last.clone_from(&fall.joints);
    }
    assert!(!fall.tumble.falls());
    assert!((fall.joints[0].y - 0.95).abs() < 1e-3);
}
