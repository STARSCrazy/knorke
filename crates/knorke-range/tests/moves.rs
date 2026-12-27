//! Up from the floor and up a crate, with a figure of sticks.

use knorke_animation::{
    Around, Joint, Limbs, Limp, Poser, Skeleton, Stance, Tumble, Xform, give_toes,
};
use knorke_figure::moves;
use knorke_math::{Vec3, Vec3Ext, det};
use knorke_range::stroll::{BLAST_TICKS, CLIMB_FROM, Stroll, TOPPLES, Wish};
use knorke_replay::Simulation;
use knorke_types::Tick;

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
const HANDS: [usize; 2] = [6, 9];
const FEET: [usize; 2] = [12, 15];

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

/// Every joint of `pose` in the world.
fn joints(skeleton: &Skeleton, pose: &[Xform]) -> Vec<Vec3> {
    placed(skeleton, pose)
        .iter()
        .map(|x| x.translation)
        .collect()
}

/// The same with their turns.
fn placed(skeleton: &Skeleton, pose: &[Xform]) -> Vec<Xform> {
    let mut world: Vec<Xform> = Vec::new();
    for (x, j) in pose.iter().zip(skeleton.joints()) {
        world.push(j.parent.map_or(*x, |p| world[usize::from(p)].then(*x)));
    }
    world
}

/// The pose of `stance`.
fn posed(skeleton: &Skeleton, stance: &Stance) -> Vec<Xform> {
    let mut pose = Vec::new();
    skeleton.rest_pose(&mut pose);
    Poser::default().pose(&LIMBS, skeleton, &mut pose, stance, 1.0);
    pose
}

#[test]
fn a_fallen_body_gets_up_as_planned() {
    let skeleton = skeleton();
    for (keys, shove) in [(moves::from_back(), false), (moves::from_front(), true)] {
        let mut sim = Stroll::new();
        let mut tumble = Tumble::default();
        let end = keys[keys.len() - 1].0;
        for t in 0..=BLAST_TICKS[2] {
            let wish = Wish {
                blast: t == 0 && !shove,
                shove: t == 0 && shove,
                ..Wish::default()
            };
            sim.step(Tick(0), &[wish]);
            let part = sim.figure.gets_up().map(|g| g.0);
            let mut pose = Vec::new();
            skeleton.rest_pose(&mut pose);
            if let Some(part) = part {
                pose = posed(&skeleton, &Stance::at(&keys, part * end));
            }
            let plan = joints(&skeleton, &pose);
            let push = Vec3::new(0.0, 0.0, if shove { 1.46 } else { -1.69 });
            let limp = sim.figure.limp().map(|hold| Limp {
                push,
                high: TOPPLES,
                hold,
                awake: true,
            });
            let around = Around::default();
            let place = Xform::IDENTITY;
            tumble.step(&LIMBS, &skeleton, &mut pose, place, FRAME, &around, limp);
            let is = joints(&skeleton, &pose);
            if !(BLAST_TICKS[1]..BLAST_TICKS[2]).contains(&t) {
                continue;
            }
            // hips, head, hands and feet; no joint and nothing on the floor holds it back
            for i in [0, 3, 6, 9, 12, 15] {
                let off = (is[i] - plan[i]).length();
                assert!(off < 0.2, "{shove} {t}: joint {i} is {off} off");
            }
        }
        assert!(sim.figure.limp().is_none());
    }
}

#[test]
fn hands_and_feet_meet_a_crate_of_any_height() {
    let skeleton = skeleton();
    for height in [0.25, 0.4, 0.54, 0.6, 0.7, 0.84, 0.9, 1.0, 1.15, 1.29] {
        let keys = moves::climb(height);
        let end = keys[keys.len() - 1].0;
        let block = |p: Vec3| det::min(p.z - CLIMB_FROM, height - p.y);
        let (mut held, mut last) = (0, None::<Vec<Vec3>>);
        for k in 0..=100 {
            let time = end * k as f32 / 100.0;
            let stance = Stance::at(&keys, time);
            let is = joints(&skeleton, &posed(&skeleton, &stance));
            for (i, &p) in is.iter().enumerate() {
                assert!(
                    block(p) < 0.045,
                    "{height} {time}: joint {i} in the crate, {p:?}"
                );
                assert!(
                    p.y > -0.02,
                    "{height} {time}: joint {i} in the floor, {p:?}"
                );
            }
            for (i, hand) in HANDS.into_iter().enumerate() {
                if stance.flat[i] > 0.99 {
                    held += 1;
                    let (y, z) = (is[hand].y - height, is[hand].z - CLIMB_FROM);
                    let on = (0.0..0.06).contains(&y) && (0.0..0.2).contains(&z);
                    assert!(on, "{height} {time}: a hand {y} above, {z} behind the edge");
                }
            }
            if let Some(last) = &last {
                let far = |i: usize| (is[i] - last[i]).length();
                let fast = (0..is.len()).max_by(|a, b| far(*a).total_cmp(&far(*b)));
                let fast = fast.unwrap();
                assert!(far(fast) < 0.14, "{height} {time}: {fast} jumps");
            }
            last = Some(is);
        }
        assert_eq!(held > 0, height > 0.85, "{height}");
        for foot in FEET {
            let y = last.as_ref().unwrap()[foot].y - height;
            assert!((0.06..0.1).contains(&y), "{height}: a foot {y} above");
        }
    }
}

#[test]
fn a_handstand_keeps_its_hands_on_the_floor_and_ends_upside_down() {
    let skeleton = skeleton();
    let keys = moves::handstand();
    let end = keys[keys.len() - 1].0;
    let mut last = None::<Vec<Vec3>>;
    for k in 0..=100 {
        let time = end * k as f32 / 100.0;
        let stance = Stance::at(&keys, time);
        let is = joints(&skeleton, &posed(&skeleton, &stance));
        for (i, p) in is.iter().enumerate() {
            assert!(p.y > -0.02, "{time}: joint {i} in the floor, {p:?}");
            let far = last.as_ref().map_or(0.0, |l| (*p - l[i]).length());
            assert!(far < 0.14, "{time}: {i} jumps by {far}");
        }
        if stance.flat[0] > 0.99 {
            for hand in HANDS {
                let on = (0.0..0.08).contains(&is[hand].y);
                assert!(on, "{time}: a hand at {:?}", is[hand]);
            }
        }
        last = Some(is);
    }
    let is = last.unwrap();
    assert!(is[FEET[0]].y > 1.7 && is[3].y < is[0].y - 0.4, "{is:?}");
}

#[test]
fn nothing_is_in_the_floor_or_in_the_legs_in_yoga() {
    let skeleton = skeleton();
    for (name, stance) in moves::yoga() {
        let at = joints(&skeleton, &posed(&skeleton, &stance));
        for (i, p) in at.iter().enumerate() {
            assert!(p.y > 0.02, "{name}: joint {i} is {} high", p.y);
        }
        let head = at[3] + (at[3] - at[2]).normalized() * 0.08;
        assert!(head.y > 0.09, "{name}: the head is {} high", head.y);
        for [hip, knee, foot] in LIMBS.legs {
            let [hip, knee, foot] = [hip, knee, foot].map(|j| at[usize::from(j)]);
            for (a, b) in [(hip + (knee - hip) * 0.3, knee), (knee, foot)] {
                for (what, p, round) in [("chest", at[1], 0.14), ("head", head, 0.12)] {
                    let t = (p - a).dot(b - a) / (b - a).length_squared();
                    let off = (p - a - (b - a) * t.clamp(0.0, 1.0)).length();
                    // as thick as a shin at least
                    let least = 0.85 * (round + 0.075) - 0.01;
                    assert!(off > least, "{name}: the {what} is {off} from a leg");
                }
            }
        }
    }
}

#[test]
fn the_weight_is_over_what_carries_it_in_yoga() {
    // joints and their share of the weight (Winter, "Biomechanics", 2009, rounded)
    let parts: [(&[usize], f32); 7] = [
        (&[0, 10, 13], 0.24),
        (&[1], 0.2),
        (&[2, 4, 7], 0.12),
        (&[3], 0.08),
        (&[5, 6, 8, 9], 0.08),
        (&[10, 11, 13, 14], 0.2),
        (&[11, 12, 14, 15], 0.12),
    ];
    let skeleton = skeleton();
    let mut off = Vec::new();
    for (name, stance) in moves::yoga() {
        let at = joints(&skeleton, &posed(&skeleton, &stance));
        let mut weight = Vec3::default();
        let mut whole = 0.0;
        for (part, share) in parts {
            whole += share;
            for &j in part {
                weight += at[j] * (share / part.len() as f32);
            }
        }
        let weight = weight * (1.0 / whole);
        let low = at.iter().enumerate().filter(|(_, p)| p.y < 0.14);
        let (mut from, mut to) = (Vec3::new(9.0, 0.0, 9.0), Vec3::new(-9.0, 0.0, -9.0));
        for (j, p) in low {
            // hips, chest, and hands and feet are wider than their joints
            let wide = if j < 2 { 0.12 } else { 0.03 };
            from = Vec3::new(
                det::min(from.x, p.x - wide),
                0.0,
                det::min(from.z, p.z - wide),
            );
            to = Vec3::new(det::max(to.x, p.x + wide), 0.0, det::max(to.z, p.z + wide));
        }
        println!("{name}: {weight:?} {from:?} {to:?}");
        let out = |at: f32, from: f32, to: f32| det::max(from - at, at - to);
        let far = det::max(out(weight.x, from.x, to.x), out(weight.z, from.z, to.z));
        if far > 0.0 {
            off.push((name, far, weight, from, to));
        }
    }
    assert!(off.is_empty(), "{off:#?}");
}

#[test]
fn feet_go_on_from_their_shins_and_hands_hold_them_in_yoga() {
    let skeleton = skeleton();
    let ahead = Vec3::new(0.0, 0.0, 1.0);
    for (name, stance) in moves::yoga() {
        let pose = posed(&skeleton, &stance);
        let world = placed(&skeleton, &pose);
        let at = |j: u16| world[usize::from(j)].translation;
        for (i, [_, knee, foot]) in LIMBS.legs.into_iter().enumerate() {
            let along = (at(foot) - at(knee)).normalized();
            let front = world[usize::from(knee)].rotation.rotate(ahead);
            let toes = (at(LIMBS.toes[i]) - at(foot)).normalized();
            let bends = det::atan2(toes.dot(along), toes.dot(front));
            let aside = toes.dot(along.cross(front));
            // the bones of the sticks are a little askew to their fronts
            let fine = (-0.6..1.75).contains(&bends) && aside.abs() < 0.35;
            assert!(fine, "{name}: foot {i} {bends} {aside}");
        }
        if name.contains("Straddle") || name.contains("Wide") {
            for (i, [hip, knee, foot]) in LIMBS.legs.into_iter().enumerate() {
                let front = world[usize::from(hip)].rotation.rotate(ahead);
                let front = world[0].rotation.inv_rotate(front);
                let way = world[0].rotation.inv_rotate(at(knee) - at(hip));
                // to the head with the leg out ahead, to the back with it up along the trunk
                let to = Vec3::new(0.0, way.z, -way.y).normalized();
                assert!(front.dot(to) > 0.3, "{name}: kneecap {i} {front:?}");
                let (a, b, hand) = (at(knee), at(foot), at(LIMBS.arms[i][2]));
                let t = (hand - a).dot(b - a) / (b - a).length_squared();
                let off = (hand - a - (b - a) * t.clamp(0.0, 1.0)).length();
                assert!(off < 0.12, "{name}: hand {i} is {off} from the shin");
            }
        }
    }
}

#[test]
fn soles_lie_flat_with_the_legs_apart_and_toes_bend_on_the_floor() {
    let skeleton = skeleton();
    let up = Vec3::new(0.0, 1.0, 0.0);
    let start = moves::handstand()[0].1;
    let wide = [0.5, -0.5].map(|x| Vec3::new(x, start.feet[0].y, 0.0));
    let wide = Stance {
        hips: Vec3::new(0.0, 0.72, 0.0),
        feet: wide,
        ..start
    };
    let world = placed(&skeleton, &posed(&skeleton, &wide));
    for (i, foot) in FEET.into_iter().enumerate() {
        let lean = world[foot].translation - world[foot - 1].translation;
        assert!(lean.normalized().x.abs() > 0.4, "{i}: {lean:?}");
        let top = world[foot].rotation.rotate(up);
        assert!(top.x.abs() < 0.05, "{i}: {top:?}");
    }

    // on tiptoe, on the instep, and in the air
    for (pitch, high, bends) in [(0.9, 0.16, 0.8), (3.0, -0.035, -0.3), (0.9, 0.5, 0.0)] {
        let mut pose = Vec::new();
        skeleton.rest_pose(&mut pose);
        let foot = placed(&skeleton, &pose)[FEET[0]].translation;
        let turn = knorke_math::Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), pitch);
        pose[FEET[0]].rotation = turn;
        let place = Xform::at(Vec3::new(0.0, high - foot.y, 0.0));
        let around = Around::default();
        give_toes(
            &LIMBS,
            &skeleton,
            &mut pose,
            place,
            &around,
            &mut Vec::new(),
        );
        let ahead = pose[18].rotation.rotate(Vec3::new(0.0, 0.0, 1.0));
        let by = det::atan2(ahead.y, ahead.z);
        assert!((by - bends).abs() < 0.2, "{pitch} {high}: {by}");
    }
}
