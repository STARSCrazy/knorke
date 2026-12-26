//! Places of the body a hand can go to, measured on each figure.

use knorke_animation::{Goal, Limbs, Skeleton};
use knorke_math::{Vec3, Vec3Ext, det};

use crate::model::Model;

/// A place of the body. Those there are two of have the left one first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs, reason = "the names say it")]
pub enum Spot {
    Crown,
    Brow,
    Cheek(usize),
    Nape,
    Shoulder(usize),
    Chest,
    Belly,
    Back,
    Hip(usize),
    Thigh(usize),
    Knee(usize),
    Shin(usize),
    Foot(usize),
}

impl Spot {
    /// All of them.
    pub const ALL: [Self; 20] = [
        Self::Crown,
        Self::Brow,
        Self::Cheek(0),
        Self::Cheek(1),
        Self::Nape,
        Self::Shoulder(0),
        Self::Shoulder(1),
        Self::Chest,
        Self::Belly,
        Self::Back,
        Self::Hip(0),
        Self::Hip(1),
        Self::Thigh(0),
        Self::Thigh(1),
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
            Self::Shoulder(side) => 1 - side,
            Self::Cheek(side)
            | Self::Hip(side)
            | Self::Thigh(side)
            | Self::Knee(side)
            | Self::Shin(side)
            | Self::Foot(side) => side,
            _ => 1,
        }
    }

    /// The bone it is on, from joint to joint; how far along that; and the way out of the body, of
    /// a figure that looks along +z with its left along +x.
    fn place(self, l: &Limbs) -> ([u16; 2], f32, Vec3) {
        let out = |side: usize, x: f32, y: f32, z: f32| {
            Vec3::new(if side == 0 { x } else { -x }, y, z).normalized()
        };
        match self {
            Self::Crown => ([l.neck, l.head], 1.7, out(1, 0.5, 1.0, 0.2)),
            Self::Brow => ([l.neck, l.head], 2.0, out(1, 0.25, 0.1, 1.0)),
            Self::Cheek(i) => ([l.neck, l.head], 1.3, out(i, 1.0, 0.0, 0.6)),
            Self::Nape => ([l.neck, l.head], 0.4, out(1, 0.5, 0.0, -1.0)),
            Self::Shoulder(i) => ([l.arms[i][0], l.arms[i][1]], 0.12, out(i, 0.5, 1.0, 0.5)),
            Self::Chest => ([l.chest, l.neck], 0.5, out(1, 0.0, 0.0, 1.0)),
            Self::Belly => ([l.pelvis, l.chest], 0.35, out(1, 0.1, 0.0, 1.0)),
            Self::Back => ([l.pelvis, l.chest], 0.3, out(1, 0.4, 0.0, -1.0)),
            Self::Hip(i) => ([l.legs[i][0], l.legs[i][1]], -0.1, out(i, 1.0, 0.0, 0.2)),
            Self::Thigh(i) => ([l.legs[i][0], l.legs[i][1]], 0.35, out(i, 0.3, 0.0, 1.0)),
            Self::Knee(i) => ([l.legs[i][1], l.legs[i][2]], -0.02, out(i, 0.25, 0.0, 1.0)),
            Self::Shin(i) => ([l.legs[i][1], l.legs[i][2]], 0.5, out(i, 0.3, 0.0, 1.0)),
            Self::Foot(i) => ([l.legs[i][2], l.toes[i]], 0.6, out(i, 0.1, 1.0, 0.1)),
        }
    }
}

/// How far from the line out of a bone the skin still counts, and how far out.
const NEAR: f32 = 0.025;
const FAR: f32 = 0.3;

/// Where the spots are on `figure`, in the order of [`Spot::ALL`]; none without [`Model::limbs`].
pub(crate) fn spots(figure: &Model, skeleton: &Skeleton) -> Vec<Goal> {
    let Some(limbs) = &figure.limbs else {
        return Vec::new();
    };
    let swings = |j: &u16| figure.chains.iter().any(|c| c.joints.contains(j));
    let skin: Vec<Vec3> = (figure.parts.iter())
        .filter(|p| p.loose.is_none() && !p.bindings.iter().any(|b| b.joints.iter().any(swings)))
        .flat_map(|p| p.vertices.iter().map(|v| Vec3::new(v.x, v.y, v.z)))
        .collect();
    let goal = |spot: Spot| {
        let ([joint, next], along, out) = spot.place(limbs);
        let on = skeleton.rest(joint);
        let from = on.translation + (skeleton.rest(next).translation - on.translation) * along;
        let high = skin.iter().filter_map(|&p| {
            let far = (p - from).dot(out);
            let near = (p - from - out * far).length() < NEAR;
            (near && (0.0..FAR).contains(&far)).then_some(far)
        });
        let high = high.reduce(det::max).unwrap_or(0.08);
        // the head carries what is on it, not the neck
        let joint = if joint == limbs.neck && along > 1.0 {
            next
        } else {
            joint
        };
        let on = skeleton.rest(joint);
        Goal::Body {
            joint,
            at: on.inverse().apply(from + out * high),
            out: on.rotation.inv_rotate(out),
        }
    };
    Spot::ALL.map(goal).to_vec()
}
