//! Standard 3D physics types and the explicit 2D collision query adapter.
//!
//! The 2D adapter implements the collision query contract (ADR 0026 point 7, ADR 0034):
//! AI, perception and game code that ask `knorke_collision::Query` see the bodies of a
//! `knorke_physics::World::<knorke_physics::D2>` without knowing the physics.
//!
//! Every physics body (static ones included) is a `Target::Body` with its slot index; there
//! are no `Target::Wall`s – walls are static bodies. `Filter::mask` is matched against the
//! bodies' collision groups. Sensors are not seen.

use core::cell::RefCell;
use knorke_collision::{Body, Filter, Hit, Query, Shape, Target};
use knorke_math::{Ray2, Rot2, Vec2};
use knorke_physics::{BodyHandle, D2, QueryFilter, Shape2};
pub use knorke_physics::{Liquid, World, grains};

pub mod detail;

/// Read-only view of a [`World<D2>`] as a [`Query`].
pub struct PhysicsQuery<'w> {
    world: &'w World<D2>,
    scratch: RefCell<Vec<BodyHandle<D2>>>,
}

impl<'w> PhysicsQuery<'w> {
    /// A view of `world`. Keep it across queries: its overlap buffer is reused.
    pub fn new(world: &'w World<D2>) -> Self {
        Self {
            world,
            scratch: RefCell::new(Vec::new()),
        }
    }

    fn filter(&self, f: &Filter) -> QueryFilter<D2> {
        QueryFilter {
            mask: f.mask,
            exclude: f.ignore.and_then(|b| self.world.handle_at(b.0)),
            ..QueryFilter::all()
        }
    }
}

fn shape2(s: &Shape) -> (Shape2, Vec2) {
    match *s {
        Shape::Circle(c) => (Shape2::circle(c.radius), c.center),
        Shape::Aabb(b) => (Shape2::cuboid(b.half_extents()), b.center()),
    }
}

impl Query for PhysicsQuery<'_> {
    fn raycast(&self, ray: &Ray2, max_t: f32, filter: &Filter) -> Option<Hit> {
        let hit = self
            .world
            .raycast(ray.origin, ray.dir, max_t, &self.filter(filter))?;
        Some(Hit {
            target: Target::Body(Body(hit.body.index())),
            t: hit.t,
            point: ray.origin + ray.dir * hit.t,
            normal: hit.normal,
        })
    }

    fn shape_cast(&self, shape: &Shape, dir: Vec2, max_t: f32, filter: &Filter) -> Option<Hit> {
        let (s, at) = shape2(shape);
        let hit =
            self.world
                .shape_cast(&s, at, Rot2::IDENTITY, dir, max_t, &self.filter(filter))?;
        Some(Hit {
            target: Target::Body(Body(hit.body.index())),
            t: hit.t,
            point: at + dir * hit.t,
            normal: hit.normal,
        })
    }

    fn overlap(&self, shape: &Shape, filter: &Filter, out: &mut Vec<Target>) {
        out.clear();
        let (s, at) = shape2(shape);
        let mut found = self.scratch.borrow_mut();
        self.world
            .overlap(&s, at, Rot2::IDENTITY, &self.filter(filter), &mut found);
        out.extend(found.iter().map(|h| Target::Body(Body(h.index()))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_math::{Circle, Vec2};
    use knorke_physics::{BodyDesc, Settings};

    #[test]
    fn default_world_has_three_axes_and_z_up_gravity() {
        let world: World = World::default();
        assert_eq!(
            world.settings().gravity,
            knorke_math::Vec3::new(0.0, 0.0, -9.81)
        );
    }

    #[test]
    fn guards_see_physics_bodies_through_the_query_contract() {
        let mut w = World::<D2>::new(Settings::new(Vec2::ZERO));
        let wall = w
            .insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.5, 2.0))).at(Vec2::new(4.0, 0.0)))
            .unwrap();
        let crate_ = w
            .insert(&BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.4))).at(Vec2::new(8.0, 0.0)))
            .unwrap();
        let q = PhysicsQuery::new(&w);
        let ray = Ray2::new(Vec2::ZERO, Vec2::X);
        let hit = q.raycast(&ray, 20.0, &Filter::ALL).unwrap();
        assert_eq!(hit.target, Target::Body(Body(wall.index())));
        assert!((hit.t - 3.5).abs() < 1e-3);
        let hit = q
            .raycast(&ray, 20.0, &Filter::all_but(Body(wall.index())))
            .unwrap();
        assert_eq!(hit.target, Target::Body(Body(crate_.index())));
        let ball = Shape::Circle(Circle::new(Vec2::ZERO, 0.5));
        let hit = q.shape_cast(&ball, Vec2::X, 20.0, &Filter::ALL).unwrap();
        assert!((hit.t - 3.0).abs() < 1e-3, "{hit:?}");
        let mut out = Vec::new();
        q.overlap(
            &Shape::Circle(Circle::new(Vec2::new(6.0, 0.0), 2.5)),
            &Filter::ALL,
            &mut out,
        );
        assert_eq!(
            out,
            vec![
                Target::Body(Body(wall.index())),
                Target::Body(Body(crate_.index()))
            ]
        );
    }
}
