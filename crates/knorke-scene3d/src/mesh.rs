//! Triangle meshes with face normals computed once at insertion (3D-1 C4).
//!
//! A host keeps meshes in a [`knorke_types::Slots<Mesh>`] and addresses them by
//! `Handle<Mesh>`; the draw parameters travel separately as [`MeshDraw`]. The renderer reads the
//! cached normals instead of recomputing them for every triangle and frame.
//!
//! A figure (3D-3 C13) is one mesh with a [`Skin`], its body in the rest pose, and one
//! [`Mesh::posed`] for every place it stands: that one holds only its joints, and the GPU
//! renderer bends the body. The CPU renderer (`knorke-render`) knows face normals and vertices
//! alone: it draws a smooth mesh flat and a posed one not at all.

use knorke_math::{Quat, Srgba8, Vec3, Vec3Ext, det};
use knorke_types::{Handle, Revision};

use crate::blend::BLEND_NONE;
use crate::hair::HairShow;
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
    /// One per vertex, or none.
    smooth: Option<Vec<Vec3>>,
    /// One per vertex, or none.
    strands: Vec<Vec3>,
    /// One per vertex, or none.
    clung: Vec<Clung>,
    skin: Option<Skin>,
    pose: Option<Pose>,
    /// Bumped by every change, so a GPU copy knows when it is stale.
    revision: Revision,
}

/// Where a joint moves a point of the rest pose: a unit quaternion `[x, y, z, w]`, then a
/// translation and how its skin gives way to a [`Press`]: `[x, y, z, soft]`, from 0.4 on fully to what
/// is not of the body, from 1.2 on to its own bones too.
pub type JointMotion = [[f32; 4]; 2];

/// Where a vertex of cloth goes when it is soaked ([`Mesh::with_clung`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clung {
    /// By so much, in the rest pose.
    pub by: Vec3,
    /// The normal there.
    pub normal: Vec3,
    /// How much is worn below: at 1 [`Wet::lining`] shows through and nothing of
    /// [`Wet::under`].
    pub covered: f32,
}

/// A wet place on a [`Mesh::posed`], in the rest pose of its body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Soak {
    /// Its middle.
    pub at: Vec3,
    /// How far it goes from there.
    pub radius: f32,
    /// How far the water has run down from it.
    pub run: f32,
    /// 0 = dry to 1 = soaked.
    pub much: f32,
    /// It is slime ([`Wet::slime`]), which lies on it.
    pub slime: bool,
}

/// Something hard in the scene that presses soft skin flat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    /// What it is.
    pub by: Hard,
    /// By how much skin close to where it presses bulges out along its surface.
    pub bulge: f32,
}

/// The shape of a [`Press`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hard {
    /// A bone of the same body between two ends, and how thick it is there. Only what is softest
    /// gives way to it: a thigh is not to flatten itself.
    Bone([(Vec3, f32); 2]),
    /// A ball: its middle and radius.
    Ball(Vec3, f32),
    /// A box: its middle, half its size and how it is turned.
    Box(Vec3, Vec3, Quat),
}

impl Hard {
    /// The way out of it at `p`, one unit long, and how far `p` is outside; below 0 it is inside.
    /// Out of a box never down.
    pub fn out(&self, p: Vec3) -> (Vec3, f32) {
        match *self {
            Self::Ball(at, r) => ((p - at).normalized(), (p - at).length() - r),
            Self::Bone([(a, r), (b, s)]) => {
                let (bone, off) = (b - a, p - a);
                let t = off.dot(bone) / det::max(bone.length_squared(), 1e-8);
                let t = t.clamp(0.0, 1.0);
                let off = off - bone * t;
                (off.normalized(), off.length() - r - (s - r) * t)
            }
            Self::Box(at, half, turn) => {
                let own = turn.inv_rotate(p - at);
                let side = |x: f32| 1.0_f32.copysign(x);
                let top = if own.y < 0.0 { -1e3 } else { own.y - half.y };
                let over = [
                    (Vec3::new(side(own.x), 0.0, 0.0), own.x.abs() - half.x),
                    (Vec3::new(0.0, 0.0, side(own.z)), own.z.abs() - half.z),
                    (Vec3::new(0.0, 1.0, 0.0), top),
                ];
                let far = over
                    .into_iter()
                    .reduce(|a, b| if b.1 > a.1 { b } else { a });
                let (way, far) = far.expect("three sides");
                (turn.rotate(way), far)
            }
        }
    }
}

impl Press {
    /// Where skin at `p` with the normal `n` goes that gives way by `soft` ([`JointMotion`]):
    /// what `Pressed` in `scene3d_skin.comp.hlsl` does, for clothes on top of it.
    pub fn moved(&self, p: Vec3, n: Vec3, soft: f32) -> Vec3 {
        const NEAR: f32 = 0.012;
        let much = match self.by {
            Hard::Bone(_) => (soft - 0.6) / 0.6,
            _ => 2.5 * soft,
        };
        let much = much.clamp(0.0, 1.0);
        let (out, gap) = self.by.out(p);
        let t = (1.0 - gap / 0.08).clamp(0.0, 1.0);
        let bulge = self.bulge * much * t * t * (3.0 - 2.0 * t);
        let p = p + (n - out * n.dot(out)) * bulge;
        if gap >= NEAR {
            return p;
        }
        p + out * ((NEAR * det::exp((gap - NEAR) / NEAR) - gap) * much)
    }
}

/// So many of them press on a mesh at once.
pub const PRESSES: usize = 8;

/// So many wet places a mesh shows at once.
pub const SOAKS: usize = 16;

/// Which joints each vertex of a [`Mesh`] hangs on, and how strongly.
#[derive(Clone, Debug)]
pub struct Skin {
    joints: Vec<[u16; 4]>,
    weights: Vec<[f32; 4]>,
    /// Per joint the box around its vertices in the rest pose; `None` without any.
    boxes: Vec<Option<(Vec3, Vec3)>>,
}

impl Skin {
    /// The joints of each vertex and its weights, which need no sum of 1. Weight 0 uses no joint.
    ///
    /// # Panics
    /// If the two differ in length.
    pub fn new(joints: Vec<[u16; 4]>, weights: Vec<[f32; 4]>) -> Self {
        assert_eq!(joints.len(), weights.len(), "weights for each vertex");
        Self {
            joints,
            weights,
            boxes: Vec::new(),
        }
    }

    /// Per vertex.
    pub fn joints(&self) -> &[[u16; 4]] {
        &self.joints
    }

    /// Per vertex.
    pub fn weights(&self) -> &[[f32; 4]] {
        &self.weights
    }

    /// Joints a pose must have.
    pub fn joint_count(&self) -> usize {
        self.boxes.len()
    }

    fn fit(&mut self, verts: &[Vertex]) {
        for (v, (joints, weights)) in verts.iter().zip(self.joints.iter().zip(&self.weights)) {
            let p = Vec3::new(v.x, v.y, v.z);
            for (&j, _) in joints.iter().zip(weights).filter(|&(_, &w)| w > 0.0) {
                let j = usize::from(j);
                if self.boxes.len() <= j {
                    self.boxes.resize(j + 1, None);
                }
                let (low, high) = self.boxes[j].get_or_insert((p, p));
                (*low, *high) = (lowest(*low, p), highest(*high, p));
            }
        }
    }

    /// Corners of a box around the body in this pose, a little larger than needed.
    pub fn bounds(&self, pose: &[JointMotion]) -> (Vec3, Vec3) {
        let mut all: Option<(Vec3, Vec3)> = None;
        for (&(low, high), &[[x, y, z, w], [tx, ty, tz, _]]) in self
            .boxes
            .iter()
            .zip(pose)
            .filter_map(|(b, j)| b.as_ref().map(|b| (b, j)))
        {
            let turn = Quat::from_xyzw(x, y, z, w);
            let half = (high - low) * 0.5;
            let middle = turn.rotate((low + high) * 0.5) + Vec3::new(tx, ty, tz);
            // blended joints swing a vertex a little out of the boxes of both
            let mut reach = Vec3::new(1.0, 1.0, 1.0) * (0.1 * half.length());
            for side in [
                Vec3::new(half.x, 0.0, 0.0),
                Vec3::new(0.0, half.y, 0.0),
                Vec3::new(0.0, 0.0, half.z),
            ] {
                let s = turn.rotate(side);
                reach += Vec3::new(s.x.abs(), s.y.abs(), s.z.abs());
            }
            let (low, high) = (middle - reach, middle + reach);
            all = Some(all.map_or((low, high), |(l, h)| (lowest(l, low), highest(h, high))));
        }
        all.unwrap_or_default()
    }
}

fn lowest(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(det::min(a.x, b.x), det::min(a.y, b.y), det::min(a.z, b.z))
}

fn highest(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(det::max(a.x, b.x), det::max(a.y, b.y), det::max(a.z, b.z))
}

/// How a [`Mesh::posed`] stands.
#[derive(Clone, Debug)]
pub struct Pose {
    body: Handle<Mesh>,
    joints: Vec<JointMotion>,
    soaks: Vec<Soak>,
    presses: Vec<Press>,
}

impl Pose {
    /// The mesh with the [`Skin`].
    pub fn body(&self) -> Handle<Mesh> {
        self.body
    }

    /// Per joint its motion from the rest pose into the scene.
    pub fn joints(&self) -> &[JointMotion] {
        &self.joints
    }

    /// Where it is wet, at most [`SOAKS`] places.
    pub fn soaks(&self) -> &[Soak] {
        &self.soaks
    }

    /// What presses on it, at most [`PRESSES`].
    pub fn presses(&self) -> &[Press] {
        &self.presses
    }
}

impl Soak {
    /// How wet the place `p` of the rest pose is, 0 to 1.
    pub fn wets(&self, p: Vec3) -> f32 {
        // `Soaked` of scene3d_skin.comp, without its uneven edge
        let mut off = p - self.at;
        if off.y < 0.0 {
            off.y = det::min(off.y + self.run, 0.0);
        }
        let t = ((self.radius - off.length()) / (0.3 * self.radius + 1e-6)).clamp(0.0, 1.0);
        self.much * t * t * (3.0 - 2.0 * t)
    }
}

impl Mesh {
    /// Copies the vertices and computes the normals. Trailing vertices that make no full
    /// triangle are dropped, as the immediate draw ignores them too.
    pub fn new(verts: &[Vertex]) -> Self {
        let mut m = Self::default();
        m.set_vertices(verts);
        m
    }

    /// Says for each vertex which way the strands of hair run there: a unit vector square to its
    /// normal. [`Finish::Hair`](crate::textures::Finish::Hair) shines across them; without, across
    /// the texture's v axis on each triangle by itself, so the shine jumps where hair bends.
    ///
    /// # Panics
    /// If there is not one for each vertex, or the mesh has no vertex normals.
    pub fn with_strands(mut self, strands: Vec<Vec3>) -> Self {
        let normals = self.smooth.as_ref().map(Vec::len);
        assert_eq!(
            normals,
            Some(strands.len()),
            "a normal and a strand per vertex"
        );
        self.strands = strands;
        self.revision.bump();
        self
    }

    /// See [`Mesh::with_strands`]; empty without.
    pub fn strands(&self) -> &[Vec3] {
        &self.strands
    }

    /// Says for each vertex of a mesh with a [`Skin`] where it lies when it is wet
    /// ([`Mesh::set_pose`]).
    ///
    /// # Panics
    /// If there is not one for each vertex.
    pub fn with_clung(mut self, clung: Vec<Clung>) -> Self {
        assert_eq!(clung.len(), self.verts.len(), "one per vertex");
        self.clung = clung;
        self.revision.bump();
        self
    }

    /// See [`Mesh::with_clung`]; empty without.
    pub fn clung(&self) -> &[Clung] {
        &self.clung
    }

    /// Shades the mesh round: one unit normal per vertex, towards the front.
    ///
    /// # Panics
    /// If there is not one for each vertex.
    pub fn with_vertex_normals(mut self, normals: Vec<Vec3>) -> Self {
        assert_eq!(normals.len(), self.verts.len(), "one normal per vertex");
        self.smooth = Some(normals);
        self.revision.bump();
        self
    }

    /// Hangs the vertices on joints. Drawn itself, the mesh stays in its rest pose.
    ///
    /// # Panics
    /// If the skin is for another number of vertices.
    pub fn with_skin(mut self, mut skin: Skin) -> Self {
        assert_eq!(
            skin.joints.len(),
            self.verts.len(),
            "joints for each vertex"
        );
        skin.fit(&self.verts);
        self.skin = Some(skin);
        self.revision.bump();
        self
    }

    /// The triangles of `body`, which has a [`Skin`], in a pose of their own. Draws nothing
    /// before the first [`Mesh::set_pose`]. A change of the body shows with the next one.
    pub fn posed(body: Handle<Mesh>) -> Self {
        Self {
            pose: Some(Pose {
                body,
                joints: Vec::new(),
                soaks: Vec::new(),
                presses: Vec::new(),
            }),
            ..Self::default()
        }
    }

    /// Moves the joints of a [`Mesh::posed`]; any other mesh stays as it is.
    pub fn set_pose(&mut self, joints: impl IntoIterator<Item = JointMotion>) {
        if let Some(pose) = &mut self.pose {
            pose.joints.clear();
            pose.joints.extend(joints);
            self.revision.bump();
        }
    }

    /// Makes a [`Mesh::posed`] wet in these places, of which the first [`SOAKS`] count.
    pub fn set_soaks(&mut self, soaks: &[Soak]) {
        if let Some(pose) = &mut self.pose {
            pose.soaks.clear();
            pose.soaks.extend(soaks.iter().take(SOAKS));
            self.revision.bump();
        }
    }

    /// Presses on the soft skin of a [`Mesh::posed`]; the first [`PRESSES`] count.
    pub fn set_presses(&mut self, presses: &[Press]) {
        if let Some(pose) = &mut self.pose {
            pose.presses.clear();
            pose.presses.extend(presses.iter().take(PRESSES));
            self.revision.bump();
        }
    }

    /// Replaces the vertices and recomputes the face normals, reusing both buffers. Vertex
    /// normals, skin and pose belong to the old ones and go.
    pub fn set_vertices(&mut self, verts: &[Vertex]) {
        (self.smooth, self.skin, self.pose) = (None, None, None);
        self.strands.clear();
        self.clung.clear();
        let tris = verts.as_chunks::<3>().0;
        self.verts.clear();
        self.verts.extend_from_slice(&verts[..tris.len() * 3]);
        self.normals.clear();
        self.normals.extend(tris.iter().map(face_normal));
        self.revision.bump();
    }

    /// [`Mesh::set_vertices`] with a unit normal each, as [`Mesh::with_vertex_normals`] takes
    /// them: for cloth, which changes in every frame.
    pub fn set_round(&mut self, verts: impl IntoIterator<Item = (Vertex, Vec3)>) {
        let mut verts_new = core::mem::take(&mut self.verts);
        let mut smooth = self.smooth.take().unwrap_or_default();
        verts_new.clear();
        smooth.clear();
        for (v, n) in verts {
            verts_new.push(v);
            smooth.push(n);
        }
        let whole = verts_new.len() - verts_new.len() % 3;
        verts_new.truncate(whole);
        smooth.truncate(whole);
        self.normals.clear();
        self.normals
            .extend(verts_new.as_chunks::<3>().0.iter().map(face_normal));
        self.verts = verts_new;
        self.smooth = Some(smooth);
        self.strands.clear();
        self.clung.clear();
        self.skin = None;
        self.pose = None;
        self.revision.bump();
    }

    /// Changes with every change of the mesh (also with [`Mesh::new`]).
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

    /// One normal per vertex, of a mesh that has them.
    pub fn vertex_normals(&self) -> Option<&[Vec3]> {
        self.smooth.as_deref()
    }

    /// The joints its vertices hang on.
    pub fn skin(&self) -> Option<&Skin> {
        self.skin.as_ref()
    }

    /// Of a [`Mesh::posed`], once it has joints.
    pub fn pose(&self) -> Option<&Pose> {
        self.pose.as_ref().filter(|p| !p.joints.is_empty())
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.normals.len()
    }
}

/// Per-instance changes to skin and eye shading on smooth GPU meshes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FaceLight {
    /// Cheek centres in world coordinates, metres.
    pub cheeks: [Vec3; 2],
    /// Local warmth and perspiration, each zero to one.
    pub flush: f32,
    /// Skin gloss from perspiration.
    pub sheen: f32,
    /// Pupil dilation relative to the texture, zero to one.
    pub pupil: f32,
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
    /// Farther from the eye than this (world units) it is not drawn; 0 = no limit. It still
    /// casts its shadow. The GPU renderer's alone.
    pub sight: f32,
    /// Darker and shinier where it is wet; the GPU renderer's alone, on opaque meshes with a
    /// normal per vertex.
    pub wet: Wet,
    /// Per-actor skin and eye response.
    pub face: FaceLight,
    /// Single hairs over the cards of a [`Mesh::posed`].
    pub hairs: Option<HairShow>,
    /// With `BLEND_ALPHA` on the GPU renderer: how much it bends what is seen through it, as glass
    /// and water do: the index of refraction - 1 (water 0.33, glass 0.5); 0 = not. The texture
    /// tints what shows through, its roughness blurs it, and `alpha` is how much of its own colour
    /// lies over it, 0 = clear. Of several one behind the other only the nearest shows.
    pub bend: f32,
    /// Lit only by the sun and the lamps it shares a bit with
    /// ([`channels`](crate::light::PointLight::channels)); all bits set = by every light. The GPU
    /// renderer's alone. Whatever is no mesh, grids and sprites, has all of them.
    pub channels: u8,
}

/// How wet a mesh is ([`MeshDraw::wet`]); by default dry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wet {
    /// Wet up to this height (world y).
    pub to: f32,
    /// 0 = dry to 1 = soaked.
    pub much: f32,
    /// What shows through where it is wet; its alpha says how much of it.
    pub under: Srgba8,
    /// The same where [`Clung::covered`] says that something is worn below.
    pub lining: Srgba8,
    /// The colour of slime on it; where that lies says [`Soak::slime`] or [`Wet::on`]. With an
    /// alpha `much` is slime too, not water.
    pub slime: Srgba8,
}

impl Wet {
    /// The normal of a vertex that is `much` wet, 0 to 1, for [`Mesh::set_round`]: its length
    /// tells the GPU renderer. Below 0 it is under so much slime.
    pub fn on(normal: Vec3, much: f32) -> Vec3 {
        // `WithWear` of scene3d_strand.hlsli, fully covered
        if much > 0.0 {
            normal * (11.0 + 0.9 * much)
        } else if much < 0.0 {
            normal * (20.0 - 0.9 * much)
        } else {
            normal
        }
    }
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
            sight: 0.0,
            wet: Wet::default(),
            face: FaceLight::default(),
            hairs: None,
            bend: 0.0,
            channels: u8::MAX,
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
    fn soft_skin_in_a_box_comes_out_of_its_near_side_and_hard_skin_stays() {
        let half = Vec3::new(0.5, 0.5, 0.5);
        let by = Hard::Box(Vec3::default(), half, Quat::IDENTITY);
        let press = Press { by, bulge: 0.0 };
        let skin = Vec3::new(0.0, 0.1, 0.45);
        let back = Vec3::new(0.0, 0.0, -1.0);
        assert_eq!(press.moved(skin, back, 0.0), skin);
        let out = press.moved(skin, back, 1.0);
        assert!(out.z > 0.5 && out.z < 0.513 && out.y == 0.1, "{out:?}");
    }

    #[test]
    fn the_bounds_hold_every_joint_and_new_vertices_drop_the_rest() {
        let verts = [v(0.0, 0.0, 0.0), v(0.0, 1.0, 0.0), v(1.0, 0.0, 0.0)];
        // joint 1 holds nothing, joint 7 has no weight
        let skin = Skin::new(
            vec![[0, 7, 0, 0], [2, 0, 0, 0], [0; 4]],
            vec![[1.0, 0.0, 0.0, 0.0]; 3],
        );
        let mut m = Mesh::new(&verts)
            .with_vertex_normals(vec![Vec3::new(0.0, 0.0, 1.0); 3])
            .with_strands(vec![Vec3::new(0.0, 1.0, 0.0); 3])
            .with_skin(skin);
        let skin = m.skin().unwrap();
        assert_eq!(skin.joint_count(), 3);
        let still = [[0.0, 0.0, 0.0, 1.0], [0.0; 4]];
        let up = [[0.0, 0.0, 0.0, 1.0], [0.0, 5.0, 0.0, 0.0]];
        let (low, high) = skin.bounds(&[still, [[0.0, 0.0, 0.0, 1.0], [99.0; 4]], up]);
        assert!(low.x <= 0.0 && low.y <= 0.0 && high.x >= 1.0 && high.y >= 6.0);
        assert!(high.x < 1.2 && high.y < 6.2, "{high:?}");
        m.set_vertices(&verts);
        assert!(m.skin().is_none() && m.vertex_normals().is_none());
        assert!(m.strands().is_empty());

        let mut posed = Mesh::posed(knorke_types::Slots::new().insert(Mesh::default()));
        assert!(posed.pose().is_none(), "no joints yet");
        posed.set_pose([still]);
        assert_eq!(posed.pose().unwrap().joints().len(), 1);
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

    #[test]
    fn set_round_replaces_vertices_normals_and_revision() {
        let v = |x: f32, y: f32| Vertex {
            x,
            y,
            z: 0.0,
            u: 0.0,
            v: 0.0,
        };
        let up = Vec3::new(0.0, 0.0, -1.0);
        let mut mesh = Mesh::default();
        let before = mesh.revision();
        // the fourth makes no triangle
        mesh.set_round([v(0.0, 0.0), v(0.0, 1.0), v(1.0, 0.0), v(5.0, 5.0)].map(|v| (v, up)));
        assert_eq!((mesh.triangle_count(), mesh.normals().len()), (1, 1));
        assert_eq!(mesh.vertex_normals(), Some(&[up; 3][..]));
        assert_ne!(mesh.revision(), before);
    }
}
