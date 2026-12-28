//! How many texels a side of each photo the picture needs, for [`photos`](super::photos) when not all fit: from how
//! large the texture lies on a mesh and how near that is, worked out on the CPU for each run of its triangles.
use super::*;
use knorke_scene3d::{Textures, Vertex};

/// Vertices of a run: enough triangles that a large mesh has few, and few enough that its near end counts by itself.
const RUN: usize = 3 * 128;
/// What lies outside the view may soon be in it, and lies about in the light and mirrors of what is.
const UNSEEN: f32 = 0.25;

/// Triangles next to each other in a mesh: the box around them, and how far the texture reaches once across it.
#[derive(Debug)]
struct Run {
    bounds: Bounds,
    across: f32,
}

/// The runs of the meshes that show photos.
#[derive(Debug, Default)]
pub(super) struct Runs(HandleMap<Mesh, (Revision, Vec<Run>)>);

fn run(vertices: &[Vertex]) -> Run {
    let at = |v: &Vertex| Vec3::new(v.x, v.y, v.z);
    let (mut world, mut texture) = (0.0f32, 0.0f32);
    for [a, b, c] in vertices.as_chunks::<3>().0 {
        world += (at(b) - at(a)).cross(at(c) - at(a)).length();
        texture += ((b.u - a.u) * (c.v - a.v) - (c.u - a.u) * (b.v - a.v)).abs();
    }
    Run {
        bounds: bounds(vertices.iter().map(at)),
        // coordinates that stand still show one texel
        across: if texture > 1e-12 {
            (world / texture).sqrt()
        } else {
            0.0
        },
    }
}

/// Raises the `need` of texture `id`, once across `size` pixels, and of the maps that belong to it.
fn raise(need: &mut [f32], store: &Textures, id: usize, size: f32) {
    let mut one = |id: i32, size: f32| {
        if let Some(n) = need.get_mut(id.max(0) as usize) {
            *n = n.max(size);
        }
    };
    let mut maps = |id: usize, size: f32| {
        one(id as i32, size);
        if let Some((map, often)) = store.reliefs()[id] {
            one(map, size / f32::from(often.max(1)));
        }
        let glow = store.glows()[id].and_then(|g| g.map);
        for map in glow.into_iter().chain(store.surface_maps()[id]) {
            one(map, size);
        }
    };
    maps(id, size);
    if let Some(layers) = store.layers()[id] {
        let often = layers.repeat[0].abs().min(layers.repeat[1].abs()).max(1e-3);
        let four = layers
            .textures
            .iter()
            .filter(|t| (0..store.len() as i32).contains(*t));
        four.for_each(|&t| maps(t as usize, size / often));
    }
}

impl Runs {
    /// Writes into `need`, by texture id, how many pixels each texture lies across in the frame at its nearest, over
    /// what it takes to be seen at full size; 0 = nothing says.
    pub(super) fn needs(
        &mut self,
        frame: &Frame3d<'_>,
        crowds: &HandleMap<Crowd, GpuCrowd<'_>>,
        need: &mut [f32],
    ) {
        need.fill(0.0);
        let (scene, view) = (frame.scene, &frame.view);
        self.0.retain_live(|h| scene.meshes.contains(h));
        for item in frame.list.items() {
            let (of, draw, crowd) = match *item {
                DrawItem::Mesh(mesh, draw) => (mesh, draw, None),
                DrawItem::Crowd(handle, draw) => {
                    let Some(crowd) = scene.crowds.get(handle) else {
                        continue;
                    };
                    let written = crowds.get(handle);
                    (crowd.mesh(), draw, written.map(|c| (c.bounds, c.scale)))
                }
                _ => continue,
            };
            let (texture, _) = scene.textures.resolve(draw.texture, frame.time);
            let Some(mesh) = scene.meshes.get(of) else {
                continue;
            };
            if scene.textures.get(texture).is_none_or(|t| !t.smooth) {
                continue;
            }
            let revision = mesh.revision();
            if self.0.get(of).is_none_or(|(r, _)| *r != revision) {
                let mut runs = self.0.remove(of).map(|(_, r)| r).unwrap_or_default();
                runs.clear();
                runs.extend(mesh.vertices().chunks(RUN).map(run));
                self.0.insert(of, (revision, runs));
            }
            let runs = self.0.get(of).map_or(&[][..], |(_, r)| r);
            let size = runs.iter().fold(0.0f32, |most, run| {
                let ((lo, hi), scale) = crowd.unwrap_or((run.bounds, 1.0));
                let distance = view.distance(lo, hi).max(view.near);
                let size = view.focal * scale * run.across / distance;
                most.max(if view.sees(lo, hi) {
                    size
                } else {
                    UNSEEN * size
                })
            });
            raise(need, &scene.textures, texture as usize, size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_scene3d::{Camera, DrawList, MeshDraw, Texture};

    #[test]
    fn need_follows_distance_and_density() {
        let mut scene = Scene3d::new();
        let smooth = || Texture::from_rgba(1, 1, &[9; 4]).unwrap().smoothed();
        let [base, map, other] = [0; 3].map(|_| scene.textures.add(smooth()));
        scene.textures.set_relief(base, Some((map, 2)));
        // four metres of wall at z = 0 with the texture twice across it
        let corner = |x: f32, y: f32| Vertex {
            x,
            y,
            z: 0.0,
            u: x / 2.0,
            v: y / 2.0,
        };
        let wall = Mesh::new(&[
            corner(-2.0, 2.0),
            corner(2.0, 2.0),
            corner(2.0, -2.0),
            corner(-2.0, 2.0),
            corner(2.0, -2.0),
            corner(-2.0, -2.0),
        ]);
        let mut list = DrawList::new();
        let wall = scene.meshes.insert(wall);
        list.push(DrawItem::Mesh(wall, MeshDraw::new(base, 1.0, false)));
        let mut runs = Runs::default();
        let mut need = |z: f32, yaw: f32| {
            let camera = Camera {
                position: Vec3::new(0.0, 0.0, z),
                yaw,
                ..Camera::default()
            };
            let frame = Frame3d {
                scene: &scene,
                list: &list,
                view: View::new(&camera, 800, 600, 0.0),
                time: 0.0,
                options: Options3d::default(),
                palette: None,
            };
            let mut need = [7.0; 3];
            runs.needs(&frame, &HandleMap::default(), &mut need);
            need.map(|n| n / frame.view.focal)
        };
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let [at_base, at_map, at_other] = need(4.0, 0.0);
        assert!(
            near(at_base, 0.5) && near(at_map, 0.25),
            "two metres at four"
        );
        assert_eq!((at_other, other), (0.0, 2), "nothing shows it");
        assert!(near(need(1.0, 0.0)[0], 2.0));
        assert!(near(need(1.0, 3.1)[0], 0.5), "behind the eye");
    }
}
