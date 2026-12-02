//! Contract: a warmed-up `Decider` allocates nothing per decision, also with groups of
//! considerations (`Apply::Max`, `Apply::Or`), the action before (`set_current`), the
//! detailed result (`decide_detailed`) and a trace; nor do the leash (`middle`, `leash`), the
//! meeting point (`Rendezvous`) and `Components::may_reach` (ADR 0006: steady-state paths do
//! not allocate). Own test binary with a single test, so the process-wide allocation counter
//! is not disturbed by other tests.

use knorke_ai::memory::{Metric, Rendezvous, leash, middle};
use knorke_ai::{Apply, Candidate, Consideration, Curve, Decider, ONE, Pick};
use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_navigation::components::Components;
use knorke_navigation::grid::{Cell, DenseGrid, GridRules, Preset};
use knorke_navigation::topology::Topology;
use knorke_observe::CallbackSink;
use knorke_types::{Seed, Tick};

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn decisions_leash_rendezvous_and_components_allocate_nothing() {
    let mut d = Decider::new();
    for option in 0..3 {
        d.add_option(ONE);
        let c = Consideration::new(option, Curve::Linear, 0, 100);
        assert!(d.add_consideration(option, c));
        for (input, apply) in [(3, Apply::Max(0)), (4, Apply::Max(0)), (3, Apply::Or(1))] {
            let c = Consideration::new(input, Curve::Inverse, 0, 100);
            assert!(d.add_weighted(option, c, ONE, apply));
        }
    }
    let candidates: Vec<Candidate> = (0..12).map(|i| Candidate::new(i % 3, i)).collect();
    let rows: Vec<i32> = (0..12 * 5).map(|i| (i * 37) % 101).collect();
    let mut scores = Vec::new();
    let mut seen = 0u64;
    let decide = |d: &mut Decider, t: u64, scores: &mut Vec<u32>, seen: &mut u64| {
        let mut sink = CallbackSink(|_| *seen += 1);
        let r = d
            .decide_detailed(
                &candidates,
                &rows,
                5,
                Pick::Weighted { top: 3 },
                Seed(t),
                scores,
                &mut sink,
            )
            .unwrap();
        d.set_current(r.choice.map(|c| candidates[c.candidate]), ONE / 10);
        r.change.ended()
    };
    decide(&mut d, 0, &mut scores, &mut seen);

    let mut map = DenseGrid::new(32, 32);
    let mut parts = Components::new(32, 32, 1).unwrap();
    parts.build(
        Topology::Square(GridRules::preset(Preset::Octile)),
        &mut map,
    );
    let places = [[0, 0, 0], [8, 4, 0], [3, -2, 0], [5, 5, 1]];
    let mut rendezvous = Rendezvous::default();

    let before = allocations();
    let mut ended = 0;
    let mut sum = 0i64;
    for t in 1..2000u64 {
        ended += u32::from(decide(&mut d, t, &mut scores, &mut seen));
        let m = middle(places.iter().copied()).unwrap();
        sum += i64::from(leash(Metric::Euclid, m, places[(t % 4) as usize], 6));
        if t % 50 == 1 {
            rendezvous.begin(0b1111, 20);
        }
        rendezvous.arrive((t % 7) as u32, Tick(t));
        sum += i64::from(rendezvous.check(Tick(t)).is_some());
        let (x, y) = ((t % 32) as i32, ((t * 7) % 32) as i32);
        sum += i64::from(parts.may_reach(Cell::new(0, 0, 0), Cell::new(x, y, -1)));
    }
    parts.build(
        Topology::Square(GridRules::preset(Preset::Octile)),
        &mut map,
    );
    assert_eq!(allocations() - before, 0, "steady state allocated");
    assert!(ended > 0 && seen > 0 && sum > 0);
}
