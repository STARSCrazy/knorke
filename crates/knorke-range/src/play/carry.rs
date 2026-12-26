//! Picking something up and carrying it: up to it, down with the hands, up with it, and how it
//! lies in them then. Any body will do; how the hands take it follows from its size.

use knorke_figure::stroll::{self, RADIUS};
use knorke_math::{Quat, Vec2, Vec3, Vec3Ext, det};
use knorke_physics::{BodyKind, D3, JointHandle, Shape3, ShapeOps};

use super::{Body, LIGHT, OTHERS, Play, phys, seen, seen_turn};

/// What the figure holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Held {
    pub joint: JointHandle<D3>,
    pub body: Body,
    /// How far its middle is before the hands.
    wide: f32,
    /// How high it is carried.
    high: f32,
    /// How far this is, in ticks: up to it, down to it, up with it.
    since: u32,
    /// Where it was before it was lifted.
    from: Vec3,
    /// How it lies in the hands, seen from the figure.
    turn: Quat,
}

knorke_types::by_fields! { Held { joint, body, wide, high, since, from, turn } }

/// Until when it goes up to the thing, at most; then its hands go there; then they lift it.
const COMES: u32 = 100;
const DOWN: u32 = COMES + 38;
const UP: u32 = DOWN + 40;
/// From when on it turns: near the floor the ends of a pole would catch on something.
const TURNS: u32 = DOWN + 26;
/// How far before its feet a thing is that it can take, from its surface.
const NEAR: f32 = 0.24;
/// How far before its middle it lays its hands on what it walks against.
const REACHES: f32 = 0.65;
/// How far apart the hands are on a rod, half of it, and at which part of its length at most.
const APART: [f32; 2] = [0.24, 0.8];
/// Half the size of what one hand takes, and half the width two arms go around.
const SMALL: f32 = 0.11;
const BROAD: f32 = 0.34;

/// Where a palm lies on a thing, in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grip {
    /// The place.
    pub at: Vec3,
    /// The way out of the thing there.
    pub out: Vec3,
    /// Where the fingers point.
    pub fingers: Vec3,
    /// How far they close, 0 to 1.
    pub curl: f32,
}

/// Half the size of a thing along its own axes, and those: x to the left as built, y up.
struct Thing {
    at: Vec3,
    half: [f32; 3],
    axes: [Vec3; 3],
}

impl Thing {
    fn of(shape: &Shape3, at: Vec3, turn: Quat) -> Self {
        let bounds = shape.bounds(Vec3::ZERO, Quat::IDENTITY);
        let half = (bounds.max - bounds.min) * 0.5;
        let unit = [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)];
        Self {
            at,
            half: [half.x, half.z, half.y],
            axes: unit.map(|(x, y, z)| turn.rotate(Vec3::new(x, y, z))),
        }
    }

    /// The long axis of a rod.
    fn rod(&self) -> Option<usize> {
        let long = (0..3).max_by(|&a, &b| self.half[a].total_cmp(&self.half[b]))?;
        let thick = self.half[(long + 1) % 3] + self.half[(long + 2) % 3];
        (self.half[long] > 1.5 * thick && thick < 0.16).then_some(long)
    }

    /// How far it goes that way from its middle.
    fn far(&self, way: Vec3) -> f32 {
        let all = self.axes.iter().zip(self.half);
        all.map(|(axis, half)| (axis.dot(way) * half).abs()).sum()
    }
}

/// The shortest turn that brings `a` to `b`.
fn arc(a: Vec3, b: Vec3) -> Quat {
    let axis = a.cross(b);
    Quat::from_xyzw(axis.x, axis.y, axis.z, 1.0 + a.dot(b)).normalize()
}

/// `turn` and then the least more after which one of `axes` points along `to` or against it.
fn aligned(turn: Quat, axes: &[Vec3], to: Vec3) -> Quat {
    let best = axes.iter().map(|&a| turn.rotate(a));
    let best = best.max_by(|a, b| a.dot(to).abs().total_cmp(&b.dot(to).abs()));
    best.map_or(turn, |a| {
        let to = if a.dot(to) < 0.0 { to * -1.0 } else { to };
        arc(a, to) * turn
    })
}

impl Held {
    /// `body` just found, held by `joint`.
    pub(super) fn new(play: &Play, body: Body, joint: JointHandle<D3>) -> Option<Self> {
        let b = play.world.body(body)?;
        let turn = seen_turn(b.rotation());
        let thing = Thing::of(b.shape(), seen(b.position()), turn);
        let lifts = b.mass() * play.gravity() < super::PULL;
        let facing = play.facing();
        let own = facing.conjugate() * turn;
        let (up, left, ahead) = (
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        );
        let axes = thing.axes.map(|a| turn.inv_rotate(a));
        let (turn, wide, high) = if let Some(rod) = thing.rod() {
            (aligned(own, &axes[rod..=rod], left), 0.02, 0.98)
        } else {
            let turn = aligned(aligned(own, &axes, up), &axes, up);
            let turn = aligned(turn, &axes, ahead);
            let lies = Thing {
                axes: axes.map(|a| turn.rotate(a)),
                ..thing
            };
            (turn, det::min(lies.far(ahead), 0.6), 1.12)
        };
        let held = Self {
            joint,
            body,
            wide,
            high,
            since: if lifts { 0 } else { UP },
            from: seen(b.position()),
            turn,
        };
        Some(held)
    }

    /// Where its middle shall be with the figure there.
    pub(super) fn place(&self, feet: Vec3, ahead: Vec3) -> Vec3 {
        let hold = feet + ahead * (RADIUS + 0.12 + self.wide) + Vec3::new(0.0, self.high, 0.0);
        let part = self.since.saturating_sub(DOWN) as f32 / (UP - DOWN) as f32;
        let part = det::min(part, 1.0);
        self.from + (hold - self.from) * (part * part * (3.0 - 2.0 * part))
    }

    /// Whether the hands are on it.
    pub(super) fn taken(&self) -> bool {
        self.since >= COMES
    }
}

impl Play {
    fn facing(&self) -> Quat {
        Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), self.figure.yaw)
    }

    /// Goes up to what it wants to lift and stands still until it has it.
    pub(super) fn fetch(&mut self, walk: &mut stroll::Wish) {
        let ahead = self.ahead();
        let Some(held) = &mut self.state.held else {
            return;
        };
        let Some(b) = self.world.body(held.body) else {
            return;
        };
        if held.since >= UP {
            return;
        }
        let thing = Thing::of(b.shape(), seen(b.position()), seen_turn(b.rotation()));
        let way = thing.at - self.figure.pos;
        let far = Vec2::new(way.x, way.z);
        let way = Vec3::new(way.x, 0.0, way.z).normalized();
        let half = thing.rod().map_or(det::min(thing.far(way), 0.5), |_| 0.0);
        let comes = held.since < COMES;
        held.since += 1;
        if comes {
            held.from = thing.at;
            let near = far.length() < RADIUS + NEAR + half;
            if near && way.dot(ahead) > 0.95 {
                held.since = COMES;
            }
            let go = if near { 0.05 } else { 0.7 };
            walk.go = Vec2::new(way.x, way.z) * go;
        } else if held.since < UP - 12 {
            walk.go = Vec2::ZERO;
        }
        (walk.run, walk.duck, walk.jump, walk.face) = (false, false, false, Vec2::ZERO);
    }

    /// Turns what it carries the way it shall lie in the hands.
    pub(super) fn turn_held(&mut self) {
        let Some(held) = self.state.held.filter(|h| h.since > TURNS) else {
            return;
        };
        let want = self.facing() * held.turn;
        let Some(b) = self.world.body(held.body) else {
            return;
        };
        if b.mass() * self.gravity() > super::PULL {
            return;
        }
        let off = want * seen_turn(b.rotation()).conjugate();
        let off = off.xyz() * if off.w < 0.0 { -2.0 } else { 2.0 };
        // as fast as hands do that, and what it leans against still counts
        let spin = off * 9.0;
        let spin = spin * (5.0 / det::max(spin.length(), 5.0));
        let (linear, now) = (b.linear_velocity(), b.angular_velocity());
        let spin = now + (phys(spin) - now) * 0.35;
        let _ = self.world.set_velocity(held.body, linear, spin);
    }

    /// Where its palms are on what it holds, or on what it walks against, left before right.
    pub fn grips(&self) -> Option<[Option<Grip>; 2]> {
        self.held_grips().or_else(|| self.pushes())
    }

    /// The hands on a wall, a door or a case it walks against.
    fn pushes(&self) -> Option<[Option<Grip>; 2]> {
        if !self.state.pushes || self.holds().is_some() {
            return None;
        }
        let (up, ahead) = (Vec3::new(0.0, 1.0, 0.0), self.ahead());
        let left = up.cross(ahead);
        let hands = [1.0, -1.0].map(|side| {
            [1.25, 1.0, 0.75].into_iter().find_map(|high| {
                let from = self.figure.pos + up * high + left * (side * 0.2);
                let hit = (self.world).raycast(phys(from), phys(ahead), REACHES, &OTHERS)?;
                let body = self.world.body(hit.body)?;
                let out = seen(hit.normal);
                let firm = body.kind() != BodyKind::Dynamic || body.mass() > LIGHT;
                (firm && out.dot(ahead) < -0.6).then(|| Grip {
                    at: seen(hit.point),
                    out,
                    fingers: across(up + left * (0.2 * side), out).normalized(),
                    curl: 0.1,
                })
            })
        });
        (hands != [None; 2]).then_some(hands)
    }

    /// Where its hands are on what it lifts or carries, left before right.
    fn held_grips(&self) -> Option<[Option<Grip>; 2]> {
        let held = self.state.held.filter(Held::taken)?;
        let b = self.world.body(held.body)?;
        let thing = Thing::of(b.shape(), seen(b.position()), seen_turn(b.rotation()));
        let (up, ahead) = (Vec3::new(0.0, 1.0, 0.0), self.ahead());
        let left = up.cross(ahead);
        let grip = |at, out: Vec3, fingers: Vec3, curl| {
            let out = out.normalized();
            let fingers = (fingers - out * fingers.dot(out)).normalized();
            Some(Grip {
                at,
                out,
                fingers,
                curl,
            })
        };
        if let Some(rod) = thing.rod() {
            // from above, the thumbs to each other
            let along = thing.axes[rod];
            let along = if along.dot(left) < 0.0 {
                along * -1.0
            } else {
                along
            };
            let apart = det::min(APART[0], APART[1] * thing.half[rod]);
            let out = up - ahead * 0.35;
            let thick = thing.far(across(out, along));
            return Some([1.0, -1.0].map(|side| {
                let at = thing.at + along * (side * apart) + out.normalized() * thick;
                grip(at, out, ahead - up * 0.35, 0.9)
            }));
        }
        let most = thing.half.iter().copied().fold(0.0, det::max);
        if most < SMALL {
            let out = left * -0.6 + up * 0.8;
            let at = thing.at + out.normalized() * thing.far(out.normalized());
            return Some([None, grip(at, out, ahead, 0.45)]);
        }
        let wide = thing.far(left);
        Some([1.0, -1.0].map(|side| {
            if wide <= BROAD {
                let at = thing.at + left * (side * wide) - ahead * (0.2 * thing.far(ahead));
                return grip(at, left * side, ahead - up * 0.5, 0.15);
            }
            // too broad to go around: at the near side
            let at = thing.at - ahead * thing.far(ahead) + left * (side * 0.8 * BROAD);
            grip(at, ahead * -1.0, up + left * (0.2 * side), 0.1)
        }))
    }
}

/// The part of `v` across `axis`, one unit long.
fn across(v: Vec3, axis: Vec3) -> Vec3 {
    (v - axis * v.dot(axis)).normalized()
}
