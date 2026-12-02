// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/tests.rs.
use super::*;
use knorke_grid::Cell;
use knorke_types::Tick;

#[test]
fn interval_first_due_then_every() {
    let mut t = Interval::default();
    assert!(t.due(Tick(0), 255) && t.due(Tick(12345), 255));
    t.mark(Tick(0));
    assert!(!t.due(Tick(254), 255));
    assert!(t.due(Tick(255), 255));
    t.reset();
    assert!(t.due(Tick(1), 255));
}

fn area(kind: u32, x: i32, radius: i32) -> Area {
    Area {
        kind,
        pos: [x, 0, 0],
        radius,
        lifetime: 255,
        ..Area::default()
    }
}

#[test]
fn area_renews_first_same_kind_within_radius() {
    let mut z = Areas::new(4).unwrap();
    assert_eq!(z.add(Tick(0), area(1, 0, 0x200)), 0);
    let mut a = area(1, 0x1ff, 0x200);
    a.data = 2;
    a.source = [5, 6, 7];
    a.has_source = 1;
    assert_eq!(z.add(Tick(10), a), 0);
    assert_eq!(z.len(), 1);
    let got = z.iter().next().unwrap();
    assert_eq!(got.pos, [0x1ff, 0, 0]);
    assert_eq!(got.data, 2);
    assert_eq!(got.since, Tick(10));
    assert_eq!(got.source, [5, 6, 7]);
    assert_eq!(got.has_source, 1);
}

#[test]
fn area_at_exact_radius_is_new() {
    let mut z = Areas::new(4).unwrap();
    z.add(Tick(0), area(1, 0, 0x200));
    assert_eq!(z.add(Tick(1), area(1, 0x200, 0x200)), 1);
    assert_eq!(z.len(), 2);
}

#[test]
fn areas_other_kind_not_merged() {
    let mut z = Areas::new(4).unwrap();
    z.add(Tick(0), area(1, 0, 100));
    assert_eq!(z.add(Tick(1), area(2, 0, 100)), 1);
    assert_eq!(z.len(), 2);
    assert_eq!(z.contains_kind([0, 0, 0], 2), Some(1));
    assert_eq!(z.contains_kind([0, 0, 0], 3), None);
}

#[test]
fn area_renewal_uses_existing_radius() {
    let mut z = Areas::new(4).unwrap();
    z.add(Tick(0), area(1, 0, 10));
    // New radius is big, but the existing one (10) decides.
    assert_eq!(z.add(Tick(1), area(1, 50, 1000)), 1);
    // Within the existing radius of 10: renewed, and radius replaced.
    assert_eq!(z.add(Tick(2), area(1, 5, 20)), 0);
    assert_eq!(z.iter().next().unwrap().radius, 20);
}

#[test]
fn area_full_drops_oldest() {
    let mut z = Areas::new(2).unwrap();
    let mut a = area(1, 0, 10);
    a.data = 1;
    z.add(Tick(5), a);
    a.pos[0] = 100;
    a.data = 2;
    z.add(Tick(2), a);
    a.pos[0] = 200;
    a.data = 3;
    assert_eq!(z.add(Tick(6), a), 1);
    let d: Vec<u32> = z.iter().map(|x| x.data).collect();
    assert_eq!(d, vec![1, 3]);
}

#[test]
fn area_expire_per_own_lifetime() {
    let mut z = Areas::new(4).unwrap();
    let mut a = area(1, 0, 10);
    a.lifetime = 100;
    z.add(Tick(0), a);
    a.pos[0] = 100;
    a.lifetime = 300;
    a.data = 2;
    z.add(Tick(1), a);
    assert_eq!(z.expire(Tick(99)), 0);
    assert_eq!(z.expire(Tick(100)), 1);
    assert_eq!(z.len(), 1);
    assert_eq!(z.iter().next().unwrap().data, 2);
    assert_eq!(z.expire(Tick(300)), 0);
    assert_eq!(z.expire(Tick(301)), 1);
    assert!(z.is_empty());
}

#[test]
fn areas_blocks_any_blocking() {
    let mut z = Areas::new(4).unwrap();
    let mut a = area(1, 0, 100);
    a.blocking = 1;
    z.add(Tick(0), a);
    let out = [1000, 0, 0];
    assert!(z.blocks([10, 0, 0], out, [2000, 0, 0]));
    assert!(!z.blocks([10, 0, 0], [20, 0, 0], out));
    assert!(!z.blocks([10, 0, 0], out, [20, 0, 0]));
    assert!(!z.blocks([500, 0, 0], out, [2000, 0, 0]));
    // Overlapping blocking area of another kind: blocked if any qualifies.
    let mut b = area(2, 150, 100);
    b.blocking = 1;
    z.add(Tick(0), b);
    assert_eq!(z.len(), 2);
    assert!(z.blocks([90, 0, 0], [-50, 0, 0], out));
    assert_eq!(z.contains([90, 0, 0]), Some(0));
    // Non-blocking areas never block.
    let mut n = Areas::new(1).unwrap();
    n.add(Tick(0), area(1, 0, 100));
    assert!(!n.blocks([10, 0, 0], out, [2000, 0, 0]));
    // radius <= 0: nothing inside.
    let mut e = Areas::new(1).unwrap();
    e.add(Tick(0), area(1, 0, 0));
    assert_eq!(e.contains([0, 0, 0]), None);
}

#[test]
fn areas_cost_sums_nonblocking_saturating() {
    let mut z = Areas::new(4).unwrap();
    let mut a = area(1, 0, 100);
    a.strength = 7;
    z.add(Tick(0), a);
    a.kind = 2;
    a.strength = 5;
    z.add(Tick(0), a);
    a.kind = 3;
    a.strength = 1000;
    a.blocking = 1;
    z.add(Tick(0), a);
    let out = [1000, 0, 0];
    assert_eq!(z.cost([10, 0, 0], out, [2000, 0, 0]), 12);
    assert_eq!(z.cost([500, 0, 0], out, [2000, 0, 0]), 0);
    // Start inside all areas: none counts.
    assert_eq!(z.cost([10, 0, 0], [20, 0, 0], out), 0);
    let mut s = Areas::new(2).unwrap();
    let mut b = area(1, 0, 100);
    b.strength = u32::MAX;
    s.add(Tick(0), b);
    b.kind = 2;
    b.strength = 9;
    s.add(Tick(0), b);
    assert_eq!(s.cost([10, 0, 0], out, [2000, 0, 0]), u32::MAX);
}

#[test]
fn area_full_evicts_slot0_then_appends() {
    let mut z = Areas::new(3).unwrap();
    let mut a = area(1, 0, 10);
    for (i, t) in [0, 5, 6].map(Tick).into_iter().enumerate() {
        a.pos[0] = 100 * i as i32;
        a.data = i as u32 + 1;
        z.add(t, a);
    }
    a.pos[0] = 300;
    a.data = 4;
    assert_eq!(z.add(Tick(7), a), 2);
    let d: Vec<u32> = z.iter().map(|x| x.data).collect();
    assert_eq!(d, vec![2, 3, 4]);
}

#[test]
fn area_full_age_tie_evicts_earlier_slot() {
    let mut z = Areas::new(3).unwrap();
    let mut a = area(1, 0, 10);
    for (i, t) in [5, 5, 6].map(Tick).into_iter().enumerate() {
        a.pos[0] = 100 * i as i32;
        a.data = i as u32 + 1;
        z.add(t, a);
    }
    a.pos[0] = 300;
    a.data = 4;
    assert_eq!(z.add(Tick(7), a), 2);
    let d: Vec<u32> = z.iter().map(|x| x.data).collect();
    assert_eq!(d, vec![2, 3, 4]);
}

#[test]
fn area_expire_past_u32() {
    let mut z = Areas::new(2).unwrap();
    let mut a = area(1, 0, 10);
    a.lifetime = 255;
    z.add(Tick(U32_END - 10), a);
    assert_eq!(z.expire(Tick(U32_END + 244)), 0);
    assert_eq!(z.expire(Tick(U32_END + 246)), 1);
}

#[test]
fn areas_extreme_coordinates_do_not_overflow() {
    let mut z = Areas::new(2).unwrap();
    let mut a = area(1, 0, i32::MAX);
    a.pos = [i32::MIN, i32::MIN, 0];
    a.blocking = 1;
    z.add(Tick(0), a);
    assert_eq!(z.contains([i32::MIN, i32::MIN, 0]), Some(0));
    // dx and dy are 2^32 - 1: the squares do not fit in i64.
    assert_eq!(z.contains([i32::MAX, i32::MAX, 0]), None);
    let far = [i32::MAX, i32::MAX, 0];
    let near = [i32::MIN, i32::MIN, 0];
    assert!(z.blocks(near, far, far));
    assert!(!z.blocks(near, near, far));
    // Renewal check with extreme centres does not overflow either.
    let mut b = a;
    b.pos = far;
    assert_eq!(z.add(Tick(1), b), 1);
}

#[test]
fn area_layout_is_stable() {
    assert_eq!(std::mem::size_of::<Area>(), 56);
    assert_eq!(std::mem::offset_of!(Area, pos), 4);
    assert_eq!(std::mem::offset_of!(Area, radius), 16);
    assert_eq!(std::mem::offset_of!(Area, since), 24);
    assert_eq!(std::mem::offset_of!(Area, source), 40);
    assert_eq!(std::mem::offset_of!(Area, blocking), 52);
    assert_eq!(std::mem::offset_of!(Area, has_source), 53);
}

fn alert_cfg(decay: u32, hold: u32, hysteresis: u32) -> AlertConfig {
    let mut thresholds = [0; 8];
    thresholds[..3].copy_from_slice(&[20, 50, 80]);
    AlertConfig {
        max: 100,
        decay_per_tick: decay,
        hold,
        hysteresis,
        count: 3,
        thresholds,
        decay_every: 0,
    }
}

#[test]
fn alertness_rises_levels() {
    let cfg = alert_cfg(2, 5, 5);
    let mut a = Alertness::default();
    a.stimulus(10, Tick(0), &cfg);
    assert_eq!(a.update(Tick(0), &cfg), None);
    a.stimulus(10, Tick(0), &cfg);
    assert_eq!(a.update(Tick(0), &cfg), Some((0, 1)));
    a.stimulus(30, Tick(0), &cfg);
    assert_eq!(a.value(), 50);
    assert_eq!(a.update(Tick(0), &cfg), Some((1, 2)));
    a.stimulus(500, Tick(0), &cfg);
    assert_eq!(a.value(), 100);
    assert_eq!(a.update(Tick(0), &cfg), Some((2, 3)));
    assert_eq!(a.level(), 3);
}

#[test]
fn alertness_jumps_levels() {
    let cfg = alert_cfg(2, 5, 5);
    let mut a = Alertness::default();
    a.stimulus(90, Tick(0), &cfg);
    assert_eq!(a.update(Tick(0), &cfg), Some((0, 3)));
    // Falls straight down too: value 0 after long decay.
    assert_eq!(a.update(Tick(1000), &cfg), Some((3, 0)));
    assert_eq!(a.value(), 0);
}

#[test]
fn alertness_hold_then_decay() {
    let cfg = alert_cfg(2, 5, 5);
    let mut a = Alertness::default();
    a.stimulus(50, Tick(10), &cfg);
    assert_eq!(a.update(Tick(10), &cfg), Some((0, 2)));
    // Hold lasts until tick 15: nothing decays yet.
    assert_eq!(a.update(Tick(15), &cfg), None);
    assert_eq!(a.value(), 50);
    // Ticks 16..=20 decay: 5 * 2 = 10; 40 < 50 - 5, so level 1.
    assert_eq!(a.update(Tick(20), &cfg), Some((2, 1)));
    assert_eq!(a.value(), 40);
    // A late update only decays the part after the hold.
    let mut b = Alertness::default();
    b.stimulus(100, Tick(10), &cfg);
    b.update(Tick(10), &cfg);
    b.update(Tick(40), &cfg);
    assert_eq!(b.value(), 100 - 2 * 25);
}

#[test]
fn alertness_hysteresis() {
    let cfg = alert_cfg(1, 0, 5);
    let mut a = Alertness::default();
    a.stimulus(50, Tick(0), &cfg);
    assert_eq!(a.update(Tick(0), &cfg), Some((0, 2)));
    assert_eq!(a.update(Tick(4), &cfg), None); // 46
    assert_eq!(a.update(Tick(5), &cfg), None); // 45, not below 45
    assert_eq!(a.update(Tick(6), &cfg), Some((2, 1))); // 44
    // Rising needs the plain threshold again: 49 stays level 1.
    a.stimulus(5, Tick(6), &cfg);
    assert_eq!(a.value(), 49);
    assert_eq!(a.update(Tick(6), &cfg), None);
    assert_eq!(a.level(), 1);
    a.stimulus(1, Tick(6), &cfg);
    assert_eq!(a.update(Tick(6), &cfg), Some((1, 2)));
}

#[test]
fn alertness_decay_to_zero_past_u32() {
    let cfg = alert_cfg(10, 5, 5);
    let mut a = Alertness::default();
    let t0 = Tick(U32_END - 5);
    a.stimulus(100, t0, &cfg);
    assert_eq!(a.update(t0, &cfg), Some((0, 3)));
    // 16 ticks later, past u32::MAX; 11 of them after the hold: 110 > 100.
    assert_eq!(a.update(t0.after(16), &cfg), Some((3, 0)));
    assert_eq!(a.value(), 0);
    // A count above 8 is treated as 8.
    let mut big = alert_cfg(1, 0, 0);
    big.count = 100;
    big.thresholds = [1, 2, 3, 4, 5, 6, 7, 8];
    let mut b = Alertness::default();
    b.stimulus(100, Tick(0), &big);
    assert_eq!(b.update(Tick(0), &big), Some((0, 8)));
}

#[test]
fn alertness_stimulus_applies_owed_decay_first() {
    let cfg = alert_cfg(1, 0, 0);
    let mut a = Alertness::default();
    a.stimulus(50, Tick(0), &cfg);
    a.update(Tick(0), &cfg);
    // 100 ticks owed: 50 - 100 saturates to 0, then +10 (not 50 + 10).
    a.stimulus(10, Tick(100), &cfg);
    assert_eq!(a.level(), 2, "stimulus leaves the level to update");
    assert_eq!(a.update(Tick(100), &cfg), Some((2, 0)));
    assert_eq!(a.value(), 10);
}

#[test]
fn alertness_lowered_count_does_not_stick() {
    let mut cfg = alert_cfg(0, 0, 0);
    let mut a = Alertness::default();
    a.stimulus(90, Tick(0), &cfg);
    assert_eq!(a.update(Tick(0), &cfg), Some((0, 3)));
    cfg.count = 1;
    // Reached is 1 (< 3): the level falls to the new count, not stuck at 3.
    assert_eq!(a.update(Tick(1), &cfg), Some((3, 1)));
    cfg.count = 0;
    assert_eq!(a.update(Tick(2), &cfg), Some((1, 0)));
}

/// `decay_every`: 1 point every 4 ticks after a hold of 204 loses the first
/// point at `stimulus + 208` and then every 4 ticks; `decay_every` 0 and 1 are
/// the old per-tick decay.
#[test]
fn alertness_decays_one_step_every_n_ticks() {
    let cfg = AlertConfig {
        max: 140,
        decay_per_tick: 1,
        hold: 204,
        decay_every: 4,
        ..AlertConfig::default()
    };
    let mut a = Alertness::default();
    a.stimulus(10, Tick(100), &cfg);
    let value_at = |t: u64| {
        let mut b = a;
        b.update(Tick(t), &cfg);
        b.value()
    };
    assert_eq!(value_at(100 + 207), 10);
    assert_eq!(value_at(100 + 208), 9);
    assert_eq!(value_at(100 + 211), 9);
    assert_eq!(value_at(100 + 212), 8);
    assert_eq!(value_at(100 + 208 + 4 * 9), 0);
    // Updating every tick or only now and then gives the same values.
    let mut each = a;
    for t in 101..=400 {
        each.update(Tick(t), &cfg);
        assert_eq!(each.value(), value_at(t), "tick {t}");
    }
    // 0 and 1 are one step per tick.
    for every in [0, 1] {
        let cfg = AlertConfig {
            decay_every: every,
            ..cfg
        };
        let mut b = Alertness::default();
        b.stimulus(10, Tick(0), &cfg);
        b.update(Tick(205), &cfg);
        assert_eq!(b.value(), 9);
    }
}

/// The alarm level of Syndicate's police (`unrest.c`, `unrest_alarm_*`, revised
/// d002042), rebuilt from its rules as the reference: points capped at 140, a
/// frame tick counts quiet frames up to 204 and then loses 1 point every 4th
/// frame; levels at 20, 45, 80 without hysteresis. Only the numbers come from
/// there; `Alertness` with `hold` 204 and `decay_every` 4 gives the same points
/// and level on every frame when an incident at frame `f` is a stimulus at `f`
/// and the frame tick an update at its frame.
#[test]
fn alertness_with_decay_every_matches_a_quiet_counter() {
    struct Alarm {
        points: u32,
        quiet: u32,
    }
    impl Alarm {
        fn add(&mut self, p: u32) {
            self.points = (self.points + p).min(140);
            self.quiet = 0;
        }
        fn tick(&mut self) {
            if self.quiet < 204 {
                self.quiet += 1;
            } else if self.points > 0 {
                self.quiet += 1;
                if self.quiet >= 208 {
                    self.points -= 1;
                    self.quiet = 204;
                }
            }
        }
        fn level(&self) -> u8 {
            [20, 45, 80].iter().filter(|&&t| self.points >= t).count() as u8
        }
    }
    let mut thresholds = [0; 8];
    thresholds[..3].copy_from_slice(&[20, 45, 80]);
    let cfg = AlertConfig {
        max: 140,
        decay_per_tick: 1,
        hold: 204,
        hysteresis: 0,
        count: 3,
        thresholds,
        decay_every: 4,
    };
    // Incidents (frame, points, before the frame tick?): bursts, one during the
    // hold, one during the decay between two steps, and long quiet stretches.
    let incidents = [
        (3, 6, true),
        (3, 6, false),
        (50, 40, false),
        (51, 20, true),
        (300, 12, false),
        (520, 6, true),
        (523, 6, false),
        (1800, 140, true),
        (2100, 6, false),
    ];
    let mut alarm = Alarm {
        points: 0,
        quiet: 0,
    };
    let mut a = Alertness::default();
    for frame in 1..4000u64 {
        // Before the frame tick: the incident happened at the frame before.
        for &(f, p, before) in &incidents {
            if f == frame && before {
                alarm.add(p);
                a.stimulus(p, Tick(frame - 1), &cfg);
            }
        }
        alarm.tick();
        a.update(Tick(frame), &cfg);
        for &(f, p, before) in &incidents {
            if f == frame && !before {
                alarm.add(p);
                a.stimulus(p, Tick(frame), &cfg);
                a.update(Tick(frame), &cfg);
            }
        }
        assert_eq!(a.value(), alarm.points, "frame {frame}");
        assert_eq!(a.level(), alarm.level(), "frame {frame}");
    }
    assert_eq!(alarm.points, 0);
}

#[test]
fn alert_layout_is_stable() {
    assert_eq!(std::mem::size_of::<AlertConfig>(), 56);
    assert_eq!(std::mem::size_of::<Alertness>(), 32);
}

/// The default pattern with the v1 sine, for the golden numbers.
fn coarse() -> PointPattern {
    PointPattern {
        min: (0, 0),
        max: (32767, 32767),
        sine: Sine::Coarse,
        ..PointPattern::default()
    }
}

#[test]
fn fine_sine_quarter_points() {
    assert_eq!(sine(0, Sine::Fine), 0);
    assert_eq!(sine(64, Sine::Fine), 65536);
    assert_eq!(sine(128, Sine::Fine), 0);
    assert_eq!(sine(192, Sine::Fine), -65536);
    assert_eq!(sine(256, Sine::Fine), 0);
    assert_eq!(sine(-64, Sine::Fine), -65536);
    assert_eq!(sine(32, Sine::Fine), 46341);
    assert_eq!(sine(1, Sine::Fine), 1608);
}

#[test]
fn fine_sine_symmetry() {
    for h in 0..256 {
        assert_eq!(sine(h, Sine::Fine), -sine(h + 128, Sine::Fine), "h {h}");
        assert_eq!(sine(h, Sine::Fine), sine(128 - h, Sine::Fine), "h {h}");
        // Cosine is even.
        assert_eq!(sine(h + 64, Sine::Fine), sine(64 - h, Sine::Fine), "h {h}");
    }
}

#[test]
fn points_around_fine_default() {
    let p = PointPattern::default();
    assert_eq!(p.sine, Sine::Fine);
    // Agent 0 looks straight along +y.
    assert_eq!(points_around(0, 0, [0, 0, 7], &p), Some([0, 256, 7]));
    // Agent 1: heading 0x62 = 98.
    let c = [5000, 5000, 7];
    assert_eq!(points_around(1, 0, c, &p), Some([5171, 4811, 7]));
    assert_eq!(points_around(1, 1, c, &p), Some([5859, 4052, 7]));
    assert_eq!(points_around(1, 3, c, &p), Some([8068, 4850, 7]));
    assert_eq!(points_around(1, 4, c, &p), None);
}

#[test]
fn points_around_missing_distance_counts_as_zero_fine() {
    let p = PointPattern {
        offsets: vec![0, 0],
        distances: vec![256],
        ..PointPattern::default()
    };
    assert_eq!(points_around(0, 2, [500, 600, 7], &p), Some([500, 600, 7]));
}

#[test]
fn coarse_sine_matches_reference() {
    let want = [
        -226, -198, -162, -142, -98, -50, 0, 25, 74, 121, 162, 181, 213, 237, 251, 255, 255, 245,
        226, 213, 181, 142, 98, 74, 25, -25, -74, -98, -142, -181, -213, -226, -245, -255, -255,
        -251, -237, -213, -181, -162, -121, -74, -25, 0, 50, 98, 142, 162, 198, 226, 245, 251, 256,
        251, 237, 226, 198, 162, 121, 98, 50, 0, -50, -74, -121, -162, -198, -213, -237, -251,
        -256, -255, -245, -226, -198, -181, -142, -98, -50, -25, 25, 74, 121, 142, 181, 213,
    ];
    let got: Vec<i32> = (-300..=300)
        .step_by(7)
        .map(|h| sine(h, Sine::Coarse))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn points_around_matches_reference() {
    /// Centre, agent, expected (x, y) for steps 0..=3.
    type Case = ((i32, i32), u32, [(i32, i32); 4]);
    #[rustfmt::skip]
    let want: [Case; 18] = [
        ((0, 0), 0, [(0, 256), (0, 1280), (1629, 1629), (0, 2172)]),
        ((0, 0), 1, [(162, 0), (810, 0), (0, 0), (3060, 0)]),
        ((0, 0), 2, [(0, 25), (0, 125), (0, 1782), (0, 0)]),
        ((0, 0), 5, [(0, 226), (0, 1130), (666, 2205), (0, 888)]),
        ((0, 0), 17, [(0, 0), (0, 0), (0, 0), (1944, 0)]),
        ((0, 0), 255, [(0, 0), (0, 0), (0, 0), (0, 0)]),
        ((5000, 5000), 0, [(5000, 5256), (5000, 6280), (6629, 6629), (2828, 7172)]),
        ((5000, 5000), 1, [(5162, 4802), (5810, 4010), (4775, 2705), (8060, 4700)]),
        ((5000, 5000), 2, [(4745, 5025), (3725, 5125), (3542, 6782), (2624, 3056)]),
        ((5000, 5000), 5, [(4879, 5226), (4395, 6130), (5666, 7205), (2060, 5888)]),
        ((5000, 5000), 17, [(4975, 4745), (4875, 3725), (3218, 3542), (6944, 2624)]),
        ((5000, 5000), 255, [(4819, 4819), (4095, 4095), (2696, 5000), (5000, 1928)]),
        ((32700, 100), 0, [(32700, 356), (32700, 1380), (32767, 1729), (30528, 2272)]),
        ((32700, 100), 1, [(32767, 0), (32767, 0), (32475, 0), (32767, 0)]),
        ((32700, 100), 2, [(32445, 125), (31425, 225), (31242, 1882), (30324, 0)]),
        ((32700, 100), 5, [(32579, 326), (32095, 1230), (32767, 2305), (29760, 988)]),
        ((32700, 100), 17, [(32675, 0), (32575, 0), (30918, 0), (32767, 0)]),
        ((32700, 100), 255, [(32519, 0), (31795, 0), (30396, 100), (32700, 0)]),
    ];
    let p = coarse();
    for (c, agent, pts) in want {
        for (step, (x, y)) in pts.into_iter().enumerate() {
            let got = points_around(agent, step, [c.0, c.1, 7], &p);
            assert_eq!(
                got,
                Some([x, y, 7]),
                "agent {agent} step {step} centre {c:?}"
            );
        }
    }
}

#[test]
fn sweep_heading_matches_reference() {
    let want = [
        10, 10, 42, 42, 74, 74, 42, 42, 10, 10, 234, 234, 202, 202, 234, 234, 10, 10, 10,
    ];
    let got: Vec<i32> = (0..=180)
        .step_by(10)
        .map(|e| sweep_heading(10, e, 20, &LOOK_OFFSETS))
        .collect();
    assert_eq!(got, want);
}

#[test]
fn points_around_clamps() {
    let p = PointPattern {
        min: (100, 200),
        max: (1000, 300),
        ..coarse()
    };
    // agent 0, step 1: straight along +y by 5 cells.
    assert_eq!(points_around(0, 1, [500, 250, 0], &p), Some([500, 300, 0]));
    // agent 255, step 3: towards -y by 12 cells.
    assert_eq!(points_around(255, 3, [50, 250, 0], &p), Some([100, 200, 0]));
}

#[test]
fn points_around_default_is_unclamped() {
    let p = PointPattern::default();
    assert_eq!((p.min, p.max), ((i32::MIN, i32::MIN), (i32::MAX, i32::MAX)));
    // Agent 0, step 1: 5 cells along +y; a centre below zero stays there.
    assert_eq!(
        points_around(0, 1, [-5000, -5000, 0], &p),
        Some([-5000, -3720, 0])
    );
    assert_eq!(
        points_around(0, 0, [i32::MAX, 0, 0], &p).map(|q| q[0]),
        Some(i32::MAX)
    );
}

#[test]
fn points_around_past_last_step_is_none() {
    let p = coarse();
    assert!(points_around(3, 3, [0; 3], &p).is_some());
    assert_eq!(points_around(3, 4, [0; 3], &p), None);
    assert_eq!(points_around(3, usize::MAX, [0; 3], &p), None);
}

#[test]
fn points_around_missing_distance_counts_as_zero() {
    let p = PointPattern {
        offsets: vec![0, 0],
        distances: vec![256],
        ..coarse()
    };
    assert_eq!(points_around(0, 2, [500, 600, 7], &p), Some([500, 600, 7]));
}

// ---- Knowledge ----

/// The last `u32` tick: tests that used to cross the `u32` wrap now run past it.
const U32_END: u64 = u32::MAX as u64;

fn fact(subject: u32, kind: u32, seen_at: u64) -> Fact {
    Fact {
        subject,
        kind,
        seen_at: Tick(seen_at),
        ..Fact::default()
    }
}

fn keys(k: &Knowledge) -> Vec<(u32, u32)> {
    k.iter().map(|f| (f.subject, f.kind)).collect()
}

#[test]
fn knowledge_key_is_subject_and_kind() {
    let mut k = Knowledge::new(4, Evict::Oldest).unwrap();
    assert_eq!(k.learn(Tick(0), fact(1, 1, 0)), None);
    assert_eq!(k.learn(Tick(0), fact(1, 2, 0)), None);
    assert_eq!(k.learn(Tick(0), fact(2, 1, 0)), None);
    assert_eq!(k.len(), 3);
    // Same key keeps its slot.
    let mut f = fact(1, 2, 5);
    f.pos = [1, 2, 3];
    assert_eq!(k.learn(Tick(5), f), None);
    assert_eq!(keys(&k), vec![(1, 1), (1, 2), (2, 1)]);
    assert_eq!(k.get(1, 2).unwrap().pos, [1, 2, 3]);
    assert_eq!(k.get(2, 2), None);
    assert_eq!(k.capacity(), 4);
    assert_eq!(Knowledge::new(0, Evict::Oldest).unwrap_err(), ZeroCapacity);
}

#[test]
fn knowledge_evict_oldest_tie_earlier() {
    let mut k = Knowledge::new(3, Evict::Oldest).unwrap();
    k.learn(Tick(0), fact(1, 0, 0));
    k.learn(Tick(1), fact(2, 0, 1));
    k.learn(Tick(2), fact(3, 0, 2));
    assert!(k.touch(1, 0, Tick(3)));
    // At now=4 subject 2 is the oldest.
    let out = k.learn(Tick(4), fact(4, 0, 4)).unwrap();
    assert_eq!(out.subject, 2);
    assert_eq!(keys(&k), vec![(1, 0), (3, 0), (4, 0)]);
    // Tie: all seen at 5, the earlier slot goes.
    let mut t = Knowledge::new(3, Evict::Oldest).unwrap();
    for s in 1..=3 {
        t.learn(Tick(5), fact(s, 0, 5));
    }
    assert_eq!(t.learn(Tick(5), fact(9, 0, 5)).unwrap().subject, 1);
    assert_eq!(keys(&t), vec![(2, 0), (3, 0), (9, 0)]);
    // A present key while full does not evict.
    assert_eq!(t.learn(Tick(6), fact(2, 0, 6)), None);
    assert_eq!(t.len(), 3);
}

#[test]
fn knowledge_evict_weakest_then_oldest() {
    let with = |s: u32, at: u64, st: u32| Fact {
        strength: st,
        ..fact(s, 0, at)
    };
    let mut k = Knowledge::new(4, Evict::Weakest).unwrap();
    k.learn(Tick(10), with(1, 10, 5));
    k.learn(Tick(10), with(2, 0, 9));
    k.learn(Tick(10), with(3, 4, 5));
    k.learn(Tick(10), with(4, 4, 5));
    // Smallest strength is 5 (slots 0, 2, 3); oldest of them: slots 2 and 3
    // (age 6), the earlier one (subject 3) goes.
    assert_eq!(k.learn(Tick(10), with(5, 10, 7)).unwrap().subject, 3);
    assert_eq!(keys(&k), vec![(1, 0), (2, 0), (4, 0), (5, 0)]);
    // Again strength 5: slot 0 (age 0) and subject 4 (age 6): subject 4 goes.
    assert_eq!(k.learn(Tick(10), with(6, 10, 9)).unwrap().subject, 4);
    // Equal strength and age: the earlier slot.
    let mut t = Knowledge::new(2, Evict::Weakest).unwrap();
    t.learn(Tick(0), with(1, 0, 3));
    t.learn(Tick(0), with(2, 0, 3));
    assert_eq!(t.learn(Tick(0), with(3, 0, 3)).unwrap().subject, 1);
    // Strength beats age.
    let mut w = Knowledge::new(2, Evict::Weakest).unwrap();
    w.learn(Tick(100), with(1, 0, 8));
    w.learn(Tick(100), with(2, 99, 2));
    assert_eq!(w.learn(Tick(100), with(3, 100, 5)).unwrap().subject, 2);
}

#[test]
fn knowledge_merge_keeps_newer() {
    let mut k = Knowledge::new(2, Evict::Oldest).unwrap();
    let mut a = fact(1, 0, 100);
    a.data = 1;
    k.merge(Tick(110), a);
    // An older fact does not overwrite.
    let mut old = fact(1, 0, 90);
    old.data = 2;
    assert_eq!(k.merge(Tick(110), old), None);
    assert_eq!(k.get(1, 0).unwrap().data, 1);
    // Equal time overwrites ("not older").
    let mut same = fact(1, 0, 100);
    same.data = 3;
    k.merge(Tick(110), same);
    assert_eq!(k.get(1, 0).unwrap().data, 3);
    // A newer one overwrites.
    let mut newer = fact(1, 0, 105);
    newer.data = 4;
    k.merge(Tick(110), newer);
    assert_eq!(
        (k.get(1, 0).unwrap().seen_at, k.get(1, 0).unwrap().data),
        (Tick(105), 4)
    );
    // Past u32: now = MAX + 6, stored seen_at = MAX - 2 (age 8); seen_at = MAX + 3 (age 3) is newer.
    let now = Tick(U32_END + 6);
    let mut w = Knowledge::new(1, Evict::Oldest).unwrap();
    w.merge(now, fact(1, 0, U32_END - 2));
    let mut n = fact(1, 0, U32_END + 3);
    n.data = 9;
    w.merge(now, n);
    assert_eq!(w.get(1, 0).unwrap().data, 9);
    // seen_at = MAX - 9 (age 15) is older and does not overwrite.
    let mut o = fact(1, 0, U32_END - 9);
    o.data = 7;
    w.merge(now, o);
    assert_eq!(w.get(1, 0).unwrap().data, 9);
    // An absent key inserts and evicts like learn.
    let mut f = Knowledge::new(1, Evict::Oldest).unwrap();
    f.merge(Tick(1), fact(1, 0, 0));
    assert_eq!(f.merge(Tick(1), fact(2, 0, 1)).unwrap().subject, 1);
}

#[test]
fn knowledge_learn_overwrites() {
    let mut k = Knowledge::new(2, Evict::Oldest).unwrap();
    k.learn(Tick(110), fact(1, 0, 100));
    let mut older = fact(1, 0, 50);
    older.source = SOURCE_TOLD;
    older.strength = 4;
    older.data = 5;
    older.pos = [7, 8, 9];
    assert_eq!(k.learn(Tick(110), older), None);
    assert_eq!(*k.get(1, 0).unwrap(), older);
    // Setters.
    assert!(k.touch(1, 0, Tick(120)) && k.set_pos(1, 0, [1, 1, 1]) && k.set_data(1, 0, 6));
    assert!(k.set_strength(1, 0, 8));
    let f = k.get(1, 0).unwrap();
    assert_eq!(
        (f.seen_at, f.pos, f.data, f.strength),
        (Tick(120), [1, 1, 1], 6, 8)
    );
    assert!(!k.touch(2, 0, Tick(0)) && !k.set_pos(2, 0, [0; 3]) && !k.set_data(2, 0, 0));
    assert!(!k.set_strength(2, 0, 0) && !k.remove(2, 0));
    assert!(k.remove(1, 0));
    assert!(k.is_empty());
    k.learn(Tick(0), fact(3, 0, 0));
    k.clear();
    assert_eq!(k.len(), 0);
}

#[test]
fn knowledge_remove_subject_all_kinds() {
    let mut k = Knowledge::new(5, Evict::Oldest).unwrap();
    k.learn(Tick(0), fact(1, 1, 0));
    k.learn(Tick(0), fact(2, 1, 0));
    k.learn(Tick(0), fact(1, 2, 0));
    k.learn(Tick(0), fact(1, 3, 0));
    assert_eq!(k.remove_subject(1), 3);
    assert_eq!(keys(&k), vec![(2, 1)]);
    assert_eq!(k.remove_subject(1), 0);
}

#[test]
fn knowledge_expire_with_per_kind() {
    let mut k = Knowledge::new(5, Evict::Oldest).unwrap();
    k.learn(Tick(0), fact(1, 1, 0));
    k.learn(Tick(0), fact(2, 2, 0));
    k.learn(Tick(10), fact(3, 1, 10));
    k.learn(Tick(10), fact(4, 2, 10));
    let mut gone = Vec::new();
    // At now=20 the first two have age 20 (>= 20), the others 10.
    k.expire(Tick(20), 20, |f| gone.push(f.subject));
    assert_eq!(gone, vec![1, 2]);
    // Kind 1 lives 5, kind 2 lives 15: only subject 3 (age 10, kind 1) goes.
    gone.clear();
    k.expire_with(
        Tick(20),
        |f| if f.kind == 1 { 5 } else { 15 },
        |f| gone.push(f.subject),
    );
    assert_eq!(gone, vec![3]);
    assert_eq!(keys(&k), vec![(4, 2)]);
    // Boundary past u32: age 15 at now = MAX + 11.
    let mut w = Knowledge::new(1, Evict::Oldest).unwrap();
    w.learn(Tick(0), fact(1, 0, U32_END - 4));
    w.expire(Tick(U32_END + 11), 16, |_| {});
    assert_eq!(w.len(), 1);
    w.expire(Tick(U32_END + 11), 15, |_| {});
    assert!(w.is_empty());
}

#[test]
fn knowledge_expire_kind_only_that_kind() {
    let mut k = Knowledge::new(5, Evict::Oldest).unwrap();
    k.learn(Tick(0), fact(1, 1, 0));
    k.learn(Tick(0), fact(2, 2, 0));
    k.learn(Tick(0), fact(3, 1, 0));
    k.learn(Tick(8), fact(4, 1, 8));
    let mut gone = Vec::new();
    k.expire_kind(Tick(10), 1, 10, |f| gone.push(f.subject));
    assert_eq!(gone, vec![1, 3]);
    assert_eq!(keys(&k), vec![(2, 2), (4, 1)]);
}

#[test]
fn fact_layout_is_stable() {
    assert_eq!(std::mem::offset_of!(Fact, subject), 0);
    assert_eq!(std::mem::offset_of!(Fact, kind), 4);
    assert_eq!(std::mem::offset_of!(Fact, pos), 8);
    assert_eq!(std::mem::offset_of!(Fact, seen_at), 24);
    assert_eq!(std::mem::offset_of!(Fact, strength), 32);
    assert_eq!(std::mem::offset_of!(Fact, data), 36);
    assert_eq!(std::mem::offset_of!(Fact, source), 40);
    assert_eq!(std::mem::size_of::<Fact>(), 48);
    assert_eq!(std::mem::size_of::<Evict>(), 1);
}

// ---- Timers ----

#[test]
fn timers_renew_and_replace_least_left() {
    let mut t = Timers::new(2).unwrap();
    assert!(t.is_empty());
    t.set(1, Tick(0), 170);
    assert!(t.active(1, Tick(169)));
    assert!(!t.active(1, Tick(170)));
    assert_eq!(t.left(1, Tick(100)), 70);
    assert_eq!(t.left(1, Tick(170)), 0);
    assert_eq!(t.left(9, Tick(0)), 0);
    assert!(!t.active(9, Tick(0)));
    // Renew with another duration.
    t.set(1, Tick(100), 50);
    assert_eq!(t.left(1, Tick(100)), 50);
    assert_eq!(t.len(), 1);
    t.set(2, Tick(100), 10);
    // Full at now=105: left(1) = 45, left(2) = 5, so id 2 is replaced.
    t.set(3, Tick(105), 20);
    assert!(t.active(1, Tick(105)) && !t.active(2, Tick(105)) && t.active(3, Tick(105)));
    assert_eq!(t.len(), 2);
    // At 150 both have run out (left 0, a tie): the earlier slot (id 1) goes.
    t.set(4, Tick(150), 5);
    assert!(!t.active(1, Tick(150)) && t.active(4, Tick(150)) && !t.active(3, Tick(150)));
    assert_eq!(t.left(4, Tick(152)), 3);
    // Duration 0 is never active.
    t.set(5, Tick(151), 0);
    assert!(!t.active(5, Tick(151)));
    assert!(t.remove(5));
    assert!(!t.remove(5));
    t.clear();
    assert_eq!((t.len(), t.is_empty()), (0, true));
    assert_eq!(Timers::new(0).unwrap_err(), ZeroCapacity);
}

#[test]
fn timers_past_u32() {
    let mut t = Timers::new(1).unwrap();
    t.set(1, Tick(U32_END - 10), 30);
    assert!(t.active(1, Tick(U32_END + 19)));
    assert!(!t.active(1, Tick(U32_END + 20)));
    assert_eq!(t.left(1, Tick(U32_END + 10)), 10);
    // A start in the future counts as just started.
    assert_eq!(t.left(1, Tick(U32_END - 20)), 30);
}

// ---- Progress ----

#[test]
fn progress_update_and_stalled() {
    let mut p = Progress::default();
    // Before start nothing happens.
    assert!(!p.update(0, Tick(5), 0) && !p.stalled(Tick(1_000_000), 0));
    p.start(1000, Tick(0));
    assert!(!p.update(900, Tick(50), 0x80));
    assert_eq!((p.best, p.since), (1000, Tick(0)));
    assert!(p.update(872, Tick(60), 0x80));
    assert_eq!((p.best, p.since), (872, Tick(60)));
    assert!(!p.stalled(Tick(144), 85));
    assert!(p.stalled(Tick(145), 85));
    // stalled is pure.
    assert_eq!((p.best, p.since), (872, Tick(60)));
    p.reset();
    assert_eq!(p, Progress::default());
}

#[test]
fn progress_i32_extremes() {
    let mut p = Progress::default();
    p.start(i32::MAX, Tick(0));
    // A gain of 2^32 - 1 does not overflow.
    assert!(p.update(i32::MIN, Tick(5), i32::MAX));
    assert_eq!(p.best, i32::MIN);
    let mut q = Progress::default();
    q.start(i32::MIN, Tick(0));
    // A gain of -(2^32 - 1) is below any min_gain: only the age counts.
    assert!(!q.update(i32::MAX, Tick(10), i32::MIN));
    assert_eq!(q.best, i32::MIN);
    assert!(q.stalled(Tick(10), 10));
    // Past u32.
    let mut w = Progress::default();
    w.start(1000, Tick(U32_END - 10));
    assert!(!w.stalled(Tick(U32_END + 74), 85));
    assert!(w.stalled(Tick(U32_END + 75), 85));
    assert!(w.update(0, Tick(U32_END + 81), 1) && w.since == Tick(U32_END + 81));
}

fn msg(subject: u32, kind: u32) -> Message {
    Message {
        kind,
        subject,
        pos: [1, 2, 3],
        seen_at: Tick(7),
        strength: 8,
        data: 9,
        sender: 10,
        keep_if_sender_gone: 0,
    }
}

#[test]
fn post_takes_now_first() {
    let mut o = Outbox::new(2).unwrap();
    assert_eq!(o.post(Tick(10), msg(1, 1), 5, 0), Ok(()));
    let mut out = Vec::new();
    o.due(Tick(14), &mut out);
    assert!(out.is_empty());
    o.due(Tick(15), &mut out);
    assert_eq!(out.len(), 1);
}

#[test]
fn outbox_cooldown_from_last_accepted_post() {
    let mut o = Outbox::new(4).unwrap();
    assert_eq!(o.post(Tick(0), msg(1, 1), 102, 170), Ok(()));
    assert_eq!(
        o.post(Tick(169), msg(2, 1), 102, 170),
        Err(Refused::Cooldown)
    );
    // A refused post does not move the cooldown start.
    assert_eq!(o.post(Tick(170), msg(3, 1), 102, 170), Ok(()));
    assert_eq!(
        o.post(Tick(339), msg(4, 1), 102, 170),
        Err(Refused::Cooldown)
    );
    assert_eq!(o.post(Tick(340), msg(5, 1), 102, 170), Ok(()));
    assert_eq!(o.pending(), 3);
    // Past u32.
    let mut w = Outbox::new(2).unwrap();
    assert_eq!(w.post(Tick(U32_END - 10), msg(1, 1), 0, 170), Ok(()));
    assert_eq!(
        w.post(Tick(U32_END + 159), msg(1, 1), 0, 170),
        Err(Refused::Cooldown)
    );
    assert_eq!(w.post(Tick(U32_END + 160), msg(1, 1), 0, 170), Ok(()));
}

#[test]
fn outbox_full_refused() {
    let mut o = Outbox::new(2).unwrap();
    assert_eq!(o.post(Tick(0), msg(1, 1), 5, 0), Ok(()));
    assert_eq!(o.post(Tick(0), msg(2, 1), 5, 0), Ok(()));
    assert_eq!(o.post(Tick(0), msg(3, 1), 5, 0), Err(Refused::Full));
    let mut out = Vec::new();
    o.due(Tick(5), &mut out);
    assert_eq!(o.post(Tick(5), msg(3, 1), 5, 0), Ok(()));
    assert!(Outbox::new(0).is_err());
}

#[test]
fn outbox_due_each_own_delay_in_post_order() {
    let mut o = Outbox::new(4).unwrap();
    o.post(Tick(0), msg(1, 1), 10, 0).unwrap();
    o.post(Tick(1), msg(2, 1), 2, 0).unwrap();
    o.post(Tick(2), msg(3, 1), 0, 0).unwrap();
    let mut out = vec![msg(99, 1)];
    o.due(Tick(3), &mut out);
    let ids: Vec<u32> = out.iter().map(|m| m.subject).collect();
    assert_eq!(ids, vec![99, 2, 3]);
    assert_eq!(o.pending(), 1);
    out.clear();
    o.due(Tick(10), &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].subject, 1);
    assert_eq!(o.pending(), 0);
}

#[test]
fn outbox_sender_gone_keeps_marked() {
    let mut o = Outbox::new(4).unwrap();
    let mut keep = msg(2, 1);
    keep.keep_if_sender_gone = 1;
    o.post(Tick(0), msg(1, 1), 5, 0).unwrap();
    o.post(Tick(0), keep, 5, 0).unwrap();
    o.sender_gone();
    assert_eq!(o.pending(), 1);
    let mut out = Vec::new();
    o.due(Tick(5), &mut out);
    assert_eq!(out[0].subject, 2);
    o.post(Tick(6), msg(3, 1), 5, 0).unwrap();
    o.clear();
    assert_eq!(o.pending(), 0);
    // The cooldown survives clear (last accepted post was at 6).
    assert_eq!(o.post(Tick(7), msg(4, 1), 5, 100), Err(Refused::Cooldown));
    assert_eq!(o.post(Tick(106), msg(4, 1), 5, 100), Ok(()));
}

#[test]
fn inbox_take_due_in_push_order() {
    let mut b = Inbox::new(4).unwrap();
    assert!(b.push(msg(1, 1), Tick(20)));
    assert!(b.push(msg(2, 1), Tick(5)));
    assert!(b.push(msg(3, 1), Tick(10)));
    let mut out = Vec::new();
    b.take_due(Tick(10), &mut out);
    let ids: Vec<u32> = out.iter().map(|m| m.subject).collect();
    assert_eq!(ids, vec![2, 3]);
    assert_eq!(b.len(), 1);
    b.take_due(Tick(19), &mut out);
    assert_eq!(out.len(), 2);
    b.take_due(Tick(20), &mut out);
    assert_eq!(out.len(), 3);
    assert!(b.is_empty());
    // Past u32: arrival just after u32::MAX.
    assert!(b.push(msg(4, 1), Tick(U32_END + 6)));
    out.clear();
    b.take_due(Tick(U32_END - 1), &mut out);
    assert!(out.is_empty());
    b.take_due(Tick(U32_END + 6), &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(arrival(Tick(U32_END - 1), 2, 3, 4), Tick(U32_END + 13));
    assert_eq!(arrival(Tick(u64::MAX - 1), 2, 3, 4), Tick(u64::MAX));
    assert_eq!(arrival(Tick(10), 0, 0, 0), Tick(10));
    assert!(b.push(msg(5, 1), Tick(1)));
    b.clear();
    assert_eq!(b.len(), 0);
}

#[test]
fn inbox_full_replaces_latest_if_earlier() {
    let mut b = Inbox::new(3).unwrap();
    assert!(b.push(msg(1, 1), Tick(10)));
    assert!(b.push(msg(2, 1), Tick(30)));
    assert!(b.push(msg(3, 1), Tick(30)));
    // Equal to the latest: refused.
    assert!(!b.push(msg(4, 1), Tick(30)));
    // Earlier: the later of the two latest (slot 2) goes.
    assert!(b.push(msg(5, 1), Tick(20)));
    let mut out = Vec::new();
    b.take_due(Tick(100), &mut out);
    let ids: Vec<u32> = out.iter().map(|m| m.subject).collect();
    assert_eq!(ids, vec![1, 2, 5]);
}

#[test]
fn route_nearest_tie_earlier() {
    let mut out = vec![99];
    let e = Metric::Euclid;
    // divisor 16: dx -15 -> 0, dx -17 -> -1.
    route(
        Route::Nearest(2),
        (0, 0),
        &[(1, -17, 0), (2, -15, 0)],
        e,
        16,
        &mut out,
    );
    assert_eq!(out, vec![2, 1]);
    route(
        Route::Nearest(2),
        (0, 0),
        &[(1, 5, 0), (2, 0, 5), (3, 1, 0)],
        e,
        1,
        &mut out,
    );
    assert_eq!(out, vec![3, 1]);
    route(Route::Nearest(3), (0, 0), &[(1, 5, 0)], e, 0, &mut out);
    assert_eq!(out, vec![1]);
    route(Route::Nearest(3), (0, 0), &[], e, 1, &mut out);
    assert!(out.is_empty());
    route(Route::Nearest(0), (0, 0), &[(1, 5, 0)], e, 1, &mut out);
    assert!(out.is_empty());
    let c = [(1, -40, 3), (2, -31, -31), (3, 20, 0), (4, -100, -17)];
    route(Route::Nearest(3), (10, 5), &c, e, 16, &mut out);
    assert_eq!(out, vec![3, 2, 1]);
    let c = [(1, i32::MIN, i32::MIN), (2, i32::MAX, i32::MAX), (3, 0, 0)];
    route(Route::Nearest(3), (i32::MAX, i32::MAX), &c, e, 1, &mut out);
    assert_eq!(out, vec![2, 3, 1]);
    route(Route::Nearest(3), (i32::MIN, i32::MIN), &c, e, 1, &mut out);
    assert_eq!(out, vec![1, 3, 2]);
}

#[test]
fn route_in_range_inclusive() {
    let c = [(1, 3, 4), (2, 5, 0), (3, 4, 4), (4, -3, -3), (5, 0, 6)];
    let mut out = Vec::new();
    // Euclid: d² <= 25: (3,4)=25 in, (5,0)=25 in, (4,4)=32 out, (-3,-3)=18 in, (0,6)=36 out.
    route(Route::InRange(5), (0, 0), &c, Metric::Euclid, 1, &mut out);
    assert_eq!(out, vec![1, 2, 4]);
    // Manhattan <= 7: 7 in, 5 in, 8 out, 6 in, 6 in.
    route(
        Route::InRange(7),
        (0, 0),
        &c,
        Metric::Manhattan,
        1,
        &mut out,
    );
    assert_eq!(out, vec![1, 2, 4, 5]);
    // Chebyshev <= 4: 4 in, 5 out, 4 in, 3 in, 6 out.
    route(
        Route::InRange(4),
        (0, 0),
        &c,
        Metric::Chebyshev,
        1,
        &mut out,
    );
    assert_eq!(out, vec![1, 3, 4]);
    // Hex <= 4: (3,4)=7, (5,0)=5, (4,4)=8, (-3,-3)=6, (0,6)=6: all out.
    route(Route::InRange(4), (0, 0), &c, Metric::Hex, 1, &mut out);
    assert!(out.is_empty());
    // Hex <= 5: (5,0)=5 in.
    route(Route::InRange(5), (0, 0), &c, Metric::Hex, 1, &mut out);
    assert_eq!(out, vec![2]);
    // Negative: nobody; zero: only the same place; divisor applies per axis.
    route(
        Route::InRange(-1),
        (0, 0),
        &[(1, 0, 0)],
        Metric::Euclid,
        1,
        &mut out,
    );
    assert!(out.is_empty());
    route(
        Route::InRange(0),
        (0, 0),
        &[(1, 0, 0), (2, 1, 0)],
        Metric::Euclid,
        1,
        &mut out,
    );
    assert_eq!(out, vec![1]);
    route(
        Route::InRange(1),
        (0, 0),
        &[(1, 15, 0), (2, 16, 0)],
        Metric::Manhattan,
        16,
        &mut out,
    );
    assert_eq!(out, vec![1, 2]);
    route(
        Route::InRange(1),
        (0, 0),
        &[(1, 31, 0), (2, 32, 0)],
        Metric::Manhattan,
        16,
        &mut out,
    );
    assert_eq!(out, vec![1]);
}

/// `Closer` is `InRange` with `<`: the rim is out. Syndicate's guard alarm
/// (`police_guard_hears_alarm`: `dx² + dy² < 0xc00²`, exact map units).
#[test]
fn route_closer_excludes_the_rim() {
    let c = [(1, 3, 4), (2, 5, 0), (3, 4, 2), (4, 0, 0)];
    let mut out = Vec::new();
    route(Route::Closer(5), (0, 0), &c, Metric::Euclid, 1, &mut out);
    assert_eq!(out, vec![3, 4]);
    route(Route::InRange(5), (0, 0), &c, Metric::Euclid, 1, &mut out);
    assert_eq!(out, vec![1, 2, 3, 4]);
    route(Route::Closer(5), (0, 0), &c, Metric::Chebyshev, 1, &mut out);
    assert_eq!(out, vec![1, 3, 4]);
    // 0 and below reach nobody, not even the same place.
    route(Route::Closer(0), (0, 0), &c, Metric::Euclid, 1, &mut out);
    assert!(out.is_empty());
    route(Route::Closer(-3), (0, 0), &c, Metric::Euclid, 1, &mut out);
    assert!(out.is_empty());
    let r = 0xc00;
    let guards = [
        (1, r - 1, 0),
        (2, 0, r),
        (3, 0x600, 0x600),
        (4, -r, 0),
        (5, 0x87f, 0x87f),
    ];
    route(
        Route::Closer(r.into()),
        (0, 0),
        &guards,
        Metric::Euclid,
        1,
        &mut out,
    );
    assert_eq!(out, vec![1, 3]);
}

/// `route_into` gives what `route` gives and stops at the end of `out`.
#[test]
fn route_into_matches_route_and_respects_room() {
    let c = [
        (1, -40, 3),
        (2, -31, -31),
        (3, 20, 0),
        (4, -100, -17),
        (5, 20, 0),
    ];
    let rules = [
        Route::Nearest(0),
        Route::Nearest(2),
        Route::Nearest(9),
        Route::InRange(3),
        Route::Closer(3),
        Route::All,
        Route::To(4),
        Route::To(6),
    ];
    let mut want = Vec::new();
    for rule in rules {
        for metric in [
            Metric::Euclid,
            Metric::Manhattan,
            Metric::Chebyshev,
            Metric::Hex,
        ] {
            route(rule, (10, 5), &c, metric, 16, &mut want);
            let mut out = [0u32; 5];
            let n = route_into(rule, (10, 5), &c, |c| *c, metric, 16, &mut out);
            assert_eq!(&out[..n], &want[..], "{rule:?} {metric:?}");
            let mut short = [0u32; 2];
            let n = route_into(rule, (10, 5), &c, |c| *c, metric, 16, &mut short);
            assert_eq!(
                &short[..n],
                &want[..want.len().min(2)],
                "{rule:?} {metric:?}"
            );
        }
    }
}

#[test]
fn route_all_and_to() {
    let c = [(7, 0, 0), (3, 9, 9), (5, -2, 1)];
    let mut out = vec![1];
    route(Route::All, (0, 0), &c, Metric::Euclid, 1, &mut out);
    assert_eq!(out, vec![7, 3, 5]);
    route(Route::To(3), (0, 0), &c, Metric::Hex, 1, &mut out);
    assert_eq!(out, vec![3]);
    route(Route::To(4), (0, 0), &c, Metric::Hex, 1, &mut out);
    assert!(out.is_empty());
}

#[test]
fn hex_distance_axial() {
    assert_eq!(distance(Metric::Hex, 0, 0), 0);
    assert_eq!(distance(Metric::Hex, 1, 0), 1);
    assert_eq!(distance(Metric::Hex, 0, -1), 1);
    // (1, -1) is a neighbour in axial; (1, 1) is two steps away.
    assert_eq!(distance(Metric::Hex, 1, -1), 1);
    assert_eq!(distance(Metric::Hex, -1, 1), 1);
    assert_eq!(distance(Metric::Hex, 1, 1), 2);
    assert_eq!(distance(Metric::Hex, 3, -5), 5);
    assert_eq!(distance(Metric::Euclid, 3, 4), 25);
    assert_eq!(distance(Metric::Manhattan, -3, 4), 7);
    assert_eq!(distance(Metric::Chebyshev, -3, 4), 4);
    let m = i64::from(i32::MAX) - i64::from(i32::MIN);
    assert_eq!(distance(Metric::Hex, m, m), i128::from(m) * 2);
}

#[test]
fn message_to_knowledge() {
    let mut k = Knowledge::new(2, Evict::Oldest).unwrap();
    let m = msg(5, 3);
    assert_eq!(k.learn_message(Tick(20), &m, SOURCE_TOLD), None);
    let f = *k.get(5, 3).unwrap();
    assert_eq!(
        f,
        Fact {
            subject: 5,
            kind: 3,
            pos: [1, 2, 3],
            seen_at: Tick(7),
            strength: 8,
            data: 9,
            source: SOURCE_TOLD,
        }
    );
    // merge: an older message does not overwrite, a newer one does.
    let mut old = msg(5, 3);
    old.seen_at = Tick(6);
    old.data = 1;
    k.merge_message(Tick(20), &old, SOURCE_HEARD);
    assert_eq!(k.get(5, 3).unwrap().data, 9);
    let mut new = msg(5, 3);
    new.seen_at = Tick(8);
    new.data = 2;
    k.merge_message(Tick(20), &new, SOURCE_HEARD);
    assert_eq!(k.get(5, 3).unwrap().data, 2);
    assert_eq!(k.get(5, 3).unwrap().source, SOURCE_HEARD);
}

#[test]
fn inbox_full_orders_past_u32() {
    let mut b = Inbox::new(3).unwrap();
    assert!(b.push(msg(1, 1), Tick(U32_END - 5)));
    assert!(b.push(msg(2, 1), Tick(U32_END + 4)));
    assert!(b.push(msg(3, 1), Tick(U32_END)));
    // Latest is arrival MAX + 4; MAX - 2 is earlier: replaces it.
    assert!(b.push(msg(4, 1), Tick(U32_END - 2)));
    // Latest is now MAX; MAX + 2 is later: refused.
    assert!(!b.push(msg(5, 1), Tick(U32_END + 2)));
    let mut out = Vec::new();
    b.take_due(Tick(U32_END), &mut out);
    let ids: Vec<u32> = out.iter().map(|m| m.subject).collect();
    assert_eq!(ids, vec![1, 3, 4]);
}

#[test]
fn route_nearest_other_metrics_and_three_way_tie() {
    let mut out = Vec::new();
    let c = [(1, 4, 4), (2, 0, 5), (3, 3, 0), (4, -2, -2)];
    // Manhattan: 8, 5, 3, 4.
    route(
        Route::Nearest(3),
        (0, 0),
        &c,
        Metric::Manhattan,
        1,
        &mut out,
    );
    assert_eq!(out, vec![3, 4, 2]);
    // Chebyshev: 4, 5, 3, 2.
    route(
        Route::Nearest(3),
        (0, 0),
        &c,
        Metric::Chebyshev,
        1,
        &mut out,
    );
    assert_eq!(out, vec![4, 3, 1]);
    // Hex: (4,4)=8, (0,5)=5, (3,0)=3, (-2,-2)=4.
    route(Route::Nearest(3), (0, 0), &c, Metric::Hex, 1, &mut out);
    assert_eq!(out, vec![3, 4, 2]);
    // Three-way tie at distance 5, k = 2: the earlier two win.
    let t = [(7, 5, 0), (8, 0, 5), (9, -5, 0)];
    route(Route::Nearest(2), (0, 0), &t, Metric::Euclid, 1, &mut out);
    assert_eq!(out, vec![7, 8]);
}

#[test]
fn outbox_due_max_leaves_the_rest_pending() {
    let mut o = Outbox::new(4).unwrap();
    o.post(Tick(0), msg(1, 1), 0, 0).unwrap();
    o.post(Tick(0), msg(2, 1), 0, 0).unwrap();
    o.post(Tick(0), msg(3, 1), 0, 0).unwrap();
    let mut out = Vec::new();
    o.due_max(Tick(5), 2, &mut out);
    let ids: Vec<u32> = out.iter().map(|m| m.subject).collect();
    assert_eq!(ids, vec![1, 2]);
    assert_eq!(o.pending(), 1);
    o.due_max(Tick(5), 0, &mut out);
    assert_eq!(o.pending(), 1);
    o.due_max(Tick(5), 9, &mut out);
    assert_eq!(out.len(), 3);
    assert_eq!(o.pending(), 0);
}

#[test]
fn inbox_take_due_max_leaves_the_rest() {
    let mut b = Inbox::new(4).unwrap();
    for id in 1..=3 {
        assert!(b.push(msg(id, 1), Tick(5)));
    }
    let mut out = Vec::new();
    b.take_due_max(Tick(5), 2, &mut out);
    let ids: Vec<u32> = out.iter().map(|m| m.subject).collect();
    assert_eq!(ids, vec![1, 2]);
    assert_eq!(b.len(), 1);
    b.take_due_max(Tick(5), 0, &mut out);
    assert_eq!(b.len(), 1);
    b.take_due_max(Tick(5), 9, &mut out);
    assert_eq!(out.len(), 3);
    assert!(b.is_empty());
}

#[test]
fn cell_cost_matches_move_cost() {
    let mut z = Areas::new(4).unwrap();
    let mut mud = area(2, 5, 2);
    mud.pos = [5, 5, 0];
    mud.strength = 7;
    z.add(Tick(0), mud);
    let (start, goal) = (Cell::new(0, 0, 0), Cell::new(9, 9, 0));
    assert_eq!(z.cell_cost(Cell::new(5, 5, 0), start, goal), Some(7));
    assert_eq!(z.cell_cost(Cell::new(8, 8, 0), start, goal), Some(0));
    // goal inside the area: it costs nothing
    assert_eq!(
        z.cell_cost(Cell::new(5, 5, 0), start, Cell::new(5, 5, 0)),
        Some(0)
    );
    let mut wall = area(1, 5, 2);
    wall.pos = [5, 5, 0];
    wall.blocking = 1;
    z.add(Tick(0), wall);
    assert_eq!(z.cell_cost(Cell::new(5, 5, 0), start, goal), None);
}

// ---- traces -------------------------------------------------------------------

use knorke_observe::{Collector, Overflow};

fn log<E>() -> Collector<E> {
    Collector::new(64, Overflow::DropNewest)
}

/// A collector that is off: it takes nothing.
fn off<E>() -> Collector<E> {
    Collector::new(0, Overflow::DropNewest)
}

fn events<E: Copy>(c: &Collector<E>) -> Vec<E> {
    c.records().map(|r| r.event).collect()
}

#[test]
fn knowledge_trace_tells_each_change() {
    use KnowledgeTrace::*;
    let mut k = Knowledge::new(2, Evict::Oldest).unwrap();
    let mut t = log();
    let (a, b, c) = (fact(1, 0, 5), fact(2, 0, 6), fact(3, 0, 7));
    assert_eq!(k.learn_traced(Tick(7), a, &mut t), None);
    assert_eq!(k.learn_traced(Tick(7), b, &mut t), None);
    // full: the oldest goes first, then the new one is added
    assert_eq!(k.learn_traced(Tick(7), c, &mut t), Some(a));
    let newer = fact(2, 0, 9);
    assert_eq!(k.learn_traced(Tick(9), newer, &mut t), None);
    assert_eq!(
        events(&t),
        [Added(a), Added(b), Evicted(a), Added(c), Updated(newer)]
    );
    t.clear();
    // merge refuses an older sighting and says so
    let older = fact(2, 0, 3);
    assert_eq!(k.merge_traced(Tick(9), older, &mut t), None);
    let told = msg(3, 0).to_fact(SOURCE_TOLD);
    assert_eq!(
        k.merge_message_traced(Tick(9), &msg(3, 0), SOURCE_TOLD, &mut t),
        None
    );
    let own = msg(3, 0).to_fact(SOURCE_OWN);
    assert_eq!(
        k.learn_message_traced(Tick(9), &msg(3, 0), SOURCE_OWN, &mut t),
        None
    );
    // the message was seen at 7, as c: merge takes it (not older)
    assert_eq!(events(&t), [Stale(older), Updated(told), Updated(own)]);
    t.clear();
    // expire: the game's callback and the trace both see the dropped fact
    let mut gone = Vec::new();
    k.expire_traced(Tick(20), 12, |f| gone.push(f), &mut t);
    assert_eq!(gone, [own]);
    assert_eq!(events(&t), [Expired(own)]);
    t.clear();
    k.expire_kind_traced(Tick(30), 1, 0, |_| {}, &mut t);
    assert_eq!(events(&t), []);
    k.expire_with_traced(Tick(30), |_| 0, |_| {}, &mut t);
    assert_eq!(events(&t), [Expired(newer)]);
    assert!(k.is_empty());
}

#[test]
fn knowledge_traced_calls_match_the_plain_ones() {
    let steps: Vec<(Tick, Fact)> = (0..40u32)
        .map(|i| {
            (
                Tick(u64::from(i) * 3),
                fact(i % 7, i % 2, u64::from((i * 5) % 17)),
            )
        })
        .collect();
    for evict in [Evict::Oldest, Evict::Weakest] {
        let mut plain = Knowledge::new(4, evict).unwrap();
        let mut traced = plain.clone();
        let mut silent = plain.clone();
        let (mut t, mut o) = (log(), off());
        for (i, &(now, f)) in steps.iter().enumerate() {
            if i % 3 == 0 {
                let p = plain.merge(now, f);
                assert_eq!(p, traced.merge_traced(now, f, &mut t));
                assert_eq!(p, silent.merge_traced(now, f, &mut o));
            } else {
                let p = plain.learn(now, f);
                assert_eq!(p, traced.learn_traced(now, f, &mut t));
                assert_eq!(p, silent.learn_traced(now, f, &mut o));
            }
            if i % 10 == 9 {
                let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
                plain.expire_kind(now, 1, 8, |f| a.push(f));
                traced.expire_kind_traced(now, 1, 8, |f| b.push(f), &mut t);
                silent.expire_kind_traced(now, 1, 8, |f| c.push(f), &mut o);
                assert_eq!((&a, &a), (&b, &c));
            }
            assert!(plain.iter().eq(traced.iter()) && plain.iter().eq(silent.iter()));
        }
        assert!(t.offered() > 0);
        assert_eq!(o.offered(), 0);
    }
}

#[test]
fn areas_trace_tells_each_change() {
    use AreasTrace::*;
    let at = |a: Area, since| Area { since, ..a };
    let mut z = Areas::new(2).unwrap();
    let mut t = log();
    let (a, b, c) = (area(1, 0, 3), area(1, 10, 3), area(1, 20, 3));
    assert_eq!(z.add_traced(Tick(1), a, &mut t), 0);
    assert_eq!(z.add_traced(Tick(2), b, &mut t), 1);
    let renewed = at(area(1, 1, 5), Tick(3));
    assert_eq!(z.add_traced(Tick(3), area(1, 1, 5), &mut t), 0);
    // full: the oldest (b, since 2) goes, the new one is appended
    assert_eq!(z.add_traced(Tick(4), c, &mut t), 1);
    assert_eq!(
        events(&t),
        [
            Added {
                index: 0,
                area: at(a, Tick(1))
            },
            Added {
                index: 1,
                area: at(b, Tick(2))
            },
            Renewed {
                index: 0,
                area: renewed
            },
            Evicted(at(b, Tick(2))),
            Added {
                index: 1,
                area: at(c, Tick(4))
            },
        ]
    );
    t.clear();
    assert_eq!(z.expire_traced(Tick(300), &mut t), 2);
    assert_eq!(events(&t), [Expired(renewed), Expired(at(c, Tick(4)))]);
}

#[test]
fn areas_traced_calls_match_the_plain_ones() {
    let mut plain = Areas::new(3).unwrap();
    let mut traced = plain.clone();
    let mut silent = plain.clone();
    let (mut t, mut o) = (log(), off());
    for i in 0..30u32 {
        let mut a = area(i % 2, (i as i32 * 7) % 23, 3);
        a.lifetime = 10 + i % 5;
        let now = Tick(u64::from(i));
        let p = plain.add(now, a);
        assert_eq!(p, traced.add_traced(now, a, &mut t));
        assert_eq!(p, silent.add_traced(now, a, &mut o));
        if i % 4 == 3 {
            let p = plain.expire(now.after(9));
            assert_eq!(p, traced.expire_traced(now.after(9), &mut t));
            assert_eq!(p, silent.expire_traced(now.after(9), &mut o));
        }
        assert!(plain.iter().eq(traced.iter()) && plain.iter().eq(silent.iter()));
    }
    assert!(t.offered() > 0);
    assert_eq!(o.offered(), 0);
}

#[test]
fn timers_trace_tells_each_set() {
    use TimersTrace::*;
    let mut s = Timers::new(2).unwrap();
    let mut t = log();
    s.set_traced(1, Tick(0), 10, &mut t);
    s.set_traced(2, Tick(0), 20, &mut t);
    s.set_traced(1, Tick(5), 30, &mut t);
    // full: id 2 has 20 - 8 = 12 left, id 1 has 30 - 3 = 27
    s.set_traced(3, Tick(8), 4, &mut t);
    assert_eq!(
        events(&t),
        [
            Started {
                id: 1,
                duration: 10
            },
            Started {
                id: 2,
                duration: 20
            },
            Renewed {
                id: 1,
                duration: 30
            },
            Replaced {
                id: 3,
                duration: 4,
                old: 2,
                old_left: 12
            },
        ]
    );
    assert!(s.active(3, Tick(8)) && !s.active(2, Tick(8)));
}

#[test]
fn timers_traced_calls_match_the_plain_ones() {
    let mut plain = Timers::new(3).unwrap();
    let mut traced = plain.clone();
    let mut silent = plain.clone();
    let (mut t, mut o) = (log(), off());
    for i in 0..40u32 {
        let (id, now, duration) = (i % 6, Tick(u64::from(i) * 2), 5 + (i * 7) % 11);
        plain.set(id, now, duration);
        traced.set_traced(id, now, duration, &mut t);
        silent.set_traced(id, now, duration, &mut o);
        for id in 0..6 {
            let left = plain.left(id, now);
            assert_eq!(left, traced.left(id, now));
            assert_eq!(left, silent.left(id, now));
        }
        assert_eq!(plain.len(), traced.len());
    }
    assert_eq!(t.offered(), 40);
    assert_eq!(o.offered(), 0);
}

#[test]
fn outbox_trace_tells_posts_deliveries_and_losses() {
    use MessageTrace::*;
    let mut b = Outbox::new(2).unwrap();
    let mut t = log();
    let (m1, m3) = (msg(1, 0), msg(3, 0));
    let mut kept = msg(2, 0);
    kept.keep_if_sender_gone = 1;
    assert_eq!(b.post_traced(Tick(10), m1, 5, 3, &mut t), Ok(()));
    assert_eq!(
        b.post_traced(Tick(11), m3, 0, 3, &mut t),
        Err(crate::memory::Refused::Cooldown)
    );
    assert_eq!(b.post_traced(Tick(13), kept, 0, 3, &mut t), Ok(()));
    assert_eq!(
        b.post_traced(Tick(20), m3, 0, 3, &mut t),
        Err(crate::memory::Refused::Full)
    );
    let mut out = Vec::new();
    b.due_traced(Tick(13), &mut out, &mut t);
    assert_eq!(out, [kept]);
    b.post_traced(Tick(20), m3, 0, 3, &mut t).unwrap();
    b.sender_gone_traced(&mut t);
    assert_eq!(
        events(&t),
        [
            Posted {
                msg: m1,
                due_at: Tick(15)
            },
            MessageTrace::Refused {
                msg: m3,
                why: crate::memory::Refused::Cooldown
            },
            Posted {
                msg: kept,
                due_at: Tick(13)
            },
            MessageTrace::Refused {
                msg: m3,
                why: crate::memory::Refused::Full
            },
            Delivered { msg: kept },
            Posted {
                msg: m3,
                due_at: Tick(20)
            },
            Dropped { msg: m1 },
            Dropped { msg: m3 },
        ]
    );
    assert_eq!(b.pending(), 0);
}

#[test]
fn inbox_trace_tells_queue_drops_and_deliveries() {
    use MessageTrace::*;
    let mut b = Inbox::new(2).unwrap();
    let mut t = log();
    let (m1, m2, m3, m4) = (msg(1, 0), msg(2, 0), msg(3, 0), msg(4, 0));
    assert!(b.push_traced(m1, Tick(10), &mut t));
    assert!(b.push_traced(m2, Tick(30), &mut t));
    // full, earlier than the latest (m2): m2 gives way
    assert!(b.push_traced(m3, Tick(20), &mut t));
    // full, not earlier than the latest: refused
    assert!(!b.push_traced(m4, Tick(25), &mut t));
    let mut out = Vec::new();
    b.take_due_max_traced(Tick(20), 1, &mut out, &mut t);
    b.take_due_traced(Tick(20), &mut out, &mut t);
    assert_eq!(out, [m1, m3]);
    assert_eq!(
        events(&t),
        [
            Queued {
                msg: m1,
                arrive_at: Tick(10)
            },
            Queued {
                msg: m2,
                arrive_at: Tick(30)
            },
            Dropped { msg: m2 },
            Queued {
                msg: m3,
                arrive_at: Tick(20)
            },
            Dropped { msg: m4 },
            Delivered { msg: m1 },
            Delivered { msg: m3 },
        ]
    );
}

#[test]
fn message_traced_calls_match_the_plain_ones() {
    let mut plain_out = Outbox::new(3).unwrap();
    let mut plain_in = Inbox::new(3).unwrap();
    let (mut out_t, mut in_t) = (plain_out.clone(), plain_in.clone());
    let (mut out_o, mut in_o) = (plain_out.clone(), plain_in.clone());
    let (mut t, mut o) = (log(), off());
    let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..60u32 {
        let mut m = msg(i, i % 3);
        m.keep_if_sender_gone = u8::from(i % 2 == 0);
        let (delay, cooldown) = (i % 4, i % 3);
        let now = Tick(u64::from(i));
        let p = plain_out.post(now, m, delay, cooldown);
        assert_eq!(p, out_t.post_traced(now, m, delay, cooldown, &mut t));
        assert_eq!(p, out_o.post_traced(now, m, delay, cooldown, &mut o));
        let at = now.after(u64::from((i * 13) % 9));
        let p = plain_in.push(m, at);
        assert_eq!(p, in_t.push_traced(m, at, &mut t));
        assert_eq!(p, in_o.push_traced(m, at, &mut o));
        match i % 5 {
            0 => {
                plain_out.due_max(now, 1, &mut a);
                out_t.due_max_traced(now, 1, &mut b, &mut t);
                out_o.due_max_traced(now, 1, &mut c, &mut o);
            }
            1 => {
                plain_in.take_due(now, &mut a);
                in_t.take_due_traced(now, &mut b, &mut t);
                in_o.take_due_traced(now, &mut c, &mut o);
            }
            2 => {
                plain_out.due(now, &mut a);
                out_t.due_traced(now, &mut b, &mut t);
                out_o.due_traced(now, &mut c, &mut o);
            }
            3 => {
                plain_in.take_due_max(now, 2, &mut a);
                in_t.take_due_max_traced(now, 2, &mut b, &mut t);
                in_o.take_due_max_traced(now, 2, &mut c, &mut o);
            }
            _ => {
                plain_out.sender_gone();
                out_t.sender_gone_traced(&mut t);
                out_o.sender_gone_traced(&mut o);
            }
        }
        assert_eq!((&a, &a), (&b, &c));
        assert_eq!(plain_out.pending(), out_t.pending());
        assert_eq!(plain_out.pending(), out_o.pending());
        assert_eq!(plain_in.len(), in_t.len());
        assert_eq!(plain_in.len(), in_o.len());
    }
    assert!(t.offered() > 0);
    assert_eq!(o.offered(), 0);
}

/// `Streak` with a window of 255 and "give up at 3" (Syndicate's
/// `police_lost_rules` in `tests/view_test.c`, revised d002042, as test values).
#[test]
fn streak_counts_events_in_a_row_within_the_window() {
    const WINDOW: u32 = 255;
    let mut s = Streak::default();
    // give up = the third in a row; then it starts again.
    let note = |s: &mut Streak, subject, t| {
        let gave_up = s.note(subject, Tick(t), WINDOW) >= 3;
        if gave_up {
            s.reset();
        }
        gave_up
    };
    assert!(!s.recent(7, Tick(100), WINDOW));
    assert!(!note(&mut s, 7, 100));
    assert!(s.recent(7, Tick(101), WINDOW));
    assert!(!s.recent(8, Tick(101), WINDOW));
    assert!(!s.recent(7, Tick(100 + 255), WINDOW));
    assert!(!note(&mut s, 7, 200));
    assert!(note(&mut s, 7, 300));
    assert!(!note(&mut s, 7, 310));
    assert!(!note(&mut s, 8, 320));
    assert!(!note(&mut s, 8, 320 + 255));
    assert!(!note(&mut s, 8, 330 + 255));
    assert!(note(&mut s, 8, 340 + 255));
    assert_eq!(s, Streak::default());
}

/// `supersedes` with a hold of 85 and strength as rank (Syndicate's
/// `police_suspect_hold`, revised d002042, as test values: ranks 0 < 1 < 2).
#[test]
fn supersedes_holds_unless_stronger_or_old() {
    let f = |subject, seen_at, strength| Fact {
        subject,
        seen_at: Tick(seen_at),
        strength,
        ..Fact::default()
    };
    const HOLD: u32 = 85;
    assert!(supersedes(None, &f(5, 100, 0), Tick(100), HOLD));
    assert!(!supersedes(
        Some(&f(5, 100, 0)),
        &f(5, 101, 1),
        Tick(101),
        HOLD
    ));
    assert!(!supersedes(
        Some(&f(5, 100, 0)),
        &f(6, 101, 0),
        Tick(101),
        HOLD
    ));
    assert!(!supersedes(
        Some(&f(5, 100, 1)),
        &f(6, 101, 1),
        Tick(101),
        HOLD
    ));
    assert!(supersedes(
        Some(&f(5, 100, 1)),
        &f(6, 101, 2),
        Tick(101),
        HOLD
    ));
    assert!(!supersedes(
        Some(&f(5, 100, 2)),
        &f(6, 101, 1),
        Tick(101),
        HOLD
    ));
    assert!(!supersedes(
        Some(&f(5, 100, 2)),
        &f(6, 184, 0),
        Tick(184),
        HOLD
    ));
    assert!(supersedes(
        Some(&f(5, 100, 2)),
        &f(6, 185, 0),
        Tick(185),
        HOLD
    ));
    // Another kind about the same subject is another fact.
    let other_kind = Fact {
        kind: 1,
        ..f(5, 101, 0)
    };
    assert!(!supersedes(
        Some(&f(5, 100, 2)),
        &other_kind,
        Tick(101),
        HOLD
    ));
    assert!(supersedes(
        Some(&f(5, 100, 0)),
        &Fact {
            strength: 1,
            ..other_kind
        },
        Tick(101),
        HOLD
    ));
}
