//! Triangle meshes with face normals computed once at insertion (3D-1 C4).
//!
//! A host keeps meshes in a [`knorke_types::Slots<Mesh>`] and addresses them by
//! `Handle<Mesh>`; the draw parameters travel separately as [`MeshDraw`]. The renderer reads the
//! cached normals instead of recomputing them for every triangle and frame.

use knorke_math::{Vec3, Vec3Ext};
use knorke_types::Revision;

use crate::blend::BLEND_NONE;
use crate::sprite::Vertex;

/// Face normal of one triangle. Clockwise on screen when seen from the front, matching the grid
/// quads. The one formula both the cached and the immediate path use, so both draw the same bits.
#[inline]
pub fn face_normal(t: &[Vertex; 3]) -> Vec3 {
    let w: [Vec3; 3] = std::array::from_fn(|i| Vec3::new(t[i].x, t[i].y, t[i].z));
    (w[2] - w[0]).cross(w[1] - w[0]).normalized()
}

/// A triangle list (three vertices per triangle) with one face normal per triangle.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    verts: Vec<Vertex>,
    normals: Vec<Vec3>,
    /// Bumped by every `set_vertices`, so a GPU copy knows when it is stale.
    revision: Revision,
}

impl Mesh {
    /// Copies the vertices and computes the normals. Trailing vertices that make no full
    /// triangle are dropped, as the immediate draw ignores them too.
    pub fn new(verts: &[Vertex]) -> Self {
        let mut m = Self::default();
        m.set_vertices(verts);
        m
    }

    /// Replaces the vertices and recomputes the normals, reusing both buffers.
    pub fn set_vertices(&mut self, verts: &[Vertex]) {
        let tris = verts.as_chunks::<3>().0;
        self.verts.clear();
        self.verts.extend_from_slice(&verts[..tris.len() * 3]);
        self.normals.clear();
        self.normals.extend(tris.iter().map(face_normal));
        self.revision.bump();
    }

    /// Changes with every [`Mesh::set_vertices`] (also the one of [`Mesh::new`]).
    pub fn revision(&self) -> Revision {
        self.revision
    }

    /// The vertices, three per triangle.
    pub fn vertices(&self) -> &[Vertex] {
        &self.verts
    }

    /// One face normal per triangle.
    pub fn normals(&self) -> &[Vec3] {
        &self.normals
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.normals.len()
    }
}

/// How one mesh is drawn; the same parameters as `Renderer::draw_triangles_ex`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshDraw {
    /// Texture id; negative draws nothing.
    pub texture: i32,
    /// Light factor.
    pub light: f32,
    /// Cull back faces.
    pub cull: bool,
    /// Casts shadows (only opaque or stippled meshes do).
    pub cast: bool,
    /// Reported by `pick`.
    pub tag: u32,
    /// Opacity for `blend`.
    pub alpha: f32,
    /// `BLEND_NONE`, `BLEND_ALPHA` or `BLEND_ADD`.
    pub blend: i32,
}

impl MeshDraw {
    /// Opaque, lit with `light`, casting shadows, tag 0: what `draw_triangles` does.
    pub fn new(texture: i32, light: f32, cull: bool) -> Self {
        Self {
            texture,
            light,
            cull,
            cast: true,
            tag: 0,
            alpha: 1.0,
            blend: BLEND_NONE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vertex {
        Vertex {
            x,
            y,
            z,
            u: 0.0,
            v: 0.0,
        }
    }

    #[test]
    fn normals_per_triangle_and_partial_triangle_dropped() {
        let verts = [
            v(0.0, 0.0, 0.0),
            v(0.0, 1.0, 0.0),
            v(1.0, 0.0, 0.0),
            v(5.0, 5.0, 5.0),
        ];
        let mut m = Mesh::new(&verts);
        assert_eq!(m.vertices().len(), 3);
        assert_eq!(m.triangle_count(), 1);
        assert_eq!(m.normals()[0], Vec3::new(0.0, 0.0, 1.0));
        let first = m.revision();
        m.set_vertices(&verts[..2]);
        assert_ne!(m.revision(), first);
        assert_eq!(m.triangle_count(), 0);
        assert!(m.vertices().is_empty());
    }
}
