use knorke_math::{Aabb2, Circle, Ray2, Vec2};

/// A placed shape: a circle or an axis-aligned box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// A circle.
    Circle(Circle),
    /// An axis-aligned box.
    Aabb(Aabb2),
}

impl Shape {
    /// Centre, half extents of the core box, corner radius.
    pub(crate) fn rounded(&self) -> (Vec2, Vec2, f32) {
        match *self {
            Shape::Circle(c) => (c.center, Vec2::ZERO, c.radius),
            Shape::Aabb(b) => (b.center(), b.half_extents(), 0.0),
        }
    }

    /// Bounding box.
    pub fn aabb(&self) -> Aabb2 {
        match *self {
            Shape::Circle(c) => c.aabb(),
            Shape::Aabb(b) => b,
        }
    }
}

/// A rectangle with rounded corners: core box `centre ± half` grown by `radius`. A
/// Minkowski sum of two shapes is one of these.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rounded {
    pub(crate) centre: Vec2,
    pub(crate) half: Vec2,
    pub(crate) radius: f32,
}

impl Rounded {
    /// The sum of a target at `centre` with `(half, radius)` and a moving shape's
    /// `(half, radius)`.
    pub(crate) fn sum(centre: Vec2, a: (Vec2, f32), b: (Vec2, f32)) -> Self {
        Self {
            centre,
            half: a.0 + b.0,
            radius: a.1 + b.1,
        }
    }

    fn core(&self) -> Aabb2 {
        Aabb2::from_center_half(self.centre, self.half)
    }

    /// Smallest `t` in `[0, max_t]` where `ray` enters; 0 if it starts inside. The rounded
    /// box is the union of two boxes (core grown along x, along y) and four corner circles.
    pub(crate) fn cast(&self, ray: &Ray2, max_t: f32) -> Option<f32> {
        let core = self.core();
        let r = self.radius;
        if r <= 0.0 {
            return ray.cast_aabb(&core, max_t);
        }
        let grow = |v: Vec2| Aabb2 {
            min: core.min - v,
            max: core.max + v,
        };
        let wide = grow(Vec2::new(r, 0.0));
        let tall = grow(Vec2::new(0.0, r));
        let corners = [
            core.min,
            Vec2::new(core.max.x, core.min.y),
            Vec2::new(core.min.x, core.max.y),
            core.max,
        ];
        let mut best: Option<f32> = None;
        let mut take = |t: Option<f32>| {
            if let Some(t) = t
                && best.is_none_or(|b| t < b)
            {
                best = Some(t);
            }
        };
        take(ray.cast_aabb(&wide, max_t));
        take(ray.cast_aabb(&tall, max_t));
        for c in corners {
            take(ray.cast_circle(&Circle::new(c, r), max_t));
        }
        best
    }

    /// `true` if `p` is strictly inside (touching does not count).
    pub(crate) fn contains(&self, p: Vec2) -> bool {
        let o = p - self.centre;
        let d = Vec2::new(o.x.abs(), o.y.abs()) - self.half;
        if self.radius <= 0.0 {
            return d.x < 0.0 && d.y < 0.0;
        }
        let out = Vec2::new(
            if d.x > 0.0 { d.x } else { 0.0 },
            if d.y > 0.0 { d.y } else { 0.0 },
        );
        out.length_squared() < self.radius * self.radius
    }

    /// Unit outward normal at a point `p` on the border; inside the core, the normal of the
    /// nearest face (the way out).
    pub(crate) fn normal(&self, p: Vec2) -> Vec2 {
        let core = self.core();
        let outside = p - core.closest_point(p);
        let len2 = outside.length_squared();
        if len2 > 0.0 {
            return outside / len2.sqrt();
        }
        // On or in the core: the face that is nearest.
        let to_faces = [
            (p.x - core.min.x, Vec2::new(-1.0, 0.0)),
            (core.max.x - p.x, Vec2::new(1.0, 0.0)),
            (p.y - core.min.y, Vec2::new(0.0, -1.0)),
            (core.max.y - p.y, Vec2::new(0.0, 1.0)),
        ];
        let mut best = to_faces[0];
        for f in &to_faces[1..] {
            if f.0 < best.0 {
                best = *f;
            }
        }
        best.1
    }
}
