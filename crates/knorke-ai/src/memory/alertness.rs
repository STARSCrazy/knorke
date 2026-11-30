// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/alertness.rs.
use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::Tick;

/// Most thresholds an [`AlertConfig`] can hold.
const MAX_LEVELS: usize = 8;

/// How alertness behaves: a ceiling, linear decay after a hold time, and
/// the thresholds of the levels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct AlertConfig {
    /// Highest value.
    pub max: u32,
    /// Value lost per tick once the hold is over.
    pub decay_per_tick: u32,
    /// Ticks after a stimulus during which nothing decays.
    pub hold: u32,
    /// How far below a threshold the value must drop before the level falls.
    pub hysteresis: u32,
    /// Number of thresholds used (more than 8 counts as 8).
    pub count: u32,
    /// Ascending thresholds; level `n` means the first `n` are reached.
    pub thresholds: [u32; MAX_LEVELS],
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

    /// Loses the value owed for the ticks since the last decay that lie after
    /// the hold (`last_stimulus + hold`), and sets `last = now`.
    fn decay(&mut self, now: Tick, cfg: &AlertConfig) {
        let since_last = now.age(self.last);
        let after_hold = now
            .age(self.last_stimulus)
            .saturating_sub(u64::from(cfg.hold));
        let ticks = since_last.min(after_hold);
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
