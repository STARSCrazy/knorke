// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/interval.rs.
use knorke_types::Tick;
/// A timer for "every N ticks". Never started counts as due.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Interval {
    /// When it was last marked.
    pub last: Tick,
    /// 0 until the first [`Interval::mark`].
    pub started: u8,
}

impl Interval {
    /// True if never marked, or at least `every` has passed since the mark.
    pub fn due(&self, now: Tick, every: u32) -> bool {
        self.started == 0 || now.age(self.last) >= u64::from(every)
    }

    /// Records that it ran at `now`.
    pub fn mark(&mut self, now: Tick) {
        self.last = now;
        self.started = 1;
    }

    /// Back to never started.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// A plain value; every bit pattern is a valid interval.
// Field order pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Interval { last, started };
}
