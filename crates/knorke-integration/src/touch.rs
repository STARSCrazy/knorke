//! Attach touch to a model without changing its render data. Keep one [Feeling] per
//! instance. Each tick, collect contacts, query the meshes in their current pose,
//! then call [Contacts::step] once, even on quiet ticks.
use knorke_animation::{Binding, Limbs, Skeleton, Xform, skin};
use knorke_math::Vec3;
use knorke_physics::{BodyHandle, D3, World, closest_triangle};
use knorke_scene3d::Mesh;
pub use knorke_touch::{Feeling, Reaction, StepError, Touch, data::Region};

/// A region with optional laterality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// Interpretation of this surface.
    pub region: Region,
    /// Left, right or unpaired.
    pub left: Option<bool>,
}

impl Zone {
    /// Unpaired surface.
    pub const fn new(region: Region) -> Self {
        Self { region, left: None }
    }

    /// The nearest labelled ancestor of a joint on a humanoid rig.
    pub fn humanoid(l: &Limbs, skeleton: &Skeleton, mut joint: u16) -> Option<Self> {
        use Region::*;
        loop {
            let bone = skeleton.joints().get(usize::from(joint))?;
            for (id, region) in [
                (l.head, Forehead),
                (l.neck, Neck),
                (l.chest, Chest),
                (l.pelvis, Abdomen),
            ] {
                if joint == id {
                    return Some(Self::new(region));
                }
            }
            for side in 0..2 {
                let [arm, elbow, hand] = l.arms[side];
                let [leg, knee, foot] = l.legs[side];
                for (id, region) in [
                    (arm, Shoulder),
                    (elbow, Forearm),
                    (hand, Palm),
                    (leg, Thigh),
                    (knee, Shin),
                    (foot, Sole),
                    (l.fingers[side], Fingertip),
                    (l.toes[side], Sole),
                ] {
                    if joint == id {
                        return Some(Self {
                            region,
                            left: Some(side == 0),
                        });
                    }
                }
            }
            joint = bone.parent?;
        }
    }
}

/// A point on the closest triangle, for custom zones on rigid or skinned models.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// Triangle within the submitted mesh.
    pub triangle: usize,
    /// Contact projected back to the rest mesh.
    pub rest: Vec3,
    /// Joint with greatest interpolated influence, absent on rigid meshes.
    pub joint: Option<u16>,
    /// Squared world distance to the surface.
    pub distance_squared: f32,
}

fn dominant(bindings: &[Binding], shares: [f32; 3]) -> Option<u16> {
    let mut weights = [(0u16, 0.0f32); 12];
    let mut count = 0;
    for (b, share) in bindings.iter().zip(shares) {
        for (id, w) in b.joints.into_iter().zip(b.weights) {
            if w <= 0.0 || share <= 0.0 {
                continue;
            }
            let slot = weights[..count]
                .iter()
                .position(|v| v.0 == id)
                .unwrap_or_else(|| {
                    count += 1;
                    count - 1
                });
            weights[slot].0 = id;
            weights[slot].1 += share * w;
        }
    }
    weights[..count]
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|v| v.0)
}

#[derive(Clone, Debug)]
struct Point {
    at: Vec3,
    touch: Touch,
    limit: f32,
    hit: Option<Hit>,
}

/// One instance's pending contacts and reusable scratch space. No mesh work
/// on idle ticks. Meshes compete for the closest match per contact.
#[derive(Clone, Default, Debug)]
pub struct Contacts {
    points: Vec<Point>,
    rest: Vec<Vec3>,
    bindings: Vec<Binding>,
    posed: Vec<Vec3>,
    touches: Vec<Touch>,
}

impl Contacts {
    /// Queue a world point and a touch template. Unmatched points are ignored.
    pub fn add(&mut self, at: Vec3, reach: f32, touch: Touch) {
        if reach.is_finite() && reach >= 0.0 {
            self.points.push(Point {
                at,
                touch,
                limit: reach * reach,
                hit: None,
            });
        }
    }

    /// Queue the current loads after the physics step. The callback can filter
    /// bodies, convert coordinates, and choose a material or a blow.
    pub fn physics(
        &mut self,
        world: &World,
        body: BodyHandle<D3>,
        reach: f32,
        mut map: impl FnMut(BodyHandle<D3>, Vec3, f32) -> Option<(Vec3, Touch)>,
    ) {
        for (other, point, force) in world.contact_loads(body) {
            if let Some((at, touch)) = map(other, point, force) {
                self.add(at, reach, touch);
            }
        }
    }

    /// Query a rest mesh. For rigid geometry use the placement and an empty
    /// palette. For a world-space skin palette use identity placement. A
    /// missing pose or an unmapped triangle contributes no touch.
    pub fn mesh(
        &mut self,
        mesh: &Mesh,
        place: Xform,
        palette: &[Xform],
        zone: impl Fn(Hit) -> Option<Zone>,
    ) {
        if self.points.is_empty() || mesh.vertices().is_empty() {
            return;
        }
        self.rest.clear();
        self.rest
            .extend(mesh.vertices().iter().map(|v| Vec3::new(v.x, v.y, v.z)));
        self.bindings.clear();
        if let Some(s) = mesh.skin() {
            if s.joint_count() > palette.len() {
                return;
            }
            for (&ids, &weights) in s.joints().iter().zip(s.weights()) {
                let mut joints = ids;
                if weights.iter().any(|w| !w.is_finite() || *w < 0.0) {
                    return;
                }
                // The dual quaternion blend uses the first joint as its sign
                // reference. An unused slot may contain any index.
                if weights[0] == 0.0 {
                    let Some(i) = weights.iter().position(|w| *w > 0.0) else {
                        return;
                    };
                    joints[0] = joints[i];
                }
                self.bindings.push(Binding { joints, weights });
            }
            skin(&self.rest, &self.bindings, palette, &mut self.posed);
        } else {
            self.posed.clone_from(&self.rest);
        }
        for v in &mut self.posed {
            *v = place.apply(*v);
        }
        for (triangle, vs) in self.posed.as_chunks::<3>().0.iter().enumerate() {
            let first = triangle * 3;
            for p in &mut self.points {
                let [a, b, c] = [0, 1, 2].map(|i| vs[i] - p.at);
                let shares = closest_triangle(a, b, c);
                let [x, y, z] = shares;
                let d = (a * x + b * y + c * z).length_squared();
                if !d.is_finite() || d > p.limit || p.hit.is_some_and(|h| d >= h.distance_squared) {
                    continue;
                }
                let r = &self.rest[first..first + 3];
                let hit = Hit {
                    triangle,
                    rest: r[0] * x + r[1] * y + r[2] * z,
                    joint: self
                        .bindings
                        .get(first..first + 3)
                        .and_then(|bs| dominant(bs, shares)),
                    distance_squared: d,
                };
                if let Some(site) = zone(hit) {
                    p.touch.region = site.region;
                    p.touch.left = site.left;
                    p.hit = Some(hit);
                }
            }
        }
    }

    /// Discard the pending queries without advancing time.
    pub fn clear(&mut self) {
        self.points.clear();
    }

    /// Matched points in input order.
    pub fn matches(&self) -> impl Iterator<Item = (Hit, Touch)> + '_ {
        self.points.iter().filter_map(|p| Some((p.hit?, p.touch)))
    }

    /// Consume this tick, including explicit touches such as a scripted blow.
    pub fn step(
        &mut self,
        feeling: &mut Feeling,
        extra: &[Touch],
        dt: f64,
    ) -> Result<Reaction, StepError> {
        self.touches.clear();
        self.touches
            .extend(self.points.drain(..).filter_map(|p| p.hit.map(|_| p.touch)));
        self.touches.extend_from_slice(extra);
        feeling.step(&self.touches, dt)
    }
}
