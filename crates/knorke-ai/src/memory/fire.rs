//! Shooting with a group: who stands in a line of fire, and one common target that a
//! group keeps. Both come from the Syndicate autopilot (`revised/autopilot/autopilot.c`,
//! `friend_in_line` and `squad_focus`, 2026-12-04), where a squad shot the person it had
//! to protect and split up over several enemies before these rules.
use super::Pos;
use super::route::{Metric, distance};

/// The first of `others` (its index) that stands within `margin` of the line of fire
/// from `from` to `to`, measured over x and y (z is ignored). The line runs on past `to`
/// by `beyond_percent` of its length, because a miss flies on. Only the part from
/// `from` onward counts: whoever stands behind the shooter is safe. `None` if nobody
/// stands in it, or if `from` and `to` are the same place (there is no line).
///
/// Pass only the places to protect (friends, hostages, objectives); leave out the
/// target itself.
pub fn in_line_of_fire(
    from: Pos,
    to: Pos,
    others: impl IntoIterator<Item = Pos>,
    margin: u32,
    beyond_percent: u32,
) -> Option<usize> {
    let dx = i128::from(to[0]) - i128::from(from[0]);
    let dy = i128::from(to[1]) - i128::from(from[1]);
    let len2 = dx * dx + dy * dy;
    if len2 == 0 {
        return None;
    }
    let margin2 = i128::from(margin) * i128::from(margin);
    let end = len2 * (100 + i128::from(beyond_percent));
    others.into_iter().position(|q| {
        let qx = i128::from(q[0]) - i128::from(from[0]);
        let qy = i128::from(q[1]) - i128::from(from[1]);
        // Projection onto the line, scaled by len2 (and by 100 against `end`).
        let along = qx * dx + qy * dy;
        if along < 0 || along * 100 > end {
            return false;
        }
        // Squared distance to the line: cross product squared over len2.
        let cross = qx * dy - qy * dx;
        cross * cross < margin2 * len2
    })
}

/// The group's common target among `candidates` (id and place): `current` as long as
/// it is still a candidate, so the target does not change while the group moves;
/// otherwise the one nearest to `anchor` (the group's [`middle`](super::middle)) by
/// `metric` over x and y, the first on a tie. `None` for no candidates.
///
/// Every member then attacks the same one first: the group fights one enemy at a time
/// instead of each member running after its own.
pub fn focus_target(
    anchor: Pos,
    candidates: impl IntoIterator<Item = (u32, Pos)>,
    current: Option<u32>,
    metric: Metric,
) -> Option<u32> {
    let mut best: Option<(u32, i128)> = None;
    for (id, p) in candidates {
        if Some(id) == current {
            return current;
        }
        let d = distance(
            metric,
            i64::from(p[0]) - i64::from(anchor[0]),
            i64::from(p[1]) - i64::from(anchor[1]),
        );
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((id, d));
        }
    }
    best.map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_of_fire_finds_who_stands_in_it() {
        let from = [0, 0, 0];
        let to = [1000, 0, 0];
        // Beside the line, within and outside the margin.
        assert_eq!(in_line_of_fire(from, to, [[500, 90, 0]], 100, 0), Some(0));
        assert_eq!(in_line_of_fire(from, to, [[500, 110, 0]], 100, 0), None);
        // Behind the shooter is safe; behind the target only within `beyond_percent`.
        assert_eq!(in_line_of_fire(from, to, [[-50, 0, 0]], 100, 0), None);
        assert_eq!(in_line_of_fire(from, to, [[1200, 0, 0]], 100, 0), None);
        assert_eq!(in_line_of_fire(from, to, [[1200, 0, 0]], 100, 25), Some(0));
        // The first of several; z does not count; no line, no answer.
        assert_eq!(
            in_line_of_fire(from, to, [[0, 900, 0], [300, -10, 99], [600, 0, 0]], 100, 0),
            Some(1)
        );
        assert_eq!(in_line_of_fire(from, from, [[0, 0, 0]], 100, 0), None);
    }

    #[test]
    fn line_of_fire_is_the_same_in_every_direction() {
        let from = [100, 100, 0];
        for to in [
            [1100, 100, 0],
            [100, 1100, 0],
            [-900, 100, 0],
            [800, 800, 0],
        ] {
            let mid = [(from[0] + to[0]) / 2, (from[1] + to[1]) / 2, 0];
            assert_eq!(
                in_line_of_fire(from, to, [mid], 10, 0),
                Some(0),
                "to {to:?}"
            );
        }
    }

    #[test]
    fn focus_keeps_the_current_target_else_takes_the_nearest() {
        let anchor = [0, 0, 0];
        let c = [(7, [500, 0, 0]), (3, [100, 0, 0]), (9, [100, 0, 0])];
        assert_eq!(focus_target(anchor, c, None, Metric::Chebyshev), Some(3));
        assert_eq!(focus_target(anchor, c, Some(7), Metric::Chebyshev), Some(7));
        // The current one is gone: the nearest again.
        assert_eq!(focus_target(anchor, c, Some(5), Metric::Chebyshev), Some(3));
        assert_eq!(focus_target(anchor, [], Some(5), Metric::Chebyshev), None);
    }
}
