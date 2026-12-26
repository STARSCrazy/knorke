//! A leg model that walks on the spot, spoiled as machines spoil motions, and mended.

use knorke_animation::{
    Clip, Joint, Key, Legs, Skeleton, Track, Xform, follow, judge, plant, smooth,
};
use knorke_math::{Quat, Vec3, det};

const LEGS: Legs = Legs {
    hips: 0,
    sides: [[1, 2, 3, 4], [5, 6, 7, 8]],
};

fn skeleton() -> Skeleton {
    let at = |parent, x: f32, y: f32, z: f32| Joint {
        parent,
        rest: Xform::at(Vec3::new(x, y, z)),
    };
    let leg = |x: f32, first: u16| {
        [
            at(Some(0), x, 0.0, 0.0),
            at(Some(first), 0.0, -0.45, 0.02),
            at(Some(first + 1), 0.0, -0.42, -0.02),
            at(Some(first + 2), 0.0, -0.08, 0.13),
        ]
    };
    let mut joints = vec![at(None, 0.0, 1.0, 0.0)];
    joints.extend(leg(0.1, 1));
    joints.extend(leg(-0.1, 5));
    Skeleton::new(joints).unwrap()
}

/// Legs that swing to and fro with bent knees on the way ahead. `shake` turns every joint to and fro from key to key, in radians.
fn walk(shake: f32) -> Clip {
    const KEYS: usize = 60;
    let turn = |a: f32| Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), a);
    let rest = skeleton();
    let mut tracks: Vec<Track> = (0..9)
        .map(|joint| Track {
            joint,
            keys: Vec::new(),
        })
        .collect();
    for k in 0..=KEYS {
        let t = (k % KEYS) as f32 / KEYS as f32;
        let round = core::f32::consts::TAU * t;
        let jitter = if k % 2 == 0 { shake } else { -shake };
        for track in &mut tracks {
            let j = usize::from(track.joint);
            let phase = round + if j > 4 { core::f32::consts::PI } else { 0.0 };
            // ahead while the cosine grows
            let swing = -0.35 * det::cos(phase);
            let bend = 0.9 * det::max(det::sin(phase), 0.0);
            let angle = match (j, (j + 3) % 4) {
                (0, _) => 0.0,
                (_, 0) => -swing - 0.5 * bend,
                (_, 1) => bend,
                (_, 2) => swing - 0.5 * bend,
                _ => 0.0,
            };
            let mut xform = rest.joints()[j].rest;
            xform.rotation = turn(angle + jitter);
            track.keys.push(Key {
                time: k as f32 / KEYS as f32,
                xform,
            });
        }
    }
    Clip {
        duration: 1.0,
        looped: true,
        tracks,
    }
}

#[test]
fn it_finds_what_is_wrong_and_mends_it() {
    let skeleton = skeleton();
    let bad = walk(0.03);
    let was = judge(&bad, &skeleton, &LEGS);
    println!("{was:?}");
    assert!(was.shakes > 1.0, "{was:?}");
    let calm = smooth(&bad, &skeleton, 0.04);
    let good = plant(&calm, &skeleton, &LEGS);
    let now = judge(&good, &skeleton, &LEGS);
    println!("{now:?}");
    assert!(now.shakes < 0.25 * was.shakes, "{now:?}");
    assert!(now.sinks < 0.003, "{now:?}");
    assert!(
        (40.0..200.0).contains(&now.steps) && now.pace > 0.5,
        "{now:?}"
    );
    assert!(now.seam[0] < 0.01 && now.seam[1] < 1e-4, "{now:?}");
}

#[test]
fn a_foot_that_slides_stays_and_a_jump_stays_a_jump() {
    let skeleton = skeleton();
    // it hovers 11 cm high, slides 10 cm to the side, and leaps 40 cm high for half a second
    let mut clip = Clip {
        duration: 2.0,
        looped: false,
        tracks: vec![Track {
            joint: 0,
            keys: Vec::new(),
        }],
    };
    for k in 0..=60 {
        let t = k as f32 / 30.0;
        let leap = (1.0 - ((t - 1.6) / 0.25) * ((t - 1.6) / 0.25)).clamp(0.0, 1.0);
        let at = Vec3::new(0.1 * det::min(t, 1.0), 1.08 + 0.4 * leap, 0.0);
        clip.tracks[0].keys.push(Key {
            time: t,
            xform: Xform::at(at),
        });
    }
    // knees a little bent, so that the legs reach
    for (hip, knee, ankle) in [(1, 2, 3), (5, 6, 7)] {
        for (joint, angle) in [(hip, -0.25), (knee, 0.5), (ankle, -0.25)] {
            let mut xform = skeleton.joints()[joint as usize].rest;
            xform.rotation = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle);
            clip.tracks.push(Track {
                joint,
                keys: vec![Key { time: 0.0, xform }],
            });
        }
    }
    let was = judge(&clip, &skeleton, &LEGS);
    let now = judge(&plant(&clip, &skeleton, &LEGS), &skeleton, &LEGS);
    println!("{was:?}\n{now:?}");
    assert!(
        was.stands == 0.0 && now.stands > 0.6 && now.slips < 0.004,
        "{was:?} {now:?}"
    );
    assert!((0.35..0.45).contains(&now.floats), "{now:?}");
}

#[test]
fn what_follows_does_the_same_later() {
    let skeleton = skeleton();
    let clip = walk(0.0);
    let late = follow(&clip, &skeleton, &[(1, 0.1)]);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for k in 0..20 {
        let t = k as f32 / 20.0;
        skeleton.rest_pose(&mut a);
        skeleton.rest_pose(&mut b);
        clip.sample(t, &mut a);
        late.sample(t + 0.1, &mut b);
        assert!(a[1].rotation.dot(b[1].rotation).abs() > 0.9999, "{k}");
        clip.sample(t + 0.1, &mut a);
        assert!(
            a[5].rotation.dot(b[5].rotation).abs() > 0.9999,
            "the others stay: {k}"
        );
    }
}

#[test]
fn hips_that_dip_bend_the_knees() {
    let skeleton = skeleton();
    let at = |time, y| Key {
        time,
        xform: Xform::at(Vec3::new(0.0, y, 0.0)),
    };
    let clip = Clip {
        duration: 1.0,
        looped: false,
        tracks: vec![Track {
            joint: 0,
            keys: vec![at(0.0, 1.0), at(0.3, 0.92), at(0.7, 0.92), at(1.0, 1.0)],
        }],
    };
    let was = judge(&clip, &skeleton, &LEGS);
    let now = judge(&plant(&clip, &skeleton, &LEGS), &skeleton, &LEGS);
    println!("{was:?}\n{now:?}");
    assert!(was.sinks > 0.07 && now.sinks < 0.002, "{now:?}");
    assert!(now.floats < 0.002 && now.stands == 1.0, "{now:?}");
    assert!((now.sways[1] - 0.08).abs() < 0.005, "{now:?}");
}
