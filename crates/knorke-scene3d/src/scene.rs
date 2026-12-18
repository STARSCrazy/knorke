//! The scene both 3D renderers read (3D-1 C5b): textures, grid rooms with their caches,
//! meshes, backdrops, emitters and lights, addressed by `Handle`. A frame is a [`DrawList`] over the scene.
//!
//! Order: the host changes the scene, calls [`Scene3d::prepare`] (the sync point, ADR 0008),
//! then hands `&Scene3d` and the frame's [`DrawList`] to a renderer. The list order is binding:
//! it decides depth ties, blend order and pick ids, exactly as the order of immediate draws.
//!
//! No `Snapshot`: render input, rebuilt by the host after a replay seek.

use knorke_types::{Handle, Slots};

use crate::backdrop::Backdrops;
use crate::grid::GridMap;
use crate::grid_mesh::GridMesh;
use crate::light::Lights;
use crate::mesh::{Mesh, MeshDraw};
use crate::particles::{Emitters, Particle};
use crate::sprite::Sprite;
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
    /// Backdrops and the legacy sky (texture ids checked against `textures`).
    pub backdrops: Backdrops,
    /// Persistent particle emitters, drawn by [`DrawItem::Emitters`].
    pub emitters: Emitters,
    /// Sun, ambient light and point lights; used by renderers with lighting on.
    pub lights: Lights,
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
    /// A sprite.
    Sprite(Sprite),
    /// The scene's emitters, with the grid that keeps rain and snow outdoors.
    Emitters(Option<Handle<SceneGrid>>),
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
