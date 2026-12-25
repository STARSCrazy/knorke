//! An elastic rod: it hangs, bends and buckles, and goes into [`Hole`]s that hold on to it.
//!
//! Points in a row, each as far from the next as at the start, and a spring against every bend
//! between them (XPBD: Macklin et al. 2016, "XPBD"; small steps: Macklin et al. 2019). A push
//! along it bends it aside once it is stronger than Euler's critical load, so a rod that a hole
//! grips too hard does not go in: it bows. The hole is of rubber too: how hard it grips comes from
//! how much thicker the rod is and how soft both are ([`Hole::fit`]).
//!
//! Slime sticks to it where it touches some, and what slides through a hole shares it with the
//! rubber there, so it gets everywhere the rod does ([`Rod::smear`]).
//!
//! Bodies stop the rod, it does not move them. World space, z up.

use alloc::vec::Vec;
use knorke_math::{Quat, Vec3, det};
use knorke_types::{Reader, Snapshot, SnapshotError, Writer};

use crate::{BodyHandle, D3, Fluid, Jets, QueryFilter, Shape3, World};

/// What a rod is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RodMaterial {
    /// Half its width.
    pub radius: f32,
    /// Kilograms per metre.
    pub mass: f32,
    /// Its stiffness against bending in N m²: Young's modulus times the second moment of area.
    pub stiff: f32,
    /// Its stiffness against being pressed shorter in N: Young's modulus times the cross-section.
    pub long: f32,
    /// Young's modulus of its outside in Pa, for being squeezed.
    pub soft: f32,
    /// Coulomb friction on bodies.
    pub friction: f32,
}

/// A hole with a ring of rubber through something that is a solid body otherwise. The rod may be
/// thicker than the hole: then both give way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
    /// The middle of its mouth.
    pub at: Vec3,
    /// The way in, of length 1.
    pub way: Vec3,
    /// How long it is.
    pub deep: f32,
    /// So far off the middle the tip still finds in.
    pub wide: f32,
    /// Its radius with nothing in it, and that of the ring's outer edge, which stays.
    pub radius: [f32; 2],
    /// Young's modulus of the ring in Pa.
    pub soft: f32,
}

/// A rod in a hole that is too narrow for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// How wide both are there: the hole is stretched, the rod squeezed.
    pub radius: f32,
    /// What they press on each other with, in Pa.
    pub pressure: f32,
}

/// Rubber keeps its volume.
const POISSON: f32 = 0.49;

impl Hole {
    /// How a rod of `material` fits in: Lamé's press fit of a solid shaft in a thick ring.
    pub fn fit(&self, material: &RodMaterial) -> Fit {
        let ([hole, ring], rod) = (self.radius, material.radius);
        let over = det::max(rod - hole, 0.0);
        let (b, c) = (rod * rod, ring * ring);
        let gives = rod * ((c + b) / det::max(c - b, 1e-9) + POISSON) / self.soft;
        let shrinks = rod * (1.0 - POISSON) / material.soft;
        let pressure = over / (gives + shrinks);
        Fit {
            radius: rod - pressure * shrinks,
            pressure,
        }
    }

    /// Newtons that hold a rod `deep` in it where `grip` of the friction is left.
    fn holds(&self, material: &RodMaterial, deep: f32, grip: f32) -> f32 {
        let fit = self.fit(material);
        let around = core::f32::consts::TAU * fit.radius * fit.pressure;
        // to stretch the ring takes work with each bit of way, slime or not; the lip is as long
        // as the rod is thick
        let work = 0.5 * around * det::max(material.radius - self.radius[0], 0.0);
        work + grip * material.friction * around * (deep + 2.0 * material.radius)
    }
}

/// Steps in a tick, and rounds over all that ties the points in each.
const STEPS: u8 = 16;
const ROUNDS: u8 = 4;
/// What leads it moves it no faster than this.
const HAND: f32 = 6.0;
/// How fast air, hands and its own material calm it, per second.
const CALMS: [f32; 3] = [0.8, 4.0, 25.0];

/// So thick a film sticks to the rod and to the inside of a hole, and so much of it gets past the
/// lip of a hole. Chosen.
const FILM: f32 = 0.002;
const PAST: f32 = 0.0008;
/// After so much way against each other two films are alike.
const SHARES: f32 = 0.08;

/// See the [module](self). Its first two points are where it is led.
#[derive(Clone, Debug)]
pub struct Rod {
    material: RodMaterial,
    /// From one point to the next.
    piece: f32,
    at: Vec<Vec3>,
    speed: Vec<Vec3>,
    /// How thick the film on it is at each point, and that in each hole.
    film: Vec<f32>,
    lining: Vec<f32>,
    /// What the films are of; not state.
    fluid: Fluid,
    /// The hole its tip is in.
    hole: Option<u8>,
    /// How hard that holds it, see [`Self::pull`]; not state.
    pull: f32,
    // work space, not state
    was: Vec<Vec3>,
    bends: Vec<Vec3>,
    shorts: Vec<f32>,
    near: Vec<BodyHandle<D3>>,
    touch: Vec<(u8, BodyHandle<D3>)>,
}

impl Rod {
    /// Straight and at rest between `ends` of `pieces` pieces (2 to 100).
    pub fn new(ends: [Vec3; 2], pieces: u8, material: RodMaterial) -> Self {
        let pieces = pieces.clamp(2, 100);
        let way = (ends[1] - ends[0]) * (1.0 / f32::from(pieces));
        let at: Vec<_> = (0..=pieces).map(|i| ends[0] + way * f32::from(i)).collect();
        Self {
            material,
            piece: way.length(),
            speed: at.iter().map(|_| Vec3::ZERO).collect(),
            was: at.clone(),
            bends: at.iter().map(|_| Vec3::ZERO).collect(),
            shorts: at.iter().map(|_| 0.0).collect(),
            film: at.iter().map(|_| 0.0).collect(),
            lining: Vec::new(),
            fluid: Fluid::SLIME,
            at,
            hole: None,
            pull: 0.0,
            near: Vec::new(),
            touch: Vec::new(),
        }
    }

    /// Its points, the last is the tip.
    pub fn points(&self) -> &[Vec3] {
        &self.at
    }

    /// How thick it is at each of [`Self::points`], as half its width: pressed shorter it swells.
    pub fn widths(&self) -> impl Iterator<Item = f32> {
        (0..self.at.len()).map(|i| {
            // the tip as the piece before it
            let i = if i + 1 < self.at.len() { i } else { i - 1 };
            let far = (self.at[i + 1] - self.at[i]).length();
            self.material.radius * (self.piece / det::max(far, 0.5 * self.piece)).sqrt()
        })
    }

    /// So far its tip hangs down under `gravity`, held level at its first piece: a beam's sag.
    pub fn sags(&self, gravity: f32) -> f32 {
        let long = self.piece * (self.at.len() - 2) as f32;
        self.material.mass * gravity * long * long * long * long / (8.0 * self.material.stiff)
    }

    /// How thick the film on it is at each of [`Self::points`].
    pub fn film(&self) -> &[f32] {
        &self.film
    }

    /// How thick the film inside the `i`-th hole is.
    pub fn lining(&self, i: usize) -> f32 {
        self.lining.get(i).copied().unwrap_or(0.0)
    }

    /// Spreads `slime` for `dt`: the rod and the holes take it from puddles they touch, share it
    /// where they rub, and a lip wipes off what is too much. No drop is lost. Before
    /// [`Self::step`], that then slides as well as the films let it.
    pub fn smear(&mut self, slime: &mut Jets, holes: &[Hole], dt: f32) {
        const TAU: f32 = core::f32::consts::TAU;
        self.fluid = slime.fluid();
        self.lining.resize(holes.len(), 0.0);
        let (radius, piece) = (self.material.radius, self.piece);
        let area = TAU * radius * piece;
        for (&at, film) in self.at.iter().zip(&mut self.film) {
            if *film < FILM {
                *film += slime.take(at, radius + 0.008, (FILM - *film) * area) / area;
            }
        }
        for (hole, lining) in holes.iter().zip(&mut self.lining) {
            let inner = TAU * hole.radius[0] * hole.deep;
            for end in [0.0, hole.deep] {
                if *lining < FILM {
                    let most = (FILM - *lining) * inner;
                    *lining += slime.take(hole.at + hole.way * end, 0.02, most) / inner;
                }
            }
        }
        let Some((hole, lining)) = (self.hole.map(usize::from))
            .and_then(|i| Some((holes.get(i)?, self.lining.get_mut(i)?)))
        else {
            return;
        };
        let inner = TAU * hole.radius[0] * hole.deep;
        for ((&at, &speed), film) in self.at.iter().zip(&self.speed).zip(&mut self.film) {
            let far = (at - hole.at).dot(hole.way);
            let slid = speed.dot(hole.way) * dt;
            // the lip it goes in by, and how far past it
            let (lip, past, out) = if slid > 0.0 {
                (hole.at, far, hole.way * -1.0)
            } else {
                (hole.at + hole.way * hole.deep, hole.deep - far, hole.way)
            };
            if (-0.5 * piece..0.5 * piece).contains(&past) && *film > PAST {
                let off = (*film - PAST) * det::min(slid.abs() / (0.3 * piece), 1.0);
                *film -= off;
                if off > 0.0 {
                    slime.pour(lip, out, off * area);
                }
            }
            if (0.0..=hole.deep).contains(&far) {
                let share = det::min(slid.abs() / SHARES, 1.0);
                let alike = (*film * area + *lining * inner) / (area + inner);
                *film += (alike - *film) * share;
                *lining += (alike - *lining) * share;
            }
        }
    }

    /// How much of the dry friction the films in `hole` leave.
    fn slides(&self, i: usize, hole: &Hole) -> f32 {
        let inside = |p: &Vec3| (0.0..=hole.deep).contains(&(*p - hole.at).dot(hole.way));
        let films = self.at.iter().zip(&self.film).filter(|(p, _)| inside(p));
        let (sum, n) = films.fold((0.0, 0.0), |(sum, n), (_, film)| (sum + film, n + 1.0));
        let on = if n > 0.0 { sum / n } else { 0.0 };
        self.fluid.grip(on + self.lining(i))
    }

    /// What it is made of.
    pub fn material(&self) -> RodMaterial {
        self.material
    }

    /// Which of `holes` it is in, and how far.
    pub fn inside(&self, holes: &[Hole]) -> Option<(usize, f32)> {
        let i = usize::from(self.hole?);
        let hole = holes.get(i)?;
        let far = (*self.at.last()? - hole.at).dot(hole.way);
        Some((i, det::max(far, 0.0)))
    }

    /// How hard the hole it is in is pulled along: 1 = inwards and it slips, below 0 outwards.
    pub fn pull(&self) -> f32 {
        self.pull
    }

    /// Moves it on by `dt`. `hand` leads its first piece: where, and which way (length 1).
    /// `grip` says how much of the dry friction is left at a place, as [`Jets::grip`](crate::Jets::grip).
    pub fn step(
        &mut self,
        world: &World<D3>,
        filter: &QueryFilter<D3>,
        holes: &[Hole],
        grip: impl Fn(Vec3) -> f32,
        hand: Option<[Vec3; 2]>,
        dt: f32,
    ) {
        let h = dt / f32::from(STEPS);
        self.touch.clear();
        for (i, (&at, speed)) in (0u8..).zip(self.at.iter().zip(&self.speed)) {
            let reach = Shape3::sphere(self.material.radius + 0.02 + speed.length() * dt);
            world.overlap(&reach, at, Quat::IDENTITY, filter, &mut self.near);
            self.touch.extend(self.near.iter().map(|&b| (i, b)));
        }
        for _ in 0..STEPS {
            self.small_step(world, holes, &grip, hand, h);
        }
    }

    fn small_step(
        &mut self,
        world: &World<D3>,
        holes: &[Hole],
        grip: &impl Fn(Vec3) -> f32,
        hand: Option<[Vec3; 2]>,
        h: f32,
    ) {
        let gravity = world.settings().gravity;
        let (last, piece) = (self.at.len() - 1, self.piece);
        self.was.copy_from_slice(&self.at);
        // who holds it keeps it from swinging
        let (calm, calms) = match hand {
            Some(_) => (self.speed[0], CALMS[1]),
            None => (Vec3::ZERO, CALMS[0]),
        };
        for i in 0..=last {
            let v = self.speed[i] + gravity * h;
            self.speed[i] = v + (calm - v) * (calms * h);
            self.at[i] += self.speed[i] * h;
        }
        let led = if hand.is_some() { 2 } else { 0 };
        if let Some([to, way]) = hand {
            let near = |from: Vec3, to: Vec3| {
                let off = to - from;
                from + off * det::min(HAND * h / det::max(off.length(), 1e-6), 1.0)
            };
            self.at[0] = near(self.was[0], to);
            let next = near(self.was[1], to + way * piece) - self.at[0];
            let far = next.length();
            let next = if far > 1e-4 { next * (1.0 / far) } else { way };
            self.at[1] = self.at[0] + next * piece;
        }
        // the ends are half a piece each
        let free = |i: usize| match i {
            _ if i < led => 0.0,
            _ if i == 0 || i == last => 2.0,
            _ => 1.0,
        };
        let mass = self.material.mass * piece;

        // the tip finds a hole or is out of it again
        let radius = self.material.radius;
        let tip = self.at[last];
        let from = |hole: &Hole| {
            let off = tip - hole.at;
            let far = off.dot(hole.way);
            (far, (off - hole.way * far).length())
        };
        if let Some(hole) = self.hole.and_then(|i| holes.get(usize::from(i))) {
            if from(hole).0 < -1.5 * radius {
                self.hole = None;
            }
        } else {
            let finds = |hole: &Hole| {
                let (far, aside) = from(hole);
                far.abs() < 1.2 * radius && aside < hole.wide
            };
            self.hole = (0..).zip(holes).find(|(_, h)| finds(h)).map(|(i, _)| i);
        }
        let hole = self.hole.and_then(|i| holes.get(usize::from(i)));

        let slides = hole.map_or(1.0, |h| {
            let i = usize::from(self.hole.unwrap_or(0));
            det::min(grip(h.at), self.slides(i, h))
        });
        self.pull = 0.0;
        self.bends.fill(Vec3::ZERO);
        self.shorts.fill(0.0);
        let gives = piece / (self.material.long * h * h) * mass;
        let soft = piece * piece * piece / (self.material.stiff * h * h);
        let mut held = 0.0;
        for _ in 0..ROUNDS {
            for i in 0..last {
                let off = self.at[i + 1] - self.at[i];
                let far = off.length();
                let sum = free(i) + free(i + 1);
                if sum > 0.0 && far > 1e-6 {
                    let pulls = (far - piece) * mass - self.shorts[i] * gives;
                    let pulls = pulls / (sum + gives);
                    self.shorts[i] += pulls;
                    let by = off * (pulls / (far * mass));
                    self.at[i] += by * free(i);
                    self.at[i + 1] -= by * free(i + 1);
                }
            }
            for i in 1..last {
                // behind the hand half a piece bends
                let soft = if i < led { 0.5 * soft } else { soft };
                // a bend pulls its middle in and its ends out
                let ways = [(i - 1, 1.0), (i, -2.0), (i + 1, 1.0)];
                let off = (ways.iter()).fold(Vec3::ZERO, |sum, &(k, w)| sum + self.at[k] * w);
                let sum = (ways.iter()).fold(0.0, |sum, &(k, w)| sum + w * w * free(k));
                let by =
                    (off * mass + self.bends[i] * (soft * mass)) * (-1.0 / (sum + soft * mass));
                self.bends[i] += by;
                for (k, w) in ways {
                    self.at[k] += by * (w * free(k) / mass);
                }
            }
            if let Some(hole) = hole {
                self.guide(hole, led);
                held = self.brake(hole, led, slides, held, h);
            }
            self.collide(world, hole, led, grip);
        }

        for i in 0..=last {
            self.speed[i] = (self.at[i] - self.was[i]) * (1.0 / h);
        }
        // its material eats what moves its points against each other
        for i in 1..last {
            let mean = (self.speed[i - 1] + self.speed[i + 1]) * 0.5;
            let off = mean - self.speed[i];
            self.speed[i] += off * (CALMS[2] * h);
        }
    }

    /// What is in the hole stays on its axis, and the rod meets its mouth and its end there.
    fn guide(&mut self, hole: &Hole, led: usize) {
        let aside = |p: Vec3| {
            let off = p - hole.at;
            off - hole.way * off.dot(hole.way)
        };
        let far = |p: Vec3| (p - hole.at).dot(hole.way);
        let last = self.at.len() - 1;
        for (i, p) in self.at.iter_mut().enumerate().skip(led) {
            let along = far(*p);
            if (0.0..=hole.deep).contains(&along) || (i == last && along < 0.0) {
                *p -= aside(*p);
            }
        }
        for i in 0..last {
            let (a, b) = (far(self.at[i]), far(self.at[i + 1]));
            for end in [0.0, hole.deep] {
                if (a < end) == (b < end) {
                    continue;
                }
                let share = (end - a) / (b - a);
                let ways = [(i, 1.0 - share), (i + 1, share)];
                let ways = ways.map(|(k, w)| (k, if k < led { 0.0 } else { w }));
                let off = aside(self.at[i] + (self.at[i + 1] - self.at[i]) * share);
                let sum = ways.iter().fold(0.0, |sum, (_, w)| sum + w * w);
                // next to the hand it has no lever
                if sum > 0.1 {
                    for (k, w) in ways {
                        self.at[k] -= off * (w / sum);
                    }
                }
            }
        }
    }

    /// The hole holds on to what is in it, up to its friction. `held` and the result: newton
    /// seconds times seconds it took so far in this small step.
    fn brake(&mut self, hole: &Hole, led: usize, grip: f32, held: f32, h: f32) -> f32 {
        let last = self.at.len() - 1;
        let far = |p: Vec3| (p - hole.at).dot(hole.way);
        let inside = |p: Vec3| (0.0..=hole.deep).contains(&far(p));
        let deep = far(self.at[last]).clamp(0.0, hole.deep);
        let most = hole.holds(&self.material, deep, grip) * h * h;
        let (mut n, mut moved) = (0.0, 0.0);
        for (i, (p, was)) in self.at.iter().zip(&self.was).enumerate().skip(led) {
            if inside(*p) || i == last {
                n += 1.0;
                moved += (*p - *was).dot(hole.way);
            }
        }
        let mass = self.material.mass * self.piece * n;
        let now = (held - moved / n * mass).clamp(-most, most);
        self.pull = -now / det::max(most, 1e-12);
        let by = hole.way * ((now - held) / mass);
        for (i, p) in self.at.iter_mut().enumerate().skip(led) {
            if inside(*p) || i == last {
                *p += by;
            }
        }
        now
    }

    /// Out of the bodies it touches, with friction.
    fn collide(
        &mut self,
        world: &World<D3>,
        hole: Option<&Hole>,
        led: usize,
        grip: &impl Fn(Vec3) -> f32,
    ) {
        let radius = self.material.radius;
        for &(i, body) in &self.touch {
            let i = usize::from(i);
            let (Some(b), true) = (world.body(body), i >= led) else {
                continue;
            };
            let p = self.at[i];
            // the way through the wall
            if let Some(hole) = hole {
                let off = p - hole.at;
                let far = off.dot(hole.way);
                let aside = (off - hole.way * far).length();
                if (-3.0 * radius..hole.deep + radius).contains(&far)
                    && (far > 0.0 || aside < hole.wide + radius)
                {
                    continue;
                }
            }
            let on = b.closest_point(p);
            let off = p - on;
            let far = off.length();
            if far >= radius {
                continue;
            }
            if far < 1e-5 {
                // in it: back to where it was
                self.at[i] = self.was[i];
                continue;
            }
            let n = off * (1.0 / far);
            let push = radius - far;
            let out = p + n * push;
            let slid = out - self.was[i];
            let slid = slid - n * slid.dot(n);
            let grip = det::min(grip(on), self.fluid.grip(self.film[i]));
            let holds = self.material.friction * b.friction * grip * push;
            let back = det::min(holds / det::max(slid.length(), 1e-9), 1.0);
            self.at[i] = out - slid * back;
        }
    }
}

impl Snapshot for Rod {
    const ID: &'static str = "knorke.physics.rod";
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put_slice(&self.at);
        w.put_slice(&self.speed);
        w.put(&self.hole);
        w.put_slice(&self.film);
        w.put_slice(&self.lining);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        for all in [&mut self.at, &mut self.speed] {
            if r.get_len()? != all.len() {
                return Err(SnapshotError::Invalid("knorke.physics.rod: another length"));
            }
            for v in all {
                *v = r.get()?;
            }
        }
        self.hole = r.get()?;
        if r.get_len()? != self.film.len() {
            return Err(SnapshotError::Invalid("knorke.physics.rod: another length"));
        }
        for film in &mut self.film {
            *film = r.get()?;
        }
        let holes = r.get_len()?;
        if holes > usize::from(u8::MAX) {
            return Err(SnapshotError::Invalid("knorke.physics.rod: too many holes"));
        }
        self.lining.resize(holes, 0.0);
        for film in &mut self.lining {
            *film = r.get()?;
        }
        Ok(())
    }
}
