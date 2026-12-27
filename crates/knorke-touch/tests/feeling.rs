//! What somebody does when touched, through the interface for games.

use knorke_touch::data::Region;
use knorke_touch::state::ClimaxPhase;
use knorke_touch::{Feel, Feeling, Params, Person, Reaction, Touch};
use knorke_types::{Reader, Seed, SnapshotBuf, restore};

const DT: f64 = 1.0 / 60.0;

fn run(f: &mut Feeling, touches: &[Touch], seconds: f64) -> Reaction {
    let mut last = f.step(touches, DT).unwrap();
    for _ in 1..(seconds / DT) as u32 {
        last = f.step(touches, DT).unwrap();
    }
    last
}

fn of(p: Person) -> Feeling {
    Feeling::new(p, Seed(41))
}

fn stroke(region: Region) -> Touch {
    Touch {
        speed: 3.0,
        ..Touch::hand(region)
    }
}

fn tickle(region: Region) -> Touch {
    Touch {
        force: 0.8,
        area: 2.0,
        speed: 18.0,
        rhythm: 4.0,
        expected: 0.3,
        ..Touch::hand(region)
    }
}

#[test]
fn untouched_it_is_idle() {
    let r = run(&mut of(Person::relaxed()), &[], 5.0);
    assert_eq!((r.feel, r.region), (Feel::Idle, None));
    assert_eq!((r.arousal, r.spent), (0.0, 0.0));
}

#[test]
fn a_calm_hand_on_the_arm_contents_it_and_it_settles_afterwards() {
    let mut f = of(Person::relaxed());
    let r = run(&mut f, &[stroke(Region::Forearm)], 6.0);
    assert_eq!(r.feel, Feel::Content);
    assert!(r.valence > 0.12, "{}", r.valence);
    assert_eq!(run(&mut f, &[], 1.0).feel, Feel::Settling);
    assert_eq!(run(&mut f, &[], 30.0).feel, Feel::Idle);
}

#[test]
fn a_blow_hurts_at_once_and_leaves_it_on_its_guard() {
    let mut f = of(Person::relaxed());
    let push = f.step(&[Touch::blow(Region::Chest, 10.0)], DT).unwrap();
    assert_eq!(push.feel, Feel::Uneasy);
    let punch = Touch::blow(Region::Chest, 40.0);
    let r = f.step(&[punch], DT).unwrap();
    assert_eq!(r.feel, Feel::Hurt);
    let r = run(&mut f, &[punch], 0.3);
    assert!(r.guard > 0.3 && r.withdraw > 0.4, "{r:?}");
}

#[test]
fn it_matters_who_is_touched() {
    let touch = [stroke(Region::Neck)];
    let relaxed = run(&mut of(Person::relaxed()), &touch, 2.0);
    let cautious = run(&mut of(Person::cautious()), &touch, 2.0);
    assert_ne!(relaxed.feel, Feel::Uneasy);
    assert_eq!(cautious.feel, Feel::Uneasy);
    assert!(cautious.stress > relaxed.stress);
}

#[test]
fn tickling_is_funny_until_it_is_too_much() {
    let mut f = of(Person::ticklish());
    let touch = [tickle(Region::Abdomen)];
    assert_eq!(run(&mut f, &touch, 1.5).feel, Feel::Ticklish);
    let worn = (0..60).any(|_| run(&mut f, &touch, 1.0).feel == Feel::Overwhelmed);
    assert!(worn);
}

#[test]
fn places_act_together() {
    let one = run(&mut of(Person::relaxed()), &[stroke(Region::Forearm)], 5.0);
    let hurt = Touch {
        area: 2.0,
        ..Touch::blow(Region::Shin, 30.0)
    };
    let both = run(
        &mut of(Person::relaxed()),
        &[stroke(Region::Forearm), hurt],
        5.0,
    );
    assert_eq!(both.region, Some(Region::Shin));
    assert!(both.valence < one.valence);
}

/// The whole course is there as numbers: without a touch, from what it imagines.
#[test]
fn arousal_builds_up_peaks_and_fades_only_where_the_scene_asks_for_it() {
    let mut p = Person::relaxed();
    p.more = Params {
        fantasy_stimulus: Some(1.0),
        visual_stimulus: Some(1.0),
        audio_stimulus: Some(1.0),
        mental_preference: Some(1.0),
        visual_preference: Some(1.0),
        audio_preference: Some(1.0),
        sexual_context: Some(1.0),
        receptivity: Some(1.0),
        inhibition: Some(0.0),
        orgasm_enabled: Some(true),
        mental_orgasm_enabled: Some(true),
        orgasm_threshold: Some(0.5),
        orgasm_build_seconds: Some(30.0),
        variability: Some(0.0),
        ..Params::default()
    };
    let mut f = of(p);
    let early = run(&mut f, &[], 5.0).arousal;
    let mut seen = Vec::new();
    let mut top = 0.0_f64;
    for _ in 0..600 {
        let r = run(&mut f, &[], 1.0);
        top = if r.arousal > top { r.arousal } else { top };
        if seen.last() != Some(&r.climax) {
            seen.push(r.climax);
        }
    }
    assert!(top > early && early > 0.0);
    assert!(
        seen.starts_with(&[
            ClimaxPhase::Building,
            ClimaxPhase::Orgasm,
            ClimaxPhase::Recovery
        ]),
        "{seen:?}"
    );
    f.person.more = Params::default();
    assert!(run(&mut f, &[], 300.0).arousal < 0.1 * top);
}

#[test]
fn a_wrong_touch_changes_nothing() {
    let mut f = of(Person::relaxed());
    run(&mut f, &[stroke(Region::Forearm)], 1.0);
    let before = f.clone();
    let wrong = Touch {
        force: f64::NAN,
        ..Touch::hand(Region::Back)
    };
    assert!(f.step(&[wrong], DT).is_err());
    assert!(f.step(&[], 0.5).is_err());
    assert_eq!(f, before);
}

#[test]
fn a_snapshot_goes_on_the_same() {
    let mut a = of(Person::cautious());
    run(&mut a, &[tickle(Region::Sole), stroke(Region::Back)], 3.0);
    let mut buf = SnapshotBuf::new();
    buf.save(&a);
    let mut b = of(Person::cautious());
    restore(&mut Reader::new(buf.bytes()), &mut b).unwrap();
    assert_eq!(a, b);
    for _ in 0..200 {
        let [x, y] = [&mut a, &mut b].map(|f| f.step(&[stroke(Region::Back)], DT).unwrap());
        assert_eq!((x.feel, x.valence.to_bits()), (y.feel, y.valence.to_bits()));
    }
    assert_eq!(a, b);
}
