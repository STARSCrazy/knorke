//! Open country: ground given by its height at the points of a square raster ([`Heights`]), drawn as tiles that get
//! coarser with the distance ([`Terrain`]). What it looks like, a texture of shares says
//! ([`Heights::paint`], [`Layers`](crate::textures::Layers)).

use knorke_math::{Vec2, Vec3, Vec3Ext};
use knorke_types::{Handle, Slots};

use crate::mesh::{Mesh, MeshDraw};
use crate::scene::{DrawItem, DrawList};
use crate::sprite::Vertex;
use crate::texture::Texture;

/// Ground by its height at the points of a square raster, flat triangles between them.
#[derive(Clone, Debug)]
pub struct Heights {
    /// x and z of the first point.
    origin: Vec2,
    /// From point to point.
    step: f32,
    /// Points along x and z.
    size: [usize; 2],
    /// Row by row along x.
    points: Vec<f32>,
}

impl Heights {
    /// `size` points along x and z, at least two each way, `step` apart, the first at `origin` (x and z); `height`
    /// gives the ground at (x, z).
    pub fn new(
        origin: Vec2,
        step: f32,
        size: [usize; 2],
        mut height: impl FnMut(f32, f32) -> f32,
    ) -> Self {
        let size = size.map(|n| n.max(2));
        let points = (0..size[0] * size[1]).map(|k| {
            let (i, j) = (k % size[0], k / size[0]);
            height(origin.x + i as f32 * step, origin.y + j as f32 * step)
        });
        Self {
            origin,
            step,
            size,
            points: points.collect(),
        }
    }

    /// Point (i, j), or the nearest one on the rim.
    fn point(&self, i: isize, j: isize) -> Vec3 {
        let [w, d] = self.size;
        let (i, j) = (
            i.clamp(0, w as isize - 1) as usize,
            j.clamp(0, d as isize - 1) as usize,
        );
        let (x, z) = (i as f32 * self.step, j as f32 * self.step);
        Vec3::new(self.origin.x + x, self.points[j * w + i], self.origin.y + z)
    }

    /// The ground at (x, z), exactly on the finest triangles that are drawn; `None` beyond the rim.
    pub fn at(&self, x: f32, z: f32) -> Option<f32> {
        let along = |v: f32, n: usize| {
            let v = v / self.step;
            let cell = v.floor().min(n as f32 - 2.0);
            (v >= 0.0 && v <= n as f32 - 1.0).then_some((cell as isize, v - cell))
        };
        let (i, u) = along(x - self.origin.x, self.size[0])?;
        let (j, v) = along(z - self.origin.y, self.size[1])?;
        let h = |di, dj| self.point(i + di, j + dj).y;
        let (a, c) = (h(0, 0), h(1, 1));
        // the two triangles of `Heights::tile` share the diagonal from (0, 0) to (1, 1)
        Some(if u >= v {
            let b = h(1, 0);
            a + (b - a) * u + (c - b) * v
        } else {
            let b = h(0, 1);
            a + (b - a) * v + (c - b) * u
        })
    }

    /// The upward normal at point (i, j), from the points around it.
    fn normal(&self, i: usize, j: usize) -> Vec3 {
        let (i, j) = (i as isize, j as isize);
        let along = self.point(i + 1, j) - self.point(i - 1, j);
        let across = self.point(i, j + 1) - self.point(i, j - 1);
        across.cross(along).normalized()
    }

    /// The shares of four layers at every point: what `share` says for a place and the
    /// normal there, such as grass where it is flat and rock where `normal.y` is small. They need no sum of 1.
    pub fn paint(&self, mut share: impl FnMut(Vec3, Vec3) -> [f32; 4]) -> Texture {
        let [w, d] = self.size;
        let mut texels = Vec::with_capacity(4 * w * d);
        for k in 0..w * d {
            let (i, j) = (k % w, k / w);
            let parts = share(self.point(i as isize, j as isize), self.normal(i, j));
            let parts = parts.map(|p| p.max(0.0));
            let sum = parts.iter().sum::<f32>().max(1e-6);
            let [r, g, b, _] = parts.map(|p| (255.0 * p / sum).round() as u8);
            texels.extend([r, g, b, 255]);
        }
        Texture::from_rgba(w, d, &texels)
            .expect("four bytes a point")
            .smoothed()
    }

    /// The points from (i0, j0) on, `cells` cells a side in steps of `every`; around it hangs a skirt `skirt` deep. Texture
    /// coordinates run from 0 to 1 over the whole raster.
    fn tile(&self, [i0, j0]: [usize; 2], cells: usize, every: usize, skirt: f32) -> Mesh {
        let [w, d] = self.size;
        let ends = [w - 1, d - 1];
        // a tile on the rim may end within a step
        let steps = |from: usize, end: usize| {
            let to = (from + cells).min(end);
            (0..(to - from).div_ceil(every))
                .map(move |k| (from + k * every, (from + (k + 1) * every).min(to)))
        };
        let corner = |i: usize, j: usize, down: f32| {
            let p = self.point(i as isize, j as isize);
            let v = Vertex {
                x: p.x,
                y: p.y - down,
                z: p.z,
                u: i as f32 / ends[0] as f32,
                v: j as f32 / ends[1] as f32,
            };
            (v, self.normal(i, j))
        };
        let mut round = Vec::new();
        for (j, down) in steps(j0, ends[1]) {
            for (i, right) in steps(i0, ends[0]) {
                let [a, b] = [(i, j), (right, down)].map(|(i, j)| corner(i, j, 0.0));
                let [c, e] = [(right, j), (i, down)].map(|(i, j)| corner(i, j, 0.0));
                round.extend([a, c, b, a, b, e]);
            }
        }
        let mut hang = |(i, j): (usize, usize), (k, l): (usize, usize)| {
            let [a, b] = [(i, j), (k, l)].map(|(i, j)| corner(i, j, 0.0));
            let [c, e] = [(i, j), (k, l)].map(|(i, j)| corner(i, j, skirt));
            round.extend([b, a, c, b, c, e]);
        };
        let (i1, j1) = ((i0 + cells).min(ends[0]), (j0 + cells).min(ends[1]));
        for (i, right) in steps(i0, ends[0]) {
            hang((i, j0), (right, j0));
            hang((right, j1), (i, j1));
        }
        for (j, down) in steps(j0, ends[1]) {
            hang((i0, down), (i0, j));
            hang((i1, j), (i1, down));
        }
        let mut mesh = Mesh::default();
        mesh.set_round(round);
        mesh
    }

    /// How far steps of `every` points at most leave the ground along the sides of the tile at `from`.
    fn strays(&self, from: [usize; 2], cells: usize, every: usize) -> f32 {
        let to = [0, 1].map(|k| (from[k] + cells).min(self.size[k] - 1));
        let side = |across: usize, fixed: usize| {
            let end = to[across];
            let h = |k: usize| {
                let mut at = [fixed as isize; 2];
                at[across] = k as isize;
                self.point(at[0], at[1]).y
            };
            (from[across]..=end)
                .map(|k| {
                    let a = from[across] + (k - from[across]) / every * every;
                    let b = (a + every).min(end);
                    let t = (k - a) as f32 / (b - a).max(1) as f32;
                    (h(a) + (h(b) - h(a)) * t - h(k)).abs()
                })
                .fold(0.0, f32::max)
        };
        [
            side(0, from[1]),
            side(0, to[1]),
            side(1, from[0]),
            side(1, to[0]),
        ]
        .into_iter()
        .fold(0.0, f32::max)
    }
}

/// The meshes of [`Heights`]: square tiles, each in several levels of half the points a side. Neighbours of
/// different levels do not meet exactly; a skirt around each tile, just deep enough, fills the gap with the colour of
/// the rim.
#[derive(Clone, Debug)]
pub struct Terrain {
    tiles: Vec<Tile>,
}

#[derive(Clone, Debug)]
struct Tile {
    low: Vec3,
    high: Vec3,
    /// Finest first.
    levels: Vec<Handle<Mesh>>,
}

impl Terrain {
    /// Puts the tiles of `heights`, `cells` cells a side (rounded up to a power of two), into `meshes`.
    pub fn new(heights: &Heights, cells: usize, meshes: &mut Slots<Mesh>) -> Self {
        let cells = cells.max(2).next_power_of_two();
        // down to two cells a side
        let levels = cells.ilog2() as usize;
        let [w, d] = heights.size;
        let mut tiles = Vec::new();
        for j in (0..d - 1).step_by(cells) {
            for i in (0..w - 1).step_by(cells) {
                let strays = |k| heights.strays([i, j], cells, 1_usize << k);
                // the neighbour may stray to the other side
                let skirt = 2.1 * (0..levels).map(strays).fold(0.0, f32::max);
                let mesh = |k| heights.tile([i, j], cells, 1_usize << k, skirt);
                let levels: Vec<_> = (0..levels).map(|k| meshes.insert(mesh(k))).collect();
                let of = meshes.get(levels[0]).expect("just put in");
                let at = |v: &Vertex| Vec3::new(v.x, v.y, v.z);
                let first = of.vertices().first().map(at).unwrap_or_default();
                let ends = of.vertices().iter().map(at);
                let (low, high) = ends.fold((first, first), |(l, h), p| (l.min(p), h.max(p)));
                tiles.push(Tile { low, high, levels });
            }
        }
        Self { tiles }
    }

    /// Draws every tile into `list`: the finest level up to `fine` from the eye, and one coarser with each doubling of
    /// that distance. A tile changes its level at once, which shows as a small jump of its silhouette.
    pub fn draw(&self, list: &mut DrawList, eye: Vec3, fine: f32, how: MeshDraw) {
        for t in &self.tiles {
            let far = (t.low - eye)
                .max(eye - t.high)
                .max(Vec3::default())
                .length();
            let level = (far / fine).max(0.5).log2().floor() as i32 + 1;
            let level = (level.max(0) as usize).min(t.levels.len() - 1);
            list.push(DrawItem::Mesh(t.levels[level], how));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hills(x: f32, z: f32) -> f32 {
        3.0 * (0.31 * x).sin() + 2.0 * (0.23 * z + 0.1 * x).cos()
    }

    #[test]
    fn the_ground_is_where_its_triangles_are() {
        let ground = Heights::new(Vec2::new(-5.0, 3.0), 0.5, [38, 21], hills);
        let mesh = ground.tile([0, 0], 64, 1, 0.0);
        for t in mesh.vertices().as_chunks::<3>().0.iter().take(37 * 20 * 2) {
            let mid = |f: fn(&Vertex) -> f32| t.iter().map(f).sum::<f32>() / 3.0;
            let (x, y, z) = (mid(|v| v.x), mid(|v| v.y), mid(|v| v.z));
            let at = ground.at(x, z).unwrap();
            assert!((at - y).abs() < 1e-4, "{x} {z}: {at} {y}");
        }
        let (last, first) = (ground.point(37, 20), ground.point(0, 0));
        assert_eq!(ground.at(last.x, last.z), Some(last.y));
        assert_eq!(ground.at(first.x, first.z), Some(first.y));
        assert_eq!(ground.at(first.x - 0.01, first.z), None);
        assert_eq!(ground.at(last.x, last.z + 0.01), None);
        assert_eq!(ground.at(f32::NAN, 4.0), None);
        // every face looks up or, on the skirt, out
        for (face, normal) in mesh
            .normals()
            .iter()
            .zip(mesh.vertex_normals().unwrap().chunks(3))
        {
            assert!(face.y == 0.0 || face.dot(normal[0]) > 0.7, "{face:?}");
        }
    }

    /// Where two levels meet, the upper rim of the one lies within the skirt of the other.
    #[test]
    fn the_skirts_reach_every_neighbour() {
        let ground = Heights::new(Vec2::default(), 1.0, [65, 33], hills);
        let mut meshes = Slots::new();
        let terrain = Terrain::new(&ground, 32, &mut meshes);
        assert_eq!(terrain.tiles.len(), 2);
        let rim = |tile: &Tile, level: usize, z: f32| {
            // the highest and the lowest of the mesh at x = 32 between the points there
            let verts = meshes.get(tile.levels[level]).unwrap().vertices();
            let on: Vec<_> = verts.iter().filter(|v| v.x == 32.0).collect();
            let before = on
                .iter()
                .filter(|v| v.z <= z)
                .map(|v| v.z)
                .fold(0.0, f32::max);
            let after = on
                .iter()
                .filter(|v| v.z >= z)
                .map(|v| v.z)
                .fold(32.0, f32::min);
            let ends = |at: f32| {
                let ys = on.iter().filter(|v| v.z == at).map(|v| v.y);
                ys.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), y| {
                    (l.min(y), h.max(y))
                })
            };
            let (a, b) = (ends(before), ends(after));
            let t = (z - before) / (after - before).max(1.0);
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        };
        let mut apart = 0.0_f32;
        for (a, b) in [(0, 4), (1, 3), (4, 0), (2, 2)] {
            for k in 0..=64 {
                let z = 0.5 * k as f32;
                let left = rim(&terrain.tiles[0], a, z);
                let right = rim(&terrain.tiles[1], b, z);
                assert!(left.0 <= right.1 && right.0 <= left.1, "{a} {b} {z}");
                apart = apart.max((left.1 - right.1).abs());
            }
        }
        assert!(apart > 0.5, "the levels do differ: {apart}");
        // far away the coarsest, near by the finest
        let mut list = DrawList::new();
        terrain.draw(
            &mut list,
            Vec3::new(-1.0, 0.0, 16.0),
            8.0,
            MeshDraw::new(0, 1.0, true),
        );
        let drawn = |k: usize| match list.items()[k] {
            DrawItem::Mesh(m, _) => m,
            _ => panic!("meshes only"),
        };
        assert_eq!(drawn(0), terrain.tiles[0].levels[0]);
        assert_eq!(drawn(1), terrain.tiles[1].levels[3]);
    }
}
