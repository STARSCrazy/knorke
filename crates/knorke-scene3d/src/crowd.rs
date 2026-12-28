//! One mesh at many places: grass, stones, trees, litter. The GPU renderer draws a [`Crowd`] with one draw call; the
//! CPU renderer (`knorke-render`) leaves it out.

use knorke_math::{Quat, Srgba8, Vec2, Vec3};
use knorke_types::{Handle, Revision, Seed, unit_f32};

use crate::mesh::Mesh;

/// Where one of a [`Crowd`] stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Where the mesh's origin comes to lie: its foot, for one that sways.
    pub at: Vec3,
    /// How it is turned, a unit quaternion.
    pub turn: Quat,
    /// Its size as a factor.
    pub scale: f32,
    /// Multiplied into the texture. Alpha is ignored.
    pub tint: Srgba8,
}

impl Placement {
    /// As the mesh is, at `at`.
    pub fn new(at: Vec3) -> Self {
        Self {
            at,
            turn: Quat::IDENTITY,
            scale: 1.0,
            tint: Srgba8::WHITE,
        }
    }
}

/// Many of one mesh, drawn by [`DrawItem::Crowd`](crate::scene::DrawItem::Crowd). All of it is
/// drawn as soon as some of it shows, so split a wide meadow into tiles.
#[derive(Clone, Debug)]
pub struct Crowd {
    mesh: Handle<Mesh>,
    places: Vec<Placement>,
    /// How far the wind bends it, in radians per world unit of height and unit a second of
    /// [`Wind::velocity`]: about 0.1 for grass, 0.004 for a young tree, 0 for stones. The mesh must stand on
    /// its origin.
    pub bend: f32,
    revision: Revision,
}

impl Crowd {
    /// Stiff ones of `mesh`, which has no pose, at `places`.
    pub fn new(mesh: Handle<Mesh>, places: impl IntoIterator<Item = Placement>) -> Self {
        let mut crowd = Self {
            mesh,
            places: Vec::new(),
            bend: 0.0,
            revision: Revision::default(),
        };
        crowd.set_places(places);
        crowd
    }

    /// Moves them; the GPU renderer then writes all of them anew.
    pub fn set_places(&mut self, places: impl IntoIterator<Item = Placement>) {
        self.places.clear();
        self.places.extend(places);
        self.revision.bump();
    }

    /// Where they stand.
    pub fn places(&self) -> &[Placement] {
        &self.places
    }

    /// What stands there.
    pub fn mesh(&self) -> Handle<Mesh> {
        self.mesh
    }

    /// Changes with the places.
    pub fn revision(&self) -> Revision {
        self.revision
    }
}

/// The wind over the scene. It bends the [`Crowd`]s and carries the [`Swarm`](crate::swarm::Swarm)s; how, follows from
/// the frame time alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wind {
    /// Where it blows and how fast, in world units a second.
    pub velocity: Vec3,
    /// How much gusts add to it and take from it, 0 = steady to 1. They travel with the wind, so a new velocity shifts
    /// them.
    pub gusts: f32,
}

/// Places at random on the ground between the corners `low` and `high` (x and z), never closer to each other than
/// `spacing` and about one in three squares of that side, turned any way around y. `height` gives the ground at (x, z), or
/// `None` where nothing grows.
///
/// Which places there are depends on `seed` and `spacing` alone: areas side by side fit together without a seam or a
/// gap.
pub fn scatter(
    seed: Seed,
    (low, high): (Vec2, Vec2),
    spacing: f32,
    height: impl Fn(f32, f32) -> Option<f32>,
) -> Vec<Placement> {
    // one candidate a cell; of two too close to each other the one that drew the lower lot goes (Matérn 1960, type II)
    let cell = 0.8 * spacing;
    let candidate = |x: i64, z: i64| {
        let own = seed.derive(x as u64).derive(z as u64);
        let r = |k: u64| unit_f32(own.derive(k).0);
        let at = Vec2::new((x as f32 + r(0)) * cell, (z as f32 + r(1)) * cell);
        (at, own.derive(2).0, r(3))
    };
    let cells = |low: f32, high: f32| (low / cell).floor() as i64..=(high / cell).floor() as i64;
    let mut out = Vec::new();
    if !(spacing > 0.0) {
        return out;
    }
    for z in cells(low.y, high.y) {
        for x in cells(low.x, high.x) {
            let (at, lot, turn) = candidate(x, z);
            if at.x < low.x || at.y < low.y || at.x >= high.x || at.y >= high.y {
                continue;
            }
            let crowded = (-2..=2).any(|dz| {
                (-2..=2).any(|dx| {
                    let (other, its, _) = candidate(x + dx, z + dz);
                    its > lot && other.distance(at) < spacing
                })
            });
            if crowded {
                continue;
            }
            let Some(y) = height(at.x, at.y) else {
                continue;
            };
            let up = Vec3::new(0.0, 1.0, 0.0);
            out.push(Placement {
                turn: Quat::from_axis_angle(up, core::f32::consts::TAU * turn),
                ..Placement::new(Vec3::new(at.x, y, at.y))
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scattered_places_keep_apart_and_tiles_fit_together() {
        let v = Vec2::new;
        let on = |x: f32, _: f32| (x < 8.0).then_some(0.5 * x);
        let all = scatter(Seed(7), (v(-10.0, -10.0), v(10.0, 10.0)), 0.5, on);
        assert!(all.iter().all(|p| p.at.x < 8.0 && p.at.y == 0.5 * p.at.x));
        let share = all.len() as f32 * 0.25 / (18.0 * 20.0);
        assert!((0.3..0.4).contains(&share), "{share}");
        for (i, a) in all.iter().enumerate() {
            let near = all[..i].iter().any(|b| {
                let (a, b) = (a.at, b.at);
                v(a.x - b.x, a.z - b.z).length() < 0.5
            });
            assert!(!near, "{a:?}");
        }
        // no hole a blade could fill twice over
        let holes = (0..1000).filter(|k| {
            let at = v((k % 40) as f32 * 0.4 - 9.0, (k / 40) as f32 * 0.7 - 9.0);
            !all.iter().any(|p| v(p.at.x, p.at.z).distance(at) < 1.0)
        });
        assert!(holes.count() < 5);
        let mut tiles = Vec::new();
        for (from, to) in [(-10.0, 0.3), (0.3, 10.0)] {
            tiles.extend(scatter(Seed(7), (v(from, -10.0), v(to, 10.0)), 0.5, on));
        }
        assert_eq!(tiles.len(), all.len());
        assert!(all.iter().all(|p| tiles.contains(p)));
        assert!(scatter(Seed(7), (v(0.0, 0.0), v(1.0, 1.0)), 0.0, on).is_empty());
    }
}
