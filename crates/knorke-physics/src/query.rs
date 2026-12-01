//! Questions to a world from outside the step: ray casts, shape casts and overlaps
//! (ADR 0034). Read-only; results in caller buffers; equal distances go to the lower body
//! index. Cost: one bounds test per body plus GJK for the candidates (no shared index yet,
//! Plan 17.1).

use crate::body::{Body, BodyHandle, BodyKind};
use crate::dim::{Bounds, Dim, Vector};
use crate::gjk;
use crate::shape::ShapeOps;
use crate::world::World;
use alloc::vec::Vec;

/// Which bodies a query sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueryFilter<D: Dim> {
    /// Bodies whose groups meet this mask.
    pub mask: u32,
    /// A body to ignore, usually the one asking.
    pub exclude: Option<BodyHandle<D>>,
    /// Whether sensors count.
    pub sensors: bool,
    /// Only static bodies (level geometry), e.g. for line of sight.
    pub static_only: bool,
}

impl<D: Dim> Default for QueryFilter<D> {
    fn default() -> Self {
        Self::all()
    }
}

impl<D: Dim> QueryFilter<D> {
    /// Every solid body.
    pub const fn all() -> Self {
        Self {
            mask: u32::MAX,
            exclude: None,
            sensors: false,
            static_only: false,
        }
    }

    /// Every solid body except `body`.
    pub const fn excluding(body: BodyHandle<D>) -> Self {
        Self {
            mask: u32::MAX,
            exclude: Some(body),
            sensors: false,
            static_only: false,
        }
    }

    pub(crate) fn accepts(&self, h: BodyHandle<D>, b: &Body<D>) -> bool {
        (b.groups & self.mask) != 0
            && self.exclude != Some(h)
            && (self.sensors || !b.sensor)
            && (!self.static_only || b.kind == BodyKind::Static)
    }
}

/// The first body a ray or shape cast reaches.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastHit<D: Dim> {
    /// The body.
    pub body: BodyHandle<D>,
    /// Parameter along the direction (units of `dir`); 0 when starting in contact.
    pub t: f32,
    /// Contact point on the body's surface.
    pub point: D::Vector,
    /// Unit surface normal of the body at `point`, pointing towards the caster.
    pub normal: D::Vector,
}

fn swept<V: Vector>(b: Bounds<V>, d: V) -> Bounds<V> {
    Bounds {
        min: b.min.cmin(b.min + d),
        max: b.max.cmax(b.max + d),
    }
}

impl<D: Dim> World<D> {
    /// Cast tolerance: casts stop this close before the surface.
    fn skin(&self) -> f32 {
        0.1 * self.settings().linear_slop
    }

    /// First body on the ray `origin + dir * t`, `t` in `[0, max_t]`. A ray starting inside
    /// a body hits it at `t = 0`.
    pub fn raycast(
        &self,
        origin: D::Vector,
        dir: D::Vector,
        max_t: f32,
        filter: &QueryFilter<D>,
    ) -> Option<CastHit<D>> {
        let span = Bounds {
            min: origin,
            max: origin,
        };
        let reach = swept(span, dir * max_t);
        let point = |_: D::Vector| origin;
        self.first_hit(&reach, filter, |b| {
            let sb = |d: D::Vector| b.shape.core_support(b.position, b.rotation, d);
            gjk::cast::<D>(
                &point,
                0.0,
                dir,
                max_t,
                &sb,
                b.shape.core_radius(),
                b.position - origin,
                self.skin(),
            )
        })
    }

    /// First body `shape` at `(position, rotation)` meets when moved by `dir * t`, `t` in
    /// `[0, max_t]` (translation only).
    pub fn shape_cast(
        &self,
        shape: &D::Shape,
        position: D::Vector,
        rotation: D::Rotation,
        dir: D::Vector,
        max_t: f32,
        filter: &QueryFilter<D>,
    ) -> Option<CastHit<D>> {
        let reach = swept(shape.bounds(position, rotation), dir * max_t);
        let sa = |d: D::Vector| shape.core_support(position, rotation, d);
        let ra = shape.core_radius();
        self.first_hit(&reach, filter, |b| {
            let sb = |d: D::Vector| b.shape.core_support(b.position, b.rotation, d);
            gjk::cast::<D>(
                &sa,
                ra,
                dir,
                max_t,
                &sb,
                b.shape.core_radius(),
                b.position - position,
                self.skin(),
            )
        })
    }

    fn first_hit(
        &self,
        reach: &Bounds<D::Vector>,
        filter: &QueryFilter<D>,
        mut test: impl FnMut(&Body<D>) -> Option<gjk::Touch<D::Vector>>,
    ) -> Option<CastHit<D>> {
        let mut best: Option<CastHit<D>> = None;
        for (h, b) in self.raw_bodies().iter() {
            if !filter.accepts(h, b) {
                continue;
            }
            if !b.shape.bounds(b.position, b.rotation).overlaps(reach) {
                continue;
            }
            if let Some(touch) = test(b)
                && best.is_none_or(|x| touch.t < x.t)
            {
                best = Some(CastHit {
                    body: h,
                    t: touch.t,
                    point: touch.point,
                    normal: -touch.normal,
                });
            }
        }
        best
    }

    /// All bodies `shape` at `(position, rotation)` overlaps (touching does not count),
    /// sorted by handle. `out` is cleared first.
    pub fn overlap(
        &self,
        shape: &D::Shape,
        position: D::Vector,
        rotation: D::Rotation,
        filter: &QueryFilter<D>,
        out: &mut Vec<BodyHandle<D>>,
    ) {
        out.clear();
        let bounds = shape.bounds(position, rotation);
        let sa = |d: D::Vector| shape.core_support(position, rotation, d);
        let ra = shape.core_radius();
        for (h, b) in self.raw_bodies().iter() {
            if !filter.accepts(h, b) || !b.shape.bounds(b.position, b.rotation).overlaps(&bounds) {
                continue;
            }
            let sb = |d: D::Vector| b.shape.core_support(b.position, b.rotation, d);
            let res = gjk::distance::<D>(&sa, &sb, b.position - position);
            if res.distance < ra + b.shape.core_radius() {
                out.push(h);
            }
        }
    }

    /// Bodies containing the point `p`, sorted by handle. `out` is cleared first.
    pub fn bodies_at(&self, p: D::Vector, filter: &QueryFilter<D>, out: &mut Vec<BodyHandle<D>>) {
        out.clear();
        for (h, b) in self.raw_bodies().iter() {
            if filter.accepts(h, b) && b.closest_point(p) == p {
                out.push(h);
            }
        }
    }
}
