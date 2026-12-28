//! Particles by the ten thousand and bands through the air, both drawn by the GPU renderer alone.
//!
//! Like an [`Emitter`](crate::particles::Emitter) a [`Swarm`] keeps no state: where each particle is follows from the
//! frame time and its number, and the GPU works it out. So a swarm costs the CPU nothing however large it is, looks the
//! same at any frame rate and can be shown at any time, but its particles cannot hit anything.

use knorke_math::{Srgba8, Vec3};

use crate::blend::BLEND_ALPHA;

/// Particles a [`Swarm`] has at most.
pub const SWARM_MAX: u32 = 1 << 20;

/// When the particles of a [`Swarm`] start, in seconds of frame time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Births {
    /// One after the other between two times, each again after [`Swarm::life`]: smoke, rain, a fountain.
    Between(f64, f64),
    /// All of them within so many seconds after a time, and none again: an explosion.
    Once(f64, f32),
}

/// Many particles from one source ([`DrawItem::Swarm`](crate::scene::DrawItem::Swarm)).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swarm {
    /// How many are in the air at most, up to [`SWARM_MAX`].
    pub count: u32,
    /// Tells it from others.
    pub seed: u32,
    /// The middle of where they start.
    pub at: Vec3,
    /// They start within so much of it along each axis.
    pub half: Vec3,
    /// In the ball or ellipsoid of that size, not in the box.
    pub round: bool,
    /// When they start.
    pub births: Births,
    /// Seconds the longest lives; the shortest lives half as long.
    pub life: f32,
    /// The speed they start with, world units a second.
    pub velocity: Vec3,
    /// How far they fly apart: up to this angle to `velocity` in degrees, 180 = all around.
    pub spread: f32,
    /// How much the slower ones lack in speed and the smaller ones in size, 0..1.
    pub uneven: f32,
    /// Speed it gains each second: mostly the pull downwards.
    pub gravity: Vec3,
    /// How fast it gives in to the air: the share of its speed against [`Scene3d::wind`](crate::scene::Scene3d::wind) it
    /// loses, per second. Below 0.01 it feels no wind.
    pub drag: f32,
    /// How far eddies in the air carry it off its way at last, and how large they are; keep the first below the
    /// second.
    pub eddies: (f32, f32),
    /// Its width at the start and at the end.
    pub size: (f32, f32),
    /// It is drawn out along its way by what it flies in so many seconds: rain, sparks. 0 = round.
    pub streak: f32,
    /// Turns a second at most, one way or the other.
    pub spin: f32,
    /// Colour and, as alpha, opacity at the start, half way and at the end.
    pub colors: [Srgba8; 3],
    /// Texture id; negative = a soft round spot.
    pub texture: i32,
    /// The texture holds so many pictures side by side and in rows, shown one after the other over the life.
    pub pictures: [u8; 2],
    /// `BLEND_ALPHA` or `BLEND_ADD`. Those that cover are not sorted among each other: later ones lie on top.
    pub blend: i32,
    /// Lit by ambient light, sun and lamps, each as a whole and without shadows; else it shines by itself.
    pub lit: bool,
    /// It fades out before a surface within this distance, so no edge shows where it goes into it; 0 = hard.
    pub soft: f32,
}

impl Default for Swarm {
    /// A thousand white spots that stand still at the origin for a second or less.
    fn default() -> Self {
        Self {
            count: 1000,
            seed: 0,
            at: Vec3::default(),
            half: Vec3::default(),
            round: true,
            births: Births::Between(f64::NEG_INFINITY, f64::INFINITY),
            life: 1.0,
            velocity: Vec3::default(),
            spread: 0.0,
            uneven: 0.0,
            gravity: Vec3::default(),
            drag: 0.0,
            eddies: (0.0, 1.0),
            size: (0.1, 0.1),
            streak: 0.0,
            spin: 0.0,
            colors: [Srgba8::WHITE; 3],
            texture: -1,
            pictures: [1, 1],
            blend: BLEND_ALPHA,
            lit: false,
            soft: 0.0,
        }
    }
}

impl Swarm {
    /// Whether none is in the air at `time`, nor later.
    pub fn over(&self, time: f64) -> bool {
        let last = match self.births {
            Births::Between(_, last) => last,
            Births::Once(at, within) => at + f64::from(within),
        };
        !(time <= last + f64::from(self.life))
    }
}

/// A point of a [`Ribbon`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RibbonPoint {
    /// Where.
    pub at: Vec3,
    /// Width there.
    pub width: f32,
    /// Colour and, as alpha, opacity.
    pub color: Srgba8,
}

/// A band through points that always turns its flat side to the eye: the trail of a bullet, a blade or a rocket. The
/// host moves the points ([`DrawItem::Ribbon`](crate::scene::DrawItem::Ribbon)).
#[derive(Clone, Debug, PartialEq)]
pub struct Ribbon {
    /// From one end to the other.
    pub points: Vec<RibbonPoint>,
    /// Texture id, u along the band from 0 to 1 and v across; negative = plain, soft towards both sides.
    pub texture: i32,
    /// `BLEND_ALPHA` or `BLEND_ADD`.
    pub blend: i32,
    /// See [`Swarm::soft`].
    pub soft: f32,
}

impl Default for Ribbon {
    /// Without points.
    fn default() -> Self {
        Self {
            points: Vec::new(),
            texture: -1,
            blend: BLEND_ALPHA,
            soft: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_swarm_is_over_when_its_last_particle_is() {
        let swarm = |births| Swarm {
            births,
            life: 2.0,
            ..Swarm::default()
        };
        assert!(!swarm(Swarm::default().births).over(1e9));
        let shot = swarm(Births::Once(10.0, 0.5));
        assert!(!shot.over(9.0) && !shot.over(12.4) && shot.over(12.6));
        assert!(swarm(Births::Between(0.0, 3.0)).over(5.1) && shot.over(f64::NAN));
    }
}
