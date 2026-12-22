//! Faces: forms of a skin, moods and lips, and eyes that find what is interesting.

use knorke_animation::{
    Binding, FACE, Face, Form, Gaze, Interest, Joint, Look, Mood, Morph, Skeleton, Xform,
};
use knorke_math::{Quat, Vec3, Vec3Ext, det};
use knorke_types::Seed;

const FRAME: f32 = 1.0 / 60.0;
const X: Vec3 = Vec3::new(1.0, 0.0, 0.0);
const Y: Vec3 = Vec3::new(0.0, 1.0, 0.0);
const Z: Vec3 = Vec3::new(0.0, 0.0, 1.0);

fn weight(face: &Face, name: &str) -> f32 {
    face.weights()[FACE.iter().position(|n| *n == name).unwrap()]
}

#[test]
fn a_form_moves_its_corners_and_turns_the_normal() {
    let corners = [Vec3::default(), X, Y];
    let lift = Form {
        name: "lift".into(),
        moves: vec![(2, Y * -1.0 + Z)],
    };
    let new = |corners: &[Vec3], names: &[&str]| {
        Morph::new(
            corners,
            &[Z; 3],
            &[Binding::rigid(0); 3],
            std::slice::from_ref(&lift),
            names,
        )
    };
    // A name the skin does not have costs its weight nothing.
    let morph = new(&corners, &["other", "lift"]).unwrap();
    let mut out = Vec::new();
    let place = [Xform::at(X)];
    morph.bend(&[1.0, 0.5], &place, &mut out);
    let near = |a: Vec3, b: Vec3| assert!((a - b).length() < 1e-5, "{a:?}, not {b:?}");
    let top = out[morph.corners()[2] as usize];
    near(top.0, X + Y * 0.5 + Z * 0.5);
    // Half way between facing +z and facing -y.
    near(top.1, (Z - Y).normalized());
    near(out[morph.corners()[0] as usize].1, Z);
    let refused = new(&corners[..2], &["lift"]).unwrap_err();
    assert_eq!(refused.code.as_str(), "knorke.animation.morph");
}

#[test]
fn moods_show_blinks_pass_and_equal_seeds_agree() {
    let mut face = Face::new(Seed(3));
    let mut twin = Face::new(Seed(3));
    let (mut shut, mut open) = (0, 0);
    for _ in 0..60 * 30 {
        face.step(FRAME, [0.0; 2]);
        twin.step(FRAME, [0.0; 2]);
        assert_eq!(face.weights(), twin.weights());
        shut += usize::from(weight(&face, "eyeBlinkLeft") > 0.9);
        open += usize::from(weight(&face, "eyeBlinkLeft") == 0.0);
    }
    assert!(
        shut > 5 && open > 60 * 25,
        "{shut} pictures shut, {open} open"
    );
    for mood in [
        Mood::Happy,
        Mood::Angry,
        Mood::Sad,
        Mood::Fear,
        Mood::Disgust,
        Mood::Pain,
        Mood::Asleep,
        Mood::Dead,
    ] {
        let before = face.weights().to_vec();
        face.feel(mood);
        for _ in 0..60 {
            face.step(FRAME, [0.0; 2]);
        }
        let way: f32 = before
            .iter()
            .zip(face.weights())
            .map(|(a, b)| (a - b).abs())
            .sum();
        assert!(way > 0.5, "{mood:?} changes {way}");
        assert!(face.weights().iter().all(|w| (0.0..=1.0).contains(w)));
    }
    // Eyes that look down take the lids along.
    face.feel(Mood::Neutral);
    for _ in 0..60 {
        face.step(FRAME, [0.0, 0.3]);
    }
    assert!(weight(&face, "eyeLookDownLeft") > 0.0 || weight(&face, "eyeBlinkLeft") > 0.5);
    assert_eq!(weight(&face, "eyeLookUpLeft"), 0.0);
}

#[test]
fn lips_follow_the_text_and_close_after_it() {
    let mut face = Face::new(Seed(1));
    let seconds = face.say("Mama, schön!");
    assert!((0.8..3.0).contains(&seconds), "{seconds}");
    let (mut lips, mut wide) = (0.0_f32, 0.0_f32);
    let mut time = 0.0;
    while face.talking() {
        face.step(FRAME, [0.0; 2]);
        lips = det::max(lips, weight(&face, "viseme_PP"));
        wide = det::max(wide, weight(&face, "viseme_aa"));
        time += FRAME;
    }
    assert!((time - seconds).abs() < 0.05, "{time}, not {seconds}");
    assert!(lips > 0.4 && wide > 0.4, "{lips} {wide}");
    for _ in 0..60 {
        face.step(FRAME, [0.0; 2]);
    }
    assert!(weight(&face, "viseme_aa") < 0.01);
    // Two stops and a space; digits are silent.
    assert!((face.say("?! 123") - 0.74).abs() < 1e-4);
}

/// A trunk with a head 1.5 up and two eyes before it.
fn seeing() -> (Skeleton, Look) {
    let joint = |parent, at| Joint {
        parent,
        rest: Xform::at(at),
    };
    let skeleton = Skeleton::new(vec![
        joint(None, Y),
        joint(Some(0), Y * 0.5),
        joint(Some(1), Vec3::new(0.03, 0.1, 0.1)),
        joint(Some(1), Vec3::new(-0.03, 0.1, 0.1)),
    ]);
    let look = Look {
        head: 1,
        turning: vec![(0, 0.2), (1, 0.8)],
        eyes: [2, 3],
    };
    (skeleton.unwrap(), look)
}

#[test]
fn eyes_and_head_find_what_draws_most() {
    let (skeleton, look) = seeing();
    // The figure stands somewhere and is turned to +x.
    let place = Xform::new(
        X * 3.0,
        Quat::from_axis_angle(Y, std::f32::consts::FRAC_PI_2),
    );
    let thing = |id, at, pull| Interest { id, at, pull };
    let side = thing(1, Vec3::new(5.0, 1.0, 2.0), 1.0);
    let behind = thing(2, Vec3::new(0.0, 1.6, 0.1), 50.0);
    let dull = thing(3, Vec3::new(6.0, 1.6, -1.0), 0.1);
    let mut gaze = Gaze::new(Seed(5));
    let mut pose = Vec::new();
    let mut step = |gaze: &mut Gaze, interests: Option<&[Interest]>| {
        skeleton.rest_pose(&mut pose);
        let eyes = gaze.step(&look, &skeleton, &mut pose, place, interests, FRAME);
        skeleton.palette(&mut pose);
        let world = |j: u16| place.then(pose[usize::from(j)]);
        let eye = world(2);
        let from = eye.apply(skeleton.rest(2).translation);
        (
            from,
            eye.rotation.rotate(Z),
            world(1).rotation.rotate(Z),
            eyes,
        )
    };
    let all = [side, behind, dull];
    let first = step(&mut gaze, Some(&all));
    assert_eq!(gaze.target(), Some(1));
    // The eyes set off before the head does.
    let ahead = |way: Vec3| way.dot(X);
    assert!(ahead(first.1) < ahead(first.2), "{first:?}");
    for _ in 0..90 {
        step(&mut gaze, Some(&all[..1]));
    }
    let (from, eye, head, _) = step(&mut gaze, Some(&all[..1]));
    let way = (side.at - from).normalized();
    // Small darts aside the eye points at it, the head most of the way.
    assert!(eye.dot(way) > 0.99, "{eye:?} {way:?}");
    assert!(head.dot(way) > 0.9 && head.dot(way) < 0.9999, "{head:?}");
    // What only lies behind is not looked at, and without interest the clip has the head again.
    step(&mut gaze, Some(&[behind]));
    assert_eq!(gaze.target(), None);
    for _ in 0..240 {
        step(&mut gaze, None);
    }
    let (_, eye, head, eyes) = step(&mut gaze, None);
    assert!(
        ahead(head) > 0.9999 && ahead(eye) > 0.999,
        "{head:?} {eye:?}"
    );
    assert!(eyes[0].abs() < 0.02, "{eyes:?}");
}
