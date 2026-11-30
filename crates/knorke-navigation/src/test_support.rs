//! Helpers of the invariant and inspection tests (ADR 0007, ADR 0010).

use knorke_observe::{Inspect, Invariants, Value, Violations, Visitor};
use knorke_types::{Diagnostic, DiagnosticCode, Tick};

use crate::grid::{Cell, DenseGrid};

/// Small deterministic random numbers for test maps.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn below(&mut self, n: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as u32) % n
    }

    /// A cell of a 24 x 24 map.
    pub(crate) fn cell(&mut self) -> Cell {
        Cell::new(self.below(24) as i32, self.below(24) as i32, 0)
    }
}

/// A 24 x 24 map: a fifth blocked, some cells dearer.
pub(crate) fn random_grid(rng: &mut Rng) -> DenseGrid {
    let mut g = DenseGrid::new(24, 24);
    for y in 0..24 {
        for x in 0..24 {
            match rng.below(10) {
                0..=1 => g.set(x, y, DenseGrid::BLOCKED),
                2..=4 => g.set(x, y, rng.below(4) * 7),
                _ => {}
            }
        }
    }
    g
}

/// A check as the tests pass it.
pub(crate) type Check<W> = fn(&W, &mut Violations<'_>);

/// Runs one invariant on `state` through [`Invariants`] and returns what it found.
pub(crate) fn run<W: 'static>(state: &W, code: DiagnosticCode, check: Check<W>) -> Vec<Diagnostic> {
    let mut inv = Invariants::<W>::new().with_limit(16);
    inv.add(code, 1, move |w, _, v| check(w, v));
    let mut found = Vec::new();
    inv.run(state, Tick(1), &mut found);
    found
}

#[track_caller]
pub(crate) fn assert_clean<W: 'static>(state: &W, code: DiagnosticCode, check: Check<W>) {
    let found = run(state, code, check);
    assert!(found.is_empty(), "{found:#?}");
}

#[track_caller]
pub(crate) fn assert_fires<W: 'static>(
    state: &W,
    code: DiagnosticCode,
    check: Check<W>,
    text: &str,
) {
    let found = run(state, code.clone(), check);
    assert!(
        found
            .iter()
            .any(|d| d.code == code && d.message.contains(text)),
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
