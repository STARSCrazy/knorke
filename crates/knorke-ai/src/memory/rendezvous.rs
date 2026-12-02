//! A meeting point with a time limit: members walk to their places, wait for each other
//! at most a while, then all start together.
use knorke_types::Tick;

/// Why a [`Rendezvous`] said "go".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Go {
    /// Every member still expected has arrived.
    AllArrived,
    /// `max_wait` ticks passed since the first arrival.
    TimedOut,
}

/// Members (bit `n` = member `n`, at most 64) meet before they start together: each
/// reports its arrival; [`Rendezvous::check`] says "go" once every member still expected
/// has arrived, or `max_wait` ticks after the first arrival, whichever comes first. From
/// then on it keeps saying "go" with the same reason until [`Rendezvous::begin`], so every
/// member reads it on the same tick, however the game orders its calls.
///
/// The clock starts with the first arrival, not with [`begin`](Rendezvous::begin): the
/// ones who are there wait for the stragglers. A limit on the whole walk is a
/// [`Timers`](super::Timers) entry or a [`Progress`](super::Progress) check of the game.
/// The squad's gather trigger ([`Trigger::AllArrived`](crate::group::Trigger)) counts from
/// the orders instead; this is the same idea without a squad.
///
/// A plain value the game keeps (in C `sx_rendezvous`): every bit pattern is valid, and
/// its snapshot is the fields in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rendezvous {
    /// Members still expected.
    pub expected: u64,
    /// Expected members that have arrived.
    pub arrived: u64,
    /// Time of the first arrival, valid if `has_first` is not 0.
    pub first: Tick,
    /// Longest wait after the first arrival, in ticks.
    pub max_wait: u32,
    /// 1 once someone arrived.
    pub has_first: u8,
    /// 0 waiting, 1 [`Go::AllArrived`], any other [`Go::TimedOut`].
    pub went: u8,
}

impl Rendezvous {
    /// Starts over: `members` are expected (bit `n` = member `n`), none has arrived.
    pub fn begin(&mut self, members: u64, max_wait: u32) {
        *self = Self {
            expected: members,
            max_wait,
            ..Self::default()
        };
    }

    /// Member `member` is at its place at `now`. `false` (nothing changes) if it is not
    /// expected (also 64 and above).
    pub fn arrive(&mut self, member: u32, now: Tick) -> bool {
        let bit = bit(member);
        if self.expected & bit == 0 {
            return false;
        }
        self.arrived |= bit;
        if self.has_first == 0 {
            self.first = now;
            self.has_first = 1;
        }
        true
    }

    /// Member `member` drops out (gone, busy elsewhere): nobody waits for it any more.
    /// The time of the first arrival stays.
    pub fn leave(&mut self, member: u32) {
        let bit = bit(member);
        self.expected &= !bit;
        self.arrived &= !bit;
    }

    /// Members still on their way.
    pub fn waiting(&self) -> u64 {
        self.expected & !self.arrived
    }

    /// "Go" and why, or `None` while waiting. Never with no member expected. Once it
    /// said "go" it keeps the answer until [`begin`](Rendezvous::begin).
    pub fn check(&mut self, now: Tick) -> Option<Go> {
        if self.went == 0 && self.expected != 0 {
            if self.waiting() == 0 {
                self.went = 1;
            } else if self.has_first != 0 && now.age(self.first) >= u64::from(self.max_wait) {
                self.went = 2;
            }
        }
        match self.went {
            0 => None,
            1 => Some(Go::AllArrived),
            _ => Some(Go::TimedOut),
        }
    }
}

/// The bit of `member`, 0 from 64 on.
fn bit(member: u32) -> u64 {
    1u64.checked_shl(member).unwrap_or(0)
}

// A plain value; every bit pattern is valid.
// Field order pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Rendezvous { expected, arrived, first, max_wait, has_first, went };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers only as an example: four members, a wait of 34 ticks (2 s at 17 per second).
    #[test]
    fn all_arrive_or_the_wait_runs_out() {
        let mut r = Rendezvous::default();
        assert_eq!(r.check(Tick(0)), None, "nobody expected: never");
        r.begin(0b1111, 34);
        assert!(r.arrive(0, Tick(10)));
        assert!(!r.arrive(5, Tick(10)), "not expected");
        assert!(!r.arrive(64, Tick(10)));
        r.arrive(1, Tick(20));
        r.arrive(2, Tick(30));
        assert_eq!(r.waiting(), 0b1000);
        assert_eq!(r.check(Tick(43)), None);
        assert_eq!(r.check(Tick(44)), Some(Go::TimedOut), "34 after the first");
        r.arrive(3, Tick(45));
        assert_eq!(r.check(Tick(45)), Some(Go::TimedOut), "the answer stays");

        r.begin(0b111, 100);
        r.arrive(0, Tick(0));
        r.arrive(1, Tick(1));
        assert_eq!(r.check(Tick(2)), None);
        r.leave(2);
        assert_eq!(
            r.check(Tick(2)),
            Some(Go::AllArrived),
            "the gone one is not waited for"
        );

        r.begin(0b11, 5);
        assert_eq!(
            r.check(Tick(1000)),
            None,
            "the clock starts with the first arrival"
        );
    }

    #[test]
    fn value_bytes_are_pinned() {
        let r = Rendezvous {
            expected: 3,
            arrived: 1,
            first: Tick(7),
            max_wait: 9,
            has_first: 1,
            went: 2,
        };
        knorke_types::assert_bytes!(
            r => "030000000000000001000000000000000700000000000000090000000102",
        );
    }
}
