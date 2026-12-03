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
            if b.shape.piece_count() == 1 {
                let sb = |d| b.shape.core_support(b.position, b.rotation, d);
                return gjk::cast::<D>(
                    &point,
                    0.0,
                    dir,
                    max_t,
                    &sb,
                    b.shape.core_radius(),
                    b.position - origin,
                    self.skin(),
                );
            }
            (0..b.shape.piece_count())
                .filter_map(|i| {
                    let (piece, offset) = b.shape.piece(i);
                    let position = b.position + D::rotate(b.rotation, offset);
                    let sb = |d| piece.core_support(position, b.rotation, d);
                    gjk::cast::<D>(
                        &point,
                        0.0,
                        dir,
                        max_t,
                        &sb,
                        piece.core_radius(),
                        position - origin,
                        self.skin(),
                    )
                })
                .min_by(|a, b| a.t.total_cmp(&b.t))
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
        self.first_hit(&reach, filter, |b| {
            cast_pieces::<D>(
                (shape, position, rotation),
                (&b.shape, b.position, b.rotation),
                dir,
                max_t,
                self.skin(),
                true,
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
            if shape.piece_count() > 1 || b.shape.piece_count() > 1 {
                let mut manifold = crate::Manifold::default();
                D::Shape::collide(
                    shape,
                    position,
                    rotation,
                    &b.shape,
                    b.position,
                    b.rotation,
                    0.0,
                    &mut manifold,
                );
                if manifold.min_separation() < 0.0 {
                    out.push(h);
                }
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

pub(crate) fn cast_pieces<D: Dim>(
    a: (&D::Shape, D::Vector, D::Rotation),
    b: (&D::Shape, D::Vector, D::Rotation),
    dir: D::Vector,
    max_t: f32,
    skin: f32,
    include_initial: bool,
) -> Option<gjk::Touch<D::Vector>> {
    if a.0.piece_count() == 1 && b.0.piece_count() == 1 {
        let sa = |d| a.0.core_support(a.1, a.2, d);
        let sb = |d| b.0.core_support(b.1, b.2, d);
        return gjk::cast::<D>(
            &sa,
            a.0.core_radius(),
            dir,
            max_t,
            &sb,
            b.0.core_radius(),
            b.1 - a.1,
            skin,
        )
        .filter(|t| include_initial || t.t > 0.0);
    }
    let mut best: Option<gjk::Touch<D::Vector>> = None;
    for i in 0..a.0.piece_count() {
        let (part_a, offset_a) = a.0.piece(i);
        let pa = a.1 + D::rotate(a.2, offset_a);
        let sa = |d| part_a.core_support(pa, a.2, d);
        for j in 0..b.0.piece_count() {
            let (part_b, offset_b) = b.0.piece(j);
            let pb = b.1 + D::rotate(b.2, offset_b);
            let sb = |d| part_b.core_support(pb, b.2, d);
            if let Some(touch) = gjk::cast::<D>(
                &sa,
                part_a.core_radius(),
                dir,
                max_t,
                &sb,
                part_b.core_radius(),
                pb - pa,
                skin,
            ) && (include_initial || touch.t > 0.0)
                && best.as_ref().is_none_or(|x| touch.t < x.t)
            {
                best = Some(touch);
            }
        }
    }
    best
}
