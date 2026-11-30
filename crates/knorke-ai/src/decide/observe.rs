//! Invariant (ADR 0010) and inspection (ADR 0007) of [`Decider`]. The code lives in
//! [`crate::invariants`].

use knorke_observe::{Inspect, Violations, Visitor};
use knorke_types::Tick;

use super::{Combine, Decider, MEMORY_LIMIT};

/// Reports a decider that remembers more than [`MEMORY_LIMIT`] actions or an action recorded
/// after `now` ([`DECIDE_INVALID`](crate::invariants::DECIDE_INVALID)). [`Decider::record`]
/// drops the oldest action when full and stamps the action with the caller's `now`, so with
/// the current tick as `now` no stamp lies ahead. The decider's own clock
/// ([`Decider::set_now`]) is the host's choice and not checked. Register with
/// `Invariants::add(DECIDE_INVALID, every, ...)`.
pub fn check_decider(d: &Decider, now: Tick, v: &mut Violations<'_>) {
    if d.memory.len() > MEMORY_LIMIT {
        v.report(
            format!(
                "decider remembers {} actions, limit {MEMORY_LIMIT}",
                d.memory.len()
            ),
            None,
        );
    }
    if let Some((c, at)) = d.memory.iter().find(|(_, at)| *at > now) {
        v.report(
            format!(
                "option {} on target {} recorded at {at}, after {now}",
                c.option, c.target
            ),
            None,
        );
    }
}

/// The options, the combination, the clock and window of the memory inputs, how many actions
/// are remembered and the current action with its bonus.
impl Inspect for Decider {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("options", self.options.len());
        v.field(
            "combine",
            match self.combine {
                Combine::Product => "product",
                Combine::GeometricMean => "geometric_mean",
                Combine::Minimum => "minimum",
                Combine::Average => "average",
                Combine::Median => "median",
                Combine::Maximum => "maximum",
            },
        );
        v.field("now", self.now);
        v.field("window", self.window);
        v.field("remembered", self.memory.len());
        if let Some((c, bonus)) = self.current {
            v.begin_object("current");
            v.field("option", c.option);
            v.field("target", c.target);
            v.field("bonus", bonus);
            v.end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Candidate;
    use crate::invariants::DECIDE_INVALID;
    use crate::test_util::{field_names, run_check_at};

    #[test]
    fn a_decider_keeps_its_memory_limit_and_clock() {
        let mut d = Decider::new();
        let c = Candidate::new(0, 0);
        let end = MEMORY_LIMIT as u64 + 10;
        for t in 0..end {
            d.record(Tick(t), c);
        }
        let now = Tick(end - 1);
        assert!(run_check_at(&d, now, DECIDE_INVALID, check_decider).is_empty());

        d.memory.push_back((c, Tick(end)));
        let found = run_check_at(&d, now, DECIDE_INVALID, check_decider);
        assert_eq!(found.len(), 2, "over the limit and after now: {found:?}");
        assert!(found[1].message.contains("after t"), "{}", found[1].message);
    }

    #[test]
    fn a_decider_shows_its_fields() {
        let mut d = Decider::new();
        d.add_option(crate::ONE);
        assert_eq!(
            field_names(&d),
            ["options", "combine", "now", "window", "remembered"]
        );
        d.set_current(Some(Candidate::new(0, 7)), 100);
        assert_eq!(field_names(&d).last().map(String::as_str), Some("current"));
    }
}
