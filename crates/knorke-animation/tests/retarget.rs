//! Motions of one skeleton on another that rests differently.

use core::f32::consts::FRAC_PI_2;

use knorke_animation::{Aim, Clip, Joint, Key, Pair, Skeleton, Track, Xform, pace, retarget};
use knorke_math::{Quat, Vec3};

const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// A chain of joints, each `at` from the one before.
fn chain(at: &[Vec3]) -> Skeleton {
    let joint = |(i, &at): (usize, &Vec3)| Joint {
        parent: i.checked_sub(1).map(|p| p as u16),
        rest: Xform::at(at),
    };
    Skeleton::new(at.iter().enumerate().map(joint).collect()).unwrap()
}

fn still(joint: u16, xform: Xform) -> Track {
    Track {
        joint,
        keys: vec![Key { time: 0.0, xform }],
    }
}

fn clip(tracks: Vec<Track>) -> Clip {
    Clip {
        duration: 1.0,
        looped: false,
        tracks,
    }
}

fn pair(joint: u16, aim: Aim) -> Pair {
    Pair {
        from: joint,
        to: joint,
        aim,
    }
}

/// Where the joints are in model space at the start of `clip`.
fn places(skeleton: &Skeleton, clip: &Clip) -> Vec<Vec3> {
    let mut pose = Vec::new();
    skeleton.rest_pose(&mut pose);
    clip.sample(0.0, &mut pose);
    skeleton.palette(&mut pose);
    let joints = 0..skeleton.joints().len() as u16;
    let at = |j| pose[usize::from(j)].apply(skeleton.rest(j).translation);
    joints.map(at).collect()
}

#[test]
fn an_arm_resting_down_does_what_one_resting_out_does() {
    let up = Vec3::new(0.0, 1.0, 0.0);
    let theirs = chain(&[up, Vec3::default(), X, X]);
    // ours hangs, and is of another length
    let ours = chain(&[up, Vec3::default(), up * -0.5, up * -0.4]);
    // the elbow bends up by a quarter turn
    let bent = Xform::new(X, Quat::from_axis_angle(Z, FRAC_PI_2));
    let pairs = [
        pair(0, Aim::Same),
        pair(1, Aim::Tip([2, 2])),
        pair(2, Aim::Tip([3, 3])),
        pair(3, Aim::Parent),
    ];
    let motion = clip(vec![still(2, bent)]);
    let at = places(&ours, &retarget(&motion, &theirs, &ours, &pairs, &[], 1.0));
    for (at, want) in at.iter().zip([up, up, up + X * 0.5, up * 1.4 + X * 0.5]) {
        assert!((*at - want).length() < 1e-4, "{at:?}, not {want:?}");
    }
}

#[test]
fn the_lowest_foot_is_as_far_off_the_ground_as_theirs() {
    let down = Vec3::new(0.0, -1.0, 0.0);
    let theirs = chain(&[down * -1.0, down]);
    let ours = chain(&[down * -2.0, down * 1.8]);
    // the hip at half its height with the leg stretched out to the side
    let sat = Xform::new(down * -0.5, Quat::from_axis_angle(Z, FRAC_PI_2));
    let pairs = [pair(0, Aim::Same), pair(1, Aim::Same)];
    let motion = clip(vec![still(0, sat)]);
    let sat = retarget(&motion, &theirs, &ours, &pairs, &[[1, 1]], 2.0);
    // theirs is raised by 0.5; ours stood at 0.2 and is twice as large
    let foot = places(&ours, &sat)[1];
    assert!(
        (foot - Vec3::new(1.8, 1.2, 0.0)).length() < 1e-4,
        "{foot:?}"
    );
}

#[test]
fn pace_is_how_fast_the_standing_foot_goes_back() {
    let skeleton = chain(&[Vec3::default()]);
    let key = |time, z| Key {
        time,
        xform: Xform::at(Vec3::new(0.0, 0.0, z)),
    };
    let slide = clip(vec![Track {
        joint: 0,
        keys: vec![key(0.0, 0.7), key(1.0, -0.7)],
    }]);
    let speed = pace(&slide, &skeleton, &[0]);
    assert!((speed - 1.4).abs() < 0.01, "{speed}");
    assert_eq!(pace(&slide, &skeleton, &[]), 0.0);
}
