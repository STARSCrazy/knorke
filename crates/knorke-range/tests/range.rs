//! The shooting range without a window: walking stops at walls and pillars, shots fell
//! boards and leave marks on the yard, and a recorded game replays (record, verify, seek).

use knorke_math::{Vec2, Vec3, det};
use knorke_range::{
    BOARDS, Command, EYE, GUARD_HEALTH, GUARD_STARTS, IMPACTS, PLAYER_HEALTH, Sim, arena,
};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_runtime::{FixedStep, Runtime};
use knorke_types::{Seed, SnapshotBuf, Tick};

const FIRE: Command = Command {
    walk: 0,
    strafe: 0,
    turn: 0.0,
    tilt: 0.0,
    fire: true,
    reset: false,
};

/// Runs `command` for `ticks` ticks from `first`; returns the next tick.
fn run(sim: &mut Sim, first: u64, ticks: u64, command: Command) -> u64 {
    for t in first..first + ticks {
        sim.step(Tick(t), &[command]);
    }
    first + ticks
}

/// The yaw and pitch that look from `from` (x, z at eye height) at `to`.
fn aim(from: Vec2, to: Vec3) -> (f32, f32) {
    let (dx, dy, dz) = (to.x - from.x, to.y - EYE, to.z - from.y);
    (
        det::atan2(dx, -dz),
        det::atan2(dy, (dx * dx + dz * dz).sqrt()),
    )
}

#[test]
fn walking_stops_at_the_wall_and_slides_along_it() {
    let mut sim = Sim::new();
    let walk = Command {
        walk: -1,
        strafe: 1,
        ..Command::default()
    };
    // Back and to the right for 20 s: into the south wall, then along it into the corner.
    run(&mut sim, 0, 1200, walk);
    let p = sim.world.player.pos;
    let limit = arena::HALF - arena::RELIEF_MAX;
    assert!(p.x > 20.0 && p.y > 20.0, "reached the corner: {p:?}");
    assert!(p.x < limit && p.y < limit, "stayed in the yard: {p:?}");
    assert!(arena::clearance(Vec3::new(p.x, EYE, p.y)) > 0.2);
}

#[test]
fn a_pillar_is_in_the_way() {
    let mut sim = Sim::new();
    let pillar = arena::pillars().next().unwrap();
    sim.world.player.pos = pillar + Vec2::new(0.0, 4.0);
    // Straight north, onto the pillar: the player ends in front of it or slides past, never in it.
    for t in 0..240 {
        sim.step(
            Tick(t),
            &[Command {
                walk: 1,
                ..Command::default()
            }],
        );
        let d = sim.world.player.pos - pillar;
        assert!(d.length() > arena::PILLAR_REACH + 0.3, "tick {t}: {d:?}");
    }
}

#[test]
fn a_shot_fells_the_board_and_later_ones_mark_the_wall() {
    let mut sim = Sim::new();
    assert_eq!(sim.world.standing(), BOARDS.len());
    // The first board stands straight ahead of the start.
    let next = run(&mut sim, 0, 1, FIRE);
    let w = &sim.world;
    assert_eq!((w.down[0], w.fell[0], w.shots), (1, -1, 1));
    assert_eq!(w.impacts.len(), 1);
    assert!(!w.impacts[0].mark);
    assert!((w.impacts[0].pos.z - BOARDS[0].base.y).abs() < 1e-3);

    // Held trigger: the cooldown lets a second shot out 9 ticks later. The board is down, so
    // the shot flies on to the far board behind it.
    let next = run(&mut sim, next, 8, FIRE);
    assert_eq!(sim.world.shots, 1);
    let next = run(&mut sim, next, 1, FIRE);
    assert_eq!(sim.world.shots, 2);
    assert_eq!(sim.world.down[7], 10);

    // With that one down too the third shot reaches the north wall and leaves a mark on its
    // relief, facing the yard.
    run(&mut sim, next, 9, FIRE);
    let mark = sim.world.impacts[2];
    assert!(mark.mark);
    let depth = mark.pos.z + arena::HALF;
    assert!(
        (0.0..=arena::RELIEF_MAX + 1e-3).contains(&depth),
        "{mark:?}"
    );
    assert!(mark.normal.z > 0.5, "{mark:?}");
    assert!(arena::clearance(mark.pos).abs() < 1e-3);
}

#[test]
fn every_board_can_be_shot_and_reset_stands_them_up() {
    let mut sim = Sim::new();
    let mut tick = 0;
    for (i, b) in BOARDS.iter().enumerate() {
        let p = sim.world.player.pos;
        let (yaw, pitch) = aim(p, Vec3::new(b.base.x, 1.0, b.base.y));
        sim.world.player.yaw = yaw;
        sim.world.player.pitch = pitch;
        tick = run(&mut sim, tick, 9, FIRE);
        assert_eq!(sim.world.standing(), BOARDS.len() - 1 - i, "board {i}");
    }
    assert!(sim.world.finished > 0);

    // The floor and a pillar take marks too, facing up and outwards.
    sim.world.player.pitch = -1.0;
    tick = run(&mut sim, tick, 9, FIRE);
    let floor = *sim.world.impacts.last().unwrap();
    assert!(floor.mark && floor.pos.y.abs() < 1e-3 && floor.normal.y > 0.99);
    let pillar = arena::pillars().next().unwrap();
    let (yaw, pitch) = aim(sim.world.player.pos, Vec3::new(pillar.x, 2.0, pillar.y));
    sim.world.player.yaw = yaw;
    sim.world.player.pitch = pitch;
    tick = run(&mut sim, tick, 9, FIRE);
    let hit = *sim.world.impacts.last().unwrap();
    let out = Vec2::new(hit.pos.x - pillar.x, hit.pos.z - pillar.y);
    assert!(hit.mark && out.length() < arena::PILLAR_REACH, "{hit:?}");
    assert!(out.dot(Vec2::new(hit.normal.x, hit.normal.z)) > 0.0);

    // More shots than the game keeps impacts: the list stays bounded.
    sim.world.player.pitch = -0.5;
    tick = run(&mut sim, tick, 9 * (IMPACTS as u64 + 4), FIRE);
    assert_eq!(sim.world.impacts.len(), IMPACTS);

    let reset = Command {
        reset: true,
        ..Command::default()
    };
    run(&mut sim, tick, 1, reset);
    let w = &sim.world;
    assert_eq!(w.standing(), BOARDS.len());
    assert_eq!((w.impacts.len(), w.shots, w.finished), (0, 0, 0));
}

#[test]
fn a_shot_over_the_wall_is_gone() {
    let mut sim = Sim::new();
    sim.world.player.pitch = 1.2;
    run(&mut sim, 0, 1, FIRE);
    assert_eq!((sim.world.shots, sim.world.impacts.len()), (1, 0));
}

#[test]
fn guards_wake_at_a_shot_close_in_and_wear_the_player_down() {
    let mut sim = Sim::new();
    // Nothing happens while the yard is quiet: they are too far to notice the player.
    let mut tick = run(&mut sim, 0, 120, Command::default());
    assert!(sim.world.guards.iter().all(|g| !g.awake));
    assert_eq!(sim.world.guards.map(|g| g.pos), GUARD_STARTS);

    // A shot into the floor wakes all of them; they come nearer and start to hit.
    sim.world.player.pitch = -1.0;
    tick = run(&mut sim, tick, 1, FIRE);
    assert!(sim.world.guards.iter().all(|g| g.awake));
    let far = sim.world.guards[0].pos.distance(sim.world.player.pos);
    tick = run(&mut sim, tick, 300, Command::default());
    assert!(sim.world.guards[0].pos.distance(sim.world.player.pos) < far - 8.0);
    assert_eq!(sim.world.health, PLAYER_HEALTH);
    let mut first_hit = 0;
    while sim.world.health > 0 {
        tick = run(&mut sim, tick, 1, Command::default());
        if sim.world.hurt != 0 && first_hit == 0 {
            first_hit = tick;
        }
        assert!(tick < 60 * 240, "the guards never finish the player");
    }
    assert!(first_hit > 0);
    // No guard walks into the player or a pillar.
    for g in &sim.world.guards {
        assert!(g.pos.distance(sim.world.player.pos) > 6.0, "{g:?}");
        assert!(arena::clearance(knorke_math::Vec3::new(g.pos.x, 1.0, g.pos.y)) > 0.3);
    }

    // Dead: commands do nothing and the guards stop, until a reset.
    let before = sim.world.clone();
    let walk = Command {
        walk: 1,
        fire: true,
        ..Command::default()
    };
    tick = run(&mut sim, tick, 60, walk);
    assert_eq!(sim.world, before);
    let reset = Command {
        reset: true,
        ..Command::default()
    };
    run(&mut sim, tick, 1, reset);
    assert_eq!(sim.world.health, PLAYER_HEALTH);
    assert_eq!(sim.world.guards.map(|g| g.pos), GUARD_STARTS);
}

#[test]
fn two_hits_kill_a_guard_and_a_pillar_hides_the_player() {
    let mut sim = Sim::new();
    let mut tick = 0;
    for hit in 1..=GUARD_HEALTH {
        let g = sim.world.guards[0];
        let (yaw, pitch) = aim(sim.world.player.pos, Vec3::new(g.pos.x, 1.0, g.pos.y));
        sim.world.player.yaw = yaw;
        sim.world.player.pitch = pitch;
        tick = run(&mut sim, tick, 9, FIRE);
        assert_eq!(sim.world.guards[0].health, GUARD_HEALTH - hit);
    }
    assert_eq!(sim.world.alive(), GUARD_STARTS.len() - 1);
    // The dead one stays where it fell; shots pass through it to the wall.
    let fell = sim.world.guards[0].pos;
    tick = run(&mut sim, tick, 9, FIRE);
    assert!(sim.world.impacts.last().unwrap().mark);
    assert_eq!(sim.world.guards[0].pos, fell);

    // Behind a pillar, seen from a guard standing still: it does not fire.
    let pillar = arena::pillars().next().unwrap();
    let mut sim = Sim::new();
    sim.world.guards = sim.world.guards.map(|mut g| {
        g.health = 0;
        g
    });
    let guard = &mut sim.world.guards[0];
    guard.health = GUARD_HEALTH;
    guard.pos = pillar + Vec2::new(0.0, 6.0);
    sim.world.player.pos = pillar + Vec2::new(0.0, -3.0);
    sim.world.player.pitch = -1.0;
    tick = run(&mut sim, tick, 1, FIRE);
    let mut shots = 0;
    for _ in 0..600 {
        let was = sim.world.guards[0].fired;
        tick = run(&mut sim, tick, 1, Command::default());
        let g = sim.world.guards[0];
        let line = sim.world.player.pos - g.pos;
        let side = (pillar - g.pos).perp_dot(line.normalize_or_zero()).abs();
        if g.fired != was {
            shots += 1;
            assert!(
                side > arena::PILLAR_REACH - 0.05,
                "shot through the pillar: {g:?}"
            );
        }
    }
    // It walks around the pillar and then does shoot.
    assert!(shots > 0);
}

/// A made-up game: walk, turn, shoot.
fn script(tick: u64) -> Command {
    Command {
        walk: if tick < 90 { 1 } else { 0 },
        strafe: if (40..120).contains(&tick) { -1 } else { 0 },
        turn: if (60..100).contains(&tick) { 0.01 } else { 0.0 },
        tilt: if (60..80).contains(&tick) { 0.004 } else { 0.0 },
        fire: tick.is_multiple_of(20),
        reset: false,
    }
}

fn state(sim: &Sim) -> Vec<u8> {
    let mut buf = SnapshotBuf::new();
    sim.save(&mut buf);
    buf.bytes().to_vec()
}

#[test]
fn a_recorded_game_verifies_and_seeks() {
    const END: u64 = 180;
    const MID: u64 = 101;
    let step = || FixedStep::new(1, 1);
    let header = ReplayHeader {
        app: "range".into(),
        seed: Seed(0),
    };
    let opts = RecordOptions {
        checksum_every: 1,
        keyframe_every: 32,
        window: None,
    };
    let sim = Sim::new();
    let recorder = Recorder::start(&sim, Tick::ZERO, header, opts);
    let mut rt = Runtime::new(sim, recorder, step(), Tick::ZERO);
    let mut middle = Vec::new();
    for t in 0..END {
        if t == MID {
            middle = state(&rt.sim);
        }
        rt.submit(script(t));
        rt.tick();
    }
    let end = state(&rt.sim);
    assert!(rt.sim.world.standing() < BOARDS.len());
    assert!(rt.sim.world.impacts.iter().any(|i| i.mark));
    let log = rt.driver.log();

    let report = verify(&mut Sim::new(), log).unwrap();
    assert_eq!((report.ticks, report.checked), (END as usize, END as usize));

    let mut sought = Sim::new();
    seek(&mut sought, log, Tick(MID)).unwrap();
    assert_eq!(state(&sought), middle);
    for t in MID..END {
        sought.step(Tick(t), &[script(t)]);
    }
    assert_eq!(state(&sought), end);
}

#[test]
fn a_broken_snapshot_is_refused() {
    let mut sim = Sim::new();
    sim.world.player.yaw = f32::NAN;
    let bytes = state(&sim);
    assert!(Sim::new().restore(&bytes).is_err());
}
