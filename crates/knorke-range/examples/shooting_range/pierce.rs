//! Counts what comes through loose clothes: an oracle for `knorke_animation::Cloth` that knows
//! nothing of how it works. It takes every triangle as drawn.

use knorke_animation::{Binding, Xform, skin};
use knorke_figure::model::Model;
use knorke_math::{Vec3, Vec3Ext, det};
use knorke_range::view::View;

/// How far something may have come through and still count.
const DEEP: f32 = 0.06;

type Triangle = [Vec3; 3];

/// What lies below loose clothes.
pub(crate) struct Skin {
    points: Vec<Vec3>,
    bindings: Vec<Binding>,
    /// Per triangle the joint it hangs on most.
    joints: Vec<u16>,
    /// Per loose piece the joints that lie on it.
    outer: Vec<Vec<u16>>,
    posed: Vec<Vec3>,
}

/// Square centimetres that came through, and pairs of triangles that cross.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Pierced {
    pub(crate) area: f32,
    pub(crate) crossings: u32,
}

impl Skin {
    /// All of `model` that is neither loose nor hair.
    pub(crate) fn new(model: &Model) -> Self {
        let loose = model.parts.iter().filter_map(|p| p.loose.as_ref());
        let swings = |j: &u16| model.chains.iter().any(|c| c.joints.contains(j));
        let mut skin = Self {
            points: Vec::new(),
            bindings: Vec::new(),
            joints: Vec::new(),
            outer: loose.map(|l| l.outer.clone()).collect(),
            posed: Vec::new(),
        };
        for p in model.parts.iter().filter(|p| p.loose.is_none()) {
            if p.bindings.iter().any(|b| b.joints.iter().any(swings)) {
                continue;
            }
            let at = p.vertices.iter().map(|v| Vec3::new(v.x, v.y, v.z));
            skin.points.extend(at);
            skin.bindings.extend_from_slice(&p.bindings);
            let most = p.bindings.iter().step_by(3).map(Binding::most);
            skin.joints.extend(most);
        }
        skin
    }

    /// What came through each loose piece of guard 0 in the last picture: the skin, and the
    /// piece before it.
    pub(crate) fn pierced(&mut self, view: &View<'_>, palette: &[Xform]) -> Vec<Pierced> {
        skin(&self.points, &self.bindings, palette, &mut self.posed);
        let body = self.posed.as_chunks::<3>().0;
        let worn: Vec<Vec<Triangle>> = (view.worn(0))
            .map(|corners| corners.collect::<Vec<_>>().as_chunks::<3>().0.to_vec())
            .collect();
        let mut out = Vec::new();
        for (i, cloth) in worn.iter().enumerate() {
            let on = body.iter().zip(&self.joints);
            let mut below: Vec<Triangle> = on
                .filter(|&(_, joint)| !self.outer[i].contains(joint))
                .map(|(t, _)| *t)
                .collect();
            below.extend(worn[..i].iter().flatten());
            out.push(through(cloth, below));
        }
        out
    }
}

fn through(cloth: &[Triangle], mut below: Vec<Triangle>) -> Pierced {
    /// Cells a metre.
    const CELLS: f32 = 16.0;
    let mid = |t: &Triangle| (t[0] + t[1] + t[2]) * (1.0 / 3.0);
    let cell = |p: Vec3| (p * CELLS).to_array().map(|v| v.floor() as i32);
    below.sort_by_cached_key(|t| cell(mid(t)));
    let cells: Vec<_> = below.iter().map(|t| cell(mid(t))).collect();
    let mut out = vec![false; below.len()];
    let mut p = Pierced::default();
    for c in cloth {
        let middle = mid(c);
        let round = c.iter().map(|&q| (q - middle).length()).fold(0.0, det::max);
        let n = (c[2] - c[0]).cross(c[1] - c[0]);
        let far = Vec3::new(1.0, 1.0, 1.0) * (round + DEEP);
        let (low, high) = (cell(middle - far), cell(middle + far));
        let rows = (low[0]..=high[0]).flat_map(|x| (low[1]..=high[1]).map(move |y| [x, y]));
        let near = rows.flat_map(|[x, y]| {
            let to = |z| cells.partition_point(|c| *c < [x, y, z]);
            to(low[2])..to(high[2] + 1)
        });
        for k in near {
            let t = &below[k];
            let m = mid(t);
            if (m - middle).length_squared() > (round + DEEP) * (round + DEEP) {
                continue;
            }
            let own = (t[2] - t[0]).cross(t[1] - t[0]);
            if own.dot(n) > 0.0 && hit(m, m - own.normalized() * DEEP, c) {
                out[k] = true;
            }
            let sides = |a: &Triangle, b: &Triangle| (0..3).any(|i| hit(a[i], a[(i + 1) % 3], b));
            p.crossings += u32::from(sides(t, c) || sides(c, t));
        }
    }
    let area = |t: &Triangle| (t[1] - t[0]).cross(t[2] - t[0]).length() * 0.5e4;
    let shown = below.iter().zip(out).filter(|(_, o)| *o);
    p.area = shown.map(|(t, _)| area(t)).sum();
    p
}

/// Whether the way from `a` to `b` meets the triangle (Möller and Trumbore 1997).
fn hit(from: Vec3, to: Vec3, [a, b, c]: &Triangle) -> bool {
    let (ab, ac, off, way) = (*b - *a, *c - *a, from - *a, to - from);
    let p = way.cross(ac);
    let q = off.cross(ab);
    let per = 1.0 / ab.dot(p);
    let (u, v, far) = (off.dot(p) * per, way.dot(q) * per, ac.dot(q) * per);
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&far)
}
