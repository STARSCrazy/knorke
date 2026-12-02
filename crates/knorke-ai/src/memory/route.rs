// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/route.rs.
use knorke_grid::Pos;

/// How the distance between two places is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Metric {
    /// Straight line; [`distance`] returns the square (`dx² + dy²`).
    Euclid = 0,
    /// Sum of the axis distances (`|dx| + |dy|`).
    Manhattan = 1,
    /// Largest axis distance (`max(|dx|, |dy|)`).
    Chebyshev = 2,
    /// Hex grid in axial coordinates (`q = x`, `r = y`):
    /// `(|dq| + |dr| + |dq + dr|) / 2`. The sum is even for whole hex steps;
    /// with a divisor the axis differences are truncated first, and the
    /// final `/ 2` truncates an odd sum.
    Hex = 3,
}

/// Walking distance between two places, for the decisions that ask how far
/// a figure has to walk (see [`SquadRules::walk`](crate::group::SquadRules::walk)).
///
/// It knows the map; the decide crate does not. The facade's
/// `FlowDistance` is a ready one built on flow fields.
pub trait Distance {
    /// Walking distance from `from` to `to` in metric units (cells), or
    /// `None` when `to` cannot be reached from `from`.
    fn distance(&mut self, from: Pos, to: Pos) -> Option<u32>;
}

impl<T: Distance + ?Sized> Distance for &mut T {
    fn distance(&mut self, from: Pos, to: Pos) -> Option<u32> {
        (**self).distance(from, to)
    }
}

/// Which candidates get a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Route {
    /// The `k` nearest, nearest first; a tie keeps the earlier candidate first.
    Nearest(usize),
    /// Every candidate within this plain distance (in the metric, after the
    /// divisor), inclusive, in candidate order. Negative reaches nobody.
    InRange(i64),
    /// Like [`InRange`](Self::InRange), but strictly closer than the
    /// distance (`<` instead of `<=`); 0 or less reaches nobody.
    Closer(i64),
    /// Every candidate, in order.
    All,
    /// This one id, if it is among the candidates.
    To(u32),
}

/// Distance for the axis differences `dx`, `dy` under `metric`, computed in
/// `i128` so nothing overflows. [`Metric::Euclid`] returns the square.
pub fn distance(metric: Metric, dx: i64, dy: i64) -> i128 {
    let (dx, dy) = (i128::from(dx), i128::from(dy));
    match metric {
        Metric::Euclid => dx * dx + dy * dy,
        Metric::Manhattan => dx.abs() + dy.abs(),
        Metric::Chebyshev => dx.abs().max(dy.abs()),
        Metric::Hex => (dx.abs() + dy.abs() + (dx + dy).abs()) / 2,
    }
}

/// The largest [`distance`] within radius `r` of `metric`: `r²` for
/// [`Metric::Euclid`] (whose distance is squared), else `r`.
pub(crate) fn limit(metric: Metric, r: impl Into<i128>) -> i128 {
    let r = r.into();
    if metric == Metric::Euclid { r * r } else { r }
}

/// [`distance`] from `a` to `b`.
pub(crate) fn dist_pos(metric: Metric, a: Pos, b: Pos) -> i128 {
    distance(
        metric,
        i64::from(b[0]) - i64::from(a[0]),
        i64::from(b[1]) - i64::from(a[1]),
    )
}

/// Picks recipients from `candidates` `(id, x, y)` for a message sent from
/// `origin`, writing their ids to `out` (cleared first). Reusing `out` keeps
/// this allocation-free once it has held as many ids as there are candidates;
/// [`route_into`] never allocates.
///
/// Each axis difference is divided (truncating toward zero) by `divisor`
/// first; a `divisor` of 0 or less counts as 1. The caller filters the
/// candidates (team, free, ...). For [`Route::InRange`] and [`Route::Closer`]
/// with [`Metric::Euclid`] the squared distance is compared with `r²`.
pub fn route(
    rule: Route,
    origin: (i32, i32),
    candidates: &[(u32, i32, i32)],
    metric: Metric,
    divisor: i32,
    out: &mut Vec<u32>,
) {
    out.clear();
    out.resize(candidates.len(), 0);
    let n = route_into(rule, origin, candidates, |c| *c, metric, divisor, out);
    out.truncate(n);
}

/// [`route`] without allocating: `place` gives `(id, x, y)` of a candidate,
/// the ids go to the front of `out` and their count is returned. At most
/// `out.len()` ids are written, so [`Route::Nearest`] picks at most that many
/// and the other rules stop when `out` is full; room for `candidates.len()`
/// ids always suffices.
pub fn route_into<T>(
    rule: Route,
    origin: (i32, i32),
    candidates: &[T],
    place: impl Fn(&T) -> (u32, i32, i32),
    metric: Metric,
    divisor: i32,
    out: &mut [u32],
) -> usize {
    let div = i64::from(divisor.max(1));
    let dist = |c: &T| {
        let (_, x, y) = place(c);
        let dx = (i64::from(x) - i64::from(origin.0)) / div;
        let dy = (i64::from(y) - i64::from(origin.1)) / div;
        distance(metric, dx, dy)
    };
    let mut n = 0;
    let mut keep = |id: u32| {
        if let Some(slot) = out.get_mut(n) {
            *slot = id;
            n += 1;
        }
    };
    match rule {
        Route::Nearest(k) => {
            // Insertion into the first `k` slots, holding candidate indices so the
            // distances need no buffer; a tie stays behind the earlier candidate.
            let k = k.min(out.len());
            let mut picked = 0;
            for (i, c) in candidates.iter().enumerate() {
                let d = dist(c);
                let mut at = picked;
                while at > 0 && dist(&candidates[out[at - 1] as usize]) > d {
                    at -= 1;
                }
                if at < k {
                    let end = picked.min(k - 1);
                    out.copy_within(at..end, at + 1);
                    out[at] = i as u32;
                    picked = (picked + 1).min(k);
                }
            }
            for slot in &mut out[..picked] {
                *slot = place(&candidates[*slot as usize]).0;
            }
            return picked;
        }
        Route::InRange(r) | Route::Closer(r) => {
            let strict = matches!(rule, Route::Closer(_));
            if r < 0 || (strict && r == 0) {
                return 0;
            }
            let limit = limit(metric, r);
            for c in candidates {
                let d = dist(c);
                if d < limit || (!strict && d == limit) {
                    keep(place(c).0);
                }
            }
        }
        Route::All => candidates.iter().for_each(|c| keep(place(c).0)),
        Route::To(id) => {
            if candidates.iter().any(|c| place(c).0 == id) {
                keep(id);
            }
        }
    }
    n
}

/// A routing rule, e.g. inside a host's command or order. `Nearest` saves its count as u64.
impl knorke_types::SnapshotValue for Route {
    fn put(&self, w: &mut knorke_types::Writer<'_>) {
        match *self {
            Route::Nearest(k) => {
                w.put(&0u8);
                w.put(&(k as u64));
            }
            Route::InRange(r) => {
                w.put(&1u8);
                w.put(&r);
            }
            Route::All => w.put(&2u8),
            Route::Closer(r) => {
                w.put(&4u8);
                w.put(&r);
            }
            Route::To(id) => {
                w.put(&3u8);
                w.put(&id);
            }
        }
    }
    fn get(r: &mut knorke_types::Reader<'_>) -> Result<Self, knorke_types::SnapshotError> {
        use knorke_types::SnapshotError;
        Ok(match r.get::<u8>()? {
            0 => Route::Nearest(
                usize::try_from(r.get::<u64>()?)
                    .map_err(|_| SnapshotError::Invalid("knorke.ai: route count"))?,
            ),
            1 => Route::InRange(r.get()?),
            2 => Route::All,
            3 => Route::To(r.get()?),
            4 => Route::Closer(r.get()?),
            _ => return Err(SnapshotError::Invalid("knorke.ai: route rule")),
        })
    }
}

// A plain value: the metric of a routing or walking rule.
// Tags pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_tag! {
    Metric, knorke_types::SnapshotError::Invalid("knorke.ai: metric") => {
        0 => Euclid,
        1 => Manhattan,
        2 => Chebyshev,
        3 => Hex,
    };
}
