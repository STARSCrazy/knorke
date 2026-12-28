//! A figure of sticks that is knocked over.

use knorke_animation::{
    Around, Block, Blow, Flinch, Flood, Joint, Limbs, Limp, Skeleton, Tumble, Xform,
};
use knorke_math::{Quat, Vec3, Vec3Ext, det};

const FRAME: f32 = 1.0 / 60.0;
const LIMBS: Limbs = Limbs {
    pelvis: 0,
    chest: 1,
    neck: 2,
    head: 3,
    arms: [[4, 5, 6], [7, 8, 9]],
    legs: [[10, 11, 12], [13, 14, 15]],
    fingers: [16, 17],
    toes: [18, 19],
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
        (Some(6), [0.0, -0.09, 0.02]),
        (Some(9), [0.0, -0.09, 0.02]),
        (Some(12), [0.0, -0.06, 0.13]),
        (Some(15), [0.0, -0.06, 0.13]),
    ];
    let joint = |(parent, [x, y, z]): (Option<u16>, [f32; 3])| Joint {
        parent,
        rest: Xform::at(Vec3::new(x, y, z)),
    };
    Skeleton::new(at.map(joint).to_vec()).unwrap()
}

#[test]
fn hands_draw_up_and_open_for_balance_without_dragging_the_feet() {
    use knorke_animation::{Expression, Poser};
    let sk = skeleton();
    let mut poser = Poser::default();
    let mut pose = Vec::new();
    let mut hands = |brace, soften| {
        sk.rest_pose(&mut pose);
        let e = Expression {
            brace,
            soften,
            curl: [brace * 0.86, brace * 0.82],
            ..Expression::default()
        };
        poser.balance(&LIMBS, &sk, &mut pose, e);
        e.apply(&LIMBS, &mut pose);
        let before = pose.clone();
        poser.steady_arms(&LIMBS, &sk, &mut pose, e);
        for (i, j) in sk.joints().iter().enumerate() {
            if !LIMBS.arms.iter().flatten().any(|&a| usize::from(a) == i) {
                assert_eq!(pose[i], before[i]);
            }
            if let Some(parent) = j.parent {
                pose[i] = pose[usize::from(parent)].then(pose[i]);
            }
        }
        LIMBS.arms.map(|arm| pose[usize::from(arm[2])].translation)
    };
    let rest = hands(0., 0.);
    let tense = hands(0.94, 0.);
    let free = hands(0., 0.87);
    assert!(
        tense[0].y > rest[0].y + 0.12 && tense[0].y > tense[1].y + 0.05,
        "{tense:?}"
    );
    assert!(free[1].x < rest[1].x - 0.09, "{free:?}");
    assert_eq!(hands(0., 0.), rest);
}

#[test]
fn each_elbow_follows_its_own_hand() {
    let sk = skeleton();
    for side in 0..2 {
        let mut pose = Vec::new();
        sk.rest_pose(&mut pose);
        let mut e = knorke_animation::Expression::default();
        e.curl[side] = 0.8;
        e.apply(&LIMBS, &mut pose);
        for (i, j) in sk.joints().iter().enumerate() {
            if let Some(parent) = j.parent {
                pose[i] = pose[usize::from(parent)].then(pose[i]);
            }
        }
        let offset = |id: u16| pose[usize::from(id)].translation - sk.rest(id).translation;
        let hand = offset(LIMBS.arms[side][2]);
        assert!(hand.z > 0.03 && hand.z < 0.18);
        assert!(offset(LIMBS.arms[1 - side][2]).length() < 0.0001);
        assert!(offset(LIMBS.head).length() < 0.0001);
    }
}

#[test]
fn weight_shift_keeps_ankles_planted_and_inhale_moves_shoulders() {
    use knorke_animation::{Expression, Poser};
    let sk = skeleton();
    let mut poser = Poser::default();
    let mut pose = Vec::new();
    for shift in [-0.032, 0., 0.032] {
        sk.rest_pose(&mut pose);
        let e = Expression {
            soften: 0.85,
            shift,
            inhale: 1.,
            lift: 0.026,
            ..Expression::default()
        };
        poser.balance(&LIMBS, &sk, &mut pose, e);
        e.apply(&LIMBS, &mut pose);
        for (i, j) in sk.joints().iter().enumerate() {
            if let Some(parent) = j.parent {
                pose[i] = pose[usize::from(parent)].then(pose[i]);
            }
        }
        for [_, knee, foot] in LIMBS.legs {
            let at = pose[usize::from(foot)].translation;
            assert!((at - sk.rest(foot).translation).length() < 0.001, "{at:?}");
            assert!(pose[usize::from(knee)].translation.z > 0.1);
        }
        assert!(pose[0].translation.y < 0.87);
        assert!(pose[1].translation.y - pose[0].translation.y > 0.32);
        assert!(pose[4].translation.x - pose[7].translation.x > 0.35);
    }
}

struct Fall {
    skeleton: Skeleton,
    tumble: Tumble,
    /// Every joint in the world.
    joints: Vec<Vec3>,
    water: Option<Flood>,
    gravity: Vec3,
}

impl Fall {
    fn new() -> Self {
        let mut fall = Self {
            skeleton: skeleton(),
            tumble: Tumble::default(),
            joints: Vec::new(),
            water: None,
            gravity: Around::default().gravity,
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
            water: self.water,
            gravity: self.gravity,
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
        // at this height the feet stay: the head gets `z`
        push: Vec3::new(0.0, 0.0, 0.56 * z),
        high: 1.06,
        hold: 0.0,
        awake: true,
    })
}

#[test]
fn in_water_it_does_not_sink_like_a_stone() {
    let falls = |level: f32| {
        let mut fall = Fall::new();
        fall.water = Some(Flood {
            level,
            flow: Vec3::default(),
        });
        for _ in 0..60 {
            fall.step(pushed(3.0), &[]);
        }
        fall.joints[1].y
    };
    let (dry, wet) = (falls(-1.0), falls(1.2));
    assert!(wet > dry + 0.2, "{dry} dry, {wet} in the water");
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
            if near(1, 0.25) {
                chest = chest.or(Some(k));
            }
        }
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
    let block = Block::new(Vec3::new(-1.0, 0.0, 0.45), Vec3::new(1.0, 0.6, 2.0));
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
        fall.step(
            Some(Limp {
                push,
                high: 1.06,
                hold,
                awake: true,
            }),
            &[],
        );
        for (a, b) in last.iter().zip(&fall.joints) {
            assert!((*a - *b).length() < 0.2, "{k}: jumps from {a:?} to {b:?}");
        }
        last.clone_from(&fall.joints);
    }
    assert!(!fall.tumble.falls());
    assert!((fall.joints[0].y - 0.95).abs() < 1e-3);
}

/// The angle between two vectors in degrees.
fn angle(a: Vec3, b: Vec3) -> f32 {
    det::atan2(a.cross(b).length(), a.dot(b)).to_degrees()
}

/// How far `p` is inside the block.
fn inside(b: &Block, p: Vec3) -> f32 {
    if b.round {
        let half = (b.high - b.low) * 0.5;
        let off = p - b.low - half;
        return det::min(half.x - det::hypot(off.x, off.z), b.high.y - p.y);
    }
    let middle = (b.low + b.high) * 0.5;
    let p = middle + b.turn.inv_rotate(p - middle);
    let (a, c) = (p - b.low, b.high - p);
    // what stands on the floor has nothing below it
    let below = if b.turn == Quat::IDENTITY {
        f32::MAX
    } else {
        a.y
    };
    [a.x, a.z, c.x, c.y, c.z, below]
        .into_iter()
        .fold(f32::MAX, det::min)
}

#[test]
fn no_joint_bends_too_far_and_nothing_goes_through_an_obstacle() {
    let block = |low: [f32; 3], high: [f32; 3], round| Block {
        round,
        ..Block::new(low.into(), high.into())
    };
    // a crate thrown over: it lies on an edge
    let tilted = Block {
        turn: Quat::from_axis_angle(Vec3::new(0.6, 0.0, 0.8), 0.6),
        ..block([-0.5, 0.0, 0.6], [0.5, 0.8, 1.6], false)
    };
    let scenes = [
        vec![],
        vec![block([-1.0, 0.0, 0.45], [1.0, 0.7, 2.0], false)],
        vec![block([-9.0, 0.0, 0.4], [9.0, 9.0, 2.0], false)],
        vec![block([-0.4, 0.0, 0.5], [0.4, 6.0, 1.3], true)],
        vec![block([-0.2, 0.0, 0.5], [0.2, 0.3, 0.9], false)],
        vec![tilted],
    ];
    // knee, elbow, hand, head, trunk, hip to the back, ankle; and what goes in, how deep
    let mut worst = [0.0_f32; 8];
    for blocks in &scenes {
        for way in 0..8 {
            // pushed over, the legs knocked away, a car
            for (speed, high) in [
                (0.85, 1.06),
                (1.7, 1.06),
                (2.8, 1.06),
                (1.3, 0.35),
                (6.0, 0.6),
            ] {
                let (s, c) = det::sin_cos(way as f32 * core::f32::consts::FRAC_PI_4);
                let push = Vec3::new(s * speed, 0.5, c * speed);
                let mut fall = Fall::new();
                for k in 0..200 {
                    let hold = det::max(k as f32 - 140.0, 0.0) / 60.0 * 0.8;
                    fall.step(
                        Some(Limp {
                            push,
                            high,
                            hold,
                            awake: true,
                        }),
                        blocks,
                    );
                    let j = &fall.joints;
                    let bone = |a: usize, b: usize| j[b] - j[a];
                    let mut now = [0.0; 8];
                    for ([hip, knee, foot], toe) in [([10, 11, 12], 18), ([13, 14, 15], 19)] {
                        now[0] = det::max(now[0], angle(bone(hip, knee), bone(knee, foot)));
                        now[6] = det::max(now[6], angle(bone(knee, foot), bone(foot, toe)));
                        let ahead = bone(13, 10).cross(bone(0, 1));
                        let back = angle(bone(hip, knee), ahead) - 90.0;
                        now[5] = det::max(now[5], back);
                    }
                    for ([shoulder, elbow, hand], tip) in [([4, 5, 6], 16), ([7, 8, 9], 17)] {
                        now[1] = det::max(now[1], angle(bone(shoulder, elbow), bone(elbow, hand)));
                        now[2] = det::max(now[2], angle(bone(elbow, hand), bone(hand, tip)));
                    }
                    now[3] = angle(bone(1, 2), bone(2, 3));
                    now[4] = angle(bone(0, 1), bone(1, 2));
                    for (a, joint) in fall.skeleton.joints().iter().enumerate() {
                        let b = joint.parent.map_or(a, usize::from);
                        for t in [0.0, 0.25, 0.5, 0.75] {
                            let p = j[a] * (1.0 - t) + j[b] * t;
                            let deep = blocks.iter().map(|b| inside(b, p));
                            now[7] = deep.fold(det::max(now[7], -p.y), det::max);
                        }
                    }
                    for (w, now) in worst.iter_mut().zip(now) {
                        *w = det::max(*w, now);
                    }
                }
            }
        }
    }
    // the ankle passes 115 in single pictures only, with a foot caught on an edge
    let most = [145.0, 150.0, 85.0, 60.0, 50.0, 25.0, 130.0, 0.02];
    for (i, (w, most)) in worst.iter().zip(most).enumerate() {
        assert!(*w <= most, "{i}: {w}, not {most}; all: {worst:.3?}");
    }
}

#[test]
fn who_loses_the_feet_falls_the_other_way() {
    for (high, z) in [(1.3, 1.0), (0.3, -1.0)] {
        let mut fall = Fall::new();
        let limp = Some(Limp {
            push: Vec3::new(0.0, 0.0, 2.0),
            high,
            hold: 0.0,
            awake: true,
        });
        for _ in 0..90 {
            fall.step(limp, &[]);
        }
        let [hips, head] = [0, 3].map(|i| fall.joints[i]);
        assert!(head.y < 0.4, "{high}: {head:?}");
        assert!((head.z - hips.z) * z > 0.3, "{high}: {hips:?} {head:?}");
    }
}

#[test]
fn thrown_fast_it_covers_its_head() {
    for (z, covers) in [(5.0, true), (-5.0, true), (1.7, false)] {
        let mut fall = Fall::new();
        let limp = Some(Limp {
            push: Vec3::new(0.0, 0.5, z),
            high: 1.06,
            hold: 0.0,
            awake: true,
        });
        let mut near = f32::MAX;
        for _ in 0..30 {
            fall.step(limp, &[]);
            let [head, a, b] = [3, 6, 9].map(|i| fall.joints[i]);
            let far = det::max((a - head).length(), (b - head).length());
            near = det::min(near, far);
        }
        assert_eq!(near < 0.35, covers, "{z}: {near}");
    }
}

#[test]
fn a_blow_bends_it_and_it_swings_back() {
    let skeleton = skeleton();
    let mut rest = Vec::new();
    skeleton.rest_pose(&mut rest);
    let place = Xform::new(
        Vec3::new(3.0, 0.0, 1.0),
        Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 1.0),
    );
    let world = |pose: &[Xform]| {
        let mut world: Vec<Xform> = Vec::new();
        for (x, j) in pose.iter().zip(skeleton.joints()) {
            world.push(j.parent.map_or(place, |p| world[usize::from(p)]).then(*x));
        }
        world
    };
    let still = world(&rest);
    // the way of the blow in the world, whichever way the figure looks: over at the chest,
    // folded round it at the belly
    for (high, over) in [(1.35, 1.0), (1.0, -1.0)] {
        for push in [0.6, 6.0] {
            let mut flinch = Flinch::default();
            let mut blow = Some(Blow {
                push: Vec3::new(push, 0.0, 0.0),
                at: Vec3::new(0.0, high, 0.0),
            });
            let mut most = 0.0;
            for k in 0..180 {
                let mut pose = rest.clone();
                flinch.step(&LIMBS, &skeleton, &mut pose, place, FRAME, blow.take());
                let now = world(&pose);
                assert_eq!(now[0], still[0], "the hips stay");
                assert_eq!(now[12], still[12], "and the feet");
                let off = (now[2].translation.x - still[2].translation.x) * over;
                most = det::max(most, off);
                if k > 150 {
                    assert!(off.abs() < 0.005, "{high} {push}: still {off} off");
                }
            }
            assert!((0.02..0.3).contains(&most), "{high} {push}: {most}");
        }
    }
}

/// Out cold, and nothing but `push` moves it.
fn cold(push: Vec3) -> Option<Limp> {
    Some(Limp {
        push,
        high: 1.06,
        hold: 0.0,
        awake: false,
    })
}

#[test]
fn weightless_it_goes_to_the_posture_of_no_effort() {
    let mut fall = Fall::new();
    fall.gravity = Vec3::default();
    let bends = |j: &[Vec3]| {
        let at = |a: usize, b: usize, c: usize| angle(j[b] - j[a], j[c] - j[b]);
        [at(4, 5, 6), at(7, 8, 9), at(10, 11, 12), at(13, 14, 15)]
    };
    let before = bends(&fall.joints);
    for _ in 0..240 {
        fall.step(cold(Vec3::default()), &[]);
    }
    let after = bends(&fall.joints);
    for (i, (was, is)) in before.iter().zip(after).enumerate() {
        assert!(
            *was < 25.0 && (30.0..100.0).contains(&is),
            "{i}: {was} to {is}"
        );
    }
    // the hands are before the body, the knees too
    let j = &fall.joints;
    let ahead = (j[4] - j[7]).cross(j[1] - j[0]).normalized();
    for i in [6, 9, 11, 14] {
        assert!((j[i] - j[0]).dot(ahead) > 0.15, "{i}: {:?} {ahead:?}", j[i]);
    }
}

#[test]
fn only_who_is_awake_catches_itself() {
    // how fast the head comes down on the ground, over pushes of all strengths
    let hits = |sign: f32, awake: bool| {
        let pushes = [1.2, 1.5, 1.7, 2.0, 2.4, 2.8, 3.2];
        let hit = |z: f32| {
            let mut fall = Fall::new();
            let limp = pushed(z * sign).map(|l| Limp { awake, ..l });
            let mut most = 0.0;
            for _ in 0..200 {
                let was = fall.joints[3].y;
                fall.step(limp, &[]);
                assert!(fall.low() > -0.02, "{z}: {}", fall.low());
                let now = fall.joints[3].y;
                if now < 0.3 {
                    most = det::max(most, (was - now) / FRAME);
                }
            }
            most
        };
        pushes.map(hit).iter().sum::<f32>() / pushes.len() as f32
    };
    // on its front the hanging arms are in the way of one out cold, too
    for (sign, less) in [(1.0, 0.9), (-1.0, 0.75)] {
        let (awake, cold) = (hits(sign, true), hits(sign, false));
        assert!(awake < less * cold, "{sign}: {awake} awake, {cold} cold");
    }
}

#[test]
fn a_throw_flings_the_limbs_each_its_own_way() {
    let mut fall = Fall::new();
    for _ in 0..12 {
        fall.step(cold(Vec3::new(0.0, 1.5, -4.0)), &[]);
    }
    let j = &fall.joints;
    // the feet stay behind the hips
    for foot in [12, 15] {
        assert!(j[foot].z > j[0].z + 0.1, "{:?} {:?}", j[foot], j[0]);
    }
    let mirrored = |a: usize, b: usize| {
        let (a, b) = (j[a] - j[1], j[b] - j[1]);
        (Vec3::new(-a.x, a.y, a.z) - b).length()
    };
    assert!(mirrored(6, 9) > 0.03, "{:?} {:?}", j[6], j[9]);
}
