//! The scene both 3D renderers read (3D-1 C5b): textures, grid rooms with their caches,
//! meshes, backdrops, emitters and lights, addressed by `Handle`. A frame is a [`DrawList`] over the scene.
//!
//! Order: the host changes the scene, calls [`Scene3d::prepare`] (the sync point, ADR 0008),
//! then hands `&Scene3d` and the frame's [`DrawList`] to a renderer. The list order is binding:
//! it decides depth ties, blend order and pick ids, exactly as the order of immediate draws.
//!
//! No `Snapshot`: render input, rebuilt by the host after a replay seek.

use knorke_math::{Srgba8, Vec3};
use knorke_types::{Handle, Slots};

use crate::backdrop::Backdrops;
use crate::crowd::{Crowd, Wind};
use crate::grid::GridMap;
use crate::grid_mesh::GridMesh;
use crate::hair::Hairs;
use crate::light::Lights;
use crate::mesh::{Mesh, MeshDraw};
use crate::particles::{Emitters, Particle};
use crate::sprite::Sprite;
use crate::swarm::{Ribbon, Swarm};
use crate::textures::Textures;

/// A grid room with its quad cache, kept current by [`Scene3d::prepare`].
#[derive(Clone, Debug)]
pub struct SceneGrid {
    /// The map; every change marks its columns for the next `prepare`.
    pub map: GridMap,
    mesh: GridMesh,
}

impl SceneGrid {
    /// A grid with an empty cache (filled by the next `prepare`).
    pub fn new(map: GridMap) -> Self {
        Self {
            map,
            mesh: GridMesh::new(),
        }
    }

    /// The quad cache; stale until the next `prepare` after a change.
    pub fn mesh(&self) -> &GridMesh {
        &self.mesh
    }
}

/// Textures, grids, meshes, backdrops, emitters and lights of one 3D scene.
#[derive(Default)]
pub struct Scene3d {
    /// Texture store (ids are `i32`, as in the draw parameters).
    pub textures: Textures,
    /// Grid rooms.
    pub grids: Slots<SceneGrid>,
    /// Triangle meshes with cached normals.
    pub meshes: Slots<Mesh>,
    /// Single hairs for hairstyles near the eye ([`MeshDraw::hairs`]).
    pub hairs: Slots<Hairs>,
    /// Meshes at many places each; the GPU renderer's alone.
    pub crowds: Slots<Crowd>,
    /// Particles by the ten thousand; the GPU renderer's alone.
    pub swarms: Slots<Swarm>,
    /// Trails through the air; the GPU renderer's alone.
    pub ribbons: Slots<Ribbon>,
    /// What bends the crowds and carries the swarms.
    pub wind: Wind,
    /// Backdrops and the legacy sky (texture ids checked against `textures`).
    pub backdrops: Backdrops,
    /// Persistent particle emitters, drawn by [`DrawItem::Emitters`].
    pub emitters: Emitters,
    /// Sun, ambient light and point lights; used by renderers with lighting on.
    pub lights: Lights,
    /// Traces on what is solid, over everything opaque; the GPU renderer's alone.
    pub stains: Vec<Stain>,
    /// Round limbs that shade what is near them; the GPU renderer's alone, with lighting on.
    pub capsules: Vec<Capsule>,
    /// Banks of fog, lit by sun and lamps past what stands in their light; the GPU renderer's
    /// alone, and only with lighting. The first [`MAX_FOGS`] count.
    pub fogs: Vec<FogBank>,
}

/// A limb of a figure, or any round thing, as what shades the ground under it and the wall beside
/// it very softly: a rod with round ends, itself not drawn. It takes from the light around what a
/// real one of this shape would, which grounds a figure in the shade too, where nothing casts a
/// shadow. A figure takes about ten: head, chest, hips, two for each arm and leg. The skin a
/// capsule lies in stays as it is, other limbs are shaded. The light of lamps is not touched, and
/// the probe's pictures are taken without capsules.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Capsule {
    /// One end of the axis.
    pub a: Vec3,
    /// The other end; the same as `a` makes it a ball.
    pub b: Vec3,
    /// How far it reaches around the axis; not above 0 = none.
    pub radius: f32,
    /// It shades the sun too, without a shadow map: the edge of that shadow widens by this much
    /// to both sides for each unit of way (0.3 = a hazy day). 0 = not at all, for a limb whose
    /// mesh casts into the shadow map already.
    pub soft: f32,
}

/// Most [`FogBank`]s of a picture.
pub const MAX_FOGS: usize = 32;

/// A bank of fog or a cloud of smoke or dust in one place. It lies over what is opaque;
/// see-through draws come after it and stay clear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FogBank {
    /// Its middle.
    pub at: Vec3,
    /// Half its size along x, y and z.
    pub half: Vec3,
    /// An ellipsoid, or else a box.
    pub round: bool,
    /// Share of that half size (0..1) over which it thins out towards its edge.
    pub soft: f32,
    /// Share of the light lost per world unit within (0.3 = thick fog).
    pub density: f32,
    /// What it makes of the light: white is fog, dark grey is smoke. Alpha is ignored.
    pub color: Srgba8,
    /// Light it gives itself, colour and strength: what one sees where it is too thick to look
    /// through. It lights nothing else.
    pub glow: (Srgba8, f32),
}

impl Default for FogBank {
    /// White fog, two units high, that thins out from its middle.
    fn default() -> Self {
        Self {
            at: Vec3::default(),
            half: Vec3::new(4.0, 1.0, 4.0),
            round: true,
            soft: 1.0,
            density: 0.3,
            color: Srgba8::WHITE,
            glow: (Srgba8::BLACK, 0.0),
        }
    }
}

/// A trace on a surface, such as a bullet hole, soot or blood. It has no surface of its own: all
/// opaque things within it take its colour, so it runs over edges and round shapes without a
/// gap. What comes to stand in it is stained too, which `depth` keeps small.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stain {
    /// Its middle, on the surface.
    pub at: Vec3,
    /// How far it reaches.
    pub radius: f32,
    /// Along this unit vector it reaches only `depth` far; the zero vector makes it a ball.
    pub normal: Vec3,
    /// See `normal`.
    pub depth: f32,
    /// What the light of the surface is multiplied by: white leaves it as it is. Alpha is ignored.
    pub color: Srgba8,
    /// Share of the radius (0..1) over which it fades out.
    pub soft: f32,
    /// How ragged its edge is: 0 = round, 1 = splashed.
    pub ragged: f32,
    /// It is drawn out this far to both sides of `at`; the zero vector leaves it round.
    pub along: Vec3,
    /// How deep it is pressed in, 0 to 1, as a foot into sand: its wall towards the sun lies in
    /// shade and the other one shines, with a low rim around it. Shows in the sun only.
    pub dent: f32,
}

impl Default for Stain {
    /// Leaves everything as it is: no reach, no colour, round and flat.
    fn default() -> Self {
        Self {
            at: Vec3::default(),
            radius: 0.0,
            normal: Vec3::default(),
            depth: 0.0,
            color: Srgba8::WHITE,
            soft: 0.0,
            ragged: 0.0,
            along: Vec3::default(),
            dent: 0.0,
        }
    }
}

impl Scene3d {
    /// An empty scene.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sync point: rebuilds the cache of every changed grid column. Allocates only while caches
    /// grow.
    pub fn prepare(&mut self) {
        for (_, g) in self.grids.iter_mut() {
            g.mesh.refresh(&mut g.map);
        }
    }
}

/// One entry of a [`DrawList`].
#[derive(Clone, Copy, Debug)]
pub enum DrawItem {
    /// A grid room from its cache.
    Grid(Handle<SceneGrid>),
    /// A mesh with its draw parameters.
    Mesh(Handle<Mesh>, MeshDraw),
    /// A crowd, all of it with the same draw parameters: always opaque, dry, without face or
    /// hairs. Near the end of [`MeshDraw::sight`] one after the other goes in a fine pattern.
    Crowd(Handle<Crowd>, MeshDraw),
    /// A sprite.
    Sprite(Sprite),
    /// The scene's emitters, with the grid that keeps rain and snow outdoors.
    Emitters(Option<Handle<SceneGrid>>),
    /// A swarm. It is drawn with the transparent things, as a whole at the depth of its source.
    Swarm(Handle<Swarm>),
    /// A ribbon, drawn as a whole at the depth of its middle point.
    Ribbon(Handle<Ribbon>),
    /// One particle of the host's, as a particle list draws it (no stretch).
    Particle(Particle),
}

/// What one frame draws, in order. Reused between frames (`clear` keeps the capacity).
#[derive(Clone, Debug, Default)]
pub struct DrawList {
    items: Vec<DrawItem>,
}

impl DrawList {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes all items, keeping the capacity.
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Appends an item.
    pub fn push(&mut self, item: DrawItem) {
        self.items.push(item);
    }

    /// The items in draw order.
    pub fn items(&self) -> &[DrawItem] {
        &self.items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_makes_grid_caches_current() {
        let mut s = Scene3d::new();
        let h = s.grids.insert(SceneGrid::new(GridMap::new(4, 4, 1.0)));
        let current = |s: &Scene3d| {
            let g = s.grids.get(h).unwrap();
            g.mesh().is_current(&g.map)
        };
        assert!(!current(&s));
        s.prepare();
        assert!(current(&s));
        s.grids
            .get_mut(h)
            .unwrap()
            .map
            .cell_mut(1, 1)
            .unwrap()
            .floor_height = 0.5;
        assert!(!current(&s));
        s.prepare();
        assert!(current(&s));
    }
}
