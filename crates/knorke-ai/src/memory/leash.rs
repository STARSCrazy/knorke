//! How far a member strays from its group: the middle of a group and the distance to an
//! anchor in percent of a leash, as a ready input for a decision.
use super::Pos;
use super::route::{Metric, distance};

/// What [`leash`] returns at the end of the leash.
pub const LEASH_END: i32 = 100;

/// The middle of `places`: the mean of each axis (x, y and z), rounded down. `None` for
/// no places. Pass the others without the member itself, so one far away does not pull
/// the middle toward it.
pub fn middle(places: impl IntoIterator<Item = Pos>) -> Option<Pos> {
    let mut sum = [0i128; 3];
    let mut n = 0i128;
    for p in places {
        for (s, v) in sum.iter_mut().zip(p) {
            *s += i128::from(v);
        }
        n += 1;
    }
    // The mean of i32 values lies within i32.
    (n > 0).then(|| sum.map(|s| s.div_euclid(n) as i32))
}

/// How far `pos` is from `anchor` (the group's [`middle`] or any place) in percent of a
/// leash of `length`: 0 at the anchor, [`LEASH_END`] (100) at the end of the leash, more
/// beyond, at most `i32::MAX`; rounded down. The length is in the units of the
/// positions, measured by `metric` over x and y (z is ignored); for [`Metric::Euclid`]
/// the true distance, not its square. Length 0: 0 at the anchor, `i32::MAX` elsewhere.
///
/// Because the leash is a parameter here and not in the curve, one consideration (say
/// [`Curve::Inverse`](crate::Curve::Inverse) over 50..100, or a step at 100) serves every
/// leash length, and the game can lengthen or shorten the leash by situation.
pub fn leash(metric: Metric, anchor: Pos, pos: Pos, length: u32) -> i32 {
    let d = distance(
        metric,
        i64::from(pos[0]) - i64::from(anchor[0]),
        i64::from(pos[1]) - i64::from(anchor[1]),
    );
    // 100 times the distance, rounded down; the Euclid square becomes a length here.
    let hundred = if metric == Metric::Euclid {
        isqrt(d * 10_000)
    } else {
        d * 100
    };
    if length == 0 {
        return if hundred == 0 { 0 } else { i32::MAX };
    }
    i32::try_from(hundred / i128::from(length)).unwrap_or(i32::MAX)
}

/// The largest `r` with `r * r <= v` (`v >= 0`; distances are never negative).
fn isqrt(v: i128) -> i128 {
    u128::try_from(v).map_or(0, |v| v.isqrt() as i128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_is_the_mean_rounded_down() {
        assert_eq!(middle([]), None);
        assert_eq!(middle([[4, -3, 1]]), Some([4, -3, 1]));
        assert_eq!(middle([[0, 0, 0], [3, -3, 1]]), Some([1, -2, 0]));
        assert_eq!(
            middle([[i32::MAX, i32::MIN, 0], [i32::MAX, i32::MIN, 0]]),
            Some([i32::MAX, i32::MIN, 0])
        );
    }

    #[test]
    fn leash_is_percent_of_its_length() {
        let a = [10, 10, 0];
        assert_eq!(leash(Metric::Euclid, a, a, 8), 0);
        assert_eq!(leash(Metric::Euclid, a, [13, 14, 5], 10), 50, "3-4-5");
        assert_eq!(leash(Metric::Euclid, a, [18, 10, 0], 8), LEASH_END);
        assert_eq!(leash(Metric::Euclid, a, [11, 11, 0], 1), 141, "sqrt 2");
        assert_eq!(leash(Metric::Chebyshev, a, [14, 7, 0], 8), 50);
        assert_eq!(leash(Metric::Manhattan, a, [14, 7, 0], 8), 87);
        assert_eq!(leash(Metric::Hex, a, [12, 12, 0], 4), 100);
        assert_eq!(leash(Metric::Manhattan, a, a, 0), 0);
        assert_eq!(leash(Metric::Manhattan, a, [11, 10, 0], 0), i32::MAX);
        let far = leash(Metric::Euclid, [i32::MIN; 3], [i32::MAX; 3], 1);
        assert_eq!(far, i32::MAX, "saturates");
    }

    /// Syndicate-like use, numbers only as an example: a leash of 8 cells, the member
    /// counts as straying from 6 cells (75 %) on.
    #[test]
    fn one_consideration_serves_every_leash_length() {
        use crate::{Consideration, Curve, ONE};
        let c = Consideration::new(0, Curve::Inverse, 75, LEASH_END);
        let factor = |pos: Pos, length| {
            let input = leash(Metric::Chebyshev, [0, 0, 0], pos, length);
            c.curve.apply(input, c.min, c.max)
        };
        assert_eq!(factor([4, 0, 0], 8), ONE);
        assert_eq!(factor([8, 0, 0], 8), 0);
        assert_eq!(factor([8, 0, 0], 16), ONE, "a longer leash, the same curve");
    }
}
