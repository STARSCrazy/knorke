use knorke_types::Tick;

/// Repeated events about one subject (losing a target, failing at a door): how many
/// came in a row, each less than a window after the one before. An event about
/// another subject, or after a longer gap, starts the count again at 1.
///
/// One value per character; "give up after `n` in a row" is the caller's
/// comparison of [`Streak::note`]'s result with `n`, followed by
/// [`Streak::reset`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Streak {
    /// The subject of the events counted (an id of the game).
    pub subject: u32,
    /// Events in a row; 0 = none.
    pub count: u32,
    /// Time of the last event.
    pub last: Tick,
}

impl Streak {
    /// True if the streak is about `subject` and its last event is less than
    /// `window` ago ("lost him lately").
    pub fn recent(&self, subject: u32, now: Tick, window: u32) -> bool {
        self.count > 0 && self.subject == subject && now.age(self.last) < u64::from(window)
    }

    /// Notes an event about `subject` at `now` and returns the count with it:
    /// one more if [`recent`](Self::recent), else 1.
    pub fn note(&mut self, subject: u32, now: Tick, window: u32) -> u32 {
        self.count = if self.recent(subject, now, window) {
            self.count.saturating_add(1)
        } else {
            1
        };
        self.subject = subject;
        self.last = now;
        self.count
    }

    /// Back to no events.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

// A plain value; every bit pattern is a valid streak.
// Field order pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Streak { subject, count, last };
}
