//! Surfaces that change their form: a [`Morph`] mixes shapes (a closed lid, an open mouth) into
//! a skin and moves it with the joints.

use std::collections::BTreeMap;

use knorke_math::{Vec3, Vec3Ext};
use knorke_types::Diagnostic;

use crate::{Binding, Xform, blended, code};

/// One form of a surface, as what differs from its rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    /// What it is called, see [`crate::FACE`].
    pub name: String,
    /// The corners that move, and how far.
    pub moves: Vec<(u32, Vec3)>,
}

/// A skin with its forms. Corners in one place count as one point, so what is worked out per
/// frame does not grow with the triangles.
#[derive(Clone, Debug)]
pub struct Morph {
    /// Place, normal and joints of each point at rest.
    points: Vec<(Vec3, Vec3, Binding)>,
    /// The point of each corner.
    corners: Vec<u32>,
    /// Per form the points it moves: how far, and how the normal changes.
    forms: Vec<Vec<(u32, Vec3, Vec3)>>,
}

impl Morph {
    /// A skin of triangles, three `corners` each, with a unit normal and a binding per corner.
    /// `names` are the forms [`Morph::bend`] takes weights for, in that order; one the skin
    /// does not have stays without effect.
    ///
    /// Fails with `knorke.animation.morph` if the lists do not fit each other.
    pub fn new(
        corners: &[Vec3],
        normals: &[Vec3],
        bindings: &[Binding],
        forms: &[Form],
        names: &[&str],
    ) -> Result<Self, Diagnostic> {
        let count = corners.len();
        let moves = forms.iter().flat_map(|f| &f.moves);
        if !count.is_multiple_of(3)
            || normals.len() != count
            || bindings.len() != count
            || moves.into_iter().any(|m| m.0 as usize >= count)
        {
            return Err(Diagnostic::error(
                code("knorke.animation.morph"),
                format!("normals, bindings or forms do not fit {count} corners in triangles"),
            ));
        }
        let mut known = BTreeMap::new();
        let mut points: Vec<(Vec3, Vec3, Binding)> = Vec::new();
        let point = |((&at, &normal), &binding): ((&Vec3, &Vec3), &Binding)| {
            let key = [at.x, at.y, at.z].map(f32::to_bits);
            *known.entry(key).or_insert_with(|| {
                points.push((at, normal, binding));
                points.len() as u32 - 1
            })
        };
        let corners: Vec<u32> = corners
            .iter()
            .zip(normals)
            .zip(bindings)
            .map(point)
            .collect();
        let forms = names.iter().map(|name| {
            let Some(form) = forms.iter().find(|f| f.name == *name) else {
                return Vec::new();
            };
            let mut moved: Vec<_> = (form.moves.iter())
                .map(|&(corner, way)| (corners[corner as usize], way, Vec3::default()))
                .collect();
            moved.sort_by_key(|m| m.0);
            moved.dedup_by_key(|m| m.0);
            turn_normals(&points, &corners, &mut moved);
            moved
        });
        Ok(Self {
            forms: forms.collect(),
            points,
            corners,
        })
    }

    /// The skin with `weights` of its forms (0 at rest, 1 the whole form) in the pose of
    /// `palette` ([`crate::Skeleton::palette`]), into `out`: place and normal per point, for
    /// [`Morph::corners`]. Allocates only while `out` grows.
    ///
    /// # Panics
    ///
    /// If `palette` lacks a joint of the skin.
    pub fn bend(&self, weights: &[f32], palette: &[Xform], out: &mut Vec<(Vec3, Vec3)>) {
        out.clear();
        out.extend(self.points.iter().map(|&(at, normal, _)| (at, normal)));
        for (form, &weight) in self.forms.iter().zip(weights) {
            if weight == 0.0 {
                continue;
            }
            for &(i, way, turn) in form {
                let (at, normal) = &mut out[i as usize];
                *at += way * weight;
                *normal += turn * weight;
            }
        }
        for ((at, normal), (_, _, binding)) in out.iter_mut().zip(&self.points) {
            let joint = blended(binding, palette);
            *at = joint.apply(*at);
            *normal = joint.rotation.rotate(normal.normalized());
        }
    }

    /// The point of each corner, as an index into what [`Morph::bend`] wrote.
    pub fn corners(&self) -> &[u32] {
        &self.corners
    }
}

/// How the normals of the `moved` points differ with the whole form.
fn turn_normals(
    points: &[(Vec3, Vec3, Binding)],
    corners: &[u32],
    moved: &mut [(u32, Vec3, Vec3)],
) {
    let find = |moved: &[(u32, Vec3, Vec3)], i: u32| moved.binary_search_by_key(&i, |m| m.0).ok();
    let mut sums = vec![[Vec3::default(); 2]; moved.len()];
    for triangle in corners.as_chunks::<3>().0 {
        let own = triangle.map(|i| find(moved, i));
        if own == [None; 3] {
            continue;
        }
        let rest = triangle.map(|i| points[i as usize].0);
        let way = own.map(|m| m.map_or(Vec3::default(), |m| moved[m].1));
        let across = |[a, b, c]: [Vec3; 3]| (b - a).cross(c - a);
        let before = across(rest);
        let after = across([0, 1, 2].map(|k| rest[k] + way[k]));
        for m in own.into_iter().flatten() {
            sums[m][0] += before;
            sums[m][1] += after;
        }
    }
    for ((i, _, turn), [before, after]) in moved.iter_mut().zip(sums) {
        // Triangles may turn either way round; the skin's own normal says which side is out.
        let out = points[*i as usize].1;
        let side = if before.dot(out) < 0.0 { -1.0 } else { 1.0 };
        *turn = (after.normalized() - before.normalized()) * side;
    }
}
