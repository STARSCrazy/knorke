//! A figure without any file: the standard puppet with the standard motions.
#![cfg(feature = "body")]

use knorke_animation::{Goal, Skeleton};
use knorke_figure::gait::Shoes;
use knorke_figure::model::{MOTIONS, Model};
use knorke_figure::motions::{Library, made, mannequin, standard};
use knorke_figure::steer::Steer;
use knorke_figure::stroll::{Act, Ground, Motion, Stroller, Water, Wish};
use knorke_math::{Vec2, Vec3, det};

#[test]
fn the_puppet_has_every_motion_and_stands_on_its_feet() {
    let mesh = mannequin().unwrap();
    let mut figure = Model::from_mesh(&mesh).unwrap();
    assert!(figure.limbs.is_some(), "it can climb and fall");
    let rig = standard().unwrap();
    let library = [Library::new(&rig, &mesh).unwrap()];
    let names: Vec<&str> = library[0].names().collect();
    assert_eq!(names.len(), 236);
    Steer::new(&mut figure, &library, &names).unwrap();
    assert_eq!(figure.more.len(), Motion::ALL.len() + names.len());

    let walk = &figure.more[Motion::Walk as usize];
    let pace = library[0].pace(walk);
    assert!((0.8..1.3).contains(&pace), "{pace}");
    let skeleton = Skeleton::new(figure.joints.clone()).unwrap();
    let foot = |name: &str| {
        let joints = &mesh.rig.as_ref().unwrap().joints;
        joints
            .iter()
            .position(|j| j.name.eq_ignore_ascii_case(name))
            .unwrap()
    };
    let feet = [foot("ball_l"), foot("ball_r")];
    for motion in [
        Motion::Idle,
        Motion::Walk,
        Motion::Back,
        Motion::Left,
        Motion::DuckWalk,
    ] {
        let clip = &figure.more[motion as usize];
        for k in 0..20 {
            let mut pose = Vec::new();
            skeleton.rest_pose(&mut pose);
            clip.sample(clip.duration * k as f32 / 20.0, &mut pose);
            skeleton.palette(&mut pose);
            let low = feet.map(|f| pose[f].apply(skeleton.rest(f as u16).translation).y);
            assert!(low.iter().any(|&y| y < 0.06), "{motion:?} {k}: {low:?}");
        }
    }
}

#[test]
fn a_gesture_ends_by_itself_and_when_it_goes() {
    let mesh = mannequin().unwrap();
    let mut figure = Model::from_mesh(&mesh).unwrap();
    let rig = standard().unwrap();
    let library = [Library::new(&rig, &mesh).unwrap()];
    let mut steer = Steer::new(&mut figure, &library, &["yes", "dance-simple"]).unwrap();
    let still = Stroller::at(Vec3::default(), 0.0);
    let shown = |steer: &mut Steer, f: &Stroller, seconds| {
        let led = steer.led([f, f], 1.0, seconds, None, &|_, _, most| most);
        led.clip as usize - MOTIONS.len()
    };
    assert_eq!(shown(&mut steer, &still, 0.1), Motion::Idle as usize);
    steer.gesture(0);
    assert_eq!(shown(&mut steer, &still, 0.1), Motion::ALL.len());
    assert_eq!(shown(&mut steer, &still, 60.0), Motion::Idle as usize);
    steer.gesture(1);
    let dance = Motion::ALL.len() + 1;
    assert_eq!(shown(&mut steer, &still, 60.0), dance, "goes round");
    let mut goes = still;
    goes.speed.x = 1.5;
    assert_eq!(shown(&mut steer, &goes, 0.1), Motion::Walk as usize);
    assert_eq!(shown(&mut steer, &still, 0.1), Motion::Idle as usize);
}

#[test]
fn it_covers_its_head_from_a_blast_and_does_something_when_it_waits() {
    let mesh = mannequin().unwrap();
    let mut figure = Model::from_mesh(&mesh).unwrap();
    let (rig, more) = (standard().unwrap(), made().unwrap());
    let library = [
        Library::new(&rig, &mesh).unwrap(),
        Library::new(&more, &mesh).unwrap().mended(),
    ];
    let mut steer = Steer::new(&mut figure, &library, &["yes"]).unwrap();
    let still = Stroller::at(Vec3::default(), 0.0);
    let led =
        |steer: &mut Steer, f: &Stroller| steer.led([f, f], 1.0, 0.1, None, &|_, _, most| most);
    let first = (MOTIONS.len() + Motion::ALL.len()) as u32;
    let mut seen = Vec::new();
    for _ in 0..400 {
        let clip = led(&mut steer, &still).clip;
        if clip >= first && seen.last() != Some(&(clip - first)) {
            seen.push(clip - first);
        }
    }
    assert_eq!(seen, [2, 3], "one after the other, not at once");
    steer.startle();
    assert_eq!(led(&mut steer, &still).clip, first + 1);
    // one that goes on only takes its hands up
    let mut goes = still;
    goes.speed.y = 1.5;
    for _ in 0..40 {
        led(&mut steer, &goes);
    }
    steer.startle();
    let high = (0..5).map(|_| led(&mut steer, &goes)).last().unwrap();
    assert_eq!(high.clip - MOTIONS.len() as u32, Motion::Walk as u32);
    let up = |h: &(Goal, f32)| matches!(h, (Goal::Wrist(at), much) if at.y > 1.6 && *much > 0.9);
    assert!(high.reach.unwrap().iter().all(up));
}

#[test]
fn it_walks_sideways_and_backwards_without_turning() {
    struct Floor;
    impl Ground for Floor {
        fn height(&self, _: Vec3) -> f32 {
            0.0
        }
        fn slide(&self, pos: Vec3, step: Vec2) -> Vec2 {
            Vec2::new(pos.x, pos.z) + step
        }
        fn climb(&self, _: Vec3, _: f32) -> Option<(Vec3, Vec3)> {
            None
        }
    }
    // looking along +z its left is +x
    for (go, motion) in [
        (Vec2::new(0.0, 1.0), Motion::Walk),
        (Vec2::new(0.0, -1.0), Motion::Back),
        (Vec2::new(1.0, 0.0), Motion::Left),
        (Vec2::new(-1.0, 0.0), Motion::Right),
    ] {
        let mut f = Stroller::at(Vec3::default(), 0.0);
        let wish = Wish {
            go,
            face: Vec2::new(0.0, 1.0),
            ..Wish::default()
        };
        for _ in 0..60 {
            f.apply(&wish, &Floor);
        }
        assert_eq!(f.motion(), motion);
        assert!(f.yaw.abs() < 1e-3 && Vec2::new(f.pos.x, f.pos.z).dot(go) > 0.8);
    }
}

/// A pool whose floor falls along +z, with a current along +x.
struct Pool {
    level: f32,
    flow: f32,
    rolls: f32,
}

impl Pool {
    const STILL: Self = Self {
        level: 0.0,
        flow: 0.0,
        rolls: 0.0,
    };
}

impl Ground for Pool {
    fn height(&self, pos: Vec3) -> f32 {
        -0.2 * pos.z
    }
    fn slide(&self, pos: Vec3, step: Vec2) -> Vec2 {
        Vec2::new(pos.x, pos.z) + step
    }
    fn water(&self, _: Vec3) -> Option<Water> {
        Some(Water {
            level: self.level,
            flow: Vec2::new(self.flow, 0.0),
            rolls: Vec2::new(self.rolls, 0.0),
        })
    }
    fn climb(&self, _: Vec3, _: f32) -> Option<(Vec3, Vec3)> {
        None
    }
}

#[test]
fn where_it_gets_deep_it_swims_and_the_water_carries_it() {
    let go = |z: f32| Wish {
        go: Vec2::new(0.0, z),
        ..Wish::default()
    };
    let mut pool = Pool::STILL;
    let mut f = Stroller::at(Vec3::default(), 0.0);
    let mut acts = vec![Act::Stand];
    let mut run = |f: &mut Stroller, pool: &Pool, wish: &Wish, ticks: u32| {
        for _ in 0..ticks {
            f.apply(wish, pool);
            assert!(f.pos.y >= pool.height(f.pos) - 0.05, "{f:?}");
            if acts.last() != Some(&f.act()) {
                acts.push(f.act());
            }
        }
    };
    run(&mut f, &pool, &go(1.0), 600);
    assert_eq!(f.motion(), Motion::Swim);
    assert!(f.pos.z < 0.9 * 1.5 * 10.0, "wading is slower than walking");
    run(&mut f, &pool, &go(1.0), 300);
    let swims = f.pos.y;
    run(&mut f, &pool, &Wish::default(), 180);
    assert_eq!(f.motion(), Motion::Float);
    assert!(swims > f.pos.y + 0.3, "stretched out it lies higher");
    // up with a wave and along with the current, without doing anything
    let was = f.pos;
    pool = Pool {
        level: 0.6,
        flow: 0.5,
        ..Pool::STILL
    };
    run(&mut f, &pool, &Wish::default(), 120);
    assert!((f.pos.y - was.y - 0.6).abs() < 0.03);
    assert!((f.pos.x - was.x - 1.0).abs() < 0.03 && (f.pos.z - was.z).abs() < 0.01);
    pool = Pool::STILL;
    run(&mut f, &pool, &go(-1.0), 3000);
    assert_eq!(acts, [Act::Stand, Act::Swim, Act::Stand]);
}

#[test]
fn it_dives_to_the_bottom_and_comes_up_again() {
    // three metres deep
    let mut f = Stroller::at(Vec3::new(0.0, -3.0, 15.0), 0.0);
    let dive = Wish {
        duck: true,
        ..Wish::default()
    };
    let mut lowest = 0.0;
    for _ in 0..360 {
        f.apply(&dive, &Pool::STILL);
        lowest = det::min(lowest, f.pos.y);
    }
    assert_eq!(f.motion(), Motion::Swim);
    // its body, a metre above where its feet would be, is a little over the floor
    assert!((-2.8..-2.3).contains(&(lowest + 1.0)), "{lowest}");
    for _ in 0..360 {
        f.apply(&Wish::default(), &Pool::STILL);
    }
    assert!(f.sunk == 0.0 && f.motion() == Motion::Float && f.pos.y > -1.5);
}

#[test]
fn it_loses_its_hold_in_as_much_water_as_real_people() {
    let stands = |deep: f32, flow: f32| {
        let mut f = Stroller::at(Vec3::new(0.0, -deep, deep / 0.2), 0.0);
        let river = Pool {
            flow,
            ..Pool::STILL
        };
        (0..300).all(|_| {
            f.apply(&Wish::default(), &river);
            f.act() == Act::Stand
        })
    };
    // measured: metres deep, metres a second; see `FEET` in stroll.rs for the sources
    let measured = [
        (0.26, 3.05),
        (0.33, 2.6),
        (0.35, 2.4),
        (0.6, 1.4),
        (0.8, 1.1),
        (1.0, 0.78),
    ];
    for (deep, flow) in measured {
        let most = (1..80)
            .map(|k| 0.05 * k as f32)
            .take_while(|&v| stands(deep, v))
            .last();
        let off = most.unwrap() / flow;
        assert!(
            (0.8..1.25).contains(&off),
            "{deep} m: {off} of the measured"
        );
    }
}

#[test]
fn a_high_breaker_knocks_over_who_stands_but_not_who_ducks_under_it() {
    let after = |high: f32, duck: bool| {
        // a wave `high` over water 0.8 deep, as fast as it is there
        let fast = (9.81 * (0.8 + high)).sqrt();
        let flow = -fast * high / (0.8 + high);
        let mut f = Stroller::at(Vec3::new(0.0, -0.8, 4.0), 1.57);
        let wave = Pool {
            level: high,
            flow,
            rolls: -fast - flow,
        };
        let wish = Wish {
            duck,
            ..Wish::default()
        };
        let mut acts = Vec::new();
        for t in 0..900 {
            // it sees it coming
            let comes = (10..46).contains(&t);
            f.apply(&wish, if comes { &wave } else { &Pool::STILL });
            acts.push(f.act());
        }
        assert_eq!(f.act(), Act::Stand, "on its feet again");
        acts.contains(&Act::Blast)
    };
    assert!(!after(0.2, false) && after(0.5, false) && !after(0.5, true));
}

#[test]
fn the_current_moves_its_feet() {
    let mut f = Stroller::at(Vec3::new(0.0, -1.2, 6.0), 0.0);
    let river = Pool {
        flow: 0.55,
        ..Pool::STILL
    };
    for _ in 0..90 {
        f.apply(&Wish::default(), &river);
    }
    // looking along +z its left is +x
    assert_eq!(f.motion(), Motion::Left);
    assert!(f.pos.x > 0.1 && f.speed == Vec2::ZERO);
}

#[test]
fn out_of_air_it_comes_up_and_breathes_before_it_dives_again() {
    let mut f = Stroller::at(Vec3::new(0.0, -3.0, 15.0), 0.0);
    let dive = Wish {
        duck: true,
        ..Wish::default()
    };
    let ticks = |f: &mut Stroller, under: bool| {
        let same = |f: &Stroller| (f.sunk > 0.3) == under;
        (0..6000)
            .take_while(|_| {
                f.apply(&dive, &Pool::STILL);
                same(f)
            })
            .count() as f32
            / 60.0
    };
    ticks(&mut f, false);
    // as long as people hold their breath at rest, and then the way up
    let long = ticks(&mut f, true);
    assert!((56.0..60.0).contains(&long), "{long}");
    let breathes = ticks(&mut f, false);
    assert!((7.0..12.0).contains(&breathes), "{breathes}");
}

#[test]
fn on_heels_the_toes_stand_and_the_steps_get_shorter() {
    let mesh = mannequin().unwrap();
    let figure = Model::from_mesh(&mesh).unwrap();
    let skeleton = Skeleton::new(figure.joints.clone()).unwrap();
    let rig = standard().unwrap();
    let heels = Shoes {
        heel: 30.0,
        sole: 0.02,
        heavy: 0.0,
    };
    let bare = Library::new(&rig, &mesh).unwrap();
    let shod = Library::new(&rig, &mesh).unwrap().in_shoes(heels);
    let joint = |name: &str| {
        let joints = &mesh.rig.as_ref().unwrap().joints;
        joints
            .iter()
            .position(|j| j.name.eq_ignore_ascii_case(name))
            .unwrap()
    };
    let pose = |library: &Library<'_>, name: &str, at: f32| {
        let clip = library.clip(name).unwrap();
        let mut pose = Vec::new();
        skeleton.rest_pose(&mut pose);
        clip.sample(clip.duration * at, &mut pose);
        skeleton.palette(&mut pose);
        let rest: Vec<Vec3> = (0..pose.len())
            .map(|j| skeleton.rest(j as u16).translation)
            .collect();
        move |j: usize| pose[j].apply(rest[j])
    };
    let (foot, ball, head) = (joint("foot_l"), joint("ball_l"), joint("head"));
    let (flat, high) = (
        pose(&bare, "idle-subtle", 0.0),
        pose(&shod, "idle-subtle", 0.0),
    );
    let toes = high(ball).y - flat(ball).y;
    assert!((toes - 0.02).abs() < 0.01, "only the sole below: {toes}");
    let ankle = high(foot).y - flat(foot).y;
    assert!((0.07..0.13).contains(&ankle), "the heel below: {ankle}");
    assert!(high(head).y > flat(head).y + 0.05, "it is taller");
    // how far the thigh swings, and the feet apart, in a round of a walk
    let (other, hip, knee) = (joint("ball_r"), joint("thigh_l"), joint("calf_l"));
    let walk = |l: &Library<'_>| {
        let (mut low, mut high, mut apart) = (f32::MAX, f32::MIN, 0.0);
        for k in 0..20 {
            let at = pose(l, "walk-relaxed", k as f32 / 20.0);
            let thigh = at(knee) - at(hip);
            let ahead = det::atan2(thigh.z, -thigh.y);
            (low, high) = (det::min(low, ahead), det::max(high, ahead));
            apart = det::max(apart, (at(ball).z - at(other).z).abs());
        }
        [high - low, apart]
    };
    let ([swing, step], [less, shorter]) = (walk(&bare), walk(&shod));
    let swing = less / swing;
    assert!((0.7..0.8).contains(&swing), "a quarter less: {swing}");
    assert!(shorter < 0.96 * step, "{shorter} of {step}");
}

#[test]
fn it_stands_upright_at_ease() {
    let mesh = mannequin().unwrap();
    let rig = standard().unwrap();
    let clip = Library::new(&rig, &mesh).unwrap().clip("idle-subtle");
    let clip = clip.unwrap();
    let figure = Model::from_mesh(&mesh).unwrap();
    let skeleton = Skeleton::new(figure.joints.clone()).unwrap();
    let joint = |name: &str| {
        let joints = &mesh.rig.as_ref().unwrap().joints;
        let at = joints
            .iter()
            .position(|j| j.name.eq_ignore_ascii_case(name));
        at.unwrap()
    };
    for side in ["l", "r"] {
        let leg = ["thigh", "calf", "foot", "ball"].map(|n| joint(&format!("{n}_{side}")));
        for k in 0..20 {
            let mut pose = Vec::new();
            skeleton.rest_pose(&mut pose);
            clip.sample(clip.duration * k as f32 / 20.0, &mut pose);
            skeleton.palette(&mut pose);
            let at = leg.map(|j| pose[j].apply(skeleton.rest(j as u16).translation));
            let along = |v: Vec3| v * (1.0 / v.length());
            let [up, down] = [along(at[1] - at[0]), along(at[2] - at[1])];
            assert!(up.dot(down) > 0.97, "knee {side} {k}: {}", up.dot(down));
            assert!(at[3].y < 0.06, "foot {side} {k}: {}", at[3].y);
        }
    }
}
