// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/src/memory/areas.rs.
use super::{Pos, ZeroCapacity};
use knorke_grid::Cell;
use knorke_observe::{Inspect, NoopSink, Sink, Violations, Visitor};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Tick, Writer};

/// A remembered or announced area: a centre and radius, how long it lasts,
/// whether it can be walked through, and a little data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct Area {
    /// The game's own kind of area (lit, noisy, searched, forbidden, ...).
    pub kind: u32,
    /// Centre of the area.
    pub pos: Pos,
    /// Radius; 0 or less means nothing is inside.
    pub radius: i32,
    /// Cost per cell for [`Areas::cost`] (non-blocking areas).
    pub strength: u32,
    /// Time the area was added or last renewed (set by [`Areas::add`]).
    pub since: Tick,
    /// Ticks the area lasts; it expires at age `>= lifetime`.
    pub lifetime: u32,
    /// Caller data attached to the area.
    pub data: u32,
    /// Where the cause of the area was, valid only if `has_source` is not 0.
    pub source: Pos,
    /// 1 if the area blocks movement, else 0.
    pub blocking: u8,
    /// 1 if `source` is set, else 0.
    pub has_source: u8,
}

/// What an [`Areas`] call did, for debugging: the record of
/// [`Areas::add_traced`] and [`Areas::expire_traced`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AreasTrace {
    /// The area was appended at `index` (after an
    /// [`Evicted`](Self::Evicted) when the set was full).
    Added {
        /// Its slot.
        index: usize,
        /// The area as stored.
        area: Area,
    },
    /// An area of the same kind near the new centre was replaced.
    Renewed {
        /// Its slot.
        index: usize,
        /// The area as stored now.
        area: Area,
    },
    /// The oldest area, removed because the set was full.
    Evicted(Area),
    /// An area whose lifetime ran out.
    Expired(Area),
}

/// Bounded set of [`Area`]s.
///
/// Distances are 2D (the third coordinate is ignored). A cell is inside an
/// area if `dx*dx + dy*dy < radius*radius`, with the area's own radius.
#[derive(Clone, Debug)]
pub struct Areas {
    pub(super) items: Vec<Area>,
    pub(super) capacity: usize,
}

/// True if `p` is strictly inside the circle of `centre` and `radius`.
fn inside(centre: Pos, radius: i32, p: Pos) -> bool {
    // i128: the square of a difference of two i32 does not fit in i64.
    let dx = i128::from(centre[0]) - i128::from(p[0]);
    let dy = i128::from(centre[1]) - i128::from(p[1]);
    let r = i128::from(radius);
    r > 0 && dx * dx + dy * dy < r * r
}

impl Areas {
    /// An empty set for at most `capacity` areas; the whole capacity is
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

    /// Adds `area` (its `since` becomes `now`). The first existing area of
    /// the same kind whose centre is closer than that area's own radius to
    /// the new centre is renewed: all fields are replaced. Otherwise the
    /// area is appended; when full, the oldest is removed first (on a tie
    /// the earlier slot), the rest keep their order. Returns the index.
    pub fn add(&mut self, now: Tick, area: Area) -> usize {
        self.add_traced(now, area, &mut NoopSink)
    }

    /// [`Areas::add`] with a trace: [`AreasTrace::Renewed`], or
    /// [`AreasTrace::Evicted`] (when full) and [`AreasTrace::Added`]. The
    /// records carry the area as stored (with `since`).
    pub fn add_traced<S: Sink<AreasTrace>>(
        &mut self,
        now: Tick,
        mut area: Area,
        sink: &mut S,
    ) -> usize {
        area.since = now;
        if let Some(i) = self
            .items
            .iter()
            .position(|a| a.kind == area.kind && inside(a.pos, a.radius, area.pos))
        {
            self.items[i] = area;
            if sink.enabled() {
                sink.emit(AreasTrace::Renewed { index: i, area });
            }
            return i;
        }
        if self.items.len() >= self.capacity {
            let mut oldest = 0;
            let mut oldest_age = 0;
            for (i, a) in self.items.iter().enumerate() {
                let age = now.age(a.since);
                if i == 0 || age > oldest_age {
                    oldest = i;
                    oldest_age = age;
                }
            }
            let gone = self.items.remove(oldest);
            if sink.enabled() {
                sink.emit(AreasTrace::Evicted(gone));
            }
        }
        self.items.push(area);
        let index = self.items.len() - 1;
        if sink.enabled() {
            sink.emit(AreasTrace::Added { index, area });
        }
        index
    }

    /// Removes areas whose age is at least their own lifetime, keeping the
    /// order of the rest. Returns how many were removed.
    pub fn expire(&mut self, now: Tick) -> usize {
        self.expire_traced(now, &mut NoopSink)
    }

    /// [`Areas::expire`] with a trace: [`AreasTrace::Expired`] for each
    /// removed area, in slot order.
    pub fn expire_traced<S: Sink<AreasTrace>>(&mut self, now: Tick, sink: &mut S) -> usize {
        let before = self.items.len();
        self.items.retain(|a| {
            let keep = now.age(a.since) < u64::from(a.lifetime);
            if !keep && sink.enabled() {
                sink.emit(AreasTrace::Expired(*a));
            }
            keep
        });
        before - self.items.len()
    }

    /// Index of the first area containing `pos`, if any.
    pub fn contains(&self, pos: Pos) -> Option<usize> {
        self.items.iter().position(|a| inside(a.pos, a.radius, pos))
    }

    /// Index of the first area of `kind` containing `pos`, if any.
    pub fn contains_kind(&self, pos: Pos, kind: u32) -> Option<usize> {
        self.items
            .iter()
            .position(|a| a.kind == kind && inside(a.pos, a.radius, pos))
    }

    /// True if `cell` is in some blocking area that holds neither `start`
    /// nor `goal`. All areas are checked.
    pub fn blocks(&self, cell: Pos, start: Pos, goal: Pos) -> bool {
        self.items.iter().any(|a| {
            a.blocking != 0
                && inside(a.pos, a.radius, cell)
                && !inside(a.pos, a.radius, start)
                && !inside(a.pos, a.radius, goal)
        })
    }

    /// Saturating sum of `strength` over non-blocking areas that contain
    /// `cell` but neither `start` nor `goal`.
    pub fn cost(&self, cell: Pos, start: Pos, goal: Pos) -> u32 {
        self.items
            .iter()
            .filter(|a| {
                a.blocking == 0
                    && inside(a.pos, a.radius, cell)
                    && !inside(a.pos, a.radius, start)
                    && !inside(a.pos, a.radius, goal)
            })
            .fold(0u32, |sum, a| sum.saturating_add(a.strength))
    }

    /// Extra cost of entering `to` for a path search from `start` to `goal`:
    /// `None` if `to` is blocked (see [`Areas::blocks`]), else `Some` of its
    /// cost (see [`Areas::cost`]). Keep the areas and the cells in
    /// the same (cell) coordinates, or convert first and call
    /// [`Areas::blocks`] and [`Areas::cost`] yourself.
    pub fn cell_cost(&self, to: Cell, start: Cell, goal: Cell) -> Option<u32> {
        let (to, start, goal) = (to.pos(), start.pos(), goal.pos());
        if self.blocks(to, start, goal) {
            None
        } else {
            Some(self.cost(to, start, goal))
        }
    }

    /// The areas in slot order.
    pub fn iter(&self) -> impl Iterator<Item = &Area> {
        self.items.iter()
    }

    /// Number of areas.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// True if there are no areas.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Removes all areas.
    pub fn clear(&mut self) {
        self.items.clear();
    }
}

// Field order pinned by `snapshot_tests::value_bytes_are_pinned`.
knorke_types::by_fields! {
    Area { kind, pos, radius, strength, since, lifetime, data, source, blocking, has_source };
}

// --- Invariant and inspection (ADR 0010, ADR 0007) -----------------------------------------

/// Reports areas over their capacity
/// or added after `now` ([`AREAS_INVALID`](crate::invariants::AREAS_INVALID));
/// [`Areas::add`] evicts the oldest when full and stamps an area with the `now` it is given.
/// Register with `Invariants::add(AREAS_INVALID, every, ...)`.
pub fn check_areas(a: &Areas, now: Tick, v: &mut Violations<'_>) {
    if let Some(x) = a.items.iter().find(|x| x.since > now) {
        v.report(
            format!("area of kind {} added at {}, after {now}", x.kind, x.since),
            None,
        );
    }
    if a.items.len() > a.capacity {
        v.report(
            format!("{} areas, capacity {}", a.items.len(), a.capacity),
            None,
        );
    }
}

/// Kind, centre, radius, strength, start, lifetime, data, blocking and the source if any.
impl Inspect for Area {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("kind", self.kind);
        super::inspect_pos(v, "pos", self.pos);
        v.field("radius", self.radius);
        v.field("strength", self.strength);
        v.field("since", self.since);
        v.field("lifetime", self.lifetime);
        v.field("data", self.data);
        v.field("blocking", self.blocking != 0);
        if self.has_source != 0 {
            super::inspect_pos(v, "source", self.source);
        }
    }
}

/// Count, capacity and (in detail) every area.
impl Inspect for Areas {
    fn inspect(&self, v: &mut dyn Visitor) {
        v.field("len", self.items.len());
        v.field("capacity", self.capacity);
        if v.wants_detail() {
            v.list("areas", &self.items);
        }
    }
}

/// One character's areas with their capacity. Restore reuses the buffer and rejects a zero
/// capacity or more areas than the capacity.
impl SnapshotValue for Areas {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(self.capacity as u64));
        w.put(&self.items);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let mut a = Areas {
            items: Vec::new(),
            capacity: 1,
        };
        a.get_into(r)?;
        Ok(a)
    }
    fn get_into(&mut self, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        self.capacity = super::get_bounded(
            r,
            &mut self.items,
            SnapshotError::Invalid("knorke.ai: areas capacity"),
        )?;
        Ok(())
    }
}
