//! A blow in the playground is felt, and it wears off.

use knorke_range::nerves::Nerves;
use knorke_range::play::{Play, Strike, Wish};
use knorke_replay::Simulation;
use knorke_touch::data::Region;
use knorke_touch::{Feel, Person};
use knorke_types::Tick;

/// What it feels in ten seconds, one after the other, and where it was hit.
fn felt(strike: Strike) -> (Vec<Feel>, Option<Region>) {
    let mut play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    let (mut feels, mut region) = (Vec::new(), None);
    for t in 0..600 {
        let strike = if t == 10 { strike } else { Strike::None };
        let wish = Wish {
            strike,
            ..Wish::default()
        };
        play.step(Tick(t), &[wish]);
        let r = nerves.step(&play.figure);
        region = region.or(r.region);
        if feels.last() != Some(&r.feel) {
            feels.push(r.feel);
        }
    }
    (feels, region)
}

#[test]
fn a_fist_hurts_then_annoys_then_it_settles() {
    let (feels, region) = felt(Strike::Fist);
    assert_eq!(
        feels,
        [
            Feel::Idle,
            Feel::Hurt,
            Feel::Uneasy,
            Feel::Settling,
            Feel::Idle
        ],
        "{region:?}"
    );
    assert!(region.is_some());
}

#[test]
fn without_a_blow_nothing_is_felt() {
    assert_eq!(felt(Strike::None), (vec![Feel::Idle], None));
}
