// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/timers.rs.
use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Tick, Writer};

use super::ZeroCapacity;

/// What [`Timers::set_traced`] did, for debugging.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimersTrace {
    /// A new id was added.
    Started {
        /// The id.
        id: u32,
        /// Its ticks.
        duration: u32,
    },
    /// A present id was started again.
    Renewed {
        /// The id.
        id: u32,
        /// Its new ticks.
        duration: u32,
    },
    /// The set was full: the timer with the least time left gave way to the
    /// new id.
    Replaced {
        /// The new id.
        id: u32,
        /// Its ticks.
        duration: u32,
        /// The id that gave way.
        old: u32,
        /// The ticks it had left.
        old_left: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Timer {
    id: u32,
    since: Tick,
    duration: u32,
}

impl Timer {
    /// Ticks left at `now` (at most `duration`, so it fits in `u32`).
    fn left(&self, now: Tick) -> u32 {
        let left = u64::from(self.duration).saturating_sub(now.age(self.since));
        u32::try_from(left).unwrap_or(u32::MAX)
    }
}

/// A bounded set of timers: each id is "on" for `duration` ticks after it
/// was set. Used for "ignore this target", "no alarm again for 30 s" or
/// "skip this round".
///
/// When full, a new id replaces the entry with the least time left (on a tie
/// the earlier slot).
#[derive(Clone, Debug)]
pub struct Timers {
    pub(super) items: Vec<Timer>,
    pub(super) capacity: usize,
}

impl Timers {
    /// An empty set for at most `capacity` ids; the whole capacity is
    /// reserved at once.
    pub fn new(capacity: usize) -> Result<Self, ZeroCapacity> {
        if capacity == 0 {
            return Err(ZeroCapacity);
        }
        Ok(Self {
            items: Vec::with_capacity(capacity),
            capacity,
        })
    }

    /// Starts `id` at `now` for `duration` ticks. A present id is renewed
    /// (new start and duration, same slot); when full the entry with the
    /// least time left is replaced.
    pub fn set(&mut self, id: u32, now: Tick, duration: u32) {
        self.set_traced(id, now, duration, &mut NoopSink);
    }

    /// [`Timers::set`] with a trace: one [`TimersTrace`] record, `Renewed`,
    /// `Started` or (when full) `Replaced`.
    pub fn set_traced<S: Sink<TimersTrace>>(
        &mut self,
        id: u32,
        now: Tick,
        duration: u32,
        sink: &mut S,
    ) {
        let timer = Timer {
            id,
            since: now,
            duration,
        };
        if let Some(t) = self.items.iter_mut().find(|t| t.id == id) {
            *t = timer;
            if sink.enabled() {
                sink.emit(TimersTrace::Renewed { id, duration });
            }
            return;
        }
        if self.items.len() < self.capacity {
            self.items.push(timer);
            if sink.enabled() {
                sink.emit(TimersTrace::Started { id, duration });
            }
            return;
        }
        let mut weakest = 0;
        let mut least = u32::MAX;
        for (i, t) in self.items.iter().enumerate() {
            let left = t.left(now);
            if i == 0 || left < least {
                weakest = i;
                least = left;
            }
        }
        let old = self.items[weakest].id;
        self.items[weakest] = timer;
        if sink.enabled() {
            sink.emit(TimersTrace::Replaced {
                id,
                duration,
                old,
                old_left: least,
            });
        }
    }

    /// True if `id` was set less than its duration ago.
    pub fn active(&self, id: u32, now: Tick) -> bool {
        self.left(id, now) > 0
    }

    /// Ticks left for `id`; 0 if unknown or run out.
    pub fn left(&self, id: u32, now: Tick) -> u32 {
        self.items
            .iter()
            .find(|t| t.id == id)
            .map_or(0, |t| t.left(now))
    }

    /// Removes `id`. False if unknown.
    pub fn remove(&mut self, id: u32) -> bool {
        match self.items.iter().position(|t| t.id == id) {
            Some(i) => {
                self.items.remove(i);
                true
            }
            None => false,
        }
    }

    /// Forgets all timers.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Number of timers (running or run out).
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True if there are no timers.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

// Field order pinned by `value_bytes::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Timer { id, since, duration };
}

/// One character's timers with their capacity. Restore reuses the buffer and rejects a
/// zero capacity, more timers than the capacity and an id that appears twice.
impl SnapshotValue for Timers {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.capacity as u64));
        w.put(&self.items);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut t = Timers {
            items: Vec::new(),
            capacity: 1,
        };
        t.get_into(r)?;
        Ok(t)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.capacity = super::get_bounded(
            r,
            &mut self.items,
            SnapshotError::Invalid("knorke.ai: timers capacity"),
        )?;
        let repeated = self
            .items
            .iter()
            .enumerate()
            .any(|(i, a)| self.items[..i].iter().any(|b| b.id == a.id));
        if repeated {
            self.items.clear();
            return Err(SnapshotError::Invalid("knorke.ai: repeated timer id"));
        }
        Ok(())
    }
}

// --- Invariant and inspection (ADR 0010, ADR 0007) -----------------------------------------

/// Reports timers over their capacity or with an id twice
/// ([`TIMERS_INVALID`](crate::invariants::TIMERS_INVALID)); [`Timers::set`] renews a present
/// id and replaces one when full. Quadratic in the (small, bounded) count. Register with
/// `Invariants::add(TIMERS_INVALID, every, ...)`.
pub fn check_timers(t: &Timers, now: Tick, v: &mut Violations<'_>) {
    if let Some(a) = t.items.iter().find(|a| a.since > now) {
        v.report(
            format!("timer {} started at {}, after {now}", a.id, a.since),
            None,
        );
    }
    if t.items.len() > t.capacity {
        v.report(
            format!("{} timers, capacity {}", t.items.len(), t.capacity),
            None,
        );
    }
    for (i, a) in t.items.iter().enumerate() {
        if t.items[..i].iter().any(|b| b.id == a.id) {
            v.report(format!("timer id {} twice", a.id), None);
        }
    }
}

impl Inspect for Timer {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("id", self.id);
        v.field("since", self.since);
        v.field("duration", self.duration);
    }
}

/// Count, capacity and (in detail) every timer with its id, start and duration.
impl Inspect for Timers {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("len", self.items.len());
        v.field("capacity", self.capacity);
        if v.wants_detail() {
            v.list("timers", &self.items);
        }
    }
}

#[cfg(test)]
mod value_bytes;
