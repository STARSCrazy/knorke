// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/alertness.rs.
use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::Tick;

/// Most thresholds an [`AlertConfig`] can hold.
const MAX_LEVELS: usize = 8;

/// How alertness behaves: a ceiling, linear decay after a hold time, and
/// the thresholds of the levels.
///
/// The decay goes in steps: `decay_per_tick` every `decay_every` ticks after
/// the hold, so with `hold` H and `decay_every` N the first loss comes N ticks
/// after the hold is over (`last_stimulus + H + N`), the next N later. The
/// steps count from the end of the hold, not from the last update, so calling
/// [`Alertness::update`] more or less often does not change the result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct AlertConfig {
    /// Highest value.
    pub max: u32,
    /// Value lost per step once the hold is over (a step is one tick unless
    /// `decay_every` says otherwise).
    pub decay_per_tick: u32,
    /// Ticks after a stimulus during which nothing decays.
    pub hold: u32,
    /// How far below a threshold the value must drop before the level falls.
    pub hysteresis: u32,
    /// Number of thresholds used (more than 8 counts as 8).
    pub count: u32,
    /// Ascending thresholds; level `n` means the first `n` are reached.
    pub thresholds: [u32; MAX_LEVELS],
    /// Ticks per decay step; 0 and 1 both mean every tick. Slower decay than
    /// one per tick, e.g. 1 point every 4 ticks.
    pub decay_every: u32,
}

/// A value that rises with stimuli, decays with time, and maps to a level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Alertness {
    pub(super) value: u32,
    last: Tick,
    last_stimulus: Tick,
    pub(super) level: u8,
}

impl Alertness {
    /// Applies the decay owed up to `now` (as [`update`](Self::update) does),
    /// adds `amount` (capped at `cfg.max`) and notes the time. The level is
    /// not changed here: call [`update`](Self::update) to get it.
    pub fn stimulus(&mut self, amount: u32, now: Tick, cfg: &AlertConfig) {
        self.decay(now, cfg);
        self.value = self.value.saturating_add(amount).min(cfg.max);
        self.last_stimulus = now;
    }

    /// Loses the value owed for the decay steps completed between the last
    /// decay and `now` (steps count from the end of the hold,
    /// `last_stimulus + hold`), and sets `last = now`.
    fn decay(&mut self, now: Tick, cfg: &AlertConfig) {
        // Ticks after the hold at `t`; the steps done by `t` are that over `every`.
        let every = u64::from(cfg.decay_every.max(1));
        let steps = |t: Tick| {
            t.age(self.last_stimulus)
                .saturating_sub(u64::from(cfg.hold))
                / every
        };
        // `last` is never before `last_stimulus` (stimulus decays first), so the
        // difference is the steps completed since the last decay; for `every` 1 it
        // is `min(now - last, ticks after the hold)`, as before the option.
        let ticks = steps(now).saturating_sub(steps(self.last));
        let lost = u64::from(cfg.decay_per_tick).saturating_mul(ticks);
        self.value = u64::from(self.value).saturating_sub(lost) as u32;
        self.last = now;
    }

    /// Decays for the ticks since the last update that lie after the hold
    /// (`last_stimulus + hold`), then finds the level: it rises straight to
    /// the highest threshold reached and falls straight to the level whose
    /// threshold minus `hysteresis` is still met (a level above `cfg.count`
    /// is first cut back to `cfg.count`). Returns `(from, to)` if the level
    /// changed.
    pub fn update(&mut self, now: Tick, cfg: &AlertConfig) -> Option<(u8, u8)> {
        self.decay(now, cfg);

        let n = (cfg.count as usize).min(MAX_LEVELS);
        let th = &cfg.thresholds[..n];
        let from = self.level;
        let reached = th.iter().filter(|&&t| self.value >= t).count() as u8;
        let mut to = from;
        if reached > to {
            to = reached;
        } else {
            to = from.min(n as u8);
            while to > 0
                && th
                    .get(usize::from(to) - 1)
                    .is_some_and(|&t| self.value < t.saturating_sub(cfg.hysteresis))
            {
                to -= 1;
            }
        }
        self.level = to;
        (to != from).then_some((from, to))
    }

    /// Current value.
    pub fn value(&self) -> u32 {
        self.value
    }

    /// Current level (0 = below every threshold).
    pub fn level(&self) -> u8 {
        self.level
    }

    /// The raw parts `(value, last, last_stimulus, level)`, for a host that keeps
    /// the value in its own form (the C interface). [`check_alertness`] tells
    /// whether parts put back with [`from_parts`](Self::from_parts) are sound.
    pub fn parts(&self) -> (u32, Tick, Tick, u8) {
        (self.value, self.last, self.last_stimulus, self.level)
    }

    /// The value with these raw parts (see [`parts`](Self::parts)).
    pub fn from_parts(value: u32, last: Tick, last_stimulus: Tick, level: u8) -> Self {
        Self {
            value,
            last,
            last_stimulus,
            level,
        }
    }
}

// --- Snapshot (ADR 0010, ADR 0012) -------------------------------------------------------

// Per-character value; the configuration stays with the game. Field order is pinned by
// `value_bytes::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Alertness { value, last, last_stimulus, level };
}

// --- Invariant and inspection (ADR 0010, ADR 0007) -----------------------------------------

/// Reports an alertness above `cfg.max`, at a level beyond `cfg.count` (at most 8)
/// thresholds, or updated or stimulated after `now`
/// ([`ALERTNESS_INVALID`](crate::invariants::ALERTNESS_INVALID)). [`Alertness::stimulus`]
/// caps the value and [`Alertness::update`] the level, so both hold while the value is driven
/// with `cfg`; a changed configuration or a hand-made snapshot can break them. Both calls
/// stamp the `now` they are given. Register with
/// `Invariants::add(ALERTNESS_INVALID, every, ...)`.
pub fn check_alertness(a: &Alertness, cfg: &AlertConfig, now: Tick, v: &mut Violations<'_>) {
    if a.last > now || a.last_stimulus > now {
        v.report(
            format!(
                "alertness updated at {}, stimulated at {}, after {now}",
                a.last, a.last_stimulus
            ),
            None,
        );
    }
    if a.value > cfg.max {
        v.report(
            format!("alertness {} above its maximum {}", a.value, cfg.max),
            None,
        );
    }
    let levels = cfg.count.min(MAX_LEVELS as u32);
    if u32::from(a.level) > levels {
        v.report(
            format!("alertness level {} beyond {levels} thresholds", a.level),
            None,
        );
    }
}

/// Value, level, the time of the last update and of the last stimulus.
impl Inspect for Alertness {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("value", self.value);
        v.field("level", self.level);
        v.field("last", self.last);
        v.field("last_stimulus", self.last_stimulus);
    }
}

#[cfg(test)]
mod value_bytes;
