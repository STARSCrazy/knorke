//! [`CONTAGION`] fires on broken memories; inspection lists the fields. (That it holds on
//! real runs is shown by `tests::invariants`.)

use super::*;
use crate::percept::PerceptKind;
use crate::tests::invariants::{assert_has, names, run};
use knorke_types::Tick;

const ATTACK: u32 = 1;
const FLEE: u32 = 2;

/// A memory of owner 1 that saw ally 7 attack at tick 3 and ally 8 flee at tick 4.
fn memory() -> Contagion {
    let config = ContagionConfig::new(Grid::Square)
        .with_deed(DeedRule {
            bits: ATTACK,
            window: 5,
        })
        .with_deed(DeedRule {
            bits: FLEE,
            window: 10,
        });
    let mut m = Contagion::new(config, 3, 1);
    let seen = |subject, cues, at| Percept {
        observer: 1,
        subject,
        sense: Sense::Sight,
        event: PerceptKind::Seen,
        stage: 2,
        point: [256 * subject as i32, 0, 0],
        cell: [subject as i32, 0, 0],
        placed: true,
        cues,
        disguised: false,
        clarity: 256,
        margin: 0,
        arrive_at: Tick(0),
        at,
    };
    m.learn(&[seen(7, ATTACK, Tick(3))], Tick(3), |_, _| true);
    m.learn(&[seen(8, FLEE, Tick(4))], Tick(4), |_, _| true);
    m
}

fn check(m: &Contagion, v: &mut Violations<'_>) {
    check_contagion(m, Tick(4), v);
}

#[test]
fn contagion_fires_on_broken_memories() {
    let ok = memory();
    assert_eq!(ok.len(), 2);
    assert!(run(&ok, CONTAGION, check).is_empty());

    let broken = |f: fn(&mut Contagion)| {
        let mut m = ok.clone();
        f(&mut m);
        run(&m, CONTAGION, check)
    };
    let found = broken(|m| m.slots[1].ally = 7);
    assert_has(&found, &CONTAGION, "ally 7 is remembered in slots 0 and 1");
    let found = broken(|m| m.slots[0].last_seen = Tick(9));
    assert_has(&found, &CONTAGION, "after now t4");
    let found = broken(|m| m.slots[0].live |= 1 << 5);
    assert_has(&found, &CONTAGION, "not in use");
    let found = broken(|m| m.slots[0].bits = FLEE);
    assert_has(
        &found,
        &CONTAGION,
        "runs deed 0 but its sighting showed none",
    );
    let found = broken(|m| m.slots[1].onset[1] = Tick(5));
    assert_has(&found, &CONTAGION, "started deed 1 at t5");
    // a freed slot is not checked
    let found = broken(|m| {
        m.slots[0].used = false;
        m.slots[0].last_seen = Tick(99);
    });
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn inspect_lists_owner_and_allies() {
    let m = memory();
    assert_eq!(
        names(&m),
        ["owner", "capacity", "remembered", "deeds", "allies"]
    );
}
