//! Jets of liquid through the air, from a toy pistol to a water cannon, and the puddles they
//! leave. For streams that fly far and hit hard; what fills a basin is
//! [`Liquid`](crate::Liquid).
//!
//! A jet is a row of slugs, one for each tick. Each flies under gravity and drag, pushes
//! what it meets with all its momentum and is reported as a [`Splash`]; its water falls to the
//! ground below and spreads there as a [`Puddle`]. A thick one such as [`Fluid::SLIME`] flies in
//! one piece, sticks to walls and creeps down them. Puddles are slippery for the feet a host asks
//! for ([`Jets::grip`]) and for bodies
//! ([`World::step_with_puddles`](crate::World::step_with_puddles)). Kinematic bodies take no
//! impulse: the host reads theirs from the splash. +Z is up.

use alloc::vec::Vec;

use knorke_math::{Vec3, det};
use knorke_types::{
    Reader, Snapshot, SnapshotError, SnapshotValue, Tick, Writer, by_fields, splitmix64, unit_f32,
};

use crate::{BodyHandle, BodyKind, D3, QueryFilter, World};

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
    /// How much of the dry friction is left in a puddle.
    pub grips: f32,
}

impl Fluid {
    /// Water; it dries within minutes, not hours.
    pub const WATER: Self = Self {
        density: 1000.0,
        viscosity: 1.0e-6,
        thick: 0.003,
        dries: 0.003 / 150.0,
        grips: 0.65,
    };
    /// Slime like syrup, 2 Pa s. Chosen, not measured, as is its grip: a little more
    /// than that of ice.
    pub const SLIME: Self = Self {
        density: 1000.0,
        viscosity: 2.0e-3,
        thick: 0.008,
        dries: 0.008 / 600.0,
        grips: 0.1,
    };

    /// How much of the dry friction it leaves where it is so deep.
    pub fn grip(&self, deep: f32) -> f32 {
        1.0 + (self.grips - 1.0) * (deep / SLICK).clamp(0.0, 1.0)
    }

    /// How far a jet so fast and wide flies until it is all drops.
    fn holds(&self, speed: f32, width: f32) -> f32 {
        let reynolds = speed * width / self.viscosity;
        if reynolds > TURBULENT {
            // a turbulent jet holds together for 11 widths times the root of how much denser it
            // is than air (Sallam, Dai and Faeth 2002)
            return 317.0 * width;
        }
        // a smooth one until its skin has pinched it off, the later the thicker it is (Weber 1931)
        let weber = self.density * speed * speed * width / SKIN;
        12.0 * width * (weber.sqrt() + 3.0 * weber / reynolds)
    }

    /// How fast a layer so `deep` runs down a wall.
    fn creeps(&self, gravity: f32, deep: f32) -> f32 {
        gravity * deep * deep / (3.0 * self.viscosity)
    }
}

/// From this Reynolds number on a jet is turbulent.
const TURBULENT: f32 = 2300.0;
/// A smooth jet wavers less by so much. Chosen.
const CALM: f32 = 0.15;
/// Surface tension of water and of what is mostly water, in newtons a metre.
const SKIN: f32 = 0.07;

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
    /// How far it flies until it is all drops.
    pub holds: f32,
    /// Slugs that hang together have numbers in a row.
    pub number: u32,
}

impl Slug {
    /// 0 = a smooth jet, 1 = all drops.
    pub fn broken(&self) -> f32 {
        (self.way / self.holds).clamp(0.0, 1.0)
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

/// Liquid lying on the ground or sticking to a wall.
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
    /// How far it has crept down the wall from there; it covers all that way.
    pub run: Vec3,
}

impl Puddle {
    /// How thick it is.
    pub fn deep(&self) -> f32 {
        self.volume / self.area()
    }

    fn area(&self) -> f32 {
        self.radius * (core::f32::consts::PI * self.radius + 2.0 * self.run.length())
    }

    /// How far `at` is from its middle along the ground; `None` = it is not on this surface.
    fn off(&self, at: Vec3) -> Option<f32> {
        let off = at - self.at;
        let share = off.dot(self.run) / det::max(self.run.dot(self.run), 1e-9);
        let off = off - self.run * share.clamp(0.0, 1.0);
        (off.dot(self.normal).abs() < 0.05).then(|| off.length())
    }

    fn lies(&self) -> bool {
        self.normal.z > FLAT
    }
}

by_fields! {
    Slug { at, speed, volume, width, way, holds, number };
    Puddle { at, normal, volume, radius, run };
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
/// On ground steeper than this a puddle runs down.
const FLAT: f32 = 0.8;
/// How far below a hit the ground is looked for.
const FALLS: f32 = 30.0;
/// Wider no puddle gets: the rest drains away.
const WIDEST: f32 = 2.5;
/// The same on a wall, and how far it creeps there.
const SPLAT: f32 = 0.22;
const CREEPS: f32 = 4.0;
/// A puddle this deep is as slippery as it gets.
const SLICK: f32 = 0.0005;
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
    /// Which side of the puddles is looked at.
    turn: u8,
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
            turn: 0,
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
            let smooth = jet.speed * jet.width() < TURBULENT * self.fluid.viscosity;
            let calm = if smooth { CALM } else { 1.0 };
            let waver = Vec3::new(r(0), r(1), r(2)) * (jet.spread * calm);
            self.number = self.number.wrapping_add(1);
            self.slugs.push(Slug {
                at: from,
                speed: (along + waver) * jet.speed + carried,
                volume: much,
                width: jet.width(),
                way: 0.0,
                holds: self.fluid.holds(jet.speed, jet.width()),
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
        let g = gravity.length();
        // water is down at once, slime takes its time
        let sticks = self.fluid.creeps(g, self.fluid.thick) < 1.0;
        for s in out.iter() {
            let still = (world.body(s.body)).is_some_and(|b| b.kind() == BodyKind::Static);
            if sticks && still && (-0.2..=FLAT).contains(&s.normal.z) {
                self.pour(s.at, s.normal, s.volume);
            } else {
                self.fall(world, &ground, s.at + s.normal * 0.05, s.volume);
            }
        }
        self.creep(world, &ground, g, dt);
        self.spread(g, dt);
    }

    /// `volume` falls from `at` to the ground.
    fn fall(&mut self, world: &World<D3>, ground: &QueryFilter<D3>, at: Vec3, volume: f32) {
        let down = Vec3::new(0.0, 0.0, -FALLS);
        if let Some(hit) = world.raycast(at, down, 1.0, ground)
            && hit.normal.z > FLAT
        {
            self.pour(hit.point, hit.normal, volume);
        }
    }

    /// What sticks to walls runs down, the slower the thinner it gets; what lies on the ground
    /// runs over its edges.
    fn creep(&mut self, world: &World<D3>, ground: &QueryFilter<D3>, gravity: f32, dt: f32) {
        const AROUND: [(f32, f32); 8] = {
            const S: f32 = core::f32::consts::FRAC_1_SQRT_2;
            [
                (1., 0.),
                (S, S),
                (0., 1.),
                (-S, S),
                (-1., 0.),
                (-S, -S),
                (0., -1.),
                (S, -S),
            ]
        };
        self.turn = self.turn.wrapping_add(3);
        for i in 0..self.puddles.len() {
            let p = self.puddles[i];
            if p.lies() {
                // one side of its rim a tick
                let (x, y) = AROUND[(usize::from(self.turn) + i) % 8];
                let out = Vec3::new(x, y, -(p.normal.x * x + p.normal.y * y) / p.normal.z);
                let rim = p.at + out * p.radius + p.normal * 0.03;
                if (world.raycast(rim, p.normal * -0.08, 1.0, ground)).is_none() {
                    let gone = 0.03 * p.volume;
                    self.puddles[i].volume -= gone;
                    self.puddles[i].radius *= 0.985;
                    self.fall(world, ground, rim, gone);
                }
                continue;
            }
            let down = p.normal * p.normal.z - Vec3::new(0.0, 0.0, 1.0);
            let deep = p.deep();
            let fast = self.fluid.creeps(gravity * down.length(), deep);
            let step = det::min(fast * dt, 0.02);
            let down = down * (1.0 / det::max(down.length(), 1e-3));
            // over the wall at its lower end: is there something in the way, and still a wall?
            let front = p.at + p.run + p.normal * 0.03;
            let reach = down * (p.radius + step);
            let free = world.raycast(front, reach, 1.0, ground).is_none();
            let wall = world.raycast(front + reach, p.normal * -0.06, 1.0, ground);
            if free && wall.is_some() && p.run.length() < CREEPS {
                self.puddles[i].run += down * step;
            } else {
                let gone = det::min(2.0 * p.radius * deep * step, p.volume);
                self.puddles[i].volume -= gone;
                self.fall(world, ground, front, gone);
            }
        }
    }

    /// What it is that flies and lies.
    pub fn fluid(&self) -> Fluid {
        self.fluid
    }

    /// How much of the dry friction is left at `at` on the ground: 1 beside all puddles.
    pub fn grip(&self, at: Vec3) -> f32 {
        let grips = |p: &Puddle| {
            let over = p.off(at).is_some_and(|off| off < p.radius);
            self.fluid.grip(if over { p.deep() } else { 0.0 })
        };
        self.puddles.iter().map(grips).fold(1.0, det::min)
    }

    /// Something no farther than `within` from the ground at `at` takes up to `most` cubic metres
    /// with it; how much it got.
    pub fn take(&mut self, at: Vec3, within: f32, most: f32) -> f32 {
        let over = |p: &&mut Puddle| {
            let near = (at - p.at).dot(p.normal).abs() < within;
            near && p.off(at).is_some_and(|off| off < p.radius)
        };
        self.puddles.iter_mut().find(over).map_or(0.0, |p| {
            let got = det::min(most, p.volume);
            p.volume -= got;
            got
        })
    }

    /// `water` cubic metres hit the ground at `at` and take twice as much away with them.
    pub fn wash(&mut self, at: Vec3, water: f32) {
        for p in &mut self.puddles {
            if p.off(at).is_some_and(|off| off < p.radius + 0.1) {
                p.volume = det::max(p.volume - 2.0 * water, 0.0);
            }
        }
    }

    /// Adds `volume` to the puddle at `at`, or makes one.
    pub fn pour(&mut self, at: Vec3, normal: Vec3, volume: f32) {
        let near = |p: &&mut Puddle| {
            normal.dot(p.normal) > 0.9 && p.off(at).is_some_and(|off| off < p.radius + 0.12)
        };
        if let Some(p) = self.puddles.iter_mut().find(near) {
            p.volume += volume;
            // it grows towards where the water comes from
            if p.run == Vec3::ZERO {
                p.at += (at - p.at) * (volume / p.volume);
            }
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
            run: Vec3::ZERO,
        });
    }

    fn spread(&mut self, gravity: f32, dt: f32) {
        let f = self.fluid;
        let flat = core::f32::consts::PI * f.thick;
        self.puddles.retain_mut(|p| {
            p.volume = det::min(p.volume, flat * WIDEST * WIDEST);
            let widest = if p.lies() { WIDEST } else { SPLAT };
            let still = det::min((p.volume / flat).sqrt(), widest);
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
            p.volume -= p.area() * f.dries * dt;
            p.volume > DROP
        });
        // two that meet become one
        let mut i = 0;
        while i < self.puddles.len() {
            let a = self.puddles[i];
            let meets = |b: &Puddle| {
                let near = 0.8 * det::max(a.radius, b.radius);
                a.lies() && b.lies() && b.off(a.at).is_some_and(|off| off < near)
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
    const VERSION: u16 = 2;

    fn save(&self, w: &mut Writer<'_>) {
        w.put_len(self.slugs.len());
        self.slugs.iter().for_each(|s| w.put(s));
        w.put_len(self.puddles.len());
        self.puddles.iter().for_each(|p| w.put(p));
        w.put(&self.number);
        w.put(&self.open);
        w.put(&self.turn);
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
        self.turn = r.get()?;
        Ok(())
    }
}
