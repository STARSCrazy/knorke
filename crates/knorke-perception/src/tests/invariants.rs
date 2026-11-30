//! The invariants (ADR 0010) hold on every state `look`, `hear` and `learn` produce over a
//! long, varied run and fire on broken states; inspection (ADR 0007) lists the fields.

use super::*;
use knorke_observe::{Inspect, Invariants, Value, Violations, Visitor};
use knorke_types::{Diagnostic, DiagnosticCode, Seed, Tick};

/// Runs one invariant on `state` through [`Invariants`] and returns what it found.
pub(crate) fn run<W: 'static>(
    state: &W,
    code: DiagnosticCode,
    check: impl Fn(&W, &mut Violations<'_>) + Send + Sync + 'static,
) -> Vec<Diagnostic> {
    let mut inv = Invariants::<W>::new().with_limit(64);
    inv.add(code, 1, move |w, _, v| check(w, v));
    let mut found = Vec::new();
    inv.run(state, Tick(1), &mut found);
    found
}

/// `found` holds a diagnostic with `code` whose message contains `text`.
#[track_caller]
pub(crate) fn assert_has(found: &[Diagnostic], code: &DiagnosticCode, text: &str) {
    assert!(
        found
            .iter()
            .any(|d| &d.code == code && d.message.contains(text)),
        "expected {code} with {text:?}, got {found:#?}"
    );
}

/// Collects the names of the top-level fields.
#[derive(Default)]
struct Names {
    depth: usize,
    names: Vec<String>,
}

impl Visitor for Names {
    fn value(&mut self, name: &str, _: Value<'_>) {
        if self.depth == 0 {
            self.names.push(name.into());
        }
    }
    fn begin_object(&mut self, name: &str) {
        if self.depth == 0 {
            self.names.push(name.into());
        }
        self.depth += 1;
    }
    fn begin_list(&mut self, name: &str) {
        self.begin_object(name);
    }
    fn end(&mut self) {
        self.depth -= 1;
    }
}

/// The top-level field names `state` describes.
pub(crate) fn names(state: &dyn Inspect) -> Vec<String> {
    let mut v = Names::default();
    state.inspect(&mut v);
    assert_eq!(v.depth, 0, "every object and list is closed");
    v.names
}

/// Small deterministic random numbers.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as u32) % n
    }
}

/// What the stress run checks: every pair of one observer and the observer's memory.
struct Scene {
    observer: u32,
    profile: SenseProfile,
    aware: Vec<Awareness>,
    memory: Contagion,
    now: Tick,
}

fn check_scene(s: &Scene, v: &mut Violations<'_>) {
    for (i, a) in s.aware.iter().enumerate() {
        check_awareness(s.observer, i as u32, a, &s.profile, s.now, v);
    }
}

#[test]
fn awareness_and_contagion_hold_over_a_long_run() {
    const ATTACK: u32 = 1;
    const FLEE: u32 = 2;
    let world = square();
    let mut rng = Rng(3);
    for variant in 0..4u32 {
        let base = match variant {
            0 => SenseProfile::human(S),
            1 => SenseProfile::guard(S).with_scanner(4 * S),
            2 => SenseProfile::watcher(S).with_hearing(0, 256),
            _ => SenseProfile {
                hysteresis: 200,
                ..SenseProfile::human(S).with_cue(CueRule {
                    bits: ATTACK,
                    gain: 512,
                    instant: 2,
                    min_clarity: 0,
                    range: 0,
                })
            },
        };
        let profile = base.with_hearing(0, 256);
        let mut e = eye(&profile);
        e.disguise.see_through = (variant == 3).then_some(SeeThrough {
            near: S,
            rate: 64,
            at: 300,
        });
        let mut targets: Vec<Target> = (0..12)
            .map(|i| Target {
                id: 100 + i,
                disguise: if i % 4 == 0 { 128 } else { 0 },
                ..person(at(1 + rng.below(10) as i32, rng.below(9) as i32 - 4))
            })
            .collect();
        let config = ContagionConfig::new(Grid::Square)
            .with_deed(DeedRule {
                bits: ATTACK,
                window: 5,
            })
            .with_deed(DeedRule {
                bits: FLEE,
                window: 12,
            });
        let mut scene = Scene {
            observer: e.id,
            profile,
            aware: vec![Awareness::default(); targets.len()],
            memory: Contagion::new(config, 4, e.id),
            now: Tick(0),
        };
        let mut attention = Attention::default();
        let budget = Budget {
            checks: 3,
            keep: 2,
            instant_cap: 2,
        };
        let mut out = Vec::new();
        for n in 1..400u64 {
            let now = Tick(n);
            scene.now = now;
            for t in &mut targets {
                // walk, and now and then start or stop a deed
                t.point[0] = (t.point[0] + rng.below(3) as i32 * 64 - 64).clamp(0, 14 * S);
                t.point[1] = (t.point[1] + rng.below(3) as i32 * 64 - 64).clamp(-6 * S, 6 * S);
                if rng.below(20) == 0 {
                    t.cues = rng.below(4);
                }
            }
            out.clear();
            look(
                &world,
                &mut OpenAir,
                now,
                &e,
                &targets,
                &mut scene.aware,
                &mut attention,
                budget,
                &mut out,
            );
            if rng.below(5) == 0 {
                let i = rng.below(targets.len() as u32) as usize;
                let s = Stimulus {
                    id: n as u32,
                    source: targets[i].id,
                    kind: 1,
                    point: targets[i].point,
                    loudness: 8 * S,
                    channel: 0,
                    disguise: targets[i].disguise,
                    at: now,
                };
                hear(
                    &world,
                    &mut OpenAir,
                    now,
                    &e,
                    &s,
                    None,
                    Some(&mut scene.aware[i]),
                    &mut out,
                    Seed(7),
                );
            }
            scene
                .memory
                .learn(&out, now, |subject, _| subject % 3 != 0 || n % 50 < 25);
            let found = run(&scene, AWARENESS, check_scene);
            assert!(
                found.is_empty(),
                "variant {variant}, tick {now}: {found:#?}"
            );
            let found = run(&scene, CONTAGION, |s: &Scene, v| {
                check_contagion(&s.memory, s.now, v)
            });
            assert!(
                found.is_empty(),
                "variant {variant}, tick {now}: {found:#?}"
            );
        }
        assert!(
            scene.aware.iter().any(|a| a.stage() == 2),
            "variant {variant}: someone was recognised"
        );
        assert!(
            !scene.memory.is_empty(),
            "variant {variant}: allies were learned"
        );
    }
}

/// One pair checked with `profile` at `now`.
struct Pair {
    aware: Awareness,
    profile: SenseProfile,
    now: Tick,
}

fn check_pair(p: &Pair, v: &mut Violations<'_>) {
    check_awareness(1, 7, &p.aware, &p.profile, p.now, v);
}

#[test]
fn awareness_fires_on_broken_states() {
    let profile = SenseProfile::human(S);
    let e = eye(&profile);
    let mut aware = Awareness::default();
    for now in 1..=20 {
        check(Tick(now), &e, &person(at(2, 0)), &mut aware);
    }
    assert_eq!(aware.stage(), 2);
    let ok = Pair {
        aware,
        profile,
        now: Tick(20),
    };
    assert!(run(&ok, AWARENESS, check_pair).is_empty());

    let broken = |f: fn(&mut Pair)| {
        let mut p = Pair { ..ok };
        f(&mut p);
        run(&p, AWARENESS, check_pair)
    };
    let found = broken(|p| p.aware.counter = p.profile.max + 1);
    assert_has(&found, &AWARENESS, "above the profile's max");
    assert_has(&found, &AWARENESS, "observer 1 target 7");
    let found = broken(|p| p.aware.pending = 1);
    assert_has(&found, &AWARENESS, "stage <= waiting");
    let found = broken(|p| p.aware.stage = 3);
    assert_has(&found, &AWARENESS, "stage <= waiting");
    let found = broken(|p| p.aware.flags |= 4);
    assert_has(&found, &AWARENESS, "unknown flags");
    let found = broken(|p| p.now = Tick(10));
    assert_has(&found, &AWARENESS, "last check t20 lies after now t10");
    let found = broken(|p| p.aware.last = Tick(19));
    assert_has(&found, &AWARENESS, "after the last check");
}

#[test]
fn inspect_lists_awareness_and_attention() {
    assert_eq!(
        names(&Awareness::default()),
        [
            "stage",
            "pending",
            "pending_since",
            "counter",
            "doubt",
            "in_view",
            "seen_through",
            "last",
            "last_seen",
            "cues",
        ]
    );
    assert_eq!(names(&Attention::default()), ["cursor"]);
}
