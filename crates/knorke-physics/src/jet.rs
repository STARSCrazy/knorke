//! Jets of liquid through the air, from a toy pistol to a water cannon, and the puddles they
//! leave. For streams that fly far and hit hard; what fills a basin is
//! [`Liquid`](crate::Liquid).
//!
//! A jet is a row of slugs, one for each tick. Each flies under gravity and drag, pushes
//! what it meets with all its momentum and is reported as a [`Splash`]; its water falls to the
//! ground below and spreads there as a [`Puddle`]. Kinematic bodies take no impulse: the host
//! reads theirs from the splash. +Z is up.

use alloc::vec::Vec;

use knorke_math::{Vec3, det};
use knorke_types::{
    Reader, Snapshot, SnapshotError, SnapshotValue, Tick, Writer, by_fields, splitmix64, unit_f32,
};

use crate::{BodyHandle, D3, QueryFilter, World};

/// What comes out of a nozzle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jet {
    /// Cubic metres a second.
    pub flow: f32,
    /// Metres a second.
    pub speed: f32,
    /// Tangent of half the angle it wavers by.
    pub spread: f32,
}

impl Jet {
    /// A toy pistol for the hand (assumed: 6 ml/s through 1 mm).
    pub const PISTOL: Self = Self::new(6.0e-6, 7.0, 0.012);
    /// A pumped toy gun like the CPS 2000: 0.85 l/s, 16 m far (Wikipedia).
    pub const SOAKER: Self = Self::new(0.85e-3, 15.0, 0.008);
    /// A garden hose with a nozzle: 18 l/min.
    pub const GARDEN: Self = Self::new(0.3e-3, 9.0, 0.012);
    /// A hand line of a fire brigade: 700 l/min, 300 N of recoil (Akron Brass).
    pub const FIRE: Self = Self::new(11.67e-3, 26.0, 0.006);
    /// One nozzle of the German police's WaWe 10: 1200 l/min, 65 m far.
    pub const CANNON: Self = Self::new(20.0e-3, 35.0, 0.005);

    const fn new(flow: f32, speed: f32, spread: f32) -> Self {
        Self {
            flow,
            speed,
            spread,
        }
    }

    /// The width of its nozzle.
    pub fn width(&self) -> f32 {
        (self.flow / (core::f32::consts::FRAC_PI_4 * self.speed)).sqrt()
    }
}

/// What a jet is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fluid {
    /// Kilograms per cubic metre.
    pub density: f32,
    /// Kinematic, in square metres a second: how slowly a puddle spreads.
    pub viscosity: f32,
    /// How thick a puddle stays where it lies still.
    pub thick: f32,
    /// Metres of thickness that dry in a second.
    pub dries: f32,
}

impl Fluid {
    /// Water; it dries within minutes, not hours.
    pub const WATER: Self = Self {
        density: 1000.0,
        viscosity: 1.0e-6,
        thick: 0.003,
        dries: 0.003 / 150.0,
    };
}

/// A piece of a jet in the air.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slug {
    /// Where it is.
    pub at: Vec3,
    /// Its velocity.
    pub speed: Vec3,
    /// Its water in cubic metres.
    pub volume: f32,
    /// The width of its nozzle.
    pub width: f32,
    /// How far it has flown.
    pub way: f32,
    /// Slugs that hang together have numbers in a row.
    pub number: u32,
}

impl Slug {
    /// 0 = a smooth jet, 1 = all drops. A turbulent jet holds together for 11 widths times the
    /// root of how much denser it is than air (Sallam, Dai and Faeth 2002).
    pub fn broken(&self) -> f32 {
        (self.way / (317.0 * self.width)).clamp(0.0, 1.0)
    }
}

/// Where a slug hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splash {
    /// What it hit.
    pub body: BodyHandle<D3>,
    /// Where.
    pub at: Vec3,
    /// The surface there, pointing out.
    pub normal: Vec3,
    /// Newton seconds it brought.
    pub impulse: Vec3,
    /// Its water in cubic metres.
    pub volume: f32,
    /// See [`Slug::broken`].
    pub broken: f32,
}

/// Liquid lying on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Puddle {
    /// Its middle.
    pub at: Vec3,
    /// The ground there.
    pub normal: Vec3,
    /// Cubic metres.
    pub volume: f32,
    /// How far it has spread.
    pub radius: f32,
}

impl Puddle {
    /// How thick it is.
    pub fn deep(&self) -> f32 {
        self.volume / (core::f32::consts::PI * self.radius * self.radius)
    }
}

by_fields! {
    Slug { at, speed, volume, width, way, number };
    Puddle { at, normal, volume, radius };
}

/// So many slugs fly at once; more are not let out.
const SLUGS: usize = 320;
/// So many puddles lie at once; the smallest goes first.
const PUDDLES: usize = 48;
/// Drag per metre, times the width: fitted to the 16 m of the toy gun and the 65 m of the
/// cannon. It grows until the jet is all drops.
const DRAG: f32 = 0.3 * 1.2e-3;
/// A slug that has flown this far is gone.
const FAR: f32 = 150.0;
/// Ground steeper than this holds no puddle.
const FLAT: f32 = 0.8;
/// How far below a hit the ground is looked for.
const FALLS: f32 = 30.0;
/// Wider no puddle gets: the rest drains away.
const WIDEST: f32 = 2.5;
/// Less than this is no puddle.
const DROP: f32 = 1.0e-9;

/// All jets of one fluid in a world, and its puddles.
#[derive(Clone, Debug)]
pub struct Jets {
    fluid: Fluid,
    slugs: Vec<Slug>,
    puddles: Vec<Puddle>,
    number: u32,
    /// 2 after a shot, less by one with each step: 0 = the last jet has ended.
    open: u8,
}

impl Jets {
    /// None yet.
    pub fn new(fluid: Fluid) -> Self {
        Self {
            fluid,
            slugs: Vec::with_capacity(SLUGS),
            puddles: Vec::with_capacity(PUDDLES),
            number: 0,
            open: 0,
        }
    }

    /// What flies, oldest first.
    pub fn slugs(&self) -> &[Slug] {
        &self.slugs
    }

    /// What lies on the ground.
    pub fn puddles(&self) -> &[Puddle] {
        &self.puddles
    }

    /// Lets `jet` out at `from` along the unit vector `along` for a tick of `dt`; `carried` is
    /// the velocity of the nozzle. Call it once a tick for as long as the jet lasts. Returns the
    /// recoil in newton seconds.
    pub fn shoot(
        &mut self,
        jet: &Jet,
        from: Vec3,
        along: Vec3,
        carried: Vec3,
        dt: f32,
        tick: Tick,
    ) -> Vec3 {
        if self.open == 0 {
            // it does not hang together with the one before
            self.number = self.number.wrapping_add(1);
        }
        self.open = 2;
        let much = jet.flow * dt;
        if self.slugs.len() < SLUGS {
            let r = |k: u64| 2.0 * unit_f32(splitmix64(tick.0.wrapping_mul(4) + k)) - 1.0;
            let waver = Vec3::new(r(0), r(1), r(2)) * jet.spread;
            self.number = self.number.wrapping_add(1);
            self.slugs.push(Slug {
                at: from,
                speed: (along + waver) * jet.speed + carried,
                volume: much,
                width: jet.width(),
                way: 0.0,
                number: self.number,
            });
        }
        along * (-self.fluid.density * much * jet.speed)
    }

    /// Moves all slugs by `dt` and pushes what they hit; the hits go to `out`, which is cleared
    /// first. Call it before the step of the world and after [`Jets::shoot`].
    pub fn step(
        &mut self,
        world: &mut World<D3>,
        filter: &QueryFilter<D3>,
        dt: f32,
        out: &mut Vec<Splash>,
    ) {
        out.clear();
        self.open = self.open.saturating_sub(1);
        let gravity = world.settings().gravity;
        let density = self.fluid.density;
        self.slugs.retain_mut(|s| {
            let drag = DRAG / s.width * s.speed.length() * s.broken();
            s.speed = (s.speed + gravity * dt) * (1.0 / (1.0 + drag * dt));
            let step = s.speed * dt;
            let Some(hit) = world.raycast(s.at, step, 1.0, filter) else {
                s.at += step;
                s.way += step.length();
                return s.way < FAR;
            };
            let met = world
                .body(hit.body)
                .map_or(Vec3::ZERO, |b| b.linear_velocity());
            let impulse = (s.speed - met) * (density * s.volume);
            // the body lives: the ray has just found it
            let _ = world.apply_impulse(hit.body, impulse, Some(hit.point));
            out.push(Splash {
                body: hit.body,
                at: hit.point,
                normal: hit.normal,
                impulse,
                volume: s.volume,
                broken: s.broken(),
            });
            false
        });
        let ground = QueryFilter {
            static_only: true,
            ..*filter
        };
        for s in out.iter() {
            let down = Vec3::new(0.0, 0.0, -FALLS);
            let over = s.at + s.normal * 0.05;
            if let Some(hit) = world.raycast(over, down, 1.0, &ground)
                && hit.normal.z > FLAT
            {
                self.pour(hit.point, hit.normal, s.volume);
            }
        }
        self.spread(gravity.length(), dt);
    }

    /// Adds `volume` to the puddle at `at`, or makes one.
    pub fn pour(&mut self, at: Vec3, normal: Vec3, volume: f32) {
        let near = |p: &&mut Puddle| {
            let off = at - p.at;
            off.z.abs() < 0.05 && off.length() < p.radius + 0.12
        };
        if let Some(p) = self.puddles.iter_mut().find(near) {
            p.volume += volume;
            // it grows towards where the water comes from
            p.at += (at - p.at) * (volume / p.volume);
            return;
        }
        if self.puddles.len() == PUDDLES {
            let least = (self.puddles.iter().enumerate())
                .min_by(|a, b| a.1.volume.total_cmp(&b.1.volume))
                .map_or(0, |(i, _)| i);
            self.puddles.swap_remove(least);
        }
        self.puddles.push(Puddle {
            at,
            normal,
            volume,
            radius: 0.01,
        });
    }

    fn spread(&mut self, gravity: f32, dt: f32) {
        let f = self.fluid;
        let flat = core::f32::consts::PI * f.thick;
        self.puddles.retain_mut(|p| {
            p.volume = det::min(p.volume, flat * WIDEST * WIDEST);
            let still = (p.volume / flat).sqrt();
            if p.radius < still {
                // a viscous current under its own weight: R^8 = 0.41 g V^3 t / 3 nu (Huppert 1982)
                let (v, r) = (p.volume, p.radius);
                let r7 = r * r * r * r * r * r * r;
                let grows = 0.41 * gravity * v * v * v / (24.0 * f.viscosity * r7);
                // and no faster than its front falls down its own height
                let front = (2.0 * gravity * v / (core::f32::consts::PI * r * r)).sqrt();
                p.radius = det::min(r + det::min(grows, front) * dt, still);
            }
            // it dries where it lies: thinner, not smaller
            p.volume -= core::f32::consts::PI * p.radius * p.radius * f.dries * dt;
            p.volume > DROP
        });
        // two that meet become one
        let mut i = 0;
        while i < self.puddles.len() {
            let a = self.puddles[i];
            let meets = |b: &Puddle| {
                let off = a.at - b.at;
                off.z.abs() < 0.05 && off.length() < 0.8 * det::max(a.radius, b.radius)
            };
            if let Some(k) = self.puddles[i + 1..].iter().position(meets) {
                let b = self.puddles.remove(i + 1 + k);
                let p = &mut self.puddles[i];
                p.volume += b.volume;
                p.at += (b.at - p.at) * (b.volume / p.volume);
                p.radius = det::max(p.radius, b.radius);
            } else {
                i += 1;
            }
        }
    }
}

impl Snapshot for Jets {
    const ID: &'static str = "knorke.physics.jets";
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put_len(self.slugs.len());
        self.slugs.iter().for_each(|s| w.put(s));
        w.put_len(self.puddles.len());
        self.puddles.iter().for_each(|p| w.put(p));
        w.put(&self.number);
        w.put(&self.open);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        fn all<T: SnapshotValue>(
            into: &mut Vec<T>,
            most: usize,
            r: &mut Reader<'_>,
        ) -> Result<(), SnapshotError> {
            let n = r.get_len()?;
            if n > most {
                return Err(SnapshotError::Invalid("knorke.physics.jets: too many"));
            }
            into.clear();
            for _ in 0..n {
                into.push(r.get()?);
            }
            Ok(())
        }
        all(&mut self.slugs, SLUGS, r)?;
        all(&mut self.puddles, PUDDLES, r)?;
        self.number = r.get()?;
        self.open = r.get()?;
        Ok(())
    }
}
