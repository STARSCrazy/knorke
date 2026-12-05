//! Moving as a group: who may go on toward a goal, who waits for the others and who
//! catches up. From the Syndicate autopilot (`revised/autopilot/autopilot.c`, 2026-12-05),
//! where agents ran ahead alone toward an enemy and died one by one.
use super::Pos;
use super::leash::{leash, middle};
use super::route::Metric;

/// What a member of a moving group does next (see [`pace`]).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pace {
    /// Go on toward the goal.
    #[default]
    Advance = 0,
    /// Ahead of the last member by more than the spread: stay until it comes up.
    Wait = 1,
    /// Farther than the spread from the group's middle: go back to the middle first.
    CatchUp = 2,
}

/// The pace of each of `members` on the way to `goal`, written to `out` (same order;
/// only `min(members, out.len())` entries). A member farther than `spread` from the
/// group's [`middle`] catches up; of the others, one nearer to the goal than the
/// member farthest from it (stragglers left out) by more than `spread` waits; the
/// rest advance. Distances by `metric` over x and y, as true lengths (rounded down).
/// Returns how many members do not advance.
///
/// The group thus moves as a line no deeper than `spread`: the front stops until the
/// rear is close, and nobody walks into the goal alone.
pub fn pace(metric: Metric, goal: Pos, members: &[Pos], spread: u32, out: &mut [Pace]) -> usize {
    let n = members.len().min(out.len());
    let Some(mid) = middle(members[..n].iter().copied()) else {
        return 0;
    };
    let len = |a: Pos, b: Pos| leash(metric, a, b, 100);
    let spread_i = i32::try_from(spread).unwrap_or(i32::MAX);
    let mut rear = i32::MIN;
    for (k, &m) in members[..n].iter().enumerate() {
        out[k] = if len(mid, m) > spread_i {
            Pace::CatchUp
        } else {
            rear = rear.max(len(goal, m));
            Pace::Advance
        };
    }
    let mut held = 0;
    for (k, &m) in members[..n].iter().enumerate() {
        if out[k] == Pace::Advance && len(goal, m).saturating_add(spread_i) < rear {
            out[k] = Pace::Wait;
        }
        held += usize::from(out[k] != Pace::Advance);
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn together_all_advance() {
        let mut out = [Pace::Wait; 3];
        let held = pace(
            Metric::Chebyshev,
            [100, 0, 0],
            &[[0, 0, 0], [2, 1, 0], [1, -2, 0]],
            3,
            &mut out,
        );
        assert_eq!((held, out), (0, [Pace::Advance; 3]));
    }

    #[test]
    fn the_front_waits_and_a_straggler_catches_up() {
        let mut out = [Pace::Advance; 4];
        // Goal far east; member 0 ran ahead, member 3 is far behind everyone.
        let held = pace(
            Metric::Chebyshev,
            [100, 0, 0],
            &[[10, 0, 0], [5, 0, 0], [4, 1, 0], [-20, 0, 0]],
            6,
            &mut out,
        );
        // middle x = -0.25 -> -1: member 0 is 11 away (catch up), member 3 is 19 away.
        assert_eq!(held, 2);
        assert_eq!(
            out,
            [Pace::CatchUp, Pace::Advance, Pace::Advance, Pace::CatchUp]
        );

        let held = pace(
            Metric::Chebyshev,
            [100, 0, 0],
            &[[8, 0, 0], [5, 0, 0], [1, 0, 0]],
            5,
            &mut out[..3],
        );
        // rear is 99 from the goal; member 0 (92) is more than 5 ahead.
        assert_eq!(held, 1);
        assert_eq!(&out[..3], &[Pace::Wait, Pace::Advance, Pace::Advance]);
    }

    #[test]
    fn euclid_measures_true_lengths_and_empty_is_fine() {
        let mut out = [Pace::Advance; 2];
        assert_eq!(pace(Metric::Euclid, [0, 0, 0], &[], 1, &mut out), 0);
        // 3-4-5: each 5 from the middle; 97 and 103 from the goal, 6 apart.
        let held = pace(
            Metric::Euclid,
            [100, 0, 0],
            &[[-3, -4, 0], [3, 4, 0]],
            6,
            &mut out,
        );
        assert_eq!((held, out), (0, [Pace::Advance; 2]));
    }
}
