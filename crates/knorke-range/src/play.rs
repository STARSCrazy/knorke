//! A playground for the figure of [`stroll`](crate::stroll): stations out of what
//! `knorke-physics` can do, to walk on, push, carry, throw, blow up and wade through.
//!
//! [`Play`] is the simulation: one [`Wish`] per tick in; the figure and the bodies are read
//! for the picture. The figure is a kinematic body: it pushes what is light, stops at what is
//! heavy, rides on what moves and is knocked over by what hits it hard.
//!
//! World space of `knorke-scene3d` (y up). The physics works with z up (ADR 0038); only this
//! module and [`level`] convert between the two.

mod carry;
mod level;

use knorke_math::{At, Quat, Vec2, Vec3, Vec3Ext, det};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{BodyFilm, JetPulse, Liquid, LiquidHeightfield};
use knorke_physics::rod::Rod;
use knorke_physics::{
    Axis3, BodyDesc, BodyKind, CastHit, CupWater, D3, Event, Explosion, Fluid, Jet, Jets,
    JointDesc, JointHandle, Laser, Pose, PressureWave, QueryFilter, Settings, Shape3, ShapeOps,
    Splash, ThermalBody, ThermalZone, Wind, World,
};
use knorke_replay::Simulation;
use knorke_types::{
    EventCursor, EventQueue, HandleMap, Reader, Serial, Snapshot, SnapshotBuf, SnapshotError,
    SnapshotValue, Tick, Writer, by_fields, by_tag, restore,
};

use crate::stroll::{self, Act, GRAVITY, Ground, RADIUS, REACH, STEP, Stroller, heading};
use crate::{DT, slide, walls};
pub use carry::Grip;
use carry::Held;
pub(crate) use level::seen;
pub use level::{
    BLOWER, DROP, HAUNTED, HEAT, LASER, LIFT, PLATE, PLATES, POOL, SIGNS, SLIME_AT, SPRINGBOARD,
    TRAIL, ZONES,
};
use level::{Body, FERRY, FIGURE, Fixed, LOOSE, Level, phys};
#[cfg(feature = "view")]
pub(crate) use level::{SLIME_POOL, slime_ground};

/// What a body is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
#[allow(missing_docs)]
pub enum Look {
    Wood,
    Brick,
    Stone,
    Metal,
    Iron,
    Ice,
    Rubber,
    Beach,
    Red,
    /// Blows up when hit hard or hot.
    Charge,
    Rope,
    /// A small car.
    Car,
}

impl Look {
    /// All of them, in the order of their numbers.
    pub const ALL: [Self; 12] = [
        Self::Wood,
        Self::Brick,
        Self::Stone,
        Self::Metal,
        Self::Iron,
        Self::Ice,
        Self::Rubber,
        Self::Beach,
        Self::Red,
        Self::Charge,
        Self::Rope,
        Self::Car,
    ];
}

by_tag! { Look, SnapshotError::Invalid("knorke.range: what a body is made of") => {
    0 => Wood, 1 => Brick, 2 => Stone, 3 => Metal, 4 => Iron, 5 => Ice, 6 => Rubber,
    7 => Beach, 8 => Red, 9 => Charge, 10 => Rope, 11 => Car,
} }

/// What the playground knows of a body besides its motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prop {
    /// Its material.
    pub look: Look,
    /// Its warmth, if it can change.
    pub heat: Option<ThermalBody>,
    /// What a cup holds.
    pub water: Option<CupWater>,
}

impl Prop {
    fn new(look: Look) -> Self {
        // joules per kelvin: little, so that a fire works within seconds
        let heat = matches!(look, Look::Wood | Look::Charge | Look::Iron)
            .then(|| ThermalBody::new(HEAT[0], 700.0))
            .flatten();
        Self {
            look,
            heat,
            water: None,
        }
    }
}

/// What a throw sends off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Shot {
    #[default]
    None,
    Ball,
    /// Small, heavy and faster than a body is thick per tick.
    Bullet,
}

/// What shall hit the figure, from where the player looks at it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Strike {
    #[default]
    None,
    /// A boxing glove: at the head, the chest and the belly in turn.
    Fist,
    /// A heavy ball: at the chest, the legs and the head in turn.
    Ball,
    Car,
}

/// A jet of water, from weak to strong.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Spray {
    #[default]
    None,
    Pistol,
    Soaker,
    Garden,
    Fire,
    Cannon,
}

impl Spray {
    /// All that spray.
    pub const ALL: [Self; 5] = [
        Self::Pistol,
        Self::Soaker,
        Self::Garden,
        Self::Fire,
        Self::Cannon,
    ];

    /// Its jet.
    pub fn jet(self) -> Option<Jet> {
        Some(match self {
            Self::None => return None,
            Self::Pistol => Jet::PISTOL,
            Self::Soaker => Jet::SOAKER,
            Self::Garden => Jet::GARDEN,
            Self::Fire => Jet::FIRE,
            Self::Cannon => Jet::CANNON,
        })
    }
}

/// What the player wants for one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wish {
    /// The figure's own part; `blast` is an explosion ahead of it, which throws whatever is
    /// near.
    pub walk: stroll::Wish,
    /// The way it aims.
    pub aim: Vec3,
    /// Takes hold of what is ahead, or lets go.
    pub hold: bool,
    /// Throws what it holds, or else a ball.
    pub shot: Shot,
    /// Something that hits the figure.
    pub strike: Strike,
    /// Water for as long as this is wished.
    pub spray: Spray,
    /// Slime in place of the water.
    pub slime: bool,
    /// It comes at the figure, from where the player looks at it, not out of its hands.
    pub sprayed: bool,
    /// Wind on or off.
    pub wind: bool,
    /// The pull of the moon in place of the earth's, or back.
    pub moon: bool,
}

by_tag! { Shot, SnapshotError::Invalid("knorke.range: what is thrown") => {
    0 => None, 1 => Ball, 2 => Bullet,
} }

by_tag! { Strike, SnapshotError::Invalid("knorke.range: what hits the figure") => {
    0 => None, 1 => Fist, 2 => Ball, 3 => Car,
} }

by_tag! { Spray, SnapshotError::Invalid("knorke.range: what sprays") => {
    0 => None, 1 => Pistol, 2 => Soaker, 3 => Garden, 4 => Fire, 5 => Cannon,
} }

/// A blast on its way out.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blast {
    wave: PressureWave<D3>,
    /// Ticks since it went off.
    age: u32,
}

/// What changes besides bodies, water and figure.
#[derive(Clone, Debug, Default, PartialEq)]
struct State {
    ticks: u32,
    held: Option<Held>,
    blasts: Vec<Blast>,
    /// What was thrown, the oldest first.
    thrown: Vec<Body>,
    /// The car, and when it came.
    car: Option<Body>,
    came: u32,
    /// How many strikes there were.
    strikes: u32,
    wind: bool,
    moon: bool,
    /// Holds the wrecking ball back.
    catch: Option<JointHandle<D3>>,
    /// The lance in its hands, which holes one has been through, and the slime in each.
    lance: Option<u8>,
    done: [bool; level::HOLES],
    linings: [f32; level::HOLES],
    /// How many bodies are on each plate and on the springboard.
    on: [i32; 3],
    /// Water on the figure.
    film: Option<BodyFilm>,
    /// The nozzle of the last tick: what sprays, whether in the figure's hands, where and
    /// which way.
    spray: Spray,
    slime: bool,
    own: bool,
    mouth: Vec3,
    way: Vec3,
    /// It walks against what is right before it.
    pushes: bool,
    /// How well its feet hold ([`Ground::grip`]).
    grip: f32,
}

by_fields! {
    Prop { look, heat, water };
    Wish { walk, aim, hold, shot, strike, spray, slime, sprayed, wind, moon };
    Blast { wave, age };
    State { ticks, held, blasts, thrown, car, came, strikes, wind, moon, catch, lance, done, linings, on, film,
        spray, slime, own, mouth, way, pushes, grip };
}

/// Most balls at a time; the oldest goes when one more is thrown.
const THROWN: usize = 30;
/// Speeds of a thrown ball and of a bullet, and the most momentum a throw gives.
const SPEEDS: [f32; 2] = [15.0, 180.0];
const PUSH: f32 = 150.0;
/// The strongest the figure pulls: enough to lift about 50 kg.
const PULL: f32 = 520.0;
/// The heaviest body it pushes along, and how heavy one at half its speed is.
const HEAVY: f32 = 80.0;
const HALF_SPEED: f32 = 45.0;
/// No foot stands on what is lighter than that.
const LIGHT: f32 = 5.0;
/// The figure: kilograms, half its height, and how far its body begins above its feet, so
/// that a step does not stop it.
const MASS: f32 = 60.0;
const TALL: f32 = 0.86;
/// How much faster than just carried along a blow makes it: a body is hardly elastic.
const BOUNCE: f32 = 1.2;
/// Glove and ball: radius, kilograms, speed and how far away they start.
const GLOVE: [f32; 4] = [0.09, 4.0, 9.0, 1.2];
const MEDICINE: [f32; 4] = [0.14, 8.0, 10.0, 3.0];
/// The car: half its size (x ahead, z up), kilograms, speed, how far away it starts at least
/// and at most, and the ticks it stays.
const CAR: Vec3 = Vec3::new(1.8, 0.8, 0.42);
const DRIVES: [f32; 4] = [900.0, 7.0, 3.0, 9.0];
const STAYS: u32 = 240;
/// What a blast gives the figure, away from it and up.
const BLOWN: [f32; 2] = [3.6, 1.5];
/// Approach speed at which a charge goes off.
const JOLT: f32 = 7.0;
/// A blast: how far it reaches, how hard it presses on a square metre and how fast it goes.
const BLAST: [f32; 3] = [6.5, 260.0, 60.0];
const WIND: Vec3 = Vec3::new(7.0, 0.0, 4.0);
/// Watts of the laser.
const POWER: f32 = 16_000.0;

/// The playground.
pub struct Play {
    /// The figure; read it freely, change it only through wishes.
    pub figure: Stroller,
    world: World<D3>,
    props: HandleMap<knorke_physics::Body<D3>, Prop>,
    pool: Liquid,
    slime: LiquidHeightfield,
    lances: [Rod; 2],
    /// Water and slime.
    jets: [Jets; 2],
    /// What they hit in the last tick; not state.
    splashes: [Vec<Splash>; 2],
    state: State,
    fixed: Fixed,
    walls: knorke_collision::GridWorld,
    events: EventQueue<Event<D3>>,
    /// Where bodies were before the last tick, for the picture between two; not state.
    was: Vec<(Body, Pose<D3>)>,
    near: Vec<Body>,
}

/// The figure's body standing with its feet at `feet`, or lying the way it looks.
fn stands(feet: Vec3, yaw: f32, lies: bool) -> (Vec3, Quat) {
    if !lies {
        return (
            phys(feet + Vec3::new(0.0, TALL + STEP * 0.5, 0.0)),
            Quat::IDENTITY,
        );
    }
    let h = heading(yaw);
    // the capsule's axis from upright to along the way it looks
    let side = phys(Vec3::new(h.y, 0.0, -h.x));
    let turn = Quat::from_axis_angle(side, core::f32::consts::FRAC_PI_2);
    (phys(feet + Vec3::new(0.0, RADIUS + 0.02, 0.0)), turn)
}

/// A turn of the physics as the picture has it, the other way round than `level::turned`.
fn seen_turn(q: Quat) -> Quat {
    Quat {
        x: q.x,
        y: q.z,
        z: -q.y,
        w: q.w,
    }
}

fn capsule() -> Shape3 {
    Shape3::capsule(Axis3::Z, TALL - 0.5 * STEP - RADIUS + 0.05, RADIUS)
}

/// The world as the figure walks through it.
struct Among<'a> {
    world: &'a World<D3>,
    props: &'a HandleMap<knorke_physics::Body<D3>, Prop>,
    jets: &'a [Jets],
    slime: &'a LiquidHeightfield,
    walls: &'a knorke_collision::GridWorld,
    held: Option<Body>,
    /// It ducks, so what is at the height of its head is not in its way.
    ducks: bool,
    near: core::cell::RefCell<&'a mut Vec<Body>>,
}

impl Among<'_> {
    /// Where a body takes up room above its feet.
    fn heights(&self) -> &'static [f32] {
        const ALL: [f32; 3] = [STEP + RADIUS, 1.0, 1.45];
        if self.ducks { &ALL[..2] } else { &ALL }
    }

    /// Whether what is above the feet at `pos` or right ahead of them along `way` lets one pass
    /// that ducks, but nobody upright.
    fn low(&self, pos: Vec3, way: Vec2) -> bool {
        let others = QueryFilter {
            exclude: self.held,
            ..OTHERS
        };
        let way = Vec3::new(way.x, 0.0, way.y);
        let ball = Shape3::sphere(0.8 * RADIUS);
        let stops = |high: f32| {
            let from = phys(pos - way * 0.45 + Vec3::new(0.0, high, 0.0));
            (self.world)
                .shape_cast(&ball, from, Quat::IDENTITY, phys(way), 1.0, &others)
                .is_some_and(|hit| self.mass(hit.body) > HEAVY)
        };
        stops(1.5) && !stops(1.0)
    }
}

/// Slime this deep holds the legs, and what it leaves of the speed where it is full.
const HELD: f32 = 0.15;
const STUCK: f32 = 0.35;

/// How deep in `slime` the feet at `pos` are.
fn deep_in(slime: &LiquidHeightfield, pos: Vec3) -> f32 {
    let at = phys(pos);
    let cell = slime.frame().cell_of(At::new(Vec2::new(at.x, at.y)));
    let deep = slime.surface(cell).map_or(0.0, |s| s - pos.y);
    det::min(det::max(deep, 0.0), slime.depth(cell).unwrap_or(0.0))
}

/// Everything but the figure itself.
const OTHERS: QueryFilter<D3> = QueryFilter {
    mask: !FIGURE,
    exclude: None,
    sensors: false,
    static_only: false,
};

impl Among<'_> {
    /// What is under feet at `pos` and where.
    fn floor(&self, pos: Vec3) -> Option<CastHit<D3>> {
        // the ball of a foot still holds when the middle is past the edge
        const FOOT: f32 = 0.12;
        const DOWN: f32 = 40.0;
        let from = phys(pos + Vec3::new(0.0, STEP + FOOT + 0.01, 0.0));
        let way = Vec3::new(0.0, 0.0, -1.0);
        let mut others = QueryFilter {
            exclude: self.held,
            ..OTHERS
        };
        for _ in 0..3 {
            let hit = self.world.shape_cast(
                &Shape3::sphere(FOOT),
                from,
                Quat::IDENTITY,
                way,
                DOWN,
                &others,
            )?;
            if hit.t > 0.0 {
                return Some(hit);
            }
            // it stands in something light: what is below that carries it
            others.exclude = Some(hit.body);
        }
        None
    }

    fn mass(&self, body: Body) -> f32 {
        self.world.body(body).map_or(0.0, |b| b.mass())
    }
}

impl Ground for Among<'_> {
    fn gravity(&self) -> f32 {
        -self.world.settings().gravity.z
    }

    fn grip(&self, pos: Vec3) -> f32 {
        let hit = self.floor(pos);
        let look = hit.and_then(|h| self.props.get(h.body)).map(|p| p.look);
        let dry = if look == Some(Look::Ice) { 0.06 } else { 1.0 };
        let wet = |at| self.jets.iter().map(|j| j.grip(at)).fold(1.0, det::min);
        let slime = |at| {
            // in the pool it holds the legs
            let least = if deep_in(self.slime, pos) > HELD {
                0.5
            } else {
                0.0
            };
            det::max(self.slime.friction_ratio_at(At::new(at)), least)
        };
        dry * hit.map_or(1.0, |h| wet(h.point) * slime(h.point))
    }

    fn height(&self, pos: Vec3) -> f32 {
        self.floor(pos).map_or(0.0, |h| h.point.z)
    }

    fn slide(&self, pos: Vec3, step: Vec2) -> Vec2 {
        let mut at = slide(self.walls, Vec2::new(pos.x, pos.z), step, RADIUS);
        let mut near = self.near.borrow_mut();
        let (middle, turn) = stands(Vec3::new(at.x, pos.y, at.y), 0.0, false);
        (self.world).overlap(&capsule(), middle, turn, &OTHERS, &mut near);
        // out of all that is in the way, twice for corners
        for _ in 0..2 {
            for &body in near.iter() {
                if self.held == Some(body) || self.mass(body) <= HEAVY {
                    continue;
                }
                let Some(b) = self.world.body(body) else {
                    continue;
                };
                for &high in self.heights() {
                    let p = Vec3::new(at.x, pos.y + high, at.y);
                    let off = p - seen(b.closest_point(phys(p)));
                    let away = Vec2::new(off.x, off.z);
                    let far = away.length();
                    // only what stands beside it; a slope underfoot carries it
                    if off.length() < RADIUS && far > 1e-4 && off.y.abs() < 0.9 * RADIUS {
                        at += away * (RADIUS / far - 1.0).clamp(0.0, 0.1 / far);
                    }
                }
            }
        }
        at
    }

    fn ahead(&self, pos: Vec3, way: Vec2, far: f32) -> Option<(f32, Vec2)> {
        let others = QueryFilter {
            exclude: self.held,
            ..OTHERS
        };
        let ball = Shape3::sphere(0.8 * RADIUS);
        let to = phys(Vec3::new(way.x, 0.0, way.y));
        let hit = |high: f32| {
            let from = phys(pos + Vec3::new(0.0, high, 0.0));
            let turn = Quat::IDENTITY;
            let hit = (self.world).shape_cast(&ball, from, turn, to, far, &others)?;
            let out = seen(hit.normal);
            // a slope is no obstacle
            let stops = self.mass(hit.body) > HEAVY && out.y.abs() < 0.6;
            let side = Vec2::new(out.x, out.z);
            stops.then(|| (hit.t, side * (1.0 / side.length())))
        };
        (self.heights().iter())
            .filter_map(|high| hit(*high))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    fn climb(&self, pos: Vec3, yaw: f32) -> Option<(Vec3, Vec3)> {
        let look = heading(yaw);
        let ahead = Vec3::new(look.x, 0.0, look.y);
        let others = QueryFilter {
            exclude: self.held,
            ..OTHERS
        };
        let over = pos + ahead * (RADIUS + 0.45) + Vec3::new(0.0, REACH, 0.0);
        let down = Vec3::new(0.0, 0.0, -1.0);
        let top = self
            .world
            .raycast(phys(over), down, REACH - STEP, &others)?;
        let body = self.world.body(top.body)?;
        let still = body.linear_velocity().length() < 0.1;
        let rise = top.point.z - pos.y;
        if top.t <= 0.0 || top.normal.z < 0.98 || !still || self.mass(top.body) < 10.0 {
            return None;
        }
        // straight at the side it stands before
        let from = phys(pos + Vec3::new(0.0, rise - 0.06, 0.0));
        let side = self.world.raycast(from, phys(ahead), 1.3, &others)?;
        let n = seen(side.normal);
        let n = Vec3::new(n.x, 0.0, n.z);
        if n.length() < 0.9 {
            return None;
        }
        let n = n.normalized();
        let edge = seen(side.point);
        let from = Vec3::new(edge.x, pos.y, edge.z) + n * stroll::CLIMB_FROM;
        let to = from - n * stroll::CLIMB + Vec3::new(0.0, rise, 0.0);
        let mut near = self.near.borrow_mut();
        let (middle, turn) = stands(to + Vec3::new(0.0, 0.05, 0.0), 0.0, false);
        (self.world).overlap(&capsule(), middle, turn, &others, &mut near);
        let free = near.iter().all(|&b| self.mass(b) <= HEAVY);
        (free && (self.height(to) - to.y).abs() < 0.05).then_some((from, to))
    }
}

fn blast(at: Vec3, strength: f32) -> Blast {
    let pulse = Explosion::new(phys(at), BLAST[0], BLAST[1] * strength).occluded();
    Blast {
        wave: PressureWave {
            pulse,
            speed: BLAST[2],
        },
        age: 0,
    }
}

impl Default for Play {
    fn default() -> Self {
        Self::new()
    }
}

impl Play {
    /// Everything in its place and the figure before the crates.
    pub fn new() -> Self {
        let figure = stroll::at_the_start();
        let (at, _) = stands(figure.pos, figure.yaw, false);
        let desc = BodyDesc::kinematic(capsule())
            .at(at)
            .material(1.0, 0.3, 0.0)
            .filter(FIGURE, u32::MAX);
        let settings = Settings {
            dt: DT,
            ..Settings::new(Vec3::new(0.0, 0.0, -GRAVITY))
        };
        let Level {
            world,
            props,
            pool,
            slime,
            fixed,
            catch,
        } = level::build(World::new(settings), &desc);
        Self {
            figure,
            world,
            props,
            pool,
            slime,
            lances: level::lances(),
            jets: [Fluid::WATER, Fluid::SLIME].map(Jets::new),
            splashes: [Vec::new(), Vec::new()],
            state: State {
                catch: Some(catch),
                film: BodyFilm::new(1.5),
                ..State::default()
            },
            fixed,
            walls: walls(),
            events: EventQueue::default(),
            was: Vec::new(),
            near: Vec::new(),
        }
    }

    /// The bodies with their shape and material, `alpha` of the way from the last tick to
    /// this one.
    pub fn bodies(&self, alpha: f32) -> impl Iterator<Item = Shown<'_>> {
        let mut was = self.was.iter().peekable();
        self.world.bodies().filter_map(move |(handle, body)| {
            while was.next_if(|w| w.0 < handle).is_some() {}
            let now = Pose {
                position: body.position(),
                rotation: body.rotation(),
            };
            let pose = match was.peek() {
                Some((h, was)) if *h == handle => Pose::lerp(was, &now, alpha),
                _ => now,
            };
            Some(Shown {
                id: handle,
                shape: body.shape(),
                at: seen(pose.position),
                turn: seen_turn(pose.rotation),
                prop: self.props.get(handle)?,
                still: body.kind() == BodyKind::Static,
                held: self.state.held.is_some_and(|h| h.body == handle),
            })
        })
    }

    /// The ends of ropes, rods and springs, and what each is made of.
    pub fn ropes(&self) -> impl Iterator<Item = ([Vec3; 2], Look)> {
        (self.fixed.ropes.iter()).filter_map(|&(joint, look)| {
            let [a, b] = self.world.joint_ends(joint)?;
            Some(([seen(a), seen(b)], look))
        })
    }

    /// Height of the water per cell of the basin, along x and then z; 0 where there is none.
    pub fn water(&self, out: &mut Vec<f32>) {
        let [nx, nz, ny] = POOL.1;
        out.clear();
        for z in 0..nz {
            for x in 0..nx {
                let row = (nz - 1 - z) as i32;
                let fill = |y: usize| {
                    let cell = knorke_math::IVec3::new(x as i32, row, y as i32);
                    self.pool.fill(At::new(cell)).unwrap_or(0.0)
                };
                let high = (0..ny).map(fill).take_while(|f| *f > 0.001);
                out.push(high.fold(0.0, |a, f| a + f) * DROP);
            }
        }
    }

    /// How deep the slime is on its slopes and in its pool, row by row ([`SLIME_AT`](level::SLIME_AT)).
    pub fn slime(&self) -> &[f32] {
        self.slime.depths()
    }

    /// The points of the thin and the thick lance from grip to tip, and half the width at each, as
    /// wide as it is beside holes, and how thick the slime on it is.
    pub fn lance(&self, i: usize) -> impl Iterator<Item = (Vec3, [f32; 2])> {
        let lance = &self.lances[i];
        let points = lance.points().iter().map(|p| seen(*p));
        let films = lance.film().iter().copied();
        points.zip(lance.widths().zip(films).map(|(w, film)| [w, film]))
    }

    /// Which hole of [`Self::holes`] the lance `i` is in.
    pub fn lance_in(&self, i: usize) -> Option<usize> {
        let holes = level::holes(self.state.linings);
        self.lances[i].inside(&holes).map(|(hole, _)| hole)
    }

    /// The holes of the wall with their rings of rubber.
    pub fn holes(&self) -> impl Iterator<Item = Ring> {
        let holes = level::holes(self.state.linings);
        let inside = [0, 1].map(|i| self.lance_in(i));
        holes.into_iter().enumerate().map(move |(i, hole)| {
            let lance = inside.iter().position(|&at| at == Some(i));
            let lance = lance.map(|l| &self.lances[l]);
            Ring {
                at: seen(hole.at),
                way: seen(hole.way),
                deep: hole.deep,
                radius: lance.map_or(hole.radius[0], |l| hole.fit(&l.material()).radius),
                size: hole.radius[1],
                pull: lance.map(Rod::pull),
                film: hole.film,
                done: self.state.done[i],
            }
        })
    }

    /// Corners of the water in each cup, the way round that shows from above.
    pub fn cups(&self) -> impl Iterator<Item = [Vec3; 4]> {
        self.props.iter().filter_map(|(handle, prop)| {
            let b = self.world.body(handle)?;
            let (n, off) =
                (prop.water.as_ref()?).surface_plane(b, self.world.settings().gravity)?;
            let Shape3::Cup(cup) = *b.shape() else {
                return None;
            };
            let r = cup.inner_half();
            Some([(-r, -r), (r, -r), (r, r), (-r, r)].map(|(x, y)| {
                let z = (off - n.x * x - n.y * y) / det::max(n.z, 0.01);
                let p = Vec3::new(x, y, z.clamp(cup.floor_z(), cup.rim_z()));
                seen(b.position() + b.rotation().rotate(p))
            }))
        })
    }

    /// What is within `reach` of `at` for clothes to lie on and a falling figure to hit: boxes
    /// however they lie or fly, and what else stands still. Lowest and highest corner, and how
    /// it is turned about its middle.
    pub fn solids(&self, at: Vec3, reach: f32) -> impl Iterator<Item = (Vec3, Vec3, Quat)> {
        let held = self.state.held.map(|h| h.body);
        self.world.bodies().filter_map(move |(handle, b)| {
            self.props.get(handle)?;
            let bounds = b.shape().bounds(b.position(), b.rotation());
            let (a, z) = (seen(bounds.min), seen(bounds.max));
            let (low, high) = (Vec3::new(a.x, a.y, z.z), Vec3::new(z.x, z.y, a.z));
            let off = |v: f32, low: f32, high: f32| (v - v.clamp(low, high)).abs();
            let near = off(at.x, low.x, high.x) < reach && off(at.z, low.z, high.z) < reach;
            if !near || held == Some(handle) {
                return None;
            }
            if let Shape3::Cuboid { half } = *b.shape() {
                let (middle, half) = (seen(b.position()), Vec3::new(half.x, half.z, half.y));
                return Some((middle - half, middle + half, seen_turn(b.rotation())));
            }
            let level = b.rotation().rotate(Vec3::new(0.0, 0.0, 1.0)).z > 0.999;
            let still = b.linear_velocity().length() < 0.1 || b.kind() == BodyKind::Kinematic;
            (level && still).then_some((low, high, Quat::IDENTITY))
        })
    }

    /// The balls within `reach` of `at` that are more than pebbles: middle, speed and radius.
    pub fn balls(&self, at: Vec3, reach: f32) -> impl Iterator<Item = (Vec3, Vec3, f32)> {
        self.world
            .bodies()
            .filter_map(move |(_, b)| match *b.shape() {
                Shape3::Sphere { radius } if radius > 0.05 => {
                    let middle = seen(b.position());
                    let near = (middle - at).length() < reach + radius;
                    near.then(|| (middle, seen(b.linear_velocity()), radius))
                }
                _ => None,
            })
    }

    /// Water in the air: where and how much.
    pub fn drops(&self) -> impl Iterator<Item = (Vec3, f32)> {
        let drops = self.pool.parcels().iter();
        drops.map(|p| (seen(p.position), p.volume))
    }

    /// The jets of water and of slime and their puddles, in the space of the physics (z up).
    pub fn jets(&self) -> &[Jets; 2] {
        &self.jets
    }

    /// What water, or `slime`, hit in the last tick: where, the surface there, its momentum, its
    /// volume, and whether that was the figure.
    pub fn splashes(&self, slime: bool) -> impl Iterator<Item = (Vec3, Vec3, Vec3, f32, bool)> {
        self.splashes[usize::from(slime)].iter().map(|s| {
            let figure = s.body == self.fixed.figure;
            let [at, normal, impulse] = [s.at, s.normal, s.impulse].map(seen);
            (at, normal, impulse, s.volume, figure)
        })
    }

    /// The nozzle in the figure's hands: its mouth, which way it points, and what sprays.
    pub fn nozzle(&self) -> Option<(Vec3, Vec3, Spray)> {
        let s = &self.state;
        (s.own && s.spray != Spray::None).then_some((s.mouth, s.way, s.spray))
    }

    /// Whether slime comes out of it.
    pub fn slimes(&self) -> bool {
        self.state.slime
    }

    /// Ticks since the start.
    pub fn ticks(&self) -> u32 {
        self.state.ticks
    }

    /// Where the laser starts and ends.
    pub fn beam(&self) -> [Vec3; 2] {
        let hit = laser().trace(&self.world, &QueryFilter::all(), DT);
        [LASER, hit.map_or(LASER, |h| seen(h.contact.point))]
    }

    /// Blasts on their way: the middle and how far each is, 0 to 1.
    pub fn blasts(&self) -> impl Iterator<Item = (Vec3, f32)> {
        self.state.blasts.iter().map(|b| {
            let far = b.age as f32 / BLAST_TICKS as f32;
            (seen(b.wave.pulse.center), far)
        })
    }

    /// Speed of the air at `at`.
    pub fn air(&self, at: Vec3) -> Vec3 {
        // the walls keep some of it off
        let wind = if self.state.wind {
            WIND * 0.6
        } else {
            Vec3::ZERO
        };
        // what carries a person blows harder than the blower's force says
        wind + seen(blower().velocity_at(phys(at))) * 2.0
    }

    /// Where the figure's hands hold something: its middle and half its width.
    pub fn holds(&self) -> Option<(Vec3, f32)> {
        if let Some((mouth, way, _)) = self.nozzle() {
            return Some((mouth - way * 0.22, 0.03));
        }
        if let Some(i) = self.state.lance {
            let lance = &self.lances[usize::from(i)];
            return Some((seen(lance.points()[0]), lance.material().radius + 0.008));
        }
        let held = self.state.held.filter(Held::taken)?;
        let body = self.world.body(held.body)?;
        Some((seen(body.position()), 0.3))
    }

    /// Height of what carries a foot at `at`, up to half a unit higher or lower, and the way out
    /// of it.
    pub fn ground(&self, at: Vec3) -> Option<(f32, Vec3)> {
        let mut others = QueryFilter {
            exclude: self.state.held.map(|h| h.body),
            ..OTHERS
        };
        let from = phys(at + Vec3::new(0.0, 0.5, 0.0));
        for _ in 0..3 {
            let hit = (self.world).raycast(from, Vec3::new(0.0, 0.0, -1.0), 1.0, &others)?;
            let body = self.world.body(hit.body)?;
            // what is light rolls away, and it does not stand on what it stands in
            if hit.t > 0.0 && (body.kind() != BodyKind::Dynamic || body.mass() > LIGHT) {
                return Some((hit.point.z, seen(hit.normal)));
            }
            others.exclude = Some(hit.body);
        }
        None
    }

    /// How little its feet hold, 0 to 1.
    pub fn slips(&self) -> f32 {
        1.0 - self.state.grip
    }

    /// How far one sees from `at` along `way` (length 1), `most` at best.
    pub fn sight(&self, at: Vec3, way: Vec3, most: f32) -> f32 {
        let hit = self.world.raycast(
            phys(at),
            phys(way),
            most,
            &QueryFilter {
                static_only: true,
                ..OTHERS
            },
        );
        hit.map_or(most, |h| h.t)
    }

    /// What `way` from `eye` points at, as the way there from the figure's chest.
    pub fn aim(&self, eye: Vec3, way: Vec3) -> Vec3 {
        const FAR: f32 = 60.0;
        let hit = self.world.raycast(phys(eye), phys(way), FAR, &OTHERS);
        let there = eye + way * hit.map_or(FAR, |h| h.t);
        let chest = self.chest();
        let to = there - chest;
        // what is between the camera and the figure is no aim
        if to.dot(way) > 0.5 {
            to.normalized()
        } else {
            way
        }
    }

    /// Whether the moon pulls.
    pub fn moon(&self) -> bool {
        self.state.moon
    }

    /// The kinematic body used to collect contact loads.
    pub fn figure_body(&self) -> knorke_physics::BodyHandle<D3> {
        self.fixed.figure
    }

    /// The bodies of the simulation, for tests.
    pub fn world(&self) -> &World<D3> {
        &self.world
    }

    fn chest(&self) -> Vec3 {
        self.figure.pos + Vec3::new(0.0, 1.25, 0.0)
    }

    fn ahead(&self) -> Vec3 {
        let h = heading(self.figure.yaw);
        Vec3::new(h.x, 0.0, h.y)
    }

    /// Moves the figure and its body.
    fn walk(&mut self, mut walk: stroll::Wish) {
        let held = self.state.held.map(|h| h.body);
        let mut near = core::mem::take(&mut self.near);
        let mut among = Among {
            world: &self.world,
            props: &self.props,
            jets: &self.jets,
            slime: &self.slime,
            walls: &self.walls,
            held,
            ducks: false,
            near: core::cell::RefCell::new(&mut near),
        };
        let f = &mut self.figure;
        let floor = among.floor(f.pos);
        // what it stands on takes it along, and carries it
        let under = floor.filter(|h| f.act() != Act::Fly && f.pos.y - h.point.z < STEP);
        let mut carries = None;
        if let Some(hit) = under
            && let Some(b) = self.world.body(hit.body)
        {
            let arm = phys(f.pos) - b.position();
            let v = seen(b.linear_velocity() + b.angular_velocity().cross(arm)) * DT;
            if b.kind() == BodyKind::Kinematic {
                f.pos.y += v.y;
            }
            if v.length() > 1e-5 {
                let at = among.slide(f.pos, Vec2::new(v.x, v.z));
                (f.pos.x, f.pos.z) = (at.x, at.y);
            }
            // down an icy or slimy slope without a hold
            if among.grip(f.pos) < stroll::SLIPS.0 {
                let n = seen(hit.normal);
                f.speed += Vec2::new(n.x, n.z) * (n.y * among.gravity() * DT);
            }
            if b.kind() == BodyKind::Dynamic {
                carries = Some((hit.body, hit.point));
            }
        }
        // wading and pushing take effort
        // legs push the water aside, so around them
        let wades = [(0.4, 0.0), (-0.4, 0.0), (0.0, 0.4), (0.0, -0.4)]
            .into_iter()
            .any(|(x, z)| {
                let at = At::new(phys(f.pos + Vec3::new(x, 0.15, z)));
                self.pool.fill_at(at) > 0.1
            });
        let (middle, turn) = stands(f.pos + Vec3::new(0.0, 0.1, 0.0), 0.0, false);
        let around = Shape3::capsule(Axis3::Z, 0.5, RADIUS + 0.08);
        let mut pushed = 0.0;
        {
            let mut near = among.near.borrow_mut();
            (self.world).overlap(&around, middle, turn, &OTHERS, &mut near);
            for &body in near.iter().filter(|b| Some(**b) != held) {
                let Some(b) = self.world.body(body) else {
                    continue;
                };
                let off = seen(b.position()) - f.pos;
                let way = Vec2::new(off.x, off.z);
                if b.kind() == BodyKind::Dynamic && way.x * walk.go.x + way.y * walk.go.y > 0.0 {
                    pushed += b.mass();
                }
            }
        }
        let far = walk.go.length();
        let ease = if wades { 0.6 } else { 1.0 } * HALF_SPEED / (HALF_SPEED + pushed);
        if far > 1.0 && far.is_finite() {
            walk.go *= 1.0 / far;
        }
        walk.go *= ease;
        let slime = deep_in(&self.slime, f.pos);
        if slime > HELD {
            walk.go *= 1.0 - (1.0 - STUCK) * det::min(slime / 0.4, 1.0);
            walk.run = false;
        }

        // the blower, a head against something
        let lift = seen(blower().velocity_at(phys(f.pos + Vec3::new(0.0, 0.4, 0.0)))).y;
        if lift > f.rise && matches!(f.act(), Act::Stand | Act::Fly) {
            let rise = f.rise + (lift - f.rise) * 1.7 * DT;
            if f.act() == Act::Fly {
                f.rise = rise;
            } else if (lift - f.rise) * 1.7 > among.gravity() {
                f.launch(0.6);
            }
        }
        if f.rise > 0.0 {
            let up = Vec3::new(0.0, 0.0, 1.0);
            let head = phys(f.pos + Vec3::new(0.0, 1.2, 0.0));
            let most = 0.55 + f.rise * DT;
            if (self.world)
                .raycast(head, up, most, &OTHERS)
                .is_some_and(|h| among.mass(h.body) > HEAVY)
            {
                f.rise = 0.0;
            }
        }
        if self.state.on[2] > 0 && f.act() != Act::Blast {
            let (at, half) = SPRINGBOARD;
            let off = f.pos - at;
            if off.x.abs() < half && off.z.abs() < half && off.y < 0.25 && f.rise <= 0.0 {
                f.launch(6.6);
            }
        }
        // what is too heavy to lift is dragged, facing it
        let drags = (held.and_then(|h| self.world.body(h)))
            .filter(|b| b.mass() * among.gravity() >= PULL)
            .map(|b| seen(b.position()) - f.pos);
        if drags.is_some() {
            walk.go *= 0.5;
            (walk.run, walk.jump) = (false, false);
        } else if let Some(held) = &self.state.held {
            held.slows(&mut walk);
        }
        let look = heading(f.yaw);
        let goes = walk.go.length() > 0.1;
        let way = if goes {
            walk.go * (1.0 / walk.go.length())
        } else {
            look
        };
        if f.act() == Act::Stand && (goes || f.ducked) {
            walk.duck |= among.low(f.pos, way);
        }
        among.ducks = walk.duck;
        self.state.pushes = f.act() == Act::Stand && goes && way.dot(look) > 0.7;
        self.state.grip = among.grip(f.pos);
        f.apply(&walk, &among);
        if let Some(way) = drags {
            f.yaw = det::atan2(way.x, way.z);
        }
        self.near = near;

        if let Some((body, point)) = carries {
            let weight = Vec3::new(0.0, 0.0, -MASS * self.gravity() * DT);
            (self.world.apply_impulse(body, weight, Some(point))).expect("it was just there");
        }
        let lies = self.figure.act() == Act::Blast
            && (20..stroll::BLAST_TICKS[1] + 60).contains(&self.figure.since);
        let (to, turn) = stands(self.figure.pos, self.figure.yaw, lies);
        let own = self.fixed.figure;
        let body = self.world.body(own).expect("the figure's body");
        let way = to - body.position();
        if turn != body.rotation() || way.length() > 0.5 {
            self.world.teleport(own, to, turn).expect("there");
            (self.world.set_velocity(own, Vec3::ZERO, Vec3::ZERO)).expect("there");
        } else {
            (self.world.set_velocity(own, way * (1.0 / DT), Vec3::ZERO)).expect("there");
        }
    }

    fn gravity(&self) -> f32 {
        -self.world.settings().gravity.z
    }

    /// Holds, lets go and throws.
    fn hands(&mut self, w: &Wish) {
        let able = matches!(self.figure.act(), Act::Stand | Act::Fly);
        let aim = if w.aim.length() > 0.1 && w.aim.length() < 10.0 {
            w.aim.normalized()
        } else {
            self.ahead()
        };
        if able && w.shot != Shot::None && Vec2::new(aim.x, aim.z).length() > 0.1 {
            self.figure.yaw = det::atan2(aim.x, aim.z);
        }
        if self.state.lance.is_some() {
            // whoever sprays puts it down
            let own = w.spray != Spray::None && !w.sprayed;
            if !able || w.hold || own {
                self.state.lance = None;
            }
            return;
        }
        if let Some(held) = self.state.held {
            let hold = held.place(self.figure.pos, self.ahead());
            let at = self.world.body(held.body).map(|b| b.position());
            let lost = at.is_none_or(|at| (at - phys(hold)).length() > 1.7);
            if w.hold || lost || !able || w.shot != Shot::None {
                self.world.remove_joint(held.joint);
                let _ = (self.world).set_filter(held.body, 1 | LOOSE, u32::MAX);
                self.state.held = None;
                if able && w.shot != Shot::None && !lost {
                    let mass = self.world.body(held.body).map_or(1.0, |b| b.mass());
                    let speed = det::min(PUSH / mass, SPEEDS[0]);
                    // a little up, for it falls on its way
                    let way = aim * speed + Vec3::new(0.0, 0.8, 0.0);
                    let v = phys(way) + self.own_speed();
                    let _ = self.world.set_velocity(held.body, v, Vec3::ZERO);
                }
            } else {
                let _ = self.world.set_grab_target(held.joint, phys(hold));
            }
            return;
        }
        if !able {
            return;
        }
        if w.hold {
            self.state.lance = self.lance_near();
            if self.state.lance.is_none() {
                self.take();
            }
        }
        let (radius, mass, speed, look) = match w.shot {
            Shot::None => return,
            Shot::Ball => (0.12, 2.5, SPEEDS[0], Look::Beach),
            Shot::Bullet => (0.06, 5.0, SPEEDS[1], Look::Iron),
        };
        if self.state.thrown.len() == THROWN {
            let old = self.state.thrown.remove(0);
            self.forget(old);
        }
        let volume = 4.0 / 3.0 * core::f32::consts::PI * radius * radius * radius;
        let desc = BodyDesc::dynamic(Shape3::sphere(radius))
            .at(phys(self.chest() + aim * 0.6))
            .moving(phys(aim * speed) + self.own_speed(), Vec3::ZERO)
            .material(mass / volume, 0.5, 0.45)
            .rolling_resistance(0.03)
            .filter(1 | LOOSE, u32::MAX);
        let ball = self.world.insert(&desc).expect("a valid ball");
        self.props.insert(ball, Prop::new(look));
        self.state.thrown.push(ball);
    }

    /// Sends off what shall hit the figure, along `aim`.
    fn strike(&mut self, strike: Strike, aim: Vec3) {
        if let Some(car) = self.state.car
            && self.state.ticks - self.state.came > STAYS
        {
            self.forget(car);
        }
        let way = Vec3::new(aim.x, 0.0, aim.z);
        let way = if way.length() > 0.1 && way.length() < 10.0 {
            way.normalized()
        } else {
            self.ahead() * -1.0
        };
        let feet = self.figure.pos;
        let turn = self.state.strikes as usize % 3;
        let ([radius, mass, speed, far], high, look) = match strike {
            Strike::None => return,
            Strike::Fist => (GLOVE, [1.55, 1.3, 1.05][turn], Look::Red),
            Strike::Ball => (MEDICINE, [1.3, 0.3, 1.55][turn], Look::Rubber),
            Strike::Car => {
                self.drive(way);
                return;
            }
        };
        self.state.strikes += 1;
        // a little beside the middle, now left, now right
        let side = Vec3::new(-way.z, 0.0, way.x) * if turn == 1 { 0.08 } else { -0.08 };
        // it falls on its way
        let time = (far - RADIUS) / speed;
        let up = 0.5 * self.gravity() * time * time;
        if self.state.thrown.len() == THROWN {
            let old = self.state.thrown.remove(0);
            self.forget(old);
        }
        let volume = 4.0 / 3.0 * core::f32::consts::PI * radius * radius * radius;
        let from = feet - way * far + side + Vec3::new(0.0, high + up, 0.0);
        let desc = BodyDesc::dynamic(Shape3::sphere(radius))
            .at(phys(from))
            .moving(phys(way * speed), Vec3::ZERO)
            .material(mass / volume, 0.5, 0.2)
            .rolling_resistance(0.05)
            .filter(1 | LOOSE, u32::MAX);
        let ball = self.world.insert(&desc).expect("a valid ball");
        self.props.insert(ball, Prop::new(look));
        self.state.thrown.push(ball);
    }

    /// A car at the figure along `way`, or from the next side with room for its run-up.
    fn drive(&mut self, way: Vec3) {
        if let Some(car) = self.state.car {
            self.forget(car);
        }
        let [mass, speed, least, most] = DRIVES;
        let up = Vec3::new(0.0, 0.0, 1.0);
        let middle = phys(self.figure.pos + Vec3::new(0.0, CAR.z + 0.03, 0.0));
        let slim = Shape3::cuboid(CAR - Vec3::new(1.5, 0.0, 0.05));
        let sides = [0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0, 4.0];
        let free = sides.into_iter().find_map(|eighths| {
            let round = Quat::from_axis_angle(up, core::f32::consts::FRAC_PI_4 * eighths);
            let along = round.rotate(phys(way));
            let turn = Quat::from_axis_angle(up, det::atan2(along.y, along.x));
            let hit = (self.world).shape_cast(&slim, middle, turn, along * -1.0, most, &OTHERS);
            let far = hit.map_or(most, |h| h.t) - 1.5;
            (far >= least).then_some((along, turn, far))
        });
        let Some((along, turn, far)) = free else {
            return;
        };
        let volume = 8.0 * CAR.x * CAR.y * CAR.z;
        let desc = BodyDesc::dynamic(Shape3::cuboid(CAR))
            .at(middle - along * far)
            .rotated(turn)
            .moving(along * speed, Vec3::ZERO)
            // it rolls
            .material(mass / volume, 0.03, 0.0);
        if let Ok(car) = self.world.insert(&desc) {
            self.props.insert(car, Prop::new(Look::Car));
            (self.state.car, self.state.came) = (Some(car), self.state.ticks);
        }
    }

    fn own_speed(&self) -> Vec3 {
        let v = self.figure.speed;
        phys(Vec3::new(v.x, 0.0, v.y))
    }

    /// Takes hold of what is ahead, first at the height of its hands.
    fn take(&mut self) {
        let loose = QueryFilter {
            mask: LOOSE,
            ..OTHERS
        };
        let ahead = phys(self.ahead());
        let found = [0.9, 0.3, 1.4].into_iter().find_map(|high| {
            let from = phys(self.figure.pos + Vec3::new(0.0, high, 0.0));
            let hand = Shape3::sphere(0.28);
            (self.world).shape_cast(&hand, from, Quat::IDENTITY, ahead, 1.0, &loose)
        });
        let Some(hit) = found else { return };
        let Some(b) = self.world.body(hit.body) else {
            return;
        };
        let mut desc = JointDesc::grab(hit.body, b.position(), b.position(), PULL);
        if let JointDesc::Grab {
            angular_damping, ..
        } = &mut desc
        {
            *angular_damping = 8.0;
        }
        if let Ok(joint) = self.world.insert_joint(&desc) {
            self.state.held = Held::new(self, hit.body, joint);
            // it does not hold itself back
            let _ = (self.world).set_filter(hit.body, 1 | LOOSE, !FIGURE);
        }
    }

    /// The lance it can take: of those with a part before its feet or hands the nearest.
    fn lance_near(&self) -> Option<u8> {
        let at = self.figure.pos + self.ahead() * 0.5;
        let far = |lance: &Rod| {
            let offs = lance.points().iter().map(|p| seen(*p) - at);
            let offs = offs.filter(|off| (-0.3..1.8).contains(&off.y));
            let far = offs.map(|off| Vec2::new(off.x, off.z).length());
            far.fold(f32::MAX, det::min)
        };
        let all = (0..).zip(self.lances.iter().map(far));
        let near = all.filter(|(_, far)| *far < 0.8);
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    /// Leads the lance in its hands to where it aims, and sees where that goes; the other one lies.
    fn lead(&mut self, w: &Wish) {
        let mut holes = level::holes(self.state.linings);
        let led = self.state.lance.map(usize::from);
        let hand = led.map(|led| {
            let mouth = self.lance_in(led).map(|i| seen(holes[i].at));
            let aims = w.aim.length() > 0.1 && w.aim.length() < 10.0;
            // in a hole the hands stay on it, however near the wall is
            let aim = if let Some(mouth) = mouth {
                (mouth - self.chest()).normalized()
            } else if aims {
                w.aim.normalized()
            } else {
                self.ahead()
            };
            if Vec2::new(aim.x, aim.z).length() > 0.1 {
                self.figure.yaw = det::atan2(aim.x, aim.z);
            }
            let chest = self.chest();
            let far = det::max(self.sight(chest, aim, 6.0), 0.8);
            let there = mouth.unwrap_or(chest + aim * far);
            let up = Vec3::new(0.0, 1.12, 0.0);
            let room = self.sight(self.figure.pos + up, self.ahead(), 1.0) - 0.12;
            let far = det::max(det::min(RADIUS + 0.12, room), 0.0);
            let from = self.figure.pos + up + self.ahead() * far;
            // its tip hangs down: the hands hold it as much higher
            let sags = Vec3::new(0.0, self.lances[led].sags(self.gravity()), 0.0);
            let way = there - from + sags;
            // no steeper than arms go
            let flat = Vec2::new(way.x, way.z).length();
            let way = Vec3::new(way.x, way.y.clamp(-0.8 * flat, 0.8 * flat), way.z);
            [phys(from), phys(way.normalized())]
        });
        for (l, lance) in self.lances.iter_mut().enumerate() {
            lance.smear(&mut self.jets[1], &mut holes, DT);
            let jets = &self.jets;
            let grip = |at| jets.iter().map(|j| j.grip(at)).fold(1.0, det::min);
            let hand = hand.filter(|_| led == Some(l));
            lance.step(&self.world, &OTHERS, &holes, grip, hand, DT);
            if let Some((i, far)) = lance.inside(&holes)
                && far > holes[i].deep + 0.05
            {
                self.state.done[i] = true;
            }
        }
        self.state.linings = holes.map(|h| h.film);
    }

    /// Takes a body out of the world.
    fn forget(&mut self, body: Body) {
        if self.state.held.is_some_and(|h| h.body == body) {
            self.state.held = None;
        }
        self.world.remove(body);
        self.props.remove(body);
        self.state.thrown.retain(|b| *b != body);
        self.state.car = self.state.car.filter(|b| *b != body);
    }

    /// Lift, ferry, flap and the catch of the wrecking ball.
    fn machines(&mut self) {
        // rests at both ends
        let go = |ticks: u32, round: f32, from: f32, to: f32| {
            let t = (ticks as f32 * DT / round).fract();
            let part = ((0.5 - (2.0 * t - 1.0).abs()) * 1.8 + 0.5).clamp(0.0, 1.0);
            from + (to - from) * part * part * (3.0 - 2.0 * part)
        };
        let t = self.state.ticks;
        let lift = LIFT.0 + Vec3::new(0.0, go(t, 14.0, 0.1, LIFT.1 - 0.1), 0.0);
        let world = &mut self.world;
        let at =
            |world: &World<D3>, body| seen(world.body(body).map_or(Vec3::ZERO, |b| b.position()));
        let ferry = Vec3::new(
            go(t, 12.0, FERRY[0], FERRY[1]),
            at(world, self.fixed.ferry).y,
            -8.0,
        );
        let mut flap = at(world, self.fixed.flap);
        let open = if self.state.on[1] > 0 { 13.8 } else { 11.6 };
        flap.x += (open - flap.x).clamp(-2.5 * DT, 2.5 * DT);
        for (body, to) in [
            (self.fixed.lift, lift),
            (self.fixed.ferry, ferry),
            (self.fixed.flap, flap),
        ] {
            let v = phys(to - at(world, body)) * (1.0 / DT);
            (world.set_velocity(body, v, Vec3::ZERO)).expect("a machine");
        }
        if self.state.on[0] > 0
            && let Some(catch) = self.state.catch.take()
        {
            self.world.remove_joint(catch);
        }
    }

    /// Blasts, wind, heat and the laser.
    fn elements(&mut self) {
        let mut blasts = core::mem::take(&mut self.state.blasts);
        let mut gone: Vec<(Body, Look)> = Vec::new();
        for b in &mut blasts {
            let (since, to) = (b.age as f32 * DT, (b.age + 1) as f32 * DT);
            self.world.apply_pressure_wave(&b.wave, since, to);
            // the figure feels it too, but behind a wall
            let middle = phys(self.figure.pos + Vec3::new(0.0, 0.9, 0.0));
            let way = middle - b.wave.pulse.center;
            let far = way.length();
            let front = (since * b.wave.speed..to * b.wave.speed).contains(&far);
            let walls = QueryFilter {
                static_only: true,
                ..OTHERS
            };
            let from = b.wave.pulse.center;
            let free = |way: Vec3| (self.world.raycast(from, way, 0.97, &walls)).is_none();
            let knocks = front && far < 0.7 * b.wave.pulse.radius && free(way);
            // charges near it go off too
            for (handle, prop) in self.props.iter() {
                if prop.look == Look::Charge
                    && let Some(body) = self.world.body(handle)
                {
                    let way = body.position() - from;
                    let far = way.length();
                    let reach = det::min(to, 0.5 * b.wave.pulse.radius / b.wave.speed);
                    if far < reach * b.wave.speed && free(way) {
                        gone.push((handle, prop.look));
                    }
                }
            }
            if knocks {
                let [away, up] = BLOWN;
                let way = seen(way);
                let way = Vec3::new(way.x, 0.0, way.z).normalized() * away;
                self.figure.throw(stroll::Hit {
                    push: way + Vec3::new(0.0, up, 0.0),
                    at: Vec3::new(0.0, stroll::TOPPLES, 0.0),
                });
            }
            b.age += 1;
        }
        blasts.retain(|b| b.age < BLAST_TICKS);
        self.state.blasts = blasts;

        if self.state.wind {
            self.world.apply_wind(&Wind::uniform(phys(WIND)), DT);
        }
        self.world.apply_wind(&blower(), DT);

        let lit = laser().trace(&self.world, &QueryFilter::all(), DT);
        for (handle, prop) in self.props.iter_mut() {
            let Some(b) = self.world.body(handle) else {
                continue;
            };
            if b.position().z < -5.0 {
                gone.push((handle, Look::Stone));
                continue;
            }
            let Some(heat) = &mut prop.heat else {
                continue;
            };
            heat.exchange(HEAT[0], 40.0, DT);
            for (at, radius, kelvin) in ZONES {
                let zone: ThermalZone<D3> = ThermalZone {
                    center: phys(at),
                    radius,
                    kelvin,
                    conductance: 160.0,
                };
                zone.exchange_at(b.position(), heat, DT);
            }
            if let Some(hit) = lit.filter(|h| h.contact.body == handle) {
                heat.add_energy(0.8 * hit.incident_energy);
            }
            let warm = heat.kelvin();
            if prop.look == Look::Ice && warm > HEAT[1]
                || prop.look == Look::Charge && warm > HEAT[2]
            {
                gone.push((handle, prop.look));
            }
        }
        for (body, look) in gone {
            self.end(body, look);
        }
    }

    /// Ends `body`; a charge with a bang.
    fn end(&mut self, body: Body, look: Look) {
        if let Some(b) = self.world.body(body) {
            let at = seen(b.position());
            self.forget(body);
            if look == Look::Charge {
                self.state.blasts.push(blast(at, 1.0));
            }
        }
    }

    /// The fountain, the cups and what is wet.
    fn water_works(&mut self, tick: Tick) {
        let [from, mouth] = level::fountain().map(|p| At::new(phys(p)));
        let jet = JetPulse {
            volume: self.pool.drain_at(from, 0.0002).unwrap_or(0.0),
            speed: 5.0,
            spread: 0.13,
            parcels: 2,
        };
        let up = Vec3::new(0.0, 0.0, 1.0);
        let sent = self.pool.emit_jet(jet, mouth, up, tick).unwrap_or(0.0);
        let _ = (self.pool).pour_at(from, det::max(jet.volume - sent, 0.0));

        let gravity = self.world.settings().gravity;
        for (handle, prop) in self.props.iter_mut() {
            let (Some(water), Some(b)) = (&mut prop.water, self.world.body(handle)) else {
                continue;
            };
            if b.is_asleep() {
                continue;
            }
            if let Some(parcel) = water.spill(b, gravity, DT, 0.0004) {
                // beside the basin it is lost
                let _ = self.pool.emit(parcel);
            }
            let volume = water.volume();
            (self.world.set_cup_load(handle, 400.0, 1000.0, volume)).expect("a cup");
        }

        let Some(film) = &mut self.state.film else {
            return;
        };
        let feet = self.figure.pos;
        let _ = film.wet_on(
            &mut self.pool,
            At::new(phys(feet + Vec3::new(0.0, 0.1, 0.0))),
        );
        if film.volume() > 0.0 && tick.0.is_multiple_of(4) {
            let r = |k: u64| knorke_types::unit_f32(knorke_types::splitmix64(tick.0 * 4 + k)) - 0.5;
            let at = feet + Vec3::new(0.4 * r(0), 0.5, 0.4 * r(1));
            // drops off the basin are lost, so the film dries there
            let _ = film.drip(&mut self.pool, At::new(phys(at)), Vec3::ZERO, 1e-5);
            let _ = film.dry(2e-5, DT);
        }
    }

    /// The slime of the slopes runs, and what is in it gets covered.
    fn slime_works(&mut self, tick: Tick) {
        level::pump(&mut self.slime, tick.0);
        let f = &self.figure;
        let deep = deep_in(&self.slime, f.pos);
        let moves = f.speed.length() > 0.2 || f.act() != Act::Stand;
        // who stands is soon covered as far as it reaches
        if deep < 0.03 || !tick.0.is_multiple_of(if moves { 2 } else { 12 }) {
            return;
        }
        let r = |k: u64| knorke_types::unit_f32(knorke_types::splitmix64(tick.0 * 4 + k));
        let (s, c) = det::sin_cos(core::f32::consts::TAU * r(0));
        let out = Vec3::new(s, 0.0, c);
        let lies = f.act() == Act::Blast;
        let along = if lies { 1.6 * (r(2) - 0.5) } else { 0.0 };
        // the faster it goes the higher it splashes
        let splashes = 0.35 * det::min(f.speed.length(), 3.0) + if lies { 0.4 } else { 0.0 };
        let high = Vec3::new(0.0, (deep + splashes) * r(1), 0.0);
        let volume = 2.0e-4;
        self.splashes[1].push(Splash {
            body: self.fixed.figure,
            at: phys(f.pos + self.ahead() * along + high + out * 0.35),
            normal: phys(out),
            impulse: phys(out * (-0.3 * 1000.0 * volume)),
            volume,
            broken: 1.0,
        });
    }

    /// The jet of water or slime, out of its hands or at it, and what that does to it.
    fn spray(&mut self, w: &Wish, tick: Tick) {
        let able = w.sprayed || matches!(self.figure.act(), Act::Stand | Act::Fly);
        let aims = w.aim.length() > 0.1 && w.aim.length() < 10.0;
        let aim = if aims {
            w.aim.normalized()
        } else {
            self.ahead()
        };
        self.state.spray = if able { w.spray } else { Spray::None };
        (self.state.own, self.state.slime) = (!w.sprayed, w.slime);
        if let Some(jet) = self.state.spray.jet() {
            let chest = self.chest();
            let (from, way, carried) = if w.sprayed {
                let flat = Vec3::new(aim.x, 0.0, aim.z);
                let flat = if flat.length() > 0.1 {
                    flat.normalized()
                } else {
                    self.ahead() * -1.0
                };
                // as far off as there is room, at most as far as it reaches well
                let most = if jet.speed < 8.0 { 1.6 } else { 4.0 };
                let far = det::max(self.sight(chest, flat * -1.0, most + 0.2) - 0.2, 0.5);
                let time = far / jet.speed;
                let up = 0.5 * self.gravity() * time * time;
                let from = chest - flat * far;
                let way = (flat * far + Vec3::new(0.0, up, 0.0)).normalized();
                (from, way, Vec3::ZERO)
            } else {
                if Vec2::new(aim.x, aim.z).length() > 0.1 {
                    self.figure.yaw = det::atan2(aim.x, aim.z);
                }
                // its feet are taken to brace it against the recoil
                (chest + aim * 0.62, aim, self.own_speed())
            };
            (self.state.mouth, self.state.way) = (from, way);
            let jets = &mut self.jets[usize::from(w.slime)];
            jets.shoot(&jet, phys(from), phys(way), carried, DT, tick);
        }
        // its own jet starts where its arms are
        let all = if w.sprayed {
            QueryFilter::all()
        } else {
            OTHERS
        };
        for (jets, hits) in self.jets.iter_mut().zip(&mut self.splashes) {
            jets.step(&mut self.world, &all, DT, hits);
        }
        for s in &self.splashes[0] {
            self.jets[1].wash(s.at, s.volume);
        }
        let own = self.fixed.figure;
        let (mut force, mut high, mut sum) = (Vec2::ZERO, 0.0, 0.0);
        for s in self.splashes.iter().flatten().filter(|s| s.body == own) {
            let push = seen(s.impulse) * (1.0 / DT);
            let much = push.length();
            force += Vec2::new(push.x, push.z);
            high += (s.at.z - self.figure.pos.y) * much;
            sum += much;
        }
        self.figure.press(force, high / det::max(sum, 1e-6));
    }

    /// What the step brought: plates, knocks and jolts.
    fn answer(&mut self, new: &mut EventCursor) {
        let mut events = core::mem::take(&mut self.events);
        let mut hits: Vec<(Body, Look)> = Vec::new();
        let mut blow = None::<stroll::Hit>;
        let own = self.fixed.figure;
        let pads = [
            self.fixed.plates[0],
            self.fixed.plates[1],
            self.fixed.springboard,
        ];
        for event in events.read(new).since().unwrap_or(&[]) {
            match *event {
                Event::Entered { sensor, .. } | Event::Left { sensor, .. } => {
                    let come = matches!(event, Event::Entered { .. });
                    if let Some(i) = pads.iter().position(|p| *p == sensor) {
                        self.state.on[i] += if come { 1 } else { -1 };
                    }
                }
                Event::Began {
                    a,
                    b,
                    speed,
                    point,
                    normal,
                    ..
                } => {
                    if speed > JOLT {
                        for body in [a, b] {
                            let look = self.props.get(body).map(|p| p.look);
                            if look == Some(Look::Charge) {
                                hits.push((body, Look::Charge));
                            }
                        }
                    }
                    let other = match (a == own, b == own) {
                        (true, _) => b,
                        (_, true) => a,
                        _ => continue,
                    };
                    if let Some(o) = self.world.body(other)
                        && o.kind() == BodyKind::Dynamic
                        && self.state.held.is_none_or(|h| h.body != other)
                    {
                        // away from what it is; what falls on it from above, from its middle
                        let out = seen(normal) * if a == own { -1.0 } else { 1.0 };
                        let out = Vec3::new(out.x, 0.0, out.z);
                        let off = self.figure.pos - seen(o.position());
                        let off = Vec3::new(off.x, 0.0, off.z);
                        let way = if out.length() > 0.5 { out } else { off }.normalized();
                        let v = self.figure.speed;
                        let own = -(v.x * way.x + v.y * way.z);
                        // only what comes at it, not what it runs into
                        let fast = det::max(speed - det::max(own, 0.0), 0.0);
                        let push = way * (fast * BOUNCE * o.mass() / (o.mass() + MASS));
                        if blow.is_none_or(|b| b.push.length() < push.length()) {
                            let at = seen(point) - self.figure.pos;
                            blow = Some(stroll::Hit { push, at });
                        }
                    }
                }
                Event::Ended { .. } => {}
            }
        }
        events.clear();
        self.events = events;
        for (body, look) in hits {
            self.end(body, look);
        }
        // a touch is no blow
        if let Some(blow) = blow.filter(|b| b.push.length() > 0.1) {
            self.figure.hit(blow);
        }
    }

    fn apply(&mut self, tick: Tick, w: &Wish) {
        self.was.clear();
        (self.was).extend(self.world.bodies().filter_map(|(h, b)| {
            let pose = Pose {
                position: b.position(),
                rotation: b.rotation(),
            };
            (b.kind() != BodyKind::Static).then_some((h, pose))
        }));
        self.state.ticks += 1;
        self.state.wind ^= w.wind;
        if w.moon {
            self.state.moon ^= true;
            let g = if self.state.moon { 1.62 } else { GRAVITY };
            self.world.set_gravity(Vec3::new(0.0, 0.0, -g));
        }
        if w.walk.blast {
            let at = self.figure.pos + self.ahead() * 2.4 + Vec3::new(0.0, 0.3, 0.0);
            self.state.blasts.push(blast(at, 1.0));
        }
        self.machines();
        let mut walk = stroll::Wish {
            blast: false,
            ..w.walk
        };
        self.fetch(&mut walk);
        self.walk(walk);
        self.hands(w);
        self.turn_held();
        self.strike(w.strike, w.aim);
        self.spray(w, tick);
        self.elements();
        self.water_works(tick);
        self.slime_works(tick);
        self.lead(w);
        let mut new = self.events.cursor_at_end();
        (self.world)
            .step_with_puddles(
                &mut [&mut self.pool, &mut self.slime],
                &self.jets,
                tick,
                &Serial,
                &mut NoProbe,
                &mut self.events,
            )
            .expect("gravity points down");
        self.answer(&mut new);
    }
}

/// Ticks until a blast has reached all it reaches, and its light is gone.
const BLAST_TICKS: u32 = 20;

fn laser() -> Laser<D3> {
    Laser {
        origin: phys(LASER),
        direction: Vec3::new(1.0, 0.0, 0.0),
        range: 30.0,
        power: POWER,
    }
}

fn blower() -> Wind<D3> {
    let (mouth, speed, reach, wide) = BLOWER;
    let up = Vec3::new(0.0, 0.0, speed);
    Wind::jet(phys(mouth), up, reach, wide, 1.4 * wide)
}

/// A hole in the wall for the picture, with its ring of rubber.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    /// The middle of its mouth.
    pub at: Vec3,
    /// The way in.
    pub way: Vec3,
    /// How long the hole is.
    pub deep: f32,
    /// How wide it is now: the lance stretches it.
    pub radius: f32,
    /// Half the width of the ring.
    pub size: f32,
    /// How far the lance in it draws the ring along, -1 to 1.
    pub pull: Option<f32>,
    /// How thick the slime in it is.
    pub film: f32,
    /// The lance has been through.
    pub done: bool,
}

/// A body for the picture.
#[derive(Clone, Copy, Debug)]
pub struct Shown<'a> {
    /// Which one it is.
    pub id: knorke_physics::BodyHandle<D3>,
    /// Its shape, in the space of the physics: its z is up here.
    pub shape: &'a Shape3,
    /// Its middle.
    pub at: Vec3,
    /// How it is turned.
    pub turn: Quat,
    /// The rest.
    pub prop: &'a Prop,
    /// It never moves.
    pub still: bool,
    /// In the figure's hands.
    pub held: bool,
}

impl knorke_types::Snapshot for State {
    const ID: &'static str = "knorke.range.play";
    const VERSION: u16 = 9;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(self);
    }

    fn restore(&mut self, _: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        *self = r.get()?;
        Ok(())
    }
}

impl Simulation for Play {
    type Command = Wish;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.figure);
        out.save(&self.state);
        out.save(&self.world);
        out.save(&self.pool);
        out.save(&self.slime);
        // two of a kind share a section: a replay tells sections apart by name
        out.write_section("knorke.range.lances", 1, |w| {
            self.lances.iter().for_each(|l| l.save(w));
        });
        out.write_section("knorke.range.jets", 1, |w| {
            self.jets.iter().for_each(|j| j.save(w));
        });
        out.write_section("knorke.range.props", 1, |w| w.put(&self.props));
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.figure)?;
        restore(&mut r, &mut self.state)?;
        restore(&mut r, &mut self.world)?;
        restore(&mut r, &mut self.pool)?;
        restore(&mut r, &mut self.slime)?;
        let (_, mut lances) = r.section("knorke.range.lances")?;
        for lance in &mut self.lances {
            lance.restore(Rod::VERSION, &mut lances)?;
        }
        lances.finish("knorke.range.lances")?;
        let (_, mut all) = r.section("knorke.range.jets")?;
        for jets in &mut self.jets {
            jets.restore(Jets::VERSION, &mut all)?;
        }
        all.finish("knorke.range.jets")?;
        let (_, mut props) = r.section("knorke.range.props")?;
        self.props.get_into(&mut props)?;
        props.finish("knorke.range.props")?;
        if self.world.body(self.fixed.figure).is_none() {
            return Err(SnapshotError::Invalid(
                "knorke.range: no body of the figure",
            ));
        }
        self.was.clear();
        self.splashes.iter_mut().for_each(Vec::clear);
        self.events.clear();
        r.finish("knorke.range")
    }

    fn step(&mut self, tick: Tick, wishes: &[Wish]) {
        for w in wishes {
            self.apply(tick, w);
        }
    }
}
