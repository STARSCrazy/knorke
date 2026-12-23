//! The figure to steer, without a window.

use knorke_math::{Vec2, Vec3};
use knorke_range::stroll::{Act, BLAST_TICKS, CLIMBS, CRATES, Motion, SPEEDS, Stroll, Wish};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_runtime::{FixedStep, Runtime};
use knorke_types::{Seed, SnapshotBuf, Tick};

const NORTH: Wish = Wish {
    go: Vec2::new(0.0, -1.0),
    face: Vec2::ZERO,
    run: false,
    duck: false,
    jump: false,
    blast: false,
    shove: false,
};
const JUMP: Wish = Wish {
    go: Vec2::ZERO,
    jump: true,
    ..NORTH
};

fn run(sim: &mut Stroll, ticks: u32, wish: Wish) {
    for _ in 0..ticks {
        sim.step(Tick::ZERO, &[wish]);
    }
}

#[test]
fn walks_runs_and_ducks_at_their_speeds() {
    for (wish, speed, motion) in [
        (NORTH, SPEEDS[1], Motion::Walk),
        (Wish { run: true, ..NORTH }, SPEEDS[2], Motion::Run),
        (
            Wish {
                duck: true,
                ..NORTH
            },
            SPEEDS[0],
            Motion::DuckWalk,
        ),
    ] {
        let mut sim = Stroll::new();
        run(&mut sim, 40, wish);
        assert!((sim.figure.speed.length() - speed).abs() < 0.01);
        assert_eq!(sim.figure.motion(), motion);
        run(&mut sim, 40, Wish::default());
        assert_eq!(sim.figure.motion(), Motion::Idle);
    }
}

#[test]
fn a_jump_goes_half_a_metre_up_and_lands() {
    let mut sim = Stroll::new();
    let mut top = 0.0_f32;
    run(&mut sim, 1, JUMP);
    assert_eq!(sim.figure.motion(), Motion::Jump);
    for _ in 0..60 {
        run(&mut sim, 1, Wish::default());
        if sim.figure.pos.y > top {
            top = sim.figure.pos.y;
        }
    }
    assert!((0.45..0.6).contains(&top), "{top}");
    assert_eq!(sim.figure.pos.y, 0.0);
    assert_eq!(sim.figure.motion(), Motion::Land);
}

#[test]
fn climbs_two_crates_and_walks_off_the_edge() {
    let mut sim = Stroll::new();
    // against the first crate: no way through
    run(&mut sim, 240, NORTH);
    let front = CRATES[1].at.y + CRATES[1].half.y;
    assert!(sim.figure.pos.z > front, "{:?}", sim.figure);
    for height in [1.0, 2.0] {
        run(&mut sim, 1, JUMP);
        assert_eq!(sim.figure.act(), Act::Climb);
        run(&mut sim, CLIMBS[2].1 + 1, Wish::default());
        assert_eq!((sim.figure.act(), sim.figure.pos.y), (Act::Stand, height));
        run(
            &mut sim,
            60,
            if height < 2.0 { NORTH } else { Wish::default() },
        );
    }
    let mut fell = false;
    for _ in 0..240 {
        run(&mut sim, 1, NORTH);
        fell |= sim.figure.motion() == Motion::Fall;
    }
    assert!(fell && sim.figure.pos.y == 0.0, "{:?}", sim.figure);
}

#[test]
fn a_blast_throws_it_back_and_it_gets_up() {
    let mut sim = Stroll::new();
    run(
        &mut sim,
        1,
        Wish {
            blast: true,
            ..Wish::default()
        },
    );
    let mut seen = vec![sim.figure.motion()];
    for _ in 0..BLAST_TICKS[2] + 20 {
        // it cannot walk away meanwhile
        run(&mut sim, 1, Wish::default());
        if seen.last() != Some(&sim.figure.motion()) {
            seen.push(sim.figure.motion());
        }
    }
    let all = [Motion::Thrown, Motion::Lie, Motion::GetUp, Motion::Idle];
    assert_eq!(seen, all);
    let back = sim.figure.pos - Vec3::new(0.0, 0.0, 16.0);
    assert!((2.7..3.3).contains(&back.z), "{back:?}");
}

#[test]
fn a_shove_throws_it_ahead_and_it_gets_up_over_its_knees() {
    let mut sim = Stroll::new();
    let shove = Wish {
        shove: true,
        ..Wish::default()
    };
    run(&mut sim, 1, shove);
    assert_eq!(sim.figure.limp(), Some(0.0));
    let mut seen = vec![sim.figure.motion()];
    let mut limp = 0.0;
    for _ in 0..BLAST_TICKS[2] + 20 {
        run(&mut sim, 1, Wish::default());
        if seen.last() != Some(&sim.figure.motion()) {
            seen.push(sim.figure.motion());
        }
        // led back into its motion bit by bit
        let now = sim.figure.limp().unwrap_or(1.0);
        assert!((0.0..0.05).contains(&(now - limp)), "{limp} {now}");
        limp = now;
    }
    let all = [Motion::Shoved, Motion::Rise, Motion::Idle];
    assert_eq!(seen, all);
    assert!(sim.figure.pos.z < 15.5, "{:?}", sim.figure);
}

#[test]
fn a_recorded_stroll_replays() {
    const END: u64 = 700;
    const MID: u64 = 333;
    let script = |t: u64| Wish {
        go: Vec2::new(if t > 400 { 0.6 } else { 0.0 }, -1.0),
        face: Vec2::ZERO,
        run: t < 60,
        duck: (500..560).contains(&t),
        jump: matches!(t, 20 | 160 | 300 | 580),
        blast: t == 640,
        shove: false,
    };
    let header = ReplayHeader {
        app: "stroll".into(),
        seed: Seed(0),
    };
    let opts = RecordOptions {
        checksum_every: 1,
        keyframe_every: 32,
        window: None,
    };
    let sim = Stroll::new();
    let recorder = Recorder::start(&sim, Tick::ZERO, header, opts);
    let mut rt = Runtime::new(sim, recorder, FixedStep::new(1, 1), Tick::ZERO);
    let mut middle = None;
    for t in 0..END {
        if t == MID {
            middle = Some(rt.sim.figure);
        }
        rt.submit(script(t));
        rt.tick();
    }
    let log = rt.driver.log();
    let report = verify(&mut Stroll::new(), log).unwrap();
    assert_eq!((report.ticks, report.checked), (END as usize, END as usize));
    let mut sought = Stroll::new();
    seek(&mut sought, log, Tick(MID)).unwrap();
    assert_eq!(Some(sought.figure), middle);
}

#[test]
fn a_broken_snapshot_is_refused() {
    let mut sim = Stroll::new();
    sim.figure.yaw = f32::NAN;
    let mut bytes = SnapshotBuf::new();
    sim.save(&mut bytes);
    assert!(Stroll::new().restore(bytes.bytes()).is_err());
}
