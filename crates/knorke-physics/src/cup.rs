//! Open square cups: the geometry ([`CupShape`], also a [`Shape3`](crate::Shape3) variant),
//! the liquid they carry ([`CupWater`]) and its effect on the rigid body
//! ([`World::set_cup_load`](crate::World::set_cup_load)).

mod load;
mod water;

pub use load::INVALID_CUP_LOAD;
pub use water::CupWater;

use knorke_math::{Quat, Vec3, det};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// Open square cup with constant wall and bottom thickness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CupShape {
    half: f32,
    height: f32,
    thickness: f32,
}

impl CupShape {
    /// Outer horizontal half-width, total height and uniform wall thickness.
    pub fn new(half: f32, height: f32, thickness: f32) -> Option<Self> {
        ([half, height, thickness]
            .into_iter()
            .all(|v| (1.0e-5..=1.0e5).contains(&v))
            && thickness < half
            && thickness < height)
            .then_some(Self {
                half,
                height,
                thickness,
            })
    }

    fn centre_height(self) -> f32 {
        let inner = self.inner_half();
        let height = self.height - self.thickness;
        let bottom = self.half * self.half * self.thickness;
        let walls = self.thickness * (self.half + inner) * height;
        (bottom * self.thickness * 0.5 + walls * (self.height + self.thickness) * 0.5)
            / (bottom + walls)
    }

    /// Inner horizontal half-width.
    pub fn inner_half(self) -> f32 {
        self.half - self.thickness
    }

    /// Outer horizontal half-width.
    pub fn outer_half(self) -> f32 {
        self.half
    }
    /// Height of the inside bottom in body space.
    pub fn floor_z(self) -> f32 {
        self.thickness - self.centre_height()
    }
    /// Height of the rim in body space.
    pub fn rim_z(self) -> f32 {
        self.height - self.centre_height()
    }
    /// Height of the outside bottom in body space.
    pub fn bottom_z(self) -> f32 {
        -self.centre_height()
    }
    /// Liquid volume up to the open rim when the vessel is upright.
    pub fn capacity(self) -> f32 {
        4.0 * self.inner_half() * self.inner_half() * (self.height - self.thickness)
    }

    /// Five non-overlapping cuboids as (body-space centre, half extents).
    pub fn parts(self) -> [(Vec3, Vec3); 5] {
        let h = self.half;
        let t = self.thickness * 0.5;
        let walls = (self.height - self.thickness) * 0.5;
        let z = self.floor_z() + walls;
        [
            (Vec3::new(0.0, 0.0, self.bottom_z() + t), Vec3::new(h, h, t)),
            (Vec3::new(-h + t, 0.0, z), Vec3::new(t, h, walls)),
            (Vec3::new(h - t, 0.0, z), Vec3::new(t, h, walls)),
            (
                Vec3::new(0.0, -h + t, z),
                Vec3::new(self.inner_half(), t, walls),
            ),
            (
                Vec3::new(0.0, h - t, z),
                Vec3::new(self.inner_half(), t, walls),
            ),
        ]
    }

    /// Lowest point on the opening's rim in body space for the given orientation.
    pub fn lowest_lip(self, rotation: Quat) -> Vec3 {
        self.lip(rotation.inv_rotate(Vec3::new(0.0, 0.0, 1.0)))
    }

    pub(crate) fn lip(self, up: Vec3) -> Vec3 {
        let half = self.inner_half();
        let edge = |g: f32| {
            if g.abs() < 1e-5 {
                0.0
            } else {
                -half.copysign(g)
            }
        };
        Vec3::new(edge(up.x), edge(up.y), self.rim_z())
    }

    /// Volume supported below a planar free surface through the lowest rim.
    /// Uses an eight-by-eight midpoint integration of the interior columns.
    pub fn retained_volume(self, up_local: Vec3) -> f32 {
        if up_local.z <= 1e-5 {
            return 0.0;
        }
        self.volume_below(up_local, self.lip(up_local).dot(up_local))
    }

    fn volume_below(self, up_local: Vec3, plane: f32) -> f32 {
        let height = self.height - self.thickness;
        let half = self.inner_half();
        let edge = 2.0 * half / 8.0;
        let mut sum = 0.0;
        for x in 0..8 {
            for y in 0..8 {
                let at = Vec3::new(
                    edge * (x as f32 + 0.5) - half,
                    edge * (y as f32 + 0.5) - half,
                    self.floor_z(),
                );
                sum += ((plane - at.dot(up_local)) / up_local.z).clamp(0.0, height);
            }
        }
        det::min(sum * edge * edge, self.capacity())
    }

    pub(crate) fn surface_offset(self, up: Vec3, volume: f32) -> Option<f32> {
        if up.z <= 1e-5 || volume <= 0.0 {
            return None;
        }
        let spread = self.inner_half() * (up.x.abs() + up.y.abs());
        let mut low = self.floor_z() * up.z - spread;
        let mut high = self.rim_z() * up.z + spread;
        for _ in 0..15 {
            let mid = 0.5 * (low + high);
            if self.volume_below(up, mid) < volume {
                low = mid;
            } else {
                high = mid;
            }
        }
        Some(0.5 * (low + high))
    }
}

impl SnapshotValue for CupShape {
    fn put(&self, writer: &mut Writer<'_>) {
        writer.put(&self.half);
        writer.put(&self.height);
        writer.put(&self.thickness);
    }
    fn get(reader: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Self::new(reader.get()?, reader.get()?, reader.get()?).ok_or(SnapshotError::Invalid(
            "knorke.physics: invalid cup geometry",
        ))
    }
}
