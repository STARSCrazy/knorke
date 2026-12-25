//! Chains that swing: a plait on a head and a skirt of four strips.

use knorke_animation::{Around, Capsule, Chain, Flood, Joint, Skeleton, Swing, Xform};
use knorke_math::{Quat, Vec3, det};

const STILL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const FRAME: f32 = 1.0 / 60.0;

fn joint(parent: Option<u16>, x: f32, y: f32, z: f32) -> Joint {
    Joint {
        parent,
        rest: Xform::at(Vec3::new(x, y, z)),
    }
}

/// A head at 1.6 with a plait of four joints, 10 cm each, 20 cm behind it.
fn plait(capsules: Vec<Capsule>, stiffness: f32) -> (Skeleton, Swing) {
    let skeleton = Skeleton::new(vec![
        joint(None, 0.0, 1.6, 0.0),
        joint(Some(0), 0.0, 0.0, -0.2),
        joint(Some(1), 0.0, -0.1, 0.0),
        joint(Some(2), 0.0, -0.1, 0.0),
        joint(Some(3), 0.0, -0.1, 0.0),
    ])
    .unwrap();
    let chain = Chain {
        joints: vec![1, 2, 3, 4],
        link: None,
        stiffness,
        damping: 1.0,
        air: 0.5,
    };
    let swing = Swing::new(&skeleton, vec![chain], capsules, 0.01).unwrap();
    (skeleton, swing)
}

/// Steps a frame and gives the places of all joints, the end of the plait last.
fn frame(skeleton: &Skeleton, swing: &mut Swing, place: Xform, dt: f32, wind: Vec3) -> Vec<Vec3> {
    let mut pose = Vec::new();
    skeleton.rest_pose(&mut pose);
    let around = Around {
        wind,
        ..Around::default()
    };
    swing.step(skeleton, &mut pose, place, dt, &around);
    let mut world: Vec<Xform> = Vec::new();
    for (j, x) in skeleton.joints().iter().zip(&pose) {
        let parent = j.parent.map_or(place, |p| world[usize::from(p)]);
        world.push(parent.then(*x));
    }
    let end = world.last().unwrap().apply(Vec3::new(0.0, -0.1, 0.0));
    world.iter().map(|x| x.translation).chain([end]).collect()
}

fn lengths_hold(at: &[Vec3]) {
    for w in at[1..].windows(2) {
        let len = (w[1] - w[0]).length();
        assert!((len - 0.1).abs() < 1e-3, "{len}");
    }
}

#[test]
fn a_plait_lags_behind_swings_past_and_comes_to_rest() {
    let (skeleton, mut swing) = plait(vec![], 1.0);
    let at = frame(&skeleton, &mut swing, Xform::IDENTITY, FRAME, STILL);
    assert!(
        (at[5] - Vec3::new(0.0, 1.2, -0.2)).length() < 1e-3,
        "{at:?}"
    );
    // a step to the side in a fifth of a second, then a stop
    let (mut behind, mut past) = (0.0_f32, 0.0_f32);
    for k in 1..=600 {
        let x = 0.5 * (k as f32 / 12.0).clamp(0.0, 1.0);
        let place = Xform::at(Vec3::new(x, 0.0, 0.0));
        let at = frame(&skeleton, &mut swing, place, FRAME, STILL);
        lengths_hold(&at);
        behind = det::min(behind, at[5].x - x);
        past = det::max(past, at[5].x - x);
        if k == 600 {
            assert!((at[5] - at[1]).x.abs() < 0.005, "still moving: {at:?}");
        }
    }
    assert!(behind < -0.1 && past > 0.05, "{behind} {past}");
}

#[test]
fn a_plait_slides_off_the_back_and_stays_out_of_it() {
    let back = Capsule {
        joint: 0,
        a: Vec3::new(0.0, -0.6, -0.05),
        b: Vec3::new(0.0, -0.1, -0.05),
        radius: 0.12,
    };
    let (skeleton, mut swing) = plait(vec![back], 0.0);
    let mut nearest = f32::MAX;
    for _ in 0..240 {
        let wind = Vec3::new(0.0, 0.0, 12.0);
        let at = frame(&skeleton, &mut swing, Xform::IDENTITY, FRAME, wind);
        lengths_hold(&at);
        for p in &at[2..] {
            let y = p.y.clamp(1.0, 1.5);
            nearest = det::min(nearest, (*p - Vec3::new(0.0, y, -0.05)).length());
        }
    }
    assert!((0.115..0.14).contains(&nearest), "{nearest}");
}

#[test]
fn the_frame_rate_changes_little_and_a_jump_or_a_long_frame_nothing_wild() {
    let end = |fps: u32| {
        let (skeleton, mut swing) = plait(vec![], 2.0);
        let mut last = STILL;
        for k in 0..=fps / 2 {
            let x = k as f32 / fps as f32;
            let place = Xform::at(Vec3::new(x, 0.0, 0.0));
            last = frame(&skeleton, &mut swing, place, 1.0 / fps as f32, STILL)[5];
        }
        last
    };
    let (slow, fast) = (end(30), end(120));
    assert!((slow - fast).length() < 0.03, "{slow:?} {fast:?}");

    let (skeleton, mut swing) = plait(vec![], 2.0);
    frame(&skeleton, &mut swing, Xform::IDENTITY, FRAME, STILL);
    let far = Xform::new(
        Vec3::new(50.0, 0.0, 0.0),
        Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 2.0),
    );
    let at = frame(&skeleton, &mut swing, far, 3.0, STILL);
    assert!((at[5] - at[1] - Vec3::new(0.0, -0.3 - 0.1, 0.0)).length() < 0.01);
    // no time, no motion
    assert_eq!(at, frame(&skeleton, &mut swing, far, 0.0, STILL));
}

#[test]
fn linked_strips_hold_together() {
    let mut joints = vec![joint(None, 0.0, 1.0, 0.0)];
    for x in [-0.1, 0.1] {
        let first = joints.len() as u16;
        joints.push(joint(Some(0), x, 0.0, 0.0));
        joints.push(joint(Some(first), 0.0, -0.2, 0.0));
        joints.push(joint(Some(first + 1), 0.0, -0.2, 0.0));
    }
    let skeleton = Skeleton::new(joints).unwrap();
    // something round between the two
    let ball = Capsule {
        joint: 0,
        a: Vec3::new(0.0, -0.5, 0.0),
        b: Vec3::new(0.0, -0.5, 0.0),
        radius: 0.05,
    };
    let gap = |link: Option<u16>| {
        let chains = [vec![1, 2, 3], vec![4, 5, 6]].map(|joints| Chain {
            joints,
            link: None,
            stiffness: 0.0,
            damping: 0.5,
            air: 0.5,
        });
        let mut chains = chains.to_vec();
        chains[1].link = link;
        let mut swing = Swing::new(&skeleton, chains, vec![ball], 0.0).unwrap();
        let mut widest = 0.0_f32;
        for k in 0..60 {
            let turn = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), k as f32 * 0.4);
            let place = Xform::new(STILL, turn);
            let at = frame(&skeleton, &mut swing, place, FRAME, STILL);
            widest = det::max(widest, (at[3] - at[6]).length());
        }
        widest
    };
    let (free, held) = (gap(None), gap(Some(0)));
    assert!(free > 0.35 && held < 0.3, "{free} {held}");
}

#[test]
fn in_water_hair_hovers_and_goes_along_with_the_flow() {
    let hangs = |water: Option<Flood>| {
        let (skeleton, mut swing) = plait(vec![], 0.0);
        let around = Around {
            water,
            ..Around::default()
        };
        let mut pose = Vec::new();
        for _ in 0..300 {
            skeleton.rest_pose(&mut pose);
            swing.step(&skeleton, &mut pose, Xform::IDENTITY, FRAME, &around);
            skeleton.palette(&mut pose);
        }
        pose[pose.len() - 1].apply(skeleton.rest(pose.len() as u16 - 1).translation)
    };
    let flow = Vec3::new(1.0, 0.0, 0.0);
    let dry = hangs(None);
    // as wet hair out of the water: as if there were none
    assert_eq!(dry, hangs(Some(Flood { level: -9.0, flow })));
    let wet = hangs(Some(Flood { level: 9.0, flow }));
    assert!(
        dry.x.abs() < 0.05 && wet.x > dry.x + 0.2 && wet.y > dry.y + 0.05,
        "{dry:?} {wet:?}"
    );
}

#[test]
fn wet_hair_hangs_lower_and_the_wind_moves_it_less() {
    let end = |wet: f32, wind: f32, place: Xform| {
        let (skeleton, mut swing) = plait(vec![], 0.5);
        swing.soak(wet);
        let wind = Vec3::new(wind, 0.0, 0.0);
        let at = (0..240).map(|_| frame(&skeleton, &mut swing, place, FRAME, wind));
        let at = at.last().unwrap();
        lengths_hold(&at);
        at[5] - at[1]
    };
    let [dry, wet] = [0.0, 1.0].map(|wet| end(wet, 4.0, Xform::IDENTITY).x);
    assert!(dry > 0.02 && wet < 0.7 * dry, "{dry} {wet}");
    // lying down its modelled shape is level: the stiffness holds it up a little
    let turn = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), core::f32::consts::FRAC_PI_2);
    let lying = Xform::new(Vec3::new(0.0, 5.0, 0.0), turn);
    let [dry, wet] = [0.0, 1.0].map(|wet| end(wet, 0.0, lying).y);
    assert!(wet < dry - 0.005, "{dry} {wet}");
}

#[test]
fn what_is_no_chain_says_so() {
    let (skeleton, _) = plait(vec![], 1.0);
    let chain = |joints: Vec<u16>, link| Chain {
        joints,
        link,
        stiffness: 1.0,
        damping: 1.0,
        air: 0.5,
    };
    for (chain, joint) in [
        (chain(vec![1], None), 0),
        (chain(vec![1, 3], None), 0),
        (chain(vec![4, 5], None), 0),
        (chain(vec![1, 2], Some(1)), 0),
        (chain(vec![1, 2], None), 9),
    ] {
        let ball = Capsule {
            joint,
            a: STILL,
            b: STILL,
            radius: 0.1,
        };
        let e = Swing::new(&skeleton, vec![chain], vec![ball], 0.0).unwrap_err();
        assert_eq!(e.code.as_str(), "knorke.animation.chain");
    }
}
