use alloc::format;
use alloc::vec::Vec;
use knorke_math::{Aabb2, Ray2, Vec2};
use knorke_observe::Violations;
use knorke_types::{BitSet, DiagnosticCode};

use crate::shape::Rounded;
use crate::{Body, Filter, Hit, Query, Shape, Target, WALLS};

/// Invariant: a body sits in a wall.
pub const IN_WALL: DiagnosticCode = DiagnosticCode::new("knorke.collision.in_wall");

/// Walls on a grid plus bodies, rebuilt by the game each tick (ADR 0026). Cell `[x, y]`
/// covers `[x, x + 1) × [y, y + 1)` times the cell size; cells outside the grid are walls.
///
/// Bodies are checked one by one: fine for the handful of actors of a yard. A broad phase
/// (Plan 17.1) comes when a game has many.
#[derive(Clone, Debug)]
pub struct GridWorld {
    size: [i32; 2],
    cell: f32,
    walls: BitSet,
    bodies: Vec<(Body, Shape, u32)>,
}

/// `floor` without `std`.
fn floor(v: f32) -> i32 {
    let i = v as i32;
    if (i as f32) > v { i - 1 } else { i }
}

impl GridWorld {
    /// An empty `width` × `height` grid of cells `cell` world units wide.
    pub fn new(width: i32, height: i32, cell: f32) -> Self {
        let (w, h) = (width.max(0), height.max(0));
        Self {
            size: [w, h],
            cell,
            walls: BitSet::with_capacity((w * h) as usize),
            bodies: Vec::new(),
        }
    }

    /// Makes `[x, y]` a wall or free; cells outside the grid are ignored.
    pub fn set_wall(&mut self, [x, y]: [i32; 2], wall: bool) {
        if let Some(i) = self.index([x, y]) {
            if wall {
                self.walls.insert(i);
            } else {
                self.walls.remove(i);
            }
        }
    }

    /// `true` for a wall cell or one outside the grid.
    pub fn is_wall(&self, c: [i32; 2]) -> bool {
        self.index(c).is_none_or(|i| self.walls.contains(i))
    }

    /// The cell that contains world point `p`.
    pub fn cell_at(&self, p: Vec2) -> [i32; 2] {
        [floor(p.x / self.cell), floor(p.y / self.cell)]
    }

    /// Removes all bodies; their capacity is kept.
    pub fn clear_bodies(&mut self) {
        self.bodies.clear();
    }

    /// Adds a body with layer bits `layers` (not [`WALLS`], which walls use).
    pub fn insert(&mut self, body: Body, shape: Shape, layers: u32) {
        self.bodies.push((body, shape, layers));
    }

    fn index(&self, [x, y]: [i32; 2]) -> Option<usize> {
        let [w, h] = self.size;
        ((0..w).contains(&x) && (0..h).contains(&y)).then(|| (y * w + x) as usize)
    }

    /// Wall cells whose cell box touches `b`, as the rounded sum with a shape of
    /// `(half, radius)`. Cells beyond the grid's one-cell border ring are not visited: any
    /// query that reaches them has hit the ring first.
    fn walls_near(
        &self,
        b: Aabb2,
        shape: (Vec2, f32),
    ) -> impl Iterator<Item = (Target, Rounded)> + '_ {
        let [w, h] = self.size;
        let lo = self.cell_at(b.min);
        let hi = self.cell_at(b.max);
        let (x0, x1) = (lo[0].clamp(-1, w), hi[0].clamp(-1, w));
        let (y0, y1) = (lo[1].clamp(-1, h), hi[1].clamp(-1, h));
        let half = Vec2::splat(self.cell * 0.5);
        (y0..=y1)
            .flat_map(move |y| (x0..=x1).map(move |x| [x, y]))
            .filter(|&c| self.is_wall(c))
            .map(move |c| {
                let centre = Vec2::new(c[0] as f32 + 0.5, c[1] as f32 + 0.5) * self.cell;
                (Target::Wall(c), Rounded::sum(centre, (half, 0.0), shape))
            })
    }

    /// Bodies the filter lets through, as the rounded sum with a shape of `(half, radius)`.
    fn bodies_seen<'a>(
        &'a self,
        filter: &'a Filter,
        shape: (Vec2, f32),
    ) -> impl Iterator<Item = (Target, Rounded)> + 'a {
        self.bodies
            .iter()
            .filter(move |(b, _, layers)| layers & filter.mask != 0 && filter.ignore != Some(*b))
            .map(move |(b, s, _)| {
                let (c, h, r) = s.rounded();
                (Target::Body(*b), Rounded::sum(c, (h, r), shape))
            })
    }

    /// The cast all queries share: the centre of a shape `(centre, half, radius)` along `dir`.
    fn cast(
        &self,
        shape: (Vec2, Vec2, f32),
        bounds: Aabb2,
        dir: Vec2,
        max_t: f32,
        filter: &Filter,
    ) -> Option<Hit> {
        let (centre, half, radius) = shape;
        let ray = Ray2::new(centre, dir);
        // The swept bounds; an endless ray is cut at the grid's border ring.
        let reach = if max_t.is_finite() { max_t } else { 0.0 };
        let end = Aabb2 {
            min: bounds.min + dir * reach,
            max: bounds.max + dir * reach,
        };
        let mut swept = bounds.union(&end);
        if !max_t.is_finite() {
            let far = Vec2::new(self.size[0] as f32 + 1.0, self.size[1] as f32 + 1.0) * self.cell;
            let lo = Vec2::splat(-self.cell);
            swept = Aabb2 { min: lo, max: far };
        }
        let walls = (filter.mask & WALLS != 0).then(|| self.walls_near(swept, (half, radius)));
        let mut best: Option<(f32, Target, Rounded)> = None;
        for (target, r) in walls
            .into_iter()
            .flatten()
            .chain(self.bodies_seen(filter, (half, radius)))
        {
            if let Some(t) = r.cast(&ray, max_t)
                && best.is_none_or(|(bt, btarget, _)| t < bt || (t == bt && target < btarget))
            {
                best = Some((t, target, r));
            }
        }
        best.map(|(t, target, r)| {
            let point = ray.at(t);
            Hit {
                target,
                t,
                point,
                normal: r.normal(point),
            }
        })
    }
}

impl Query for GridWorld {
    fn raycast(&self, ray: &Ray2, max_t: f32, filter: &Filter) -> Option<Hit> {
        let at = Aabb2 {
            min: ray.origin,
            max: ray.origin,
        };
        self.cast((ray.origin, Vec2::ZERO, 0.0), at, ray.dir, max_t, filter)
    }

    fn shape_cast(&self, shape: &Shape, dir: Vec2, max_t: f32, filter: &Filter) -> Option<Hit> {
        self.cast(shape.rounded(), shape.aabb(), dir, max_t, filter)
    }

    fn overlap(&self, shape: &Shape, filter: &Filter, out: &mut Vec<Target>) {
        out.clear();
        let (centre, half, radius) = shape.rounded();
        let walls =
            (filter.mask & WALLS != 0).then(|| self.walls_near(shape.aabb(), (half, radius)));
        for (target, r) in walls
            .into_iter()
            .flatten()
            .chain(self.bodies_seen(filter, (half, radius)))
        {
            if r.contains(centre) {
                out.push(target);
            }
        }
        out.sort_unstable();
    }
}

/// Invariant check (ADR 0010): reports every body with a layer in `mask` that overlaps a
/// wall. Register it with `Invariants::add(IN_WALL, every, ...)`.
pub fn check_in_wall(world: &GridWorld, mask: u32, v: &mut Violations<'_>) {
    for &(body, shape, layers) in &world.bodies {
        if layers & mask == 0 {
            continue;
        }
        let (centre, half, radius) = shape.rounded();
        if let Some((Target::Wall(c), _)) = world
            .walls_near(shape.aabb(), (half, radius))
            .find(|(_, r)| r.contains(centre))
        {
            v.report(format!("body {} overlaps wall {c:?}", body.0), None);
        }
    }
}
