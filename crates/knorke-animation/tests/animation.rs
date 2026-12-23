//! A two-joint arm: poses, clips, cross-fade and skinning.

use core::f32::consts::FRAC_PI_2;

use knorke_animation::{
    Animator, Binding, Clip, Joint, Key, Seam, Skeleton, Track, Xform, blend, skin,
};
use knorke_math::{Quat, Vec3, det};
use knorke_types::{Reader, Writer};

const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    (d.x * d.x + d.y * d.y + d.z * d.z).sqrt() < 1e-5
}

fn turn(angle: f32) -> Xform {
    Xform::new(Vec3::new(1.0, 0.0, 0.0), Quat::from_axis_angle(Z, angle))
}

/// A shoulder at the origin and an elbow one unit along x.
fn arm() -> Skeleton {
    Skeleton::new(vec![
        Joint {
            parent: None,
            rest: Xform::IDENTITY,
        },
        Joint {
            parent: Some(0),
            rest: turn(0.0),
        },
    ])
    .unwrap()
}

/// The elbow bends by a quarter turn within one second.
fn bend(looped: bool) -> Clip {
    Clip {
        duration: 1.0,
        looped,
        tracks: vec![Track {
            joint: 1,
            keys: vec![
                Key {
                    time: 0.0,
                    xform: turn(0.0),
                },
                Key {
                    time: 1.0,
                    xform: turn(FRAC_PI_2),
                },
            ],
        }],
    }
}

#[test]
fn xform_composes_and_inverts() {
    let a = Xform::new(Vec3::new(1.0, 2.0, 3.0), Quat::from_axis_angle(Z, 0.7));
    let b = Xform::new(
        Vec3::new(-2.0, 0.5, 1.0),
        Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -1.1),
    );
    let p = Vec3::new(0.3, -0.4, 0.9);
    assert!(near(a.then(b).apply(p), a.apply(b.apply(p))));
    assert!(near(a.inverse().apply(a.apply(p)), p));
    assert!(near(a.mix(b, 0.0).apply(p), a.apply(p)));
    assert!(near(a.mix(b, 1.0).apply(p), b.apply(p)));
}

#[test]
fn a_child_before_its_parent_is_refused() {
    let joint = |parent| Joint {
        parent,
        rest: Xform::IDENTITY,
    };
    let err = Skeleton::new(vec![joint(Some(1)), joint(None)]).unwrap_err();
    assert_eq!(err.code.as_str(), "knorke.animation.joint_order");
    let err = Skeleton::new(vec![joint(Some(0))]).unwrap_err();
    assert_eq!(err.code.as_str(), "knorke.animation.joint_order");
}

#[test]
fn the_rest_pose_moves_nothing_and_a_bend_moves_the_forearm() {
    let skeleton = arm();
    let points = [Vec3::new(0.5, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
    let bindings = [Binding::rigid(0), Binding::rigid(1)];
    let (mut pose, mut out) = (Vec::new(), Vec::new());

    skeleton.rest_pose(&mut pose);
    skeleton.palette(&mut pose);
    skin(&points, &bindings, &pose, &mut out);
    assert!(near(out[0], points[0]) && near(out[1], points[1]));

    skeleton.rest_pose(&mut pose);
    bend(false).sample(1.0, &mut pose);
    skeleton.palette(&mut pose);
    skin(&points, &bindings, &pose, &mut out);
    // The upper arm stays; the hand, one unit past the elbow, now points along y.
    assert!(near(out[0], points[0]));
    assert!(near(out[1], Vec3::new(1.0, 1.0, 0.0)), "{:?}", out[1]);
}

#[test]
fn a_point_between_two_joints_goes_half_the_way() {
    let skeleton = arm();
    let mut pose = Vec::new();
    skeleton.rest_pose(&mut pose);
    bend(false).sample(1.0, &mut pose);
    skeleton.palette(&mut pose);
    let mut out = Vec::new();
    skin(
        &[Vec3::new(2.0, 0.0, 0.0)],
        &[Binding::between(0, 1, 0.5)],
        &pose,
        &mut out,
    );
    // half the turn at full length, not the middle of both places
    let half = core::f32::consts::FRAC_1_SQRT_2;
    assert!(
        near(out[0], Vec3::new(1.0 + half, half, 0.0)),
        "{:?}",
        out[0]
    );
}

#[test]
fn a_clip_holds_its_ends_or_starts_over() {
    let skeleton = arm();
    let angle = |clip: &Clip, time| {
        let mut pose = Vec::new();
        skeleton.rest_pose(&mut pose);
        clip.sample(time, &mut pose);
        pose[1].rotation.rotate(Vec3::new(1.0, 0.0, 0.0))
    };
    let once = bend(false);
    assert!(near(angle(&once, -1.0), Vec3::new(1.0, 0.0, 0.0)));
    assert!(near(angle(&once, 5.0), Vec3::new(0.0, 1.0, 0.0)));
    let half = angle(&once, 0.5);
    assert!((half.x - half.y).abs() < 1e-5 && half.x > 0.7);
    assert!(near(angle(&bend(true), 2.5), half));
    // A track for a joint the pose lacks is skipped.
    once.sample(0.5, &mut [Xform::IDENTITY]);
}

#[test]
fn the_animator_fades_from_one_clip_to_the_next() {
    let skeleton = arm();
    let still = Clip {
        duration: 1.0,
        looped: true,
        tracks: Vec::new(),
    };
    let bent = Clip {
        duration: 1.0,
        looped: true,
        tracks: vec![Track {
            joint: 1,
            keys: vec![Key {
                time: 0.0,
                xform: turn(FRAC_PI_2),
            }],
        }],
    };
    let clips = [still, bent];
    let (mut pose, mut scratch) = (Vec::new(), Vec::new());
    let mut hand = |a: &Animator| {
        a.pose(&skeleton, &clips, &mut pose, &mut scratch);
        pose[1].rotation.rotate(Vec3::new(1.0, 0.0, 0.0))
    };

    let mut a = Animator::default();
    assert!(near(hand(&a), Vec3::new(1.0, 0.0, 0.0)));
    a.play(1, 0.2);
    assert!(a.fading());
    assert!(
        near(hand(&a), Vec3::new(1.0, 0.0, 0.0)),
        "the fade starts at the old clip"
    );
    a.advance(0.1, 1.0);
    let mid = hand(&a);
    assert!((mid.x - mid.y).abs() < 1e-4, "half way: {mid:?}");
    a.play(1, 5.0);
    assert_eq!(a.fade, 0.2, "playing the same clip again changes nothing");
    a.advance(0.1, 1.0);
    assert!(!a.fading());
    assert!(near(hand(&a), Vec3::new(0.0, 1.0, 0.0)));

    let mut bytes = Vec::new();
    Writer::new(&mut bytes).put(&a);
    assert_eq!(Reader::new(&bytes).get::<Animator>(), Ok(a));
}

#[test]
fn a_fade_cut_short_by_the_next_does_not_jump() {
    // running, one picture of walking, standing
    let mut a = Animator::default();
    let (mut seam, mut was) = (Seam::default(), 0.0);
    let angles = [0.0, 0.4, 1.5];
    for k in 0..60 {
        match k {
            20 => a.play(1, 0.2),
            22 => a.play(2, 0.2),
            _ => {}
        }
        a.advance(1.0 / 60.0, 1.0);
        let of = |clip: u32| [turn(angles[clip as usize])];
        let mut pose = of(a.clip);
        if a.fading() {
            let t = a.faded / a.fade;
            blend(&mut pose, &of(a.from), 1.0 - t * t * (3.0 - 2.0 * t));
        }
        seam.mend(&a, &mut pose);
        let way = pose[0].rotation.rotate(Vec3::new(1.0, 0.0, 0.0));
        let now = det::atan2(way.y, way.x);
        assert!((now - was).abs() < 0.25, "{k}: from {was} to {now}");
        was = now;
    }
    assert!((was - angles[2]).abs() < 1e-3, "{was}");
}

#[test]
fn a_clip_that_stands_still_is_faded_into() {
    let mut a = Animator::default();
    a.play(1, 0.2);
    a.advance(0.1, 0.0);
    assert!(a.fading());
    a.advance(0.15, 0.0);
    assert!(!a.fading());
}

#[test]
fn blend_mixes_two_poses() {
    let mut pose = [turn(0.0)];
    blend(&mut pose, &[turn(FRAC_PI_2)], 1.0);
    assert!(near(
        pose[0].rotation.rotate(Vec3::new(1.0, 0.0, 0.0)),
        Vec3::new(0.0, 1.0, 0.0)
    ));
}
