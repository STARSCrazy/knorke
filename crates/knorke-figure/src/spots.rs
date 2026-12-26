//! Places of the body a hand can go to, measured on each figure.

use knorke_animation::{Goal, Limbs, Skeleton, Touch};
use knorke_math::{Vec3, Vec3Ext, det};

use crate::model::Model;
use crate::wardrobe::meets;

/// A place of the body. Those there are two of have the left one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "the names say it")]
pub enum Spot {
    Crown,
    Brow,
    /// With the tip of a finger.
    Nose,
    Cheek(usize),
    Ear(usize),
    Nape,
    Shoulder(usize),
    Chest,
    Belly,
    /// The belly at the side.
    Flank(usize),
    Back,
    /// The hand on the hip, the elbow out.
    Waist(usize),
    Hip(usize),
    Thigh(usize),
    InnerThigh(usize),
    Knee(usize),
    Shin(usize),
    Foot(usize),
}

impl Spot {
    /// All of them.
    pub const ALL: [Self; 29] = [
        Self::Crown,
        Self::Brow,
        Self::Nose,
        Self::Cheek(0),
        Self::Cheek(1),
        Self::Ear(0),
        Self::Ear(1),
        Self::Nape,
        Self::Shoulder(0),
        Self::Shoulder(1),
        Self::Chest,
        Self::Belly,
        Self::Flank(0),
        Self::Flank(1),
        Self::Back,
        Self::Waist(0),
        Self::Waist(1),
        Self::Hip(0),
        Self::Hip(1),
        Self::Thigh(0),
        Self::Thigh(1),
        Self::InnerThigh(0),
        Self::InnerThigh(1),
        Self::Knee(0),
        Self::Knee(1),
        Self::Shin(0),
        Self::Shin(1),
        Self::Foot(0),
        Self::Foot(1),
    ];

    /// The hand one takes for it: 0 left, 1 right.
    pub fn hand(self) -> usize {
        match self {
            Self::Shoulder(side) | Self::Flank(side) => 1 - side,
            Self::Cheek(side)
            | Self::Ear(side)
            | Self::Hip(side)
            | Self::Waist(side)
            | Self::Thigh(side)
            | Self::InnerThigh(side)
            | Self::Knee(side)
            | Self::Shin(side)
            | Self::Foot(side) => side,
            _ => 1,
        }
    }

    /// The bone it is on, from joint to joint; how far along that; and the way out of the body, of
    /// a figure that looks along +z with its left along +x, for that `hand`.
    fn place(self, l: &Limbs, hand: usize) -> ([u16; 2], f32, Vec3) {
        let out = |side: usize, x: f32, y: f32, z: f32| {
            Vec3::new(if side == 0 { x } else { -x }, y, z).normalized()
        };
        let (skull, trunk) = ([l.neck, l.head], [l.pelvis, l.chest]);
        let thigh = |i: usize| [l.legs[i][0], l.legs[i][1]];
        let shin = |i: usize| [l.legs[i][1], l.legs[i][2]];
        match self {
            Self::Crown => (skull, 1.7, out(hand, 0.2, 1.0, 0.0)),
            Self::Brow => (skull, 2.0, out(hand, 0.25, 0.1, 1.0)),
            Self::Nose => (skull, 1.55, out(hand, 0.0, 0.0, 1.0)),
            Self::Cheek(i) => (skull, 1.3, out(i, 1.0, 0.0, 0.6)),
            Self::Ear(i) => (skull, 1.17, out(i, 1.0, 0.0, 0.0)),
            Self::Nape => (skull, 1.5, out(hand, 0.3, 0.0, -1.0)),
            Self::Shoulder(i) => ([l.arms[i][0], l.arms[i][1]], 0.12, out(i, 0.5, 1.0, 0.5)),
            Self::Chest => ([l.chest, l.neck], 0.5, out(hand, 0.0, 0.0, 1.0)),
            Self::Belly => (trunk, 0.35, out(hand, 0.1, 0.0, 1.0)),
            Self::Flank(i) => (trunk, 0.4, out(i, 0.8, 0.0, 0.7)),
            Self::Back => (trunk, 0.3, out(hand, 0.4, 0.0, -1.0)),
            Self::Waist(i) => (trunk, 0.25, out(i, 1.0, 0.0, 0.15)),
            Self::Hip(i) => (thigh(i), -0.1, out(i, 1.0, 0.0, 0.2)),
            Self::Thigh(i) => (thigh(i), 0.35, out(i, 0.3, 0.0, 1.0)),
            Self::InnerThigh(i) => (thigh(i), 0.65, out(i, -0.7, 0.0, 0.7)),
            Self::Knee(i) => (shin(i), -0.02, out(i, 0.25, 0.0, 1.0)),
            Self::Shin(i) => (shin(i), 0.5, out(i, 0.3, 0.0, 1.0)),
            Self::Foot(i) => ([l.legs[i][2], l.toes[i]], 0.6, out(i, 0.1, 1.0, 0.1)),
        }
    }

    /// Where a hand that strokes it is at `part` of the way there and back or around, 0 to 1:
    /// how much further along the bone, how far to the left and ahead. Others are only touched.
    fn stroke(self, part: f32) -> Option<[f32; 3]> {
        let (s, c) = det::sin_cos(core::f32::consts::TAU * part);
        match self {
            Self::Belly => Some([0.16 * s, 0.06 * c, 0.0]),
            Self::Thigh(_) => Some([0.17 - 0.25 * c, 0.0, 0.0]),
            _ => None,
        }
    }

    /// The same for the tip of a finger.
    fn trace(self, part: f32) -> Option<[f32; 3]> {
        let (s, c) = det::sin_cos(core::f32::consts::TAU * part);
        match self {
            Self::Cheek(_) => Some([0.2 * c - 0.25, 0.0, 0.0]),
            Self::Shoulder(_) => Some([0.15 - 0.15 * c, 0.0, 0.0]),
            // along its rim
            Self::Ear(_) => Some([0.16 * c, 0.0, 0.0075 * c * c - 0.004 * c - 0.0105]),
            Self::Belly => Some([0.3 + 0.12 * s, 0.035 * c, 0.0]),
            Self::Knee(_) => Some([0.06 * s, 0.025 * c, 0.0]),
            _ => None,
        }
    }
}

/// What the hands do for a while, left before right.
#[derive(Clone, Copy, Debug)]
pub struct Exercise {
    /// Where they go.
    pub touches: [Option<Spot>; 2],
    /// What they do there.
    pub moves: Moves,
}

/// What a hand does where it touches the body.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Moves {
    /// It lies there.
    #[default]
    Stays,
    /// It strokes there and back, if the spot has room for that.
    Strokes,
    /// From the other shoulder it slides down the body to the foot, see [`Moves::down`].
    Sweeps,
    /// It strokes there and back with the tip of the index finger, if the spot has room for that.
    Traces,
}

impl Moves {
    /// The way of a sweep of that `hand`: down the breastbone, and outside over the hip.
    pub const fn down(hand: usize) -> [Spot; 8] {
        [
            Spot::Shoulder(1 - hand),
            Spot::Chest,
            Spot::Belly,
            Spot::Hip(hand),
            Spot::Thigh(hand),
            Spot::Knee(hand),
            Spot::Shin(hand),
            Spot::Foot(hand),
        ]
    }
}

const fn left(spot: Spot) -> Exercise {
    both([Some(spot), None])
}

const fn right(spot: Spot) -> Exercise {
    both([None, Some(spot)])
}

const fn both(touches: [Option<Spot>; 2]) -> Exercise {
    Exercise {
        touches,
        moves: Moves::Stays,
    }
}

const fn strokes(exercise: Exercise) -> Exercise {
    Exercise {
        moves: Moves::Strokes,
        ..exercise
    }
}

const fn sweeps(exercise: Exercise) -> Exercise {
    Exercise {
        moves: Moves::Sweeps,
        ..exercise
    }
}

const fn traces(exercise: Exercise) -> Exercise {
    Exercise {
        moves: Moves::Traces,
        ..exercise
    }
}

/// One after the other, the hands by turns.
pub const EXERCISES: [Exercise; 44] = {
    use Spot::*;
    [
        left(Flank(1)),
        right(Flank(0)),
        left(Shoulder(1)),
        right(Shoulder(0)),
        left(Belly),
        right(Belly),
        left(Thigh(0)),
        right(Thigh(1)),
        both([Some(Thigh(0)), Some(Thigh(1))]),
        left(InnerThigh(0)),
        right(InnerThigh(1)),
        left(Knee(0)),
        right(Knee(1)),
        both([Some(Knee(0)), Some(Knee(1))]),
        left(Foot(0)),
        right(Foot(1)),
        both([Some(Foot(0)), Some(Foot(1))]),
        left(Back),
        right(Back),
        both([Some(Waist(0)), Some(Waist(1))]),
        left(Nose),
        right(Nose),
        left(Crown),
        right(Crown),
        left(Nape),
        right(Nape),
        strokes(left(Belly)),
        strokes(right(Belly)),
        strokes(left(Thigh(0))),
        strokes(right(Thigh(1))),
        strokes(both([Some(Thigh(0)), Some(Thigh(1))])),
        sweeps(left(Shoulder(1))),
        sweeps(right(Shoulder(0))),
        traces(left(Cheek(0))),
        traces(right(Cheek(1))),
        traces(left(Ear(0))),
        traces(right(Ear(1))),
        traces(left(Shoulder(1))),
        traces(right(Shoulder(0))),
        traces(left(Belly)),
        traces(right(Belly)),
        traces(left(Knee(0))),
        traces(right(Knee(1))),
        both([None; 2]),
    ]
};

/// How far from the line out of a bone the skin still counts, and how far out.
const NEAR: f32 = 0.025;
const FAR: f32 = 0.3;
/// How much further out a hand lies where a skirt comes between, which its fingers would sink into.
const CLOTH: f32 = 0.014;
/// How many places a stroke goes through.
const PLACES: usize = 24;
/// Into how many steps a sweep goes from one spot to the next.
const STEPS: usize = 6;

/// A place on the skin: the joint that carries it, and the place and the way out as that sees them.
pub(crate) type Place = (u16, Vec3, Vec3);

/// Where the hands go on a figure, left before right. Empty without [`Model::limbs`].
#[derive(Default)]
pub(crate) struct Places {
    /// In the order of [`Spot::ALL`]: the place itself, then those of a stroke around it, if it
    /// has one.
    pub spots: Vec<[Vec<Goal>; 2]>,
    /// The same for the tip of a finger; empty where that has no way to go.
    pub traces: Vec<[Vec<Goal>; 2]>,
    /// The way of a sweep.
    pub sweeps: [Vec<Place>; 2],
}

/// Measures them on `figure`.
pub(crate) fn spots(figure: &Model, skeleton: &Skeleton) -> Places {
    let Some(limbs) = &figure.limbs else {
        return Default::default();
    };
    let swings = |j: &u16| figure.chains.iter().any(|c| c.joints.contains(j));
    let skin: Vec<Vec3> = (figure.parts.iter())
        .filter(|p| p.loose.is_none() && !p.bindings.iter().any(|b| b.joints.iter().any(swings)))
        .flat_map(|p| p.vertices.iter().map(|v| Vec3::new(v.x, v.y, v.z)))
        .collect();
    let skirt: Vec<Vec3> = (figure.parts.iter())
        .filter(|p| p.loose.as_ref().is_some_and(|l| !l.outer.is_empty()))
        .flat_map(|p| p.vertices.iter().map(|v| Vec3::new(v.x, v.y, v.z)))
        .collect();
    // where the line out of a bone starts, and the joint that carries the place
    let line = |spot: Spot, hand: usize, [further, aside, ahead]: [f32; 3]| {
        let ([joint, next], along, mut out) = spot.place(limbs, hand);
        if matches!(spot, Spot::InnerThigh(_)) && !skirt.is_empty() {
            // a skirt hangs from thigh to thigh: the hand stays before it
            out = Vec3::new(0.2 * out.x, 0.0, out.z).normalized();
        }
        let on = skeleton.rest(joint);
        let bone = skeleton.rest(next).translation - on.translation;
        let mut from = on.translation + bone * (along + further) + Vec3::new(aside, 0.0, ahead);
        if spot == Spot::Nose {
            // what stands out most between chin and brow
            let face = skin.iter().filter(|p| {
                (p.y - from.y).abs() < 0.35 * bone.length() && (p.x - from.x).abs() < 0.02
            });
            if let Some(nose) = face.max_by(|a, b| a.z.total_cmp(&b.z)) {
                from.y = nose.y;
            }
        }
        // the head carries what is on it, not the neck
        let joint = if joint == limbs.neck && along > 1.0 {
            next
        } else {
            joint
        };
        (joint, from, out)
    };
    let highest = |points: &[Vec3], from: Vec3, out: Vec3| {
        let far = points.iter().filter_map(|&p| {
            let far = (p - from).dot(out);
            let near = (p - from - out * far).length() < NEAR;
            (near && (0.0..FAR).contains(&far)).then_some(far)
        });
        far.reduce(det::max)
    };
    let cloth = |from: Vec3, out: Vec3| highest(&skirt, from, out).map_or(0.0, |_| CLOTH);
    let skinned = |(joint, from, out): Place| -> Place {
        let high = highest(&skin, from, out).unwrap_or(0.08) + cloth(from, out);
        let on = skeleton.rest(joint);
        let at = on.inverse().apply(from + out * high);
        (joint, at, on.rotation.inv_rotate(out))
    };
    let goal = |spot: Spot, hand: usize, by: [f32; 3]| {
        let (joint, at, out) = skinned(line(spot, hand, by));
        let on = skeleton.rest(joint);
        let side = if hand == 0 { 1.0 } else { -1.0 };
        let way = |x: f32, y: f32, z: f32| {
            on.rotation
                .inv_rotate(Vec3::new(x * side, y, z).normalized())
        };
        Goal::Body {
            joint,
            at,
            out,
            with: match spot {
                Spot::Nose => Touch::Tip(way(-0.35, 0.8, -0.5)),
                Spot::Waist(_) => Touch::Akimbo(way(-0.2, -0.4, 0.9)),
                _ => Touch::Palm,
            },
        }
    };
    // a finger tip shows every hollow a palm goes over
    let trace = |spot: Spot, hand: usize, by: [f32; 3]| {
        let (joint, from, out) = line(spot, hand, by);
        let far = (skin.as_chunks().0.iter())
            .filter_map(|triangle| meets(from, out, triangle))
            .filter(|far| (0.0..FAR).contains(far))
            .reduce(det::max)?
            + cloth(from, out);
        let on = skeleton.rest(joint);
        Some(Goal::Body {
            joint,
            at: on.inverse().apply(from + out * far),
            out: on.rotation.inv_rotate(out),
            with: Touch::Pad,
        })
    };
    let traces = |spot: Spot, hand: usize| {
        // first where it arrives, which is where its way begins
        let ways = std::iter::once(0).chain(0..PLACES);
        ways.filter_map(|k| trace(spot, hand, spot.trace(k as f32 / PLACES as f32)?))
            .collect::<Vec<Goal>>()
    };
    let places = |spot: Spot, hand: usize| {
        let strokes = (0..PLACES).filter_map(|k| spot.stroke(k as f32 / PLACES as f32));
        let mut all = vec![goal(spot, hand, [0.0; 3])];
        all.extend(strokes.map(|by| goal(spot, hand, by)));
        all
    };
    let sweeps = [0, 1].map(|hand| {
        let lines = Moves::down(hand).map(|spot| line(spot, hand, [0.0; 3]));
        let mut way = Vec::new();
        // what is above a joint does not swing with what is below it
        for pair in lines.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            way.extend((0..STEPS).map(|k| {
                let t = k as f32 / STEPS as f32;
                let out = (a.2 + (b.2 - a.2) * t).normalized();
                skinned((a.0, a.1 + (b.1 - a.1) * t, out))
            }));
        }
        way.push(skinned(lines[lines.len() - 1]));
        way
    });
    let all = Spot::ALL.iter();
    Places {
        spots: (all.clone())
            .map(|&spot| [places(spot, 0), places(spot, 1)])
            .collect(),
        traces: all
            .map(|&spot| [traces(spot, 0), traces(spot, 1)])
            .collect(),
        sweeps,
    }
}
