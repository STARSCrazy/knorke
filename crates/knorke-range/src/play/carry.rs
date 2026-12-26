//! Picking something up and carrying it: up to it, down with the hands, up with it, and how it
//! lies in them then. Any body will do; how the hands take it follows from its size.

use knorke_figure::steer::leans;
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
    /// When it is up, or given up as too heavy.
    up: u32,
    /// How hard that is: its weight as part of what the figure can lift.
    hard: f32,
    /// Where it was before it was lifted.
    from: Vec3,
    /// How it lies in the hands, seen from the figure.
    turn: Quat,
}

knorke_types::by_fields! { Held { joint, body, wide, high, since, up, hard, from, turn } }

/// Until when it goes up to the thing, at most; then its hands go there; then they lift it.
const COMES: u32 = 100;
const DOWN: u32 = COMES + 38;
/// How long that takes, how much longer with all one can lift, and how long one tries in vain.
const LIFTS: [u32; 2] = [40, 110];
const TRIES: u32 = 60;
/// From when on it turns, as part of the lift: near the floor the ends of a pole would catch on
/// something.
const TURNS: f32 = 0.65;
/// From which part of what one can lift on it is set on the thighs on its way, and from which
/// always.
const RESTS: [f32; 2] = [0.2, 0.5];
/// How far before its feet a thing is that it can take, from its surface.
const NEAR: f32 = 0.24;
/// The same for a case or a ball: one squats right before it.
const UPTO: f32 = 0.04;
/// How far before its middle it lays its hands on what it walks against.
const REACHES: f32 = 0.65;
/// How far apart the hands are on a rod, half of it, and at which part of its length at most.
const APART: [f32; 2] = [0.24, 0.8];
/// Half the size of what one hand takes, and half the width two arms go around.
const SMALL: f32 = 0.11;
const BROAD: f32 = 0.34;
/// How far before the middle of the figure the near side of what it carries is.
const CLOSE: f32 = 0.13;
/// How high the lower edge of a case is then.
const LOWEST: f32 = 1.04;
/// How high the hips are, about which the trunk leans back.
const HIPS: f32 = 0.95;
/// What stands for the width of a rod.
const ROD: f32 = 0.02;
/// How far below its middle a ball is held, as part of its size.
const BELOW: f32 = 0.4;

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
    /// Whether one squats for it.
    pub squats: bool,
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

    /// The one of its axes that points up most.
    fn upright(&self) -> Vec3 {
        let axes = self.axes.map(|a| if a.y < 0.0 { a * -1.0 } else { a });
        let [a, b, c] = axes;
        let best = if a.y > b.y { a } else { b };
        if c.y > best.y { c } else { best }
    }

    /// How far it goes that way from its middle.
    fn far(&self, way: Vec3) -> f32 {
        let all = self.axes.iter().zip(self.half);
        all.map(|(axis, half)| (axis.dot(way) * half).abs()).sum()
    }
}

/// From 0 to 1 while `t` does that, gently at both ends.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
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
        let hard = b.mass() * play.gravity() / super::PULL;
        let facing = play.facing();
        let own = facing.conjugate() * turn;
        let (up, left, ahead) = (
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        );
        let axes = thing.axes.map(|a| turn.inv_rotate(a));
        let (turn, wide, high) = if let Some(rod) = thing.rod() {
            (aligned(own, &axes[rod..=rod], left), ROD, 0.98)
        } else {
            let turn = aligned(aligned(own, &axes, up), &axes, up);
            let turn = aligned(turn, &axes, ahead);
            let lies = Thing {
                axes: axes.map(|a| turn.rotate(a)),
                ..thing
            };
            // its lower edge where the arms get to it without a bend
            let high = (LOWEST + lies.far(up)).clamp(1.02, 1.24);
            let wide = det::min(lies.far(ahead), 0.6);
            // as far back as the trunk it lies against
            let back = leans(b.mass() * (CLOSE + wide));
            let wide = wide - back * (high - HIPS);
            (Quat::from_axis_angle(left, -back) * turn, wide, high)
        };
        let held = Self {
            joint,
            body,
            wide,
            high,
            since: 0,
            up: DOWN
                + if hard < 1.0 {
                    LIFTS[0] + (LIFTS[1] as f32 * hard) as u32
                } else {
                    TRIES
                },
            hard,
            from: seen(b.position()),
            turn,
        };
        Some(held)
    }

    /// Where its middle shall be with the figure there.
    pub(super) fn place(&self, feet: Vec3, ahead: Vec3) -> Vec3 {
        // against the body, a rod before it
        let near = if self.wide > ROD {
            CLOSE
        } else {
            RADIUS + 0.12
        };
        let hold = feet + ahead * (near + self.wide) + Vec3::new(0.0, self.high, 0.0);
        if self.hard >= 1.0 && self.since < self.up {
            // it pulls, and that is all
            return self.from + Vec3::new(0.0, 0.3, 0.0);
        }
        let part = |from: f32, to: f32| smooth((self.lifted() - from) / (to - from));
        // something light goes up at once; what is heavy goes to the thighs, stays there until the
        // knees have given a little, and is pushed up to the chest from there
        let push = 0.5 * part(0.0, 0.45) - 0.07 * part(0.5, 0.64) + 0.57 * part(0.64, 0.95);
        let rests = smooth((self.hard - RESTS[0]) / (RESTS[1] - RESTS[0]));
        let once = part(0.0, 1.0);
        let up = once + (push - once) * rests;
        // up first and then to the body, which still leans over it
        let near = part(1.0 / 3.0, 1.0);
        let by = hold - self.from;
        self.from + Vec3::new(by.x * near, by.y * up, by.z * near)
    }

    /// How much of the way up is done, 0 to 1.
    fn lifted(&self) -> f32 {
        let part = self.since.saturating_sub(DOWN) as f32 / (self.up - DOWN) as f32;
        det::min(part, 1.0)
    }

    /// Slower the heavier it is, and with half of what one can lift no more running or jumping.
    pub(super) fn slows(&self, walk: &mut stroll::Wish) {
        walk.go *= 1.0 - 0.5 * self.hard;
        if self.hard > 0.5 {
            (walk.run, walk.jump) = (false, false);
        }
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

    /// What it carries or tries to lift, in kilograms times how far that is before its feet.
    pub fn load(&self) -> f32 {
        let held = self.state.held.filter(|h| h.since > DOWN);
        let held = held.filter(|h| h.hard < 1.0 || h.since < h.up);
        let load = held.and_then(|h| {
            let body = self.world.body(h.body)?;
            let far = (seen(body.position()) - self.figure.pos).dot(self.ahead());
            Some(body.mass() / det::max(h.hard, 1.0) * det::max(far, 0.0))
        });
        load.unwrap_or(0.0)
    }

    /// A hand on a case: on the floor it takes hold of the lower edge at the `side`, and then
    /// its fingers go under it and carry it.
    fn below(&self, held: &Held, thing: &Thing, side: f32, wide: f32) -> Option<Grip> {
        // it may lie back against the trunk
        let up = thing.upright();
        let ahead = across(self.ahead(), up);
        let left = up.cross(ahead) * side;
        // as soon as there is room
        let t = if held.hard < 1.0 {
            smooth(held.since.saturating_sub(DOWN + 3) as f32 / 16.0)
        } else {
            0.0
        };
        let deep = thing.far(ahead);
        let near = ahead * (det::min(0.6 * deep, 0.04) - deep);
        let edge = thing.at - up * thing.far(up) + near;
        let broad = wide > BROAD;
        // one too broad to go around is taken by its near edge
        let (on, out, fingers, under, along) = if broad {
            let edge = edge - near - ahead * deep + left * (0.8 * BROAD);
            (
                edge + up * 0.07,
                ahead * -1.0,
                up * -1.0,
                edge + ahead * 0.06,
                ahead,
            )
        } else {
            let edge = edge + left * wide;
            (
                edge + up * 0.12,
                left,
                ahead * 0.5 - up,
                edge,
                ahead * 0.5 - left - up * 0.2,
            )
        };
        let mix = |a: Vec3, b: Vec3| (a + (b - a) * t).normalized();
        let out = mix(
            out,
            if broad {
                up * -1.0
            } else {
                left * 0.6 - up * 0.8
            },
        );
        Some(Grip {
            at: on + (under - on) * t,
            out,
            fingers: across(mix(fingers, along), out).normalized(),
            curl: 0.35,
            squats: true,
        })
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
        if held.since >= held.up {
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
            let near = if thing.rod().is_some() { NEAR } else { UPTO };
            let near = far.length() < RADIUS + near + half;
            if near && way.dot(ahead) > 0.95 {
                held.since = COMES;
            }
            let go = if near { 0.05 } else { 0.7 };
            walk.go = Vec2::new(way.x, way.z) * go;
        } else if held.since < held.up - 12 {
            walk.go = Vec2::ZERO;
        }
        (walk.run, walk.duck, walk.jump, walk.face) = (false, false, false, Vec2::ZERO);
    }

    /// Turns what it carries the way it shall lie in the hands.
    pub(super) fn turn_held(&mut self) {
        let Some(held) = self.state.held.filter(|h| h.lifted() > TURNS) else {
            return;
        };
        let want = self.facing() * held.turn;
        let Some(b) = self.world.body(held.body) else {
            return;
        };
        if held.hard >= 1.0 {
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
                    squats: false,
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
        let most = thing.half.iter().copied().fold(0.0, det::max);
        let grip = |at, out: Vec3, fingers: Vec3, curl| {
            let out = out.normalized();
            let fingers = (fingers - out * fingers.dot(out)).normalized();
            Some(Grip {
                at,
                out,
                fingers,
                curl,
                squats: thing.rod().is_none() && most >= SMALL,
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
        if most < SMALL {
            let out = left * -0.6 + up * 0.8;
            let at = thing.at + out.normalized() * thing.far(out.normalized());
            return Some([None, grip(at, out, ahead, 0.45)]);
        }
        if matches!(b.shape(), Shape3::Sphere { .. }) {
            // the whole hand around it, from the sides and below
            return Some([1.0, -1.0].map(|side| {
                let out = (left * side - up * BELOW - ahead * 0.45).normalized();
                let at = thing.at + out * thing.half[0];
                grip(at, out, ahead + up * 0.2 - left * (0.3 * side), 0.3)
            }));
        }
        let wide = thing.far(left);
        if held.hard < 1.0 || held.since < held.up {
            return Some([1.0, -1.0].map(|side| self.below(&held, &thing, side, wide)));
        }
        Some([1.0, -1.0].map(|side| {
            // too heavy to lift: on its near upper edge
            let edge = thing.at + up * thing.far(up) - ahead * (thing.far(ahead) - 0.06);
            Some(Grip {
                at: edge + left * (side * 0.8 * BROAD),
                out: up,
                fingers: ahead,
                curl: 0.1,
                squats: false,
            })
        }))
    }
}

/// The part of `v` across `axis`, one unit long.
fn across(v: Vec3, axis: Vec3) -> Vec3 {
    (v - axis * v.dot(axis)).normalized()
}
