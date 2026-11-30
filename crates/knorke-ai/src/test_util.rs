//! Snapshot, inspection and invariant helpers shared by the crate's tests.
use knorke_observe::{Inspect, Invariants, Value, Violations, Visitor};
use knorke_types::{
    Diagnostic, DiagnosticCode, Reader, SnapshotError, SnapshotValue, Tick, Writer,
};

/// The snapshot bytes of `v`.
pub(crate) fn save<T: SnapshotValue>(v: &T) -> Vec<u8> {
    let mut out = Vec::new();
    Writer::new(&mut out).put(v);
    out
}

/// Restores `bytes` into `v` in place; the whole snapshot must be read.
pub(crate) fn load_into<T: SnapshotValue>(v: &mut T, bytes: &[u8]) -> Result<(), SnapshotError> {
    let mut r = Reader::new(bytes);
    v.get_into(&mut r)?;
    assert_eq!(r.remaining(), 0, "the whole snapshot is read");
    Ok(())
}

/// The top-level value, object and list names `x` reports to a visitor, in order.
pub(crate) fn field_names(x: &impl Inspect) -> Vec<String> {
    struct Names {
        depth: usize,
        names: Vec<String>,
    }
    impl Visitor for Names {
        fn value(&mut self, name: &str, _: Value<'_>) {
            if self.depth == 0 {
                self.names.push(name.to_string());
            }
        }
        fn begin_object(&mut self, name: &str) {
            self.begin_list(name);
        }
        fn begin_list(&mut self, name: &str) {
            if self.depth == 0 {
                self.names.push(name.to_string());
            }
            self.depth += 1;
        }
        fn end(&mut self) {
            self.depth -= 1;
        }
    }
    let mut v = Names {
        depth: 0,
        names: Vec::new(),
    };
    x.inspect(&mut v);
    assert_eq!(v.depth, 0, "every object and list is closed");
    v.names
}

/// Runs one invariant over `world` the way a host does ([`Invariants`]) and returns what
/// it reported (every diagnostic carries `code`).
pub(crate) fn run_check<W: 'static>(
    world: &W,
    code: DiagnosticCode,
    check: impl Fn(&W, &mut Violations<'_>) + Send + Sync + 'static,
) -> Vec<Diagnostic> {
    run_check_at(world, Tick(0), code, move |w, _, v| check(w, v))
}

/// [`run_check`] for a check that compares stored times with the tick `now` the host runs
/// it at.
pub(crate) fn run_check_at<W: 'static>(
    world: &W,
    now: Tick,
    code: DiagnosticCode,
    check: impl Fn(&W, Tick, &mut Violations<'_>) + Send + Sync + 'static,
) -> Vec<Diagnostic> {
    let mut inv = Invariants::<W>::new();
    inv.add(code.clone(), 1, check);
    let mut found: Vec<Diagnostic> = Vec::new();
    inv.run(world, now, &mut found);
    assert!(found.iter().all(|d| d.code == code), "{found:?}");
    found
}
