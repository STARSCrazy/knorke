// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/tests.rs.
use super::*;
use knorke_observe::CallbackSink;
use knorke_types::{Seed, Tick};

#[test]
fn curves() {
    assert_eq!(Curve::Linear.apply(5, 0, 10), ONE / 2);
    assert_eq!(Curve::Linear.apply(-3, 0, 10), 0);
    assert_eq!(Curve::Linear.apply(99, 0, 10), ONE);
    assert_eq!(Curve::Inverse.apply(0, 0, 10), ONE);
    assert_eq!(Curve::Inverse.apply(10, 0, 10), 0);
    assert_eq!(Curve::Quadratic.apply(5, 0, 10), mul(ONE / 2, ONE / 2));
    assert_eq!(Curve::InverseQuadratic.apply(0, 0, 10), ONE);
    assert_eq!(Curve::Step.apply(3, 3, 0), ONE);
    assert_eq!(Curve::Step.apply(2, 3, 0), 0);
    assert_eq!(Curve::InverseStep.apply(2, 3, 0), ONE);
    // max <= min: a step at max.
    assert_eq!(Curve::Linear.apply(4, 4, 4), ONE);
    assert_eq!(Curve::Linear.apply(3, 4, 4), 0);
    // Extreme ranges do not overflow.
    assert_eq!(Curve::Linear.apply(0, i32::MIN, i32::MAX), ONE / 2);
    for n in 0..6 {
        assert_eq!(Curve::from_u32(n).map(|c| c as u32), Some(n));
    }
}

#[test]
fn compensation() {
    assert_eq!(compensate(0, 3), 0);
    assert_eq!(compensate(ONE, 3), ONE);
    assert_eq!(compensate(ONE / 2, 1), ONE / 2);
    // Two factors of 0.5 = 0.25, made up to 0.25 + 0.75 * 0.5 * 0.25 = 0.34375.
    let p = compensate(mul(ONE / 2, ONE / 2), 2);
    assert!((22_500..22_600).contains(&p), "{p}");
}

fn two_options() -> Decider {
    let mut d = Decider::new();
    let attack = d.add_option(ONE);
    let flee = d.add_option(ONE);
    // input 0: distance to the target (near is better), 1: own health 0..100.
    assert!(d.add_consideration(attack, Consideration::new(0, Curve::Inverse, 1, 10)));
    assert!(d.add_consideration(attack, Consideration::new(1, Curve::Linear, 0, 100)));
    assert!(d.add_consideration(flee, Consideration::new(1, Curve::InverseQuadratic, 0, 100)));
    assert!(!d.add_consideration(9, Consideration::new(0, Curve::Linear, 0, 1)));
    d
}

#[test]
fn best_choice_follows_the_inputs() {
    let mut d = two_options();
    let candidates = [
        Candidate::new(0, 7),
        Candidate::new(0, 8),
        Candidate::new(1, 0),
    ];
    let mut scores = Vec::new();
    // Healthy: attack the near target 8.
    let inputs = [5, 90, 2, 90, 0, 90];
    let c = d
        .decide(&candidates, &inputs, 2, Pick::Best, Seed(0), &mut scores)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 1);
    assert_eq!(scores.len(), 3);
    // Nearly dead: flee.
    let inputs = [5, 5, 2, 5, 0, 5];
    let c = d
        .decide(&candidates, &inputs, 2, Pick::Best, Seed(0), &mut scores)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 2);
}

#[test]
fn zero_rules_out_and_ties_take_the_smaller_index() {
    let mut d = two_options();
    let candidates = [Candidate::new(0, 1), Candidate::new(0, 2)];
    let mut scores = Vec::new();
    // Both out of reach: nothing.
    let none = d
        .decide(
            &candidates,
            &[10, 50, 12, 50],
            2,
            Pick::Best,
            Seed(0),
            &mut scores,
        )
        .unwrap();
    assert_eq!(none, None);
    assert_eq!(scores, [0, 0]);
    // Equal: the first one.
    let c = d
        .decide(
            &candidates,
            &[3, 50, 3, 50],
            2,
            Pick::Best,
            Seed(0),
            &mut scores,
        )
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 0);
    // Weighted with top 1 is the best, too.
    let c = d
        .decide(
            &candidates,
            &[3, 50, 3, 50],
            2,
            Pick::Weighted { top: 1 },
            Seed(12345),
            &mut scores,
        )
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 0);
}

#[test]
fn chance_is_seeded_and_proportional() {
    let mut d = Decider::new();
    let a = d.add_option(3 * ONE);
    let b = d.add_option(ONE);
    let _ = (a, b);
    let candidates = [Candidate::new(0, 0), Candidate::new(1, 0)];
    let mut scores = Vec::new();
    let mut count = [0u32; 2];
    for seed in 0..4000u64 {
        let c = d
            .decide(
                &candidates,
                &[],
                0,
                Pick::Weighted { top: 0 },
                Seed(seed),
                &mut scores,
            )
            .unwrap()
            .unwrap();
        count[c.candidate] += 1;
        // Same seed, same choice.
        let again = d
            .decide(
                &candidates,
                &[],
                0,
                Pick::Weighted { top: 0 },
                Seed(seed),
                &mut scores,
            )
            .unwrap()
            .unwrap();
        assert_eq!(c, again);
    }
    // About 3:1.
    assert!((2800..3200).contains(&count[0]), "{count:?}");
    let mut uniform = [0u32; 2];
    for seed in 0..4000u64 {
        let c = d
            .decide(
                &candidates,
                &[],
                0,
                Pick::Uniform { top: 2 },
                Seed(seed),
                &mut scores,
            )
            .unwrap()
            .unwrap();
        uniform[c.candidate] += 1;
    }
    assert!((1800..2200).contains(&uniform[0]), "{uniform:?}");
}

#[test]
fn fixed_seed_gives_a_fixed_answer() {
    // Pins the random function (ADR 0012): `choose` draws from `Seed(seed).derive(0)`.
    let mut order = Vec::new();
    let scores = [10, 20, 30, 40];
    let a = choose(&scores, Pick::Uniform { top: 0 }, Seed(42), &mut order).unwrap();
    let r = knorke_types::Seed(42).derive(0).0;
    let sorted = [3usize, 2, 1, 0];
    assert_eq!(a.candidate, sorted[(r % 4) as usize]);
}

#[test]
fn errors() {
    let mut d = two_options();
    let mut s = Vec::new();
    assert_eq!(
        d.decide(
            &[Candidate::new(5, 0)],
            &[0, 0],
            2,
            Pick::Best,
            Seed(0),
            &mut s
        ),
        Err(DecideError::UnknownOption { candidate: 0 })
    );
    assert_eq!(
        d.decide(
            &[Candidate::new(0, 0)],
            &[0],
            1,
            Pick::Best,
            Seed(0),
            &mut s
        ),
        Err(DecideError::InputOutOfRange {
            candidate: 0,
            input: 1
        })
    );
    assert_eq!(
        d.decide(
            &[Candidate::new(0, 0)],
            &[0],
            2,
            Pick::Best,
            Seed(0),
            &mut s
        ),
        Err(DecideError::InputsTooShort)
    );
}

#[test]
fn trace_shows_every_factor() {
    let mut d = two_options();
    let mut events = Vec::new();
    let mut scores = Vec::new();
    d.decide_traced(
        &[Candidate::new(0, 0), Candidate::new(1, 0)],
        &[1, 100, 1, 100],
        2,
        Pick::Best,
        Seed(0),
        &mut scores,
        &mut CallbackSink(|e| events.push(e)),
    )
    .unwrap();
    assert_eq!(
        events,
        [
            DecideTrace::Factor {
                candidate: 0,
                consideration: 0,
                input: 1,
                value: ONE
            },
            DecideTrace::Factor {
                candidate: 0,
                consideration: 1,
                input: 100,
                value: ONE
            },
            DecideTrace::Scored {
                candidate: 0,
                product: ONE,
                score: ONE,
                cooled: false
            },
            DecideTrace::Factor {
                candidate: 1,
                consideration: 0,
                input: 100,
                value: 0
            },
            DecideTrace::Scored {
                candidate: 1,
                product: 0,
                score: 0,
                cooled: false
            },
            DecideTrace::Chosen {
                candidate: 0,
                score: ONE
            },
        ]
    );
}

#[test]
fn trace_marks_cooldowns_and_mixed_ranks() {
    let mut d = Decider::new();
    let idle = d.add_option(ONE);
    let strike = d.add_option(ONE);
    let flee = d.add_option(ONE / 10);
    assert!(d.set_rank(flee, 1));
    assert!(d.set_cooldown(strike, 3));
    d.set_now(Tick(10));
    d.record(Tick(9), Candidate::new(strike, 0));
    let cands = [
        Candidate::new(idle, 0),
        Candidate::new(strike, 0),
        Candidate::new(flee, 0),
    ];
    let mut log = knorke_observe::Collector::new(100, knorke_observe::Overflow::DropNewest);
    let mut scores = Vec::new();
    let c = d
        .decide_traced(&cands, &[], 0, Pick::Best, Seed(0), &mut scores, &mut log)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 2);
    let events: Vec<_> = log.records().map(|r| r.event).collect();
    assert_eq!(
        events,
        [
            DecideTrace::Scored {
                candidate: 0,
                product: ONE,
                score: ONE,
                cooled: false
            },
            DecideTrace::Scored {
                candidate: 1,
                product: 0,
                score: 0,
                cooled: true
            },
            DecideTrace::Scored {
                candidate: 2,
                product: ONE,
                score: ONE / 10,
                cooled: false
            },
            DecideTrace::Ranked { rank: 1 },
            DecideTrace::Chosen {
                candidate: 2,
                score: ONE / 10
            },
        ]
    );
}

#[test]
fn traced_decisions_match_the_plain_ones_and_off_is_off() {
    use knorke_observe::{Collector, Overflow};

    let inputs = [[1, 100, 1, 100], [5, 50, 9, 10], [10, 0, 1, 1]];
    for pick in [
        Pick::Best,
        Pick::Weighted { top: 0 },
        Pick::Uniform { top: 0 },
    ] {
        for (seed, row) in inputs.iter().enumerate() {
            let cands = [Candidate::new(0, 0), Candidate::new(1, 0)];
            let (mut plain, mut traced, mut silent) = (two_options(), two_options(), two_options());
            let (mut a, mut b, mut c) = (Vec::new(), Vec::new(), Vec::new());
            let mut log = Collector::new(1000, Overflow::DropNewest);
            let mut off = Collector::new(0, Overflow::DropNewest);
            let seed = seed as u64;
            let p = plain.decide(&cands, row, 2, pick, Seed(seed), &mut a);
            let t = traced.decide_traced(&cands, row, 2, pick, Seed(seed), &mut b, &mut log);
            let o = silent.decide_traced(&cands, row, 2, pick, Seed(seed), &mut c, &mut off);
            assert_eq!((p, &a), (t, &b));
            assert_eq!((p, &a), (o, &c));
            assert!(log.records().len() > 0);
            assert_eq!(off.offered(), 0);
            let s = plain.score(cands[0], &row[..2]);
            let mut off = Collector::new(0, Overflow::DropNewest);
            assert_eq!(s, traced.score_traced(0, cands[0], &row[..2], &mut off));
            assert_eq!(off.offered(), 0);
        }
    }
}

const H: u32 = ONE / 2;
const P95: u32 = 62258; // 0.95

#[test]
fn new_curves() {
    assert_eq!(Curve::SCurve.apply(0, 0, 10), 0);
    assert_eq!(Curve::SCurve.apply(10, 0, 10), ONE);
    let mid = Curve::SCurve.apply(5, 0, 10);
    assert!((32_700..32_800).contains(&mid), "{mid}");
    // flat near the ends: at 0.1 far below linear
    assert!(Curve::SCurve.apply(1, 0, 10) < ONE / 20);
    assert_eq!(Curve::InverseSCurve.apply(0, 0, 10), ONE);
    // sqrt(0.25) = 0.5
    let root = Curve::Root.apply(25, 0, 100);
    assert!((32_760..=32_768).contains(&root), "{root}");
    assert_eq!(Curve::Root.apply(100, 0, 100), ONE);
    assert!(Curve::Cubic.apply(5, 0, 10) < ONE / 8 + 2);
    for n in 6..10 {
        assert_eq!(Curve::from_u32(n).map(|c| c as u32), Some(n));
    }
    assert_eq!(Curve::from_u32(10), None);
}

#[test]
fn combines() {
    let three = [P95, P95, P95];
    let product = combine(Combine::Product, &mut three.clone());
    let geo = combine(Combine::GeometricMean, &mut three.clone());
    // plain product 0.857; compensation lifts it to 0.939; the mean keeps 0.95
    assert_eq!(product, 61528);
    assert!((P95 - 2..=P95).contains(&geo), "{geo}");
    assert_eq!(combine(Combine::Minimum, &mut [H, ONE, 100]), 100);
    assert_eq!(combine(Combine::Average, &mut [0, ONE]), H);
    assert_eq!(combine(Combine::Median, &mut [ONE, 0, H]), H);
    assert_eq!(combine(Combine::Median, &mut [0, 100, 200, ONE]), 150);
    assert_eq!(combine(Combine::Maximum, &mut [0, 100, H]), H);
    assert_eq!(combine(Combine::Maximum, &mut [0, 0]), 0);
    assert_eq!(Combine::from_u32(5), Some(Combine::Maximum));
    // a 0 rules out in product, mean and minimum, not in average and median
    for how in [Combine::Product, Combine::GeometricMean, Combine::Minimum] {
        assert_eq!(combine(how, &mut [0, ONE, ONE]), 0, "{how:?}");
    }
    assert!(combine(Combine::Average, &mut [0, ONE, ONE]) > 0);
    assert_eq!(combine(Combine::Median, &mut [0, ONE, ONE]), ONE);
    assert_eq!(combine(Combine::GeometricMean, &mut []), ONE);
    // geometric mean of 0.25 and 1 is 0.5
    let g = geometric_mean(&[ONE / 4, ONE]);
    assert!((H - 2..=H + 1).contains(&g), "{g}");
}

#[test]
fn pull_softens_and_sharpens() {
    assert_eq!(pull(0, ONE), 0);
    assert_eq!(pull(0, H), ONE - H); // gentle: never below 0.5
    assert_eq!(pull(H, 2 * ONE), 0); // strict: 0 from 0.5 down
    assert_eq!(pull(0, 0), ONE); // off
    assert_eq!(pull(ONE, 5 * ONE), ONE);
}

#[test]
fn multiply_stays_a_true_factor() {
    // Average would let "no ammunition" through; Multiply does not.
    let mut d = Decider::new();
    d.set_combine(Combine::Average);
    let shoot = d.add_option(ONE);
    assert!(d.add_consideration(shoot, Consideration::new(0, Curve::Linear, 0, 10)));
    assert!(d.add_weighted(
        shoot,
        Consideration::new(1, Curve::Step, 1, 0),
        ONE,
        Apply::Multiply,
    ));
    let c = [Candidate::new(shoot, 0)];
    assert!(d.score(c[0], &[10, 1]).unwrap() == ONE);
    assert_eq!(d.score(c[0], &[10, 0]).unwrap(), 0);
    // an option can follow its own combine
    let other = d.add_option(ONE);
    assert!(d.add_consideration(other, Consideration::new(0, Curve::Linear, 0, 10)));
    assert!(d.add_consideration(other, Consideration::new(1, Curve::Linear, 0, 10)));
    assert_eq!(d.score(Candidate::new(other, 0), &[10, 0]).unwrap(), H);
    assert!(d.set_option_combine(other, Some(Combine::Minimum)));
    assert_eq!(d.score(Candidate::new(other, 0), &[10, 0]).unwrap(), 0);
    assert!(!d.set_option_combine(9, None));
}

#[test]
fn rank_and_inertia() {
    let mut d = Decider::new();
    let idle = d.add_option(ONE);
    let flee = d.add_option(ONE / 10);
    assert!(d.add_consideration(flee, Consideration::new(0, Curve::Step, 1, 0)));
    assert!(d.set_rank(flee, 1));
    let cands = [Candidate::new(idle, 0), Candidate::new(flee, 0)];
    let mut s = Vec::new();
    // danger: flee wins although idle scores higher
    let c = d
        .decide(&cands, &[1, 1], 1, Pick::Best, Seed(0), &mut s)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 1);
    // no danger: flee scores 0, idle is chosen
    let c = d
        .decide(&cands, &[0, 0], 1, Pick::Best, Seed(0), &mut s)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 0);

    // inertia: two equal attacks, the current one stays
    let mut d = Decider::new();
    let attack = d.add_option(ONE);
    let cands = [Candidate::new(attack, 1), Candidate::new(attack, 2)];
    d.set_current(Some(cands[1]), ONE / 10);
    let c = d
        .decide(&cands, &[], 0, Pick::Best, Seed(0), &mut s)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 1);
    assert_eq!(s[1], ONE + ONE / 10);
    d.set_current(None, 0);
    let c = d
        .decide(&cands, &[], 0, Pick::Best, Seed(0), &mut s)
        .unwrap()
        .unwrap();
    assert_eq!(c.candidate, 0);
}

#[test]
fn memory_cooldown_and_dislike() {
    let mut d = Decider::new();
    let strike = d.add_option(ONE);
    let other = d.add_option(ONE / 2);
    // soft dislike: the longer ago, the better (full again after 10)
    assert!(d.add_consideration(
        strike,
        Consideration::new(INPUT_SINCE_PAIR, Curve::Linear, 0, 10),
    ));
    let cands = [
        Candidate::new(strike, 1),
        Candidate::new(strike, 2),
        Candidate::new(other, 0),
    ];
    let mut s = Vec::new();
    d.set_now(Tick(100));
    // never done: full score, the first target
    assert_eq!(
        d.decide(&cands, &[], 0, Pick::Best, Seed(0), &mut s)
            .unwrap()
            .unwrap()
            .candidate,
        0
    );
    d.record(Tick(100), cands[0]);
    d.set_now(Tick(102));
    // target 1 was struck 2 ago: target 2 is preferred now
    assert_eq!(
        d.decide(&cands, &[], 0, Pick::Best, Seed(0), &mut s)
            .unwrap()
            .unwrap()
            .candidate,
        1
    );
    assert_eq!(d.since(strike, None), Some(2));
    assert_eq!(d.since(strike, Some(2)), None);

    // hard cooldown: 3 ticks after any strike nothing but the other option
    assert!(d.set_cooldown(strike, 3));
    assert_eq!(
        d.decide(&cands, &[], 0, Pick::Best, Seed(0), &mut s)
            .unwrap()
            .unwrap()
            .candidate,
        2
    );
    d.set_now(Tick(103));
    assert_eq!(
        d.decide(&cands, &[], 0, Pick::Best, Seed(0), &mut s)
            .unwrap()
            .unwrap()
            .candidate,
        1
    );
    assert!(!d.set_cooldown(9, 1));

    // counting within a window
    d.record(Tick(103), cands[1]);
    d.record(Tick(104), cands[1]);
    d.set_now(Tick(105));
    assert_eq!(d.count(strike, None), 3);
    d.set_window(3);
    assert_eq!(d.count(strike, None), 2);
    assert_eq!(d.count(strike, Some(1)), 0);
    d.forget();
    assert_eq!(d.count(strike, None), 0);
    for i in 0..300 {
        d.record(Tick(i), cands[2]);
    }
    d.set_window(0);
    d.set_now(Tick(300));
    assert_eq!(d.count(other, None), MEMORY_LIMIT as u32);
}

/// "Near the squad and (has a gun or can pick one up)": input 0 the squad, inputs 1 and 2
/// the two reasons, each a step at 1.
fn grouped(apply: Apply) -> Decider {
    let mut d = Decider::new();
    let o = d.add_option(ONE);
    assert!(d.add_consideration(o, Consideration::new(0, Curve::Inverse, 0, 8)));
    for input in [1, 2] {
        assert!(d.add_weighted(o, Consideration::new(input, Curve::Step, 1, 1), ONE, apply));
    }
    d
}

#[test]
fn a_group_is_an_or_inside_an_option() {
    let c = Candidate::new(0, 0);
    for apply in [Apply::Max(0), Apply::Or(3)] {
        let d = grouped(apply);
        // The squad factor is 1; the group stands for one factor.
        assert_eq!(
            d.score(c, &[0, 1, 0]).unwrap(),
            ONE,
            "{apply:?}: one reason"
        );
        assert_eq!(d.score(c, &[0, 0, 1]).unwrap(), ONE, "{apply:?}: the other");
        assert_eq!(d.score(c, &[0, 0, 0]).unwrap(), 0, "{apply:?}: no reason");
        // Far from the squad: the squad factor rules out, whatever the reasons.
        assert_eq!(d.score(c, &[8, 1, 1]).unwrap(), 0, "{apply:?}");
    }
    // Two half reasons: max keeps 0.5, or adds up to 0.75. With the squad factor 1 and
    // the product's compensation for two factors: 0.5 -> 0.625, 0.75 -> 0.84375.
    let mut d = Decider::new();
    let o = d.add_option(ONE);
    let half = Consideration::new(0, Curve::Linear, 0, 2);
    assert!(d.add_consideration(o, Consideration::new(1, Curve::Step, 0, 0)));
    assert!(d.add_weighted(o, half, ONE, Apply::Max(1)));
    assert!(d.add_weighted(o, half, ONE, Apply::Max(1)));
    assert!(d.add_weighted(o, half, ONE, Apply::Or(1)));
    assert!(d.add_weighted(o, half, ONE, Apply::Or(1)));
    let mut values = vec![ONE, ONE / 2, ONE - mul(ONE - ONE / 2, ONE - ONE / 2)];
    let want = combine(Combine::Product, &mut values);
    assert_eq!(
        d.score(c, &[1, 0]).unwrap(),
        want,
        "three factors: squad, max, or"
    );
}

#[test]
fn apply_numbers_round_trip() {
    for a in [
        Apply::Combine,
        Apply::Multiply,
        Apply::Max(0),
        Apply::Max(255),
        Apply::Or(7),
    ] {
        assert_eq!(Apply::from_u32(a.to_u32()), Some(a));
    }
    assert_eq!(Apply::from_u32(2), None);
    assert_eq!(Apply::from_u32(0x300), None);
    assert_eq!(Apply::from_u32(0x105), Some(Apply::Max(5)));
}

#[test]
fn a_decision_says_when_the_action_before_ends() {
    // Option 0 on target 1 or 2 by input 0; option 1 by input 1.
    let mut d = Decider::new();
    for (option, input) in [(0u32, 0u32), (1, 1)] {
        assert_eq!(d.add_option(ONE), option);
        assert!(d.add_consideration(option, Consideration::new(input, Curve::Linear, 0, 100)));
    }
    let cands = [
        Candidate::new(0, 1),
        Candidate::new(0, 2),
        Candidate::new(1, 0),
    ];
    let mut scores = Vec::new();
    let mut run = |d: &mut Decider, rows: [i32; 6]| {
        let mut log = knorke_observe::Collector::new(64, knorke_observe::Overflow::DropNewest);
        let r = d
            .decide_detailed(&cands, &rows, 2, Pick::Best, Seed(0), &mut scores, &mut log)
            .unwrap();
        let changed: Vec<_> = log
            .records()
            .map(|r| r.event)
            .filter(|e| matches!(e, DecideTrace::Changed { .. }))
            .collect();
        (r, changed)
    };
    // Nothing before: started, no Changed record.
    let (r, changed) = run(&mut d, [60, 10, 50, 10, 0, 30]);
    assert_eq!(r.change, Change::Started);
    assert_eq!(r.choice.map(|c| c.candidate), Some(0));
    assert_eq!(
        r.runner_up,
        Some(Choice {
            candidate: 1,
            score: Curve::Linear.apply(50, 0, 100)
        })
    );
    assert!(changed.is_empty());
    // Same again: kept.
    d.set_current(Some(cands[0]), 0);
    assert_eq!(run(&mut d, [60, 10, 50, 10, 0, 30]).0.change, Change::Kept);
    // The same option on the other target: the action before ends, also in the trace.
    let (r, changed) = run(&mut d, [40, 10, 70, 10, 0, 30]);
    assert_eq!(r.change, Change::OtherTarget);
    assert!(r.change.ended());
    assert_eq!(r.previous, Some(cands[0]));
    assert_eq!(
        changed,
        [DecideTrace::Changed {
            change: Change::OtherTarget,
            previous: cands[0],
            chosen: Some(1),
            runner_up: r.runner_up,
            rank: 0,
        }]
    );
    // Another option.
    assert_eq!(
        run(&mut d, [10, 10, 10, 10, 0, 90]).0.change,
        Change::OtherOption
    );
    // Every score 0: stopped.
    let (r, changed) = run(&mut d, [0, 0, 0, 0, 0, 0]);
    assert_eq!(
        (r.change, r.choice, r.runner_up),
        (Change::Stopped, None, None)
    );
    assert_eq!(changed.len(), 1);
    // The action before need not be a candidate any more: its end is still seen.
    d.set_current(Some(Candidate::new(0, 9)), 0);
    assert_eq!(
        run(&mut d, [60, 10, 50, 10, 0, 30]).0.change,
        Change::OtherTarget
    );
    d.set_current(None, 0);
    assert_eq!(run(&mut d, [0; 6]).0.change, Change::Idle);
    for (n, c) in [
        Change::Idle,
        Change::Kept,
        Change::Started,
        Change::OtherOption,
        Change::OtherTarget,
        Change::Stopped,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(c.to_u32(), n as u32);
    }
}

#[test]
fn the_runner_up_comes_from_the_winners_rank() {
    let mut d = Decider::new();
    let low = d.add_option(ONE);
    let high = d.add_option(ONE / 2);
    assert!(d.set_rank(high, 1));
    let cands = [
        Candidate::new(low, 0),
        Candidate::new(high, 1),
        Candidate::new(high, 2),
    ];
    let mut scores = Vec::new();
    let r = d
        .decide_detailed(
            &cands,
            &[],
            0,
            Pick::Best,
            Seed(0),
            &mut scores,
            &mut knorke_observe::NoopSink,
        )
        .unwrap();
    assert_eq!(r.rank, 1);
    assert_eq!(
        r.choice.map(|c| c.candidate),
        Some(1),
        "equal: smaller index"
    );
    assert_eq!(
        r.runner_up,
        Some(Choice {
            candidate: 2,
            score: ONE / 2
        }),
        "the low rank scores more but did not take part"
    );
}
