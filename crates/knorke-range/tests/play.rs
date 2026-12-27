//! The playground without a window: every station does what its sign says.

use knorke_math::{Vec2, Vec3, Vec3Ext, det};
use knorke_range::play::{
    BLOWER, LASER, LIFT, Look, PLATES, Play, SPRINGBOARD, Shot, Spray, Strike, Wish,
};
use knorke_range::stroll::{self, Act, Hit};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_runtime::{FixedStep, Runtime};
use knorke_types::{Seed, SnapshotBuf, Tick};

const NONE: Wish = Wish {
    walk: stroll::Wish {
        go: Vec2::ZERO,
        face: Vec2::ZERO,
        run: false,
        duck: false,
        jump: false,
        blast: false,
        shove: false,
    },
    aim: Vec3::ZERO,
    hold: false,
    shot: Shot::None,
    strike: Strike::None,
    spray: Spray::None,
    slime: false,
    sprayed: false,
    wind: false,
    moon: false,
};

fn go(x: f32, z: f32) -> Wish {
    let mut w = NONE;
    w.walk.go = Vec2::new(x, z);
    w
}

struct Try {
    sim: Play,
    tick: u64,
}

impl Try {
    /// With the figure at `at`, looking north or `yaw` further to the left.
    fn at(at: Vec3, yaw: f32) -> Self {
        let mut sim = Play::new();
        (sim.figure.pos, sim.figure.yaw) = (at, core::f32::consts::PI + yaw);
        let mut t = Self { sim, tick: 0 };
        t.run(2, NONE);
        t
    }

    fn run(&mut self, ticks: u32, wish: Wish) {
        for _ in 0..ticks {
            self.sim.step(Tick(self.tick), &[wish]);
            self.tick += 1;
        }
    }

    fn pos(&self) -> Vec3 {
        self.sim.figure.pos
    }

    /// Where bodies of `look` are.
    fn all(&self, look: Look) -> Vec<Vec3> {
        let bodies = self.sim.bodies(1.0);
        bodies
            .filter(|b| b.prop.look == look && !b.still)
            .map(|b| b.at)
            .collect()
    }
}

/// How far the bodies `now` are from where they were `before`, at most.
fn moved(before: &[Vec3], now: &[Vec3]) -> f32 {
    let far = before.iter().zip(now).map(|(a, b)| (*a - *b).length());
    far.fold(0.0, det::max)
}

#[test]
fn nothing_moves_much_until_someone_comes() {
    let mut t = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
    let looks = [Look::Brick, Look::Wood, Look::Charge, Look::Ice];
    // what swims may drift
    let dry = |t: &Try, look| {
        let mut all = t.all(look);
        all.retain(|p| p.x > -10.0 || p.z > -10.0);
        all
    };
    let before = looks.map(|l| dry(&t, l));
    t.run(300, NONE);
    for (look, before) in looks.iter().zip(&before) {
        let now = dry(&t, *look);
        assert_eq!(now.len(), before.len(), "{look:?}");
        let far = moved(before, &now);
        println!("{look:?} {far}");
        assert!(far < 0.7, "{look:?} moved {far}");
    }
    assert_eq!(t.sim.figure.act(), Act::Stand);
}

#[test]
fn the_plate_lets_the_ball_go_and_the_wall_falls() {
    let mut t = Try::at(PLATES[0] + Vec3::new(1.5, 0.0, 0.0), 0.0);
    t.run(60, NONE);
    let before = t.all(Look::Brick);
    t.run(60, NONE);
    assert!(moved(&before, &t.all(Look::Brick)) < 0.05);
    t.run(60, go(-1.0, 0.0));
    t.run(240, NONE);
    let far = moved(&before, &t.all(Look::Brick));
    assert!(far > 1.5, "bricks moved {far}");
}

#[test]
fn the_hopper_lets_its_balls_out() {
    let high = |t: &Try| {
        let balls = t.all(Look::Rubber);
        balls.iter().filter(|p| p.y > 2.5).count()
    };
    let mut t = Try::at(PLATES[1] + Vec3::new(-2.0, 0.0, 0.0), 0.0);
    t.run(60, NONE);
    assert_eq!(high(&t), 9);
    (t.sim.figure.pos.x, t.sim.figure.pos.z) = (PLATES[1].x, PLATES[1].z);
    t.run(180, NONE);
    assert_eq!(high(&t), 0);
}

#[test]
fn a_blast_throws_cases_and_sets_off_charges() {
    let mut t = Try::at(Vec3::new(14.6, 0.0, 14.6), 0.0);
    let (wood, red) = (t.all(Look::Wood), t.all(Look::Charge));
    let mut w = NONE;
    w.walk.blast = true;
    t.run(1, w);
    t.run(240, NONE);
    println!("{} charges of {}", t.all(Look::Charge).len(), red.len());
    assert!(t.all(Look::Charge).len() < red.len());
    let far = moved(&wood, &t.all(Look::Wood));
    assert!(far > 1.5, "{far}");
}

#[test]
fn it_carries_a_case_and_throws_it() {
    let mut t = Try::at(Vec3::new(-2.0, 0.0, 16.0), 0.0);
    let hold = Wish { hold: true, ..NONE };
    t.run(1, hold);
    // up to it, down to it and up again
    t.run(140, NONE);
    let (at, _) = t.sim.holds().expect("in its hands");
    println!("held at {at:?}");
    assert!(at.y > 0.85, "{at:?}");
    t.run(60, go(1.0, 0.0));
    let (at, _) = t.sim.holds().expect("still in its hands");
    assert!((at - t.pos()).length() < 1.7);
    let shot = Wish {
        shot: Shot::Ball,
        aim: Vec3::new(1.0, 0.0, 0.0),
        ..NONE
    };
    t.run(1, shot);
    assert!(t.sim.holds().is_none());
    t.run(60, NONE);
    let far = t
        .all(Look::Wood)
        .iter()
        .any(|p| p.x > at.x + 2.5 && p.z > 14.0);
    assert!(far, "it did not fly");
}

#[test]
fn heavy_things_are_dragged_not_lifted() {
    let mut t = Try::at(Vec3::new(-4.0, 0.0, 17.1), 0.0);
    t.run(1, Wish { hold: true, ..NONE });
    // up to it, and tries in vain
    t.run(200, NONE);
    let (at, _) = t.sim.holds().expect("held");
    assert!(at.y < 0.6, "{at:?}");
    t.run(120, go(0.0, 1.0));
    let (to, _) = t.sim.holds().expect("held");
    println!("dragged {at:?} to {to:?}");
    assert!(to.z > at.z + 0.5);
}

#[test]
fn it_pushes_light_things_and_stops_at_walls_of_the_level() {
    let mut t = Try::at(Vec3::new(-2.0, 0.0, 16.2), 0.0);
    let before = t.all(Look::Wood);
    t.run(45, go(0.0, -1.0));
    assert!(moved(&before, &t.all(Look::Wood)) > 0.3);
    // the shield among the charges
    let mut t = Try::at(Vec3::new(18.6, 0.0, 10.6), 0.0);
    t.run(120, go(0.0, -1.0));
    assert!(t.pos().z > 9.6, "{:?}", t.pos());
}

#[test]
fn the_lift_and_the_ferry_take_it_along() {
    let mut t = Try::at(LIFT.0 + Vec3::new(0.0, 0.2, 0.0), 0.0);
    let mut top = 0.0;
    for _ in 0..500 {
        t.run(1, NONE);
        top = det::max(top, t.pos().y);
        assert_eq!(t.sim.figure.act(), Act::Stand);
    }
    assert!((top - LIFT.1).abs() < 0.05, "{top}");
    let mut t = Try::at(Vec3::new(4.0, 3.2, -8.0), 0.0);
    let mut far = 0.0;
    for _ in 0..500 {
        t.run(1, NONE);
        far = det::max(far, t.pos().x);
    }
    assert!(far > 8.3 && t.pos().y > 3.1, "{far} {:?}", t.pos());
}

#[test]
fn the_springboard_and_the_blower_lift_it() {
    let mut top = [0.0; 2];
    for (top, at) in top.iter_mut().zip([SPRINGBOARD.0, BLOWER.0]) {
        let mut t = Try::at(at + Vec3::new(1.4, 0.0, 0.0), 0.0);
        for _ in 0..240 {
            let near = (t.pos().x - at.x).abs() < 0.2;
            t.run(1, if near { NONE } else { go(-1.0, 0.0) });
            *top = det::max(*top, t.pos().y);
        }
    }
    println!("{top:?}");
    assert!(top[0] > 1.5 && top[1] > 1.2, "{top:?}");
}

#[test]
fn the_seesaw_tips_under_it() {
    let mut t = Try::at(Vec3::new(2.0, 0.0, 0.5), 0.0);
    let mut top = 0.0;
    let mut low = 9.0;
    for _ in 0..200 {
        t.run(1, go(1.0, 0.0));
        top = det::max(top, t.pos().y);
        if t.pos().x > 5.6 && t.pos().x < 6.6 {
            low = det::min(low, t.pos().y);
        }
    }
    println!("up to {top}, then down to {low}");
    assert!(top > 0.35 && low < top - 0.1, "{top} {low}");
}

#[test]
fn dominoes_fall_to_the_last() {
    let mut t = Try::at(Vec3::new(-6.0, 0.0, -15.6), 0.0);
    let tall = |t: &Try| {
        let all = t.all(Look::Red);
        all.iter().filter(|p| p.y > 0.3 && p.z < -12.0).count()
    };
    assert_eq!(tall(&t), 13);
    t.run(75, go(1.0, 0.0));
    t.run(400, NONE);
    assert_eq!(tall(&t), 0);
}

#[test]
fn it_slides_down_ice_and_walks_down_wood() {
    let speed = [10.4, 12.0].map(|x| {
        let mut t = Try::at(Vec3::new(x, 3.2, -9.0), 0.0);
        let mut top = 0.0;
        for tick in 0..160 {
            t.run(1, if tick < 70 { go(0.0, -1.0) } else { NONE });
            top = det::max(top, t.sim.figure.speed.length());
        }
        top
    });
    println!("{speed:?}");
    assert!(speed[0] > 3.0 && speed[1] < 1.6, "{speed:?}");
}

#[test]
fn the_moon_makes_jumps_high() {
    let mut top = [0.0; 2];
    for (top, moon) in top.iter_mut().zip([false, true]) {
        let mut t = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
        t.run(1, Wish { moon, ..NONE });
        let mut w = NONE;
        w.walk.jump = true;
        t.run(1, w);
        for _ in 0..200 {
            t.run(1, NONE);
            *top = det::max(*top, t.pos().y);
        }
    }
    assert!(top[1] > 4.0 * top[0], "{top:?}");
}

#[test]
fn the_water_floats_cases_slows_and_splashes() {
    let mut t = Try::at(Vec3::new(-13.2, 0.0, -12.0), 0.0);
    t.run(60, NONE);
    let mut water = Vec::new();
    t.sim.water(&mut water);
    let high = water.iter().fold(0.0, |a, b| det::max(a, *b));
    println!("deepest {high}, drops {}", t.sim.drops().count());
    assert!(high > 0.25);
    assert!(t.sim.drops().count() > 3);
    let from = t.pos();
    t.run(60, go(1.0, 0.0));
    let slow = t.pos().x - from.x;
    let mut dry = Try::at(Vec3::new(0.0, 0.0, 20.0), 0.0);
    dry.run(60, go(1.0, 0.0));
    assert!(slow < 0.75 * dry.pos().x, "{slow} {}", dry.pos().x);
    let floats = t.all(Look::Wood);
    let floats = floats.iter().filter(|p| p.x < -10.6 && p.z < -10.6);
    let lowest = floats.fold(9.0, |a, p| det::min(a, p.y));
    println!("lowest case {lowest}");
    assert!(lowest > 0.2);
}

#[test]
fn cold_ice_stays_and_warm_ice_melts() {
    let mut t = Try::at(Vec3::new(14.0, 0.0, -6.0), 0.0);
    assert_eq!(t.all(Look::Ice).len(), 4);
    t.run(600, NONE);
    assert_eq!(t.all(Look::Ice).len(), 4);
    // one of them carried off into the warmth
    let mut t = Try::at(Vec3::new(14.0, 0.0, -2.9), 0.0);
    t.run(1, Wish { hold: true, ..NONE });
    t.run(100, NONE);
    assert!(t.sim.holds().is_some());
    t.run(300, go(0.0, 1.0));
    t.run(1500, NONE);
    println!("{} left", t.all(Look::Ice).len());
    assert!(t.all(Look::Ice).len() < 4);
}

#[test]
fn the_laser_reaches_the_charge_once_the_way_is_free() {
    let red = Vec3::new(19.6, 0.35, LASER.z);
    let there = |t: &Try| {
        let all = t.all(Look::Charge);
        all.iter().any(|p| (*p - red).length() < 1.0)
    };
    let mut t = Try::at(Vec3::new(14.4, 0.0, 3.0), 0.0);
    t.run(200, NONE);
    assert!(there(&t) && t.sim.beam()[1].x < 14.5);
    t.run(1, Wish { hold: true, ..NONE });
    t.run(110, NONE);
    t.run(90, go(0.0, 1.0));
    t.run(30, go(-1.0, 0.0));
    let beam = t.sim.beam();
    println!("{beam:?}");
    assert!(beam[1].x > 19.0);
    t.run(900, NONE);
    assert!(!there(&t));
}

#[test]
fn bullets_do_not_pass_through_a_thin_door() {
    let mut t = Try::at(Vec3::new(5.0, 0.0, 2.8), 0.0);
    let before = t.all(Look::Iron).len();
    t.run(
        1,
        Wish {
            shot: Shot::Bullet,
            aim: Vec3::new(0.0, 0.0, -1.0),
            ..NONE
        },
    );
    assert_eq!(t.all(Look::Iron).len(), before + 1);
    let mut least = 9.0;
    for _ in 0..4 {
        t.run(1, NONE);
        let iron = t.all(Look::Iron);
        least = det::min(least, iron.last().map_or(9.0, |p| p.z));
    }
    println!("reached z {least}");
    assert!(least > -1.9);
}

#[test]
fn the_wrecking_ball_knocks_it_over() {
    let mut t = Try::at(Vec3::new(-15.0, 0.0, 9.0), 0.0);
    // someone else steps on the plate: a ball
    let mut fell = false;
    t.sim.figure.pos = PLATES[0];
    t.run(3, NONE);
    t.sim.figure.pos = Vec3::new(-15.0, 0.0, 9.0);
    for _ in 0..240 {
        t.run(1, NONE);
        fell |= t.sim.figure.act() == Act::Blast;
    }
    assert!(fell);
}

#[test]
fn it_climbs_a_heavy_case() {
    let mut t = Try::at(Vec3::new(5.0, 0.0, 11.2), 0.0);
    t.sim.figure.pos = Vec3::new(-4.0, 0.0, 17.1);
    let mut w = NONE;
    w.walk.jump = true;
    t.run(1, w);
    assert_eq!(t.sim.figure.act(), Act::Climb);
    t.run(160, NONE);
    println!("{:?}", t.pos());
    assert!((t.pos().y - 0.9).abs() < 0.08);
}

#[test]
fn a_recorded_round_replays() {
    const END: u64 = 420;
    const MID: u64 = 260;
    let script = |t: u64| {
        let mut w = go(0.0, if t < 90 { -1.0 } else { 0.4 });
        w.hold = matches!(t, 5 | 60);
        w.wind = t == 30;
        w.moon = t == 100;
        w.walk.jump = t == 110;
        w.walk.blast = t == 200;
        // water, then slime
        if (62..98).contains(&t) {
            (w.spray, w.slime) = (Spray::Soaker, t > 80);
        }
        w.shot = match t {
            150 | 170 => Shot::Ball,
            180 => Shot::Bullet,
            _ => Shot::None,
        };
        w.strike = match t {
            250 => Strike::Fist,
            300 => Strike::Ball,
            340 => Strike::Car,
            _ => Strike::None,
        };
        w
    };
    let header = ReplayHeader {
        app: "play".into(),
        seed: Seed(0),
    };
    let opts = RecordOptions {
        checksum_every: 1,
        keyframe_every: 64,
        window: None,
    };
    let start = || {
        let mut sim = Play::new();
        sim.figure.pos = Vec3::new(-2.0, 0.0, 16.0);
        sim
    };
    let sim = start();
    let recorder = Recorder::start(&sim, Tick::ZERO, header, opts);
    let mut rt = Runtime::new(sim, recorder, FixedStep::new(1, 1), Tick::ZERO);
    let mut middle = SnapshotBuf::new();
    for t in 0..END {
        if t == MID {
            rt.sim.save(&mut middle);
        }
        rt.submit(script(t));
        rt.tick();
    }
    let log = rt.driver.log();
    let report = verify(&mut start(), log).unwrap();
    assert_eq!((report.ticks, report.checked), (END as usize, END as usize));
    let mut sought = Play::new();
    seek(&mut sought, log, Tick(MID)).unwrap();
    let mut there = SnapshotBuf::new();
    sought.save(&mut there);
    assert_eq!(middle.checksum(), there.checksum());
}

#[test]
fn it_slows_down_before_a_heavy_case_and_still_climbs_it() {
    // the case's side is at 12
    let mut t = Try::at(Vec3::new(0.0, 0.0, 17.0), 0.0);
    let mut w = go(0.0, -1.0);
    w.walk.run = true;
    t.run(50, w);
    assert!(t.sim.figure.speed.length() > 4.0, "it runs");
    t.run(120, w);
    let z = t.pos().z;
    assert!((12.4..12.6).contains(&z), "a knee fits between: {z}");
    assert!(t.sim.figure.speed.length() < 0.15, "it stands");
    w.walk.jump = true;
    t.run(1, w);
    assert_eq!(t.sim.figure.act(), Act::Climb);
}

/// What the strike number `turn` does to a figure that looks along +z, from behind or from the
/// front, and where it ends up from there.
fn struck(strike: Strike, turn: u32, from_behind: bool) -> (Act, Vec3) {
    let home = Vec3::new(0.0, 0.0, 4.5);
    let mut t = Try::at(home, 0.0);
    t.sim.figure.yaw = 0.0;
    let aim = Vec3::new(0.0, 0.0, if from_behind { 1.0 } else { -1.0 });
    let wish = Wish {
        strike,
        aim,
        ..NONE
    };
    for _ in 0..turn {
        // those before hit nothing
        t.sim.figure.pos = Vec3::new(-2.0, 0.0, 13.0);
        t.run(1, wish);
    }
    t.sim.figure.pos = home;
    t.run(90, NONE);
    let hits = t.sim.figure.hits;
    t.run(1, wish);
    for _ in 0..120 {
        if t.sim.figure.hits == hits {
            t.run(1, NONE);
        }
    }
    let f = t.sim.figure;
    println!("{strike:?} {turn} {from_behind} {:?} {:?}", f.hit, f.act());
    assert!(f.hits > hits, "missed");
    t.run(420, NONE);
    assert_eq!(t.sim.figure.act(), Act::Stand, "on its feet again");
    (f.act(), t.pos() - home)
}

#[test]
fn blows_do_what_their_force_and_place_do() {
    let (stagger, falls) = (Act::Stagger, Act::Blast);
    for (strike, turn, behind, does) in [
        // a fist costs a step, wherever it hits
        (Strike::Fist, 0, true, stagger),
        (Strike::Fist, 1, false, stagger),
        (Strike::Fist, 2, false, stagger),
        // the ball at the chest, the legs and the head
        (Strike::Ball, 0, true, stagger),
        (Strike::Ball, 0, false, stagger),
        (Strike::Ball, 1, true, falls),
        (Strike::Ball, 1, false, falls),
        (Strike::Ball, 2, true, stagger),
        (Strike::Ball, 2, false, stagger),
        (Strike::Car, 0, true, falls),
        (Strike::Car, 0, false, falls),
    ] {
        let (did, way) = struck(strike, turn, behind);
        assert_eq!(did, does, "{strike:?} {turn} {behind}");
        let far = Vec3::new(way.x, 0.0, way.z).length();
        println!("{far} m");
        // some steps after its weight, or thrown
        let most = if strike == Strike::Car { 8.0 } else { 2.0 };
        assert!(
            far > 0.05 && far < most,
            "{strike:?} {turn} {behind}: {way:?}"
        );
    }
}

#[test]
fn blow_after_blow_brings_it_down() {
    let hit = Hit {
        push: Vec3::new(0.0, 0.0, 0.9),
        at: Vec3::new(0.0, 1.3, 0.0),
    };
    let mut t = Try::at(Vec3::new(0.0, 0.0, 4.5), 0.0);
    t.sim.figure.yaw = 0.0;
    let mut acts = Vec::new();
    for _ in 0..3 {
        t.sim.figure.hit(hit);
        acts.push(t.sim.figure.act());
        t.run(6, NONE);
    }
    assert_eq!(acts, [Act::Stagger, Act::Stagger, Act::Blast]);
    // from its left it goes over to the right and lies along the way
    let mut t = Try::at(Vec3::new(0.0, 0.0, 4.5), 0.0);
    t.sim.figure.yaw = 0.0;
    t.sim.figure.hit(Hit {
        push: Vec3::new(-2.5, 0.0, 0.1),
        ..hit
    });
    t.run(90, NONE);
    let ahead = stroll::heading(t.sim.figure.yaw);
    assert!(ahead.x < -0.99, "on its front: {ahead:?}");
    // a touch is none, and nonsense does nothing
    let mut f = Try::at(Vec3::new(0.0, 0.0, 4.5), 0.0).sim.figure;
    for push in [0.1, f32::NAN, f32::INFINITY] {
        let push = Vec3::new(push, 0.0, 0.0);
        f.hit(Hit { push, ..hit });
        assert_eq!(f.act(), Act::Stand);
    }
}

#[test]
fn only_strong_water_knocks_it_over_and_all_of_it_leaves_puddles() {
    for spray in Spray::ALL {
        let mut t = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
        let wish = Wish {
            spray,
            sprayed: true,
            aim: Vec3::new(0.0, 0.0, 1.0),
            ..NONE
        };
        let (mut hits, mut falls) = (0, None);
        for k in 0..120 {
            t.run(1, wish);
            hits += t.sim.splashes(false).filter(|s| s.4).count();
            if falls.is_none() && t.sim.figure.act() == Act::Blast {
                falls = Some(k);
            }
        }
        println!("{spray:?}: {hits} hits, falls {falls:?}");
        assert!(hits > 60 || falls.is_some(), "{spray:?}");
        let strong = matches!(spray, Spray::Fire | Spray::Cannon);
        assert_eq!(falls.is_some(), strong, "{spray:?}");
        assert!(!t.sim.jets()[0].puddles().is_empty());
    }
}

#[test]
fn it_sprays_what_it_aims_at() {
    let mut t = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
    let wish = Wish {
        spray: Spray::Garden,
        aim: Vec3::new(0.0, -0.3, -1.0),
        ..NONE
    };
    t.run(90, wish);
    assert!(t.sim.nozzle().is_some() && t.sim.holds().is_some());
    assert!(t.sim.splashes(false).all(|s| !s.4 && s.0.z < 14.0));
    t.run(90, NONE);
    assert!(t.sim.nozzle().is_none() && t.sim.jets()[0].slugs().is_empty());
}

/// Slime from the garden hose on the way north of (0, 16), and the figure back at its start.
fn slimy() -> Try {
    let mut t = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
    let wish = Wish {
        spray: Spray::Garden,
        slime: true,
        aim: Vec3::new(0.0, -0.6, -1.0),
        ..NONE
    };
    t.run(240, wish);
    t.run(60, NONE);
    t
}

#[test]
fn who_runs_on_slime_slips_and_who_walks_slides() {
    let across = |mut t: Try, wish: Wish| {
        let mut fell = false;
        for _ in 0..200 {
            t.run(1, wish);
            fell |= t.sim.figure.act() == Act::Blast;
        }
        (fell, t)
    };
    let mut run = go(0.0, -1.0);
    run.walk.run = true;
    let clean = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
    assert!(!across(clean, run).0);
    let (fell, mut t) = across(slimy(), run);
    assert!(fell && t.sim.jets()[1].puddles().len() == 1);
    t.run(400, NONE);
    assert_eq!(t.sim.figure.act(), Act::Stand, "it gets up again");
    assert!(!across(slimy(), go(0.0, -1.0)).0);
    // letting go it slides on
    let slides = |mut t: Try| {
        let puddle = t.sim.jets()[1].puddles().first().map_or(14.0, |p| -p.at.y);
        while t.pos().z > puddle + 0.1 {
            t.run(1, go(0.0, -1.0));
        }
        let from = t.pos().z;
        t.run(60, NONE);
        from - t.pos().z
    };
    let clean = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
    let (dry, slime) = (slides(clean), slides(slimy()));
    println!("slides {dry} dry, {slime} on slime");
    assert!(slime > 3.0 * dry);
}

#[test]
fn slime_hits_as_water_does_and_water_washes_the_ground() {
    let mut t = slimy();
    let much = |t: &Try| {
        (t.sim.jets()[1].puddles().iter())
            .map(|p| p.volume)
            .sum::<f32>()
    };
    assert!(much(&t) > 1.0e-3 && t.sim.jets()[0].puddles().is_empty());
    let water = Wish {
        spray: Spray::Garden,
        aim: Vec3::new(0.0, -0.6, -1.0),
        ..NONE
    };
    t.run(240, water);
    assert!(much(&t) < 1.0e-4, "{}", much(&t));
    let at_it = Wish {
        spray: Spray::Soaker,
        slime: true,
        sprayed: true,
        aim: Vec3::new(0.0, 0.0, 1.0),
        ..NONE
    };
    t.run(60, at_it);
    assert!(t.sim.splashes(true).any(|s| s.4) && t.sim.slimes());
}

#[test]
fn it_slides_down_the_slime_wades_through_the_pool_and_gets_out() {
    let mut t = Try::at(Vec3::new(18.2, 3.2, -8.9), 0.0);
    let full: f32 = t.sim.slime().iter().sum();
    let (mut top, mut hit) = (0.0, 0);
    for tick in 0..240 {
        t.run(1, if tick < 60 { go(0.0, -1.0) } else { NONE });
        top = det::max(top, t.sim.figure.speed.length());
        hit += t.sim.splashes(true).filter(|s| s.4).count();
    }
    let at = t.pos();
    println!("fastest {top}, then at {at:?}, {hit} places");
    assert!(top > 2.0 && at.y < 0.1 && at.z < -12.8, "{top} {at:?}");
    assert!(hit > 20);
    let from = t.pos();
    t.run(60, go(-1.0, 0.0));
    let slow = (t.pos() - from).length();
    println!("{slow} m in a second");
    assert!((0.2..0.8).contains(&slow));
    // over the steps out of it
    for _ in 0..900 {
        let p = t.pos();
        let side = if (p.z + 16.0).abs() > 0.3 {
            -16.0 - p.z
        } else {
            0.0
        };
        let on = if side == 0.0 { -1.0 } else { 0.0 };
        t.run(1, go(on, side.clamp(-1.0, 1.0)));
        if t.pos().x < 14.8 {
            break;
        }
    }
    assert!(t.pos().x < 14.8 && t.pos().y < 0.1, "{:?}", t.pos());
    let now: f32 = t.sim.slime().iter().sum();
    assert!((now - full).abs() < 1.0e-3 * full, "{full} {now}");
}

#[test]
fn slime_covers_both_slopes_and_things_float_or_sink_in_it() {
    let mut t = Try::at(Vec3::new(0.0, 0.0, 16.0), 0.0);
    t.run(1200, NONE);
    let (_, [nx, nz]) = knorke_range::play::SLIME_AT;
    let deep = t.sim.slime();
    let of = |row: usize| {
        let row = &deep[row * nx..(row + 1) * nx];
        let least = row.iter().copied().fold(9.0, det::min);
        (least, row.iter().copied().fold(0.0, det::max))
    };
    let all = [2, 7, 12, 26, nz - 4].map(of);
    println!("{all:?}");
    assert!(all.iter().all(|r| r.0 > 0.015));
    assert!([0, 1, 2, 4].iter().all(|&i| all[i].1 < 0.12) && all[3].0 > 0.35);
    let inside = |p: &Vec3| (16.0..20.8).contains(&p.x) && (-20.0..-12.8).contains(&p.z);
    let of = |look| t.all(look).into_iter().filter(inside).collect::<Vec<_>>();
    let (wood, iron) = (of(Look::Wood), of(Look::Iron));
    println!("{wood:?} {iron:?}");
    assert!(wood.len() == 2 && wood.iter().all(|p| p.y > 0.25));
    assert!(iron.len() == 1 && iron[0].y < 0.25);
}

/// Takes the lance and pushes it at hole `i` as a player does, who sees where its tip is. How
/// far it bent aside on its way, whether it went through, and how far in it got.
fn with_the_lance(i: usize, slime: bool) -> (f32, bool, f32) {
    // the last hole is for the thick lance
    let which = usize::from(i == 3);
    let lies = [6.05, 7.65][which];
    let mut t = Try::at(Vec3::new(lies, 0.0, 19.3), 0.0);
    let hole = t.sim.holes().nth(i).unwrap().at;
    let to = |t: &Try, x: f32, z: f32| {
        let off = Vec3::new(x, 0.0, z) - t.pos();
        go(
            (3.0 * off.x).clamp(-1.0, 1.0),
            (3.0 * off.z).clamp(-1.0, 1.0),
        )
    };
    let aim_at = |t: &Try, at: Vec3| (at - t.pos() - Vec3::new(0.0, 1.25, 0.0)).normalized();
    if slime {
        for _ in 0..90 {
            let mut w = to(&t, hole.x, hole.z + 1.95);
            w.aim = aim_at(&t, hole);
            (w.spray, w.slime) = (Spray::Soaker, true);
            t.run(1, w);
        }
    }
    t.run(40, to(&t, lies, hole.z + 1.65));
    t.run(1, Wish { hold: true, ..NONE });
    let mut at = hole;
    let (mut bent, mut deep) = (0.0, 0.0);
    for tick in 0..900 {
        let near = if tick < 300 {
            2.15
        } else {
            2.15 - 0.006 * (tick - 300) as f32
        };
        let mut w = to(&t, hole.x, hole.z + det::max(near, 0.45));
        w.walk.go *= 0.4;
        w.aim = aim_at(&t, at);
        t.run(1, w);
        let points: Vec<_> = t.sim.lance(which).map(|p| p.0).collect();
        let tip = points[points.len() - 1];
        let inside = t.sim.holes().nth(i).unwrap().pull.is_some();
        if tick > 60 && tip.z > hole.z + 0.05 {
            at.y += 0.05 * (hole.y - tip.y).clamp(-0.1, 0.1);
            at.x += 0.05 * (hole.x - tip.x).clamp(-0.1, 0.1);
        }
        if inside {
            deep = det::max(deep, hole.z - tip.z);
            let straight = |p: &Vec3| Vec2::new(p.x - hole.x, p.y - hole.y).length();
            bent = points.iter().map(straight).fold(bent, det::max);
        }
    }
    (bent, t.sim.holes().nth(i).unwrap().done, deep)
}

#[test]
fn the_lance_goes_through_a_tight_hole_only_with_slime() {
    let all = [(0, false), (0, true), (2, false), (3, false), (3, true)]
        .map(|(i, slime)| with_the_lance(i, slime));
    println!(
        "tight and dry {:?}, with slime {:?}, wide and dry {:?}",
        all[0], all[1], all[2]
    );
    assert!(!all[0].1 && all[0].0 > 0.25);
    assert!(all[1].1 && all[2].1);
    println!("the thick one dry {:?}, with slime {:?}", all[3], all[4]);
    assert!(!all[3].1 && all[3].0 > 0.25 && all[4].1);
    // half a metre and more
    assert!([1, 2, 4].iter().all(|&i| all[i].2 > 0.5));
}
