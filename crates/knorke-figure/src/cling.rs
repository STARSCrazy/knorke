//! How tops, trousers and hair lie when they are soaked: drawn to the body, and thin light cloth
//! lets the skin show through wherever no other piece of clothing lies below it.

use knorke_assets::MeshPart;
use knorke_math::{Vec3, det};
use knorke_scene3d::Clung;

use crate::hang::{normals_of, smooth, welded};

/// How far wet cloth stays off the skin.
const OFF: f32 = 0.004;
/// And off clothes below: they bend with other joints, and would come through at each step.
const OVER: f32 = 0.016;
/// Cloth so far from the body is drawn all the way to it, and from the second on not at all.
const DRAWN: [f32; 2] = [0.05, 0.12];

/// How hair lies when it is wet: nearer to the head.
pub(crate) fn flat(hair: &MeshPart, body: &MeshPart) -> Vec<Clung> {
    /// The share of the way it goes, metres at most, and how far from the skin that ends.
    const NEARER: (f32, f32, [f32; 2]) = (0.5, 0.02, [0.04, 0.1]);
    let out = outward(body);
    let skin: Vec<Vec3> = body.positions.iter().map(|&p| p.into()).collect();
    let nearest = Nearest::new(&skin);
    let clung = hair.positions.iter().map(|&p| {
        let p = Vec3::from(p);
        let by = nearest.to(p).map_or(Vec3::ZERO, |q| {
            let high = (p - skin[q]).dot(out[q]);
            let [near, far] = NEARER.2;
            let share = NEARER.0 * (1.0 - smooth((high - near) / (far - near)));
            out[q] * -det::min(det::max(high - OFF, 0.0) * share, NEARER.1)
        });
        Clung {
            by,
            normal: Vec3::ZERO,
            covered: 1.0,
        }
    });
    clung.collect()
}

fn outward(part: &MeshPart) -> Vec<Vec3> {
    match &part.normals {
        Some(own) => own.iter().map(|&n| n.into()).collect(),
        None => {
            let points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
            normals_of(&points, &part.indices, &welded(&points))
        }
    }
}

/// Finds the nearest of some points.
struct Nearest<'a> {
    points: &'a [Vec3],
    /// By height.
    order: Vec<u32>,
}

impl<'a> Nearest<'a> {
    fn new(points: &'a [Vec3]) -> Self {
        let mut order: Vec<u32> = (0..points.len() as u32).collect();
        let y = |i: u32| points[i as usize].y;
        order.sort_by(|&a, &b| y(a).total_cmp(&y(b)));
        Self { points, order }
    }

    /// The one nearest to `p`, no farther than the end of [`DRAWN`].
    fn to(&self, p: Vec3) -> Option<usize> {
        // from the same height up and down until nothing nearer can come
        let start = (self.order).partition_point(|&i| self.points[i as usize].y < p.y);
        let mut best = (DRAWN[1] * DRAWN[1], None);
        let mut look = |i: u32| {
            let off = self.points[i as usize] - p;
            if off.length_squared() < best.0 {
                best = (off.length_squared(), Some(i as usize));
            }
            off.y * off.y < best.0
        };
        let _ = self.order[start..].iter().all(|&i| look(i));
        let _ = self.order[..start].iter().rev().all(|&i| look(i));
        best.1
    }
}

/// Where each point of `part` goes when it is wet, in the rest pose, over what is `below` it:
/// the body first, then clothes it is worn over.
pub(crate) fn clung(part: &MeshPart, below: &[&MeshPart]) -> Vec<Clung> {
    let points: Vec<Vec3> = part.positions.iter().map(|&p| p.into()).collect();
    let same = welded(&points);
    let (mut skin, mut out) = (Vec::<Vec3>::new(), Vec::<Vec3>::new());
    for body in below {
        skin.extend(body.positions.iter().map(|&p| Vec3::from(p)));
        out.extend(outward(body));
    }
    let nearest = Nearest::new(&skin);
    let near: Vec<Option<usize>> = (points.iter().zip(&same).enumerate())
        .map(|(i, (&p, &first))| (first as usize == i).then(|| nearest.to(p)).flatten())
        .collect();
    let bare = below.first().map_or(0, |body| body.positions.len());
    let over = |i: usize| near[i].is_some_and(|q| q >= bare);
    let off = |i: usize| if over(i) { OVER } else { OFF };
    let by: Vec<Vec3> = (near.iter().enumerate())
        .map(|(i, q)| {
            let Some(q) = *q else { return Vec3::ZERO };
            let high = (points[i] - skin[q]).dot(out[q]);
            let drawn = 1.0 - smooth((high - DRAWN[0]) / (DRAWN[1] - DRAWN[0]));
            out[q] * (-det::max(high - off(i), 0.0) * drawn)
        })
        .collect();
    let by: Vec<Vec3> = same.iter().map(|&i| by[i as usize]).collect();
    let covers = same
        .iter()
        .map(|&i| if over(i as usize) { 1.0 } else { 0.0 });
    let there: Vec<Vec3> = points.iter().zip(&by).map(|(p, by)| *p + *by).collect();
    let normals = normals_of(&there, &part.indices, &same);
    (by.into_iter().zip(normals).zip(covers))
        .map(|((by, normal), covered)| Clung {
            by,
            normal,
            covered,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_assets::Surface;

    /// A tube around the y axis, `wide(y)` in radius.
    fn tube(wide: impl Fn(f32) -> f32) -> MeshPart {
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for row in 0..=100_u32 {
            let y = 0.7 + row as f32 * 0.01;
            for k in 0..40_u32 {
                let turn = k as f32 / 40.0 * core::f32::consts::TAU;
                let r = wide(y);
                positions.push([r * det::sin(turn), y, r * det::cos(turn)]);
                let next = (k + 1) % 40;
                if row < 100 {
                    let [a, b] = [k, next].map(|k| 40 * row + k);
                    indices.extend([a, b, a + 40, b, b + 40, a + 40]);
                }
            }
        }
        MeshPart {
            name: String::new(),
            positions,
            normals: None,
            strands: None,
            indices,
            surface: Surface::Plain,
            base_color: [1.0; 4],
            anim: None,
            relief: None,
            maps: knorke_assets::Maps::default(),
            skin: None,
            shapes: Vec::new(),
        }
    }

    #[test]
    fn wet_cloth_comes_to_the_body_but_not_into_it() {
        // a waist, and at the chest a rim of 6 mm
        let body = tube(|y| {
            let waist = 0.03 * (1.0 - smooth((y - 1.08).abs() / 0.08));
            0.12 - waist + if (y - 1.27).abs() < 0.004 { 0.006 } else { 0.0 }
        });
        let cloth = tube(|_| 0.15);
        let wet = clung(&cloth, &[&body]);
        let at = |y: f32| {
            let i = ((y - 0.7) * 100.0).round() as usize * 40;
            let p = Vec3::from(cloth.positions[i]) + wet[i].by;
            ((p.x * p.x + p.z * p.z).sqrt(), wet[i].covered)
        };
        let (belly, bare) = at(1.08);
        assert!(
            (0.092..0.108).contains(&belly) && bare < 0.01,
            "{belly} {bare}"
        );
        // the cloth follows the rim directly and leaves bare skin uncovered everywhere
        let (chest, chest_cov) = at(1.27);
        let (beside, _) = at(1.29);
        assert!(chest - beside > 0.005, "{chest} {beside}");
        assert!(chest > 0.129 && chest_cov < 0.01 && at(0.9).1 < 0.01);
        let mut low = f32::MAX;
        for (p, w) in cloth.positions.iter().zip(&wet) {
            let p = Vec3::from(*p) + w.by;
            low = det::min(low, (p.x * p.x + p.z * p.z).sqrt());
        }
        assert!(low > 0.09, "{low}");

        // over trousers it keeps more distance and is covered by them
        let trousers = tube(|y| if y < 1.0 { 0.123 } else { 0.05 });
        let wet = clung(&cloth, &[&body, &trousers]);
        let i = 20 * 40;
        let p = Vec3::from(cloth.positions[i]) + wet[i].by;
        assert!(
            p.z > 0.123 + 0.9 * OVER && wet[i].covered > 0.99,
            "{} {}",
            p.z,
            wet[i].covered
        );
    }
}
