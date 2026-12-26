//! Soft parts of a body: they come to rest, support holds them, gravity pulls them.

use knorke_animation::{Joint, Skeleton, Soft, Wobble, Xform};
use knorke_math::{Quat, Vec3, det};

const G: Vec3 = Vec3::new(0.0, -9.81, 0.0);
const SOFT: Soft = Soft {
    joint: 1,
    at: Vec3::new(0.0, 0.0, 0.1),
    round: 0.05,
    pace: 3.5,
    reach: 0.04,
    share: 0.4,
};

fn chest() -> Skeleton {
    let joint = |parent, at| Joint {
        parent,
        rest: Xform::at(at),
    };
    let ahead = Vec3::new(0.0, 0.0, 0.1);
    Skeleton::new(vec![joint(None, Vec3::default()), joint(Some(0), ahead)]).unwrap()
}

/// How far the soft part is from its place after each frame of a body that is at `place`.
fn run(frames: u32, rate: f32, support: f32, place: impl Fn(f32) -> Xform) -> Vec<Vec3> {
    let skeleton = chest();
    let (mut wobble, mut pose) = (Wobble::new(vec![SOFT]), Vec::new());
    let step = |k| {
        skeleton.rest_pose(&mut pose);
        let own = pose[1].translation;
        let place = place(k as f32 / rate);
        wobble.step(&skeleton, &mut pose, place, 1.0 / rate, G, support, &[]);
        place.rotation.rotate(pose[1].translation - own) * SOFT.share
    };
    (0..frames).map(step).collect()
}

/// A run on the spot: up and down by 8 cm, 2.7 steps a second.
fn running(t: f32) -> Xform {
    let up = 0.04 * det::sin(std::f32::consts::TAU * 2.7 * t);
    Xform::at(Vec3::new(0.0, up, 0.0))
}

fn height(way: &[Vec3]) -> f32 {
    let ys = || way.iter().map(|v| v.y);
    ys().fold(f32::MIN, det::max) - ys().fold(f32::MAX, det::min)
}

#[test]
fn a_bra_holds_as_much_as_measured() {
    let sway = |support| height(&run(600, 60.0, support, running)[300..]);
    let (none, everyday, sports) = (sway(0.0), sway(0.5), sway(1.0));
    println!("{none} {everyday} {sports}");
    assert!((0.03..0.08).contains(&none), "{none}");
    assert!((0.3..0.55).contains(&(everyday / none)), "{everyday}");
    assert!((0.12..0.33).contains(&(sports / none)), "{sports}");
    // about the same at another frame rate
    let slow = height(&run(300, 30.0, 0.5, running)[150..]);
    assert!((slow / everyday - 1.0).abs() < 0.25, "{slow} {everyday}");
}

#[test]
fn it_comes_to_rest_where_it_was_modelled() {
    let stop = |t: f32| running(if t < 2.0 { t } else { 2.0 });
    let way = run(420, 60.0, 0.0, stop);
    assert!(way[419].length() < 1e-3, "{:?}", way[419]);
    let jump = |t: f32| Xform::at(Vec3::new(if t < 1.0 { 0.0 } else { 9.0 }, 0.0, 0.0));
    assert!(run(90, 60.0, 0.0, jump).iter().all(|v| v.length() < 1e-4));
}

#[test]
fn it_hangs_down_however_the_body_lies() {
    let lying = |_| Xform {
        rotation: Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), std::f32::consts::PI),
        ..Xform::IDENTITY
    };
    let last = |support| run(400, 60.0, support, lying)[399];
    let (free, held) = (last(0.0), last(1.0));
    assert!(
        free.y < -0.02 && free.length() <= SOFT.reach + 1e-5,
        "{free:?}"
    );
    assert!(held.y < 0.0 && held.y > free.y * 0.5, "{held:?}");
}

#[test]
fn a_push_shoves_it_aside_and_a_bra_holds_it() {
    let skeleton = chest();
    let rests = |support, push: Vec3| {
        let (mut wobble, mut pose) = (Wobble::new(vec![SOFT]), Vec::new());
        for _ in 0..300 {
            skeleton.rest_pose(&mut pose);
            let place = Xform::IDENTITY;
            wobble.step(&skeleton, &mut pose, place, 1.0 / 60.0, G, support, &[push]);
        }
        (pose[1].translation - Vec3::new(0.0, 0.0, 0.1)) * SOFT.share
    };
    let push = Vec3::new(0.02, 0.0, 0.0);
    let (free, held) = (rests(0.0, push), rests(1.0, push));
    assert!((free - push).length() < 1e-3, "{free:?}");
    assert!(held.x > 0.3 * push.x && held.x < 0.7 * push.x, "{held:?}");
    assert!(rests(0.0, Vec3::default()).length() < 1e-3);
}
