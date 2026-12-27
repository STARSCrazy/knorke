//! Motions that meet what is there, as postures at points in time: up a crate of any height,
//! and up from the floor. Written by hand after how people do it; see `docs/3d/3d-5-shooter.md`.
//!
//! They stand at the origin looking along +z. A person of about 1.7 m.

use knorke_animation::Stance;
use knorke_math::{Vec2, Vec3, det};

use crate::stroll::{CLIMB, CLIMB_FROM};

/// Postures and the seconds at which it is in them.
pub type Keys = Vec<(f32, Stance)>;

/// Height of an ankle and of a wrist over what they are on.
const ANKLE: f32 = 0.08;
const WRIST: f32 = 0.035;

const fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

/// Upright with the feet `z` ahead and `y` up.
fn stands(y: f32, z: f32) -> Stance {
    Stance {
        hips: v(0.0, 0.94, 0.0),
        lean: [0.0, 0.05, 0.0],
        hands: [v(0.27, 0.82, 0.06), v(-0.27, 0.82, 0.06)],
        flat: [0.0; 2],
        feet: [v(0.11, ANKLE, 0.0), v(-0.11, ANKLE, 0.0)],
        toes: [0.0; 2],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    }
    .moved(v(0.0, y, z))
}

/// Up a crate `h` high whose side is [`CLIMB_FROM`] ahead, to [`CLIMB`] ahead.
pub fn climb(h: f32) -> Keys {
    let (edge, end) = (CLIMB_FROM, CLIMB);
    let start = stands(0.0, 0.0);
    let done = stands(h, end);
    let top = h + ANKLE;
    // where the left foot lands and the right one follows; the right one first steps near
    let [left, right] = done.feet;
    let near = v(-0.12, ANKLE, 0.24);
    // the same one with its heel up
    let tip = v(-0.12, ANKLE + 0.065, 0.26);
    // over the edge, clear of it
    let over = v(-0.2, top + 0.2, edge - 0.3);
    let palms = [
        v(0.24, h + WRIST, edge + 0.09),
        v(-0.24, h + WRIST, edge + 0.09),
    ];
    if h < 0.55 {
        // one step up, the hands swing along
        let first = Stance {
            hips: v(0.0, 0.9, 0.2),
            lean: [0.1, 0.15, 0.1],
            hands: [v(0.28, 0.85, 0.12), v(-0.28, 0.9, 0.4)],
            feet: [v(0.12, top + 0.1, 0.26), near],
            toes: [0.5, 0.0],
            ..start
        };
        let on = Stance {
            hips: v(0.0, 0.93, 0.42),
            lean: [0.25, 0.35, 0.1],
            hands: [v(0.28, 0.9, 0.3), v(-0.26, 1.0, 0.75)],
            feet: [left, tip],
            toes: [0.0, 0.35],
            ..start
        };
        let up = Stance {
            hips: v(0.0, h + 0.8, end - 0.12),
            lean: [0.3, 0.35, 0.1],
            hands: [v(0.27, h + 0.85, end + 0.15), v(-0.28, h + 0.8, end - 0.1)],
            feet: [left, over],
            toes: [0.0, 0.7],
            knees: [0.1, 0.8],
            ..start
        };
        return vec![
            (0.0, start),
            (0.25, first),
            (0.5, on),
            (0.85, up),
            (1.15, done),
        ];
    }
    if h < 0.85 {
        // a foot up, a hand on that knee, push
        let nears = Stance {
            hips: v(0.0, 0.9, 0.1),
            lean: [0.1, 0.2, 0.2],
            hands: [v(0.27, 0.9, 0.3), v(-0.27, 0.9, 0.25)],
            feet: [v(0.12, 0.2, -0.05), near],
            toes: [0.6, 0.0],
            ..start
        };
        let lifts = Stance {
            hips: v(0.0, 0.93, 0.08),
            lean: [0.1, 0.4, 0.3],
            hands: [v(0.3, h + 0.35, 0.5), v(-0.27, h + 0.25, 0.5)],
            feet: [v(0.18, top + 0.08, 0.42), near],
            toes: [0.2, 0.1],
            ..nears
        };
        let on = Stance {
            hips: v(0.0, 0.92, 0.28),
            lean: [0.35, 0.6, 0.3],
            hands: [v(0.2, h + 0.5, 0.62), v(-0.28, h + 0.4, 0.5)],
            flat: [0.0; 2],
            feet: [left, tip],
            toes: [0.0, 0.5],
            knees: [0.1, 0.45],
            twist: 0.0,
            points: [0.0; 2],
            side: [0.0; 3],
            fists: [0.0; 2],
        };
        let pushes = Stance {
            hips: v(0.0, h + 0.5, end - 0.32),
            lean: [0.55, 0.75, 0.3],
            hands: [v(0.2, h + 0.5, end), v(-0.24, h + 0.12, edge + 0.2)],
            flat: [0.0, 0.3],
            feet: [left, over],
            toes: [0.0, 0.9],
            knees: [0.1, 0.8],
            twist: 0.0,
            points: [0.0; 2],
            side: [0.0; 3],
            fists: [0.0; 2],
        };
        let up = Stance {
            hips: v(0.0, h + 0.74, end - 0.08),
            lean: [0.45, 0.55, 0.15],
            hands: [v(0.24, h + 0.65, end + 0.2), v(-0.25, h + 0.62, end + 0.15)],
            flat: [0.0; 2],
            feet: [left, right],
            toes: [0.0; 2],
            knees: [0.15; 2],
            twist: 0.0,
            points: [0.0; 2],
            side: [0.0; 3],
            fists: [0.0; 2],
        };
        return vec![
            (0.0, start),
            (0.22, nears),
            (0.62, lifts),
            (0.88, on),
            (1.12, pushes),
            (1.32, up),
            (1.6, done),
        ];
    }
    // hands on the edge, jump into the support, a foot up, stand
    let dips = Stance {
        hips: v(0.0, 0.72, 0.14),
        lean: [0.35, 0.45, 0.0],
        hands: palms,
        flat: [1.0; 2],
        feet: [v(0.11, ANKLE, 0.12), v(-0.11, ANKLE, 0.16)],
        toes: [0.0; 2],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    };
    // the hands come from above
    let reaches = Stance {
        hips: v(0.0, 0.88, 0.06),
        lean: [0.12, 0.2, 0.0],
        hands: palms.map(|p| p + v(0.0, 0.1, -0.12)),
        flat: [0.5; 2],
        ..start
    };
    let props = Stance {
        hips: v(0.0, h + 0.02, 0.34),
        lean: [0.3, 0.5, 0.2],
        feet: [v(0.12, h - 0.72, 0.02), v(-0.12, h - 0.76, 0.0)],
        toes: [0.9; 2],
        ..dips
    };
    // Then the knees and not a foot: a leg swung up over the edge throws the skirt over.
    let hangs = v(-0.12, h - 0.42, 0.04);
    let lifts = Stance {
        hips: v(0.0, h + 0.3, 0.24),
        lean: [0.95, 1.25, 0.4],
        feet: [v(0.12, h - 0.16, 0.0), hangs],
        toes: [1.5, 1.2],
        ..dips
    };
    let shin = v(0.12, h + 0.12, 0.34);
    let knee = Stance {
        hips: v(0.0, h + 0.37, 0.43),
        lean: [1.05, 1.35, 0.4],
        feet: [shin, hangs],
        toes: [1.9, 1.2],
        ..dips
    };
    let kneels = Stance {
        hips: v(0.0, h + 0.44, 0.5),
        lean: [0.7, 0.95, 0.3],
        hands: [v(0.24, h + 0.12, 0.85), v(-0.24, h + 0.12, 0.85)],
        flat: [0.3; 2],
        feet: [shin, v(-0.12, h + 0.12, 0.3)],
        toes: [1.9; 2],
        ..dips
    };
    // the right foot ahead, a hand on that knee
    let half = Stance {
        hips: v(0.0, h + 0.53, 0.6),
        lean: [0.45, 0.65, 0.2],
        hands: [v(0.28, h + 0.45, 0.8), v(-0.17, h + 0.52, 0.98)],
        flat: [0.0; 2],
        feet: [v(0.12, h + 0.13, 0.25), right],
        toes: [1.5, 0.0],
        ..dips
    };
    let rises = Stance {
        hips: v(0.0, h + 0.8, 0.86),
        lean: [0.35, 0.45, 0.1],
        hands: [v(0.28, h + 0.72, 0.98), v(-0.24, h + 0.68, 1.1)],
        feet: [v(0.12, h + 0.2, 0.55), right],
        toes: [0.7, 0.0],
        ..half
    };
    vec![
        (0.0, start),
        (0.24, reaches),
        (0.38, dips),
        (0.62, props),
        (0.82, lifts),
        (1.0, knee),
        (1.25, kneels),
        (1.6, half),
        (1.95, rises),
        (2.25, done),
    ]
}

/// Up from its back: draws up its legs, sits, leans over its feet, squats, stands.
pub fn from_back() -> Keys {
    let done = stands(0.0, 0.0);
    let lies = Stance {
        hips: v(0.0, 0.13, -0.45),
        lean: [-1.55, -1.5, -1.4],
        hands: [v(0.36, 0.05, -0.55), v(-0.36, 0.05, -0.55)],
        flat: [1.0; 2],
        feet: [v(0.13, 0.08, 0.36), v(-0.13, 0.08, 0.36)],
        toes: [-0.9; 2],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    };
    // on its elbows
    let props = Stance {
        lean: [-1.3, -0.85, -0.3],
        hands: [v(0.34, WRIST, -0.55), v(-0.34, WRIST, -0.55)],
        feet: [v(0.13, ANKLE, -0.02), v(-0.13, 0.1, 0.12)],
        toes: [0.0, -0.2],
        ..lies
    };
    let sits = Stance {
        lean: [-0.45, 0.1, 0.15],
        hands: [v(0.33, WRIST, -0.66), v(-0.33, WRIST, -0.66)],
        feet: done.feet,
        toes: [0.0; 2],
        ..props
    };
    // one hand pushes, the other one swings ahead
    let leans = Stance {
        hips: v(0.0, 0.26, -0.3),
        lean: [0.2, 0.8, 0.2],
        hands: [v(0.2, 0.5, 0.35), v(-0.34, WRIST, -0.42)],
        flat: [0.0, 1.0],
        toes: [0.15; 2],
        ..sits
    };
    let squats = Stance {
        hips: v(0.0, 0.42, -0.14),
        lean: [0.65, 1.0, 0.3],
        hands: [v(0.2, 0.42, 0.36), v(-0.24, 0.35, 0.22)],
        flat: [0.0; 2],
        toes: [0.05; 2],
        ..leans
    };
    let rises = Stance {
        hips: v(0.0, 0.72, -0.08),
        lean: [0.55, 0.75, 0.2],
        hands: [v(0.24, 0.6, 0.25), v(-0.25, 0.56, 0.2)],
        toes: [0.0; 2],
        ..squats
    };
    vec![
        (0.0, lies),
        (0.55, props),
        (1.05, sits),
        (1.5, leans),
        (1.9, squats),
        (2.3, rises),
        (2.9, done),
    ]
}

/// Up from its front: pushes up, onto its knees, a foot ahead, stands.
pub fn from_front() -> Keys {
    let done = stands(0.0, 0.0);
    let palms = [v(0.27, WRIST, 0.02), v(-0.27, WRIST, 0.02)];
    let lies = Stance {
        hips: v(0.0, 0.13, -0.5),
        lean: [1.55, 1.5, 1.3],
        hands: palms,
        flat: [1.0; 2],
        feet: [v(0.12, 0.09, -1.33), v(-0.12, 0.09, -1.33)],
        toes: [2.5; 2],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    };
    let pushes = Stance {
        hips: v(0.0, 0.2, -0.52),
        lean: [1.3, 1.1, 0.7],
        feet: [v(0.12, 0.09, -1.2), v(-0.12, 0.09, -1.2)],
        toes: [2.1; 2],
        ..lies
    };
    // the knees under the hips, on hands and knees
    let kneels = Stance {
        hips: v(0.0, 0.5, -0.5),
        lean: [1.3, 1.4, 0.9],
        feet: [v(0.12, 0.11, -0.92), v(-0.12, 0.11, -0.92)],
        toes: [1.4; 2],
        ..lies
    };
    // the left foot comes ahead beside the hands
    let half = Stance {
        hips: v(0.0, 0.52, -0.42),
        lean: [0.95, 1.15, 0.5],
        hands: [v(0.17, 0.5, 0.0), palms[1]],
        flat: [0.0, 1.0],
        feet: [done.feet[0], v(-0.12, 0.13, -0.86)],
        toes: [0.0, 1.2],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    };
    // a hand on that knee
    let pushes_up = Stance {
        hips: v(0.0, 0.6, -0.28),
        lean: [0.6, 0.8, 0.2],
        hands: [v(0.16, 0.55, 0.05), v(-0.27, 0.45, 0.1)],
        flat: [0.0; 2],
        feet: [done.feet[0], v(-0.12, 0.14, -0.7)],
        toes: [0.0, 1.0],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    };
    let rises = Stance {
        hips: v(0.0, 0.82, -0.08),
        lean: [0.3, 0.4, 0.1],
        hands: [v(0.24, 0.68, 0.16), v(-0.27, 0.7, 0.05)],
        feet: [done.feet[0], v(-0.12, 0.16, -0.35)],
        toes: [0.0, 0.6],
        ..pushes_up
    };
    vec![
        (0.0, lies),
        (0.5, pushes),
        (1.0, kneels),
        (1.55, half),
        (2.0, pushes_up),
        (2.45, rises),
        (2.95, done),
    ]
}

/// Down on its knees, a moment to catch its breath, and up again.
pub fn knees() -> Keys {
    let start = stands(0.0, 0.0);
    let buckles = Stance {
        hips: v(0.0, 0.7, -0.2),
        lean: [0.2, 0.5, 0.35],
        hands: [v(0.3, 0.78, 0.22), v(-0.3, 0.78, 0.22)],
        feet: [v(0.11, 0.11, -0.35), v(-0.11, 0.11, -0.35)],
        toes: [0.6; 2],
        ..start
    };
    let kneels = Stance {
        hips: v(0.0, 0.49, -0.5),
        lean: [0.25, 0.7, 0.55],
        hands: [v(0.15, 0.63, -0.36), v(-0.15, 0.63, -0.36)],
        feet: [v(0.12, 0.11, -0.92), v(-0.12, 0.11, -0.92)],
        toes: [1.4; 2],
        ..start
    };
    let breathes = Stance {
        lean: [0.2, 0.5, 0.3],
        ..kneels
    };
    let mut keys = vec![
        (0.0, start),
        (0.2, buckles),
        (0.45, kneels),
        (1.2, breathes),
    ];
    // from there as one gets up from the floor
    keys.extend(from_front().drain(3..).map(|(t, s)| (t + 0.15, s)));
    keys
}

/// Tips over with its ankles at `feet` (its own, as [`Stance`]), its weight `lean` off them as
/// (x, z), and rows with its arms, `time` seconds after it began to.
pub fn reels(feet: [Vec3; 2], toes: [f32; 2], lean: Vec2, time: f32) -> Stance {
    // half a metre is as far as it goes; back it only bends a little, or it would fall
    let ahead = (lean.y / 0.5).clamp(-0.4, 1.0);
    let much = det::min(lean.length() / 0.35, 1.0);
    let hand = |side: f32| {
        let (s, c) = det::sin_cos(8.0 * time + 1.1 * side);
        let up = 1.05 + much * (0.12 + 0.28 * s);
        v(
            side * (0.38 + 0.2 * much),
            up,
            0.12 + much * (0.25 * c - 0.15 * ahead),
        )
    };
    let start = stands(0.0, 0.0);
    Stance {
        hips: v(0.0, 0.93 - 0.06 * much, -0.06 * ahead),
        lean: [0.2 * ahead, 0.12 * much + 0.4 * ahead, 0.15 * much],
        hands: [hand(1.0), hand(-1.0)],
        feet: feet.map(|foot| foot + v(0.0, ANKLE, 0.0)),
        toes,
        ..start
    }
}

/// From standing up on its hands, half a step ahead; backwards down again.
pub fn handstand() -> Keys {
    use core::f32::consts::PI;
    let start = stands(0.0, 0.0);
    let on = 0.85;
    let palms = [v(0.2, WRIST, on), v(-0.2, WRIST, on)];
    // around the shoulder at arm's length, or the elbow snaps over
    let lifts = Stance {
        hips: v(0.0, 0.93, 0.06),
        hands: [v(0.24, 1.3, 0.48), v(-0.24, 1.3, 0.48)],
        feet: [v(0.11, ANKLE + 0.04, 0.16), v(-0.11, ANKLE, 0.0)],
        ..start
    };
    let reaches = Stance {
        hips: v(0.0, 0.92, 0.12),
        lean: [0.0, -0.05, 0.0],
        hands: [v(0.22, 1.85, 0.2), v(-0.22, 1.85, 0.2)],
        feet: [v(0.11, ANKLE, 0.32), v(-0.11, ANKLE + 0.05, 0.0)],
        toes: [0.0, 0.5],
        ..start
    };
    let bends = Stance {
        hips: v(0.0, 0.82, 0.22),
        lean: [1.3, 1.5, 1.2],
        hands: [v(0.2, 0.3, on), v(-0.2, 0.3, on)],
        flat: [0.5; 2],
        feet: [v(0.11, ANKLE, 0.32), v(-0.11, 0.5, -0.5)],
        toes: [0.0, 1.8],
        ..start
    };
    let kicks = Stance {
        hips: v(0.0, 0.82, 0.5),
        lean: [2.2, 2.3, 1.9],
        hands: palms,
        flat: [1.0; 2],
        feet: [v(0.11, 0.35, 0.2), v(-0.1, 1.5, 0.0)],
        toes: [1.0, 2.6],
        knees: [0.1; 2],
        twist: 0.0,
        points: [0.0; 2],
        side: [0.0; 3],
        fists: [0.0; 2],
    };
    let up = Stance {
        hips: v(0.0, 0.99, on),
        lean: [PI, PI, 2.8],
        feet: [v(0.09, 1.86, on), v(-0.09, 1.86, on)],
        toes: [3.4; 2],
        ..kicks
    };
    vec![
        (0.0, start),
        (0.25, lifts),
        (0.45, reaches),
        (0.95, bends),
        (1.3, kicks),
        (1.8, up),
    ]
}

/// Postures of yoga by name, in the order in which one goes into the next.
pub fn yoga() -> [(&'static str, Stance); 24] {
    // both sides alike
    let two = |p: Vec3| [p, v(-p.x, p.y, p.z)];
    let start = stands(0.0, 0.0);
    // the top of the foot on the floor, and the toes up on the back
    let (back, up) = ([2.5; 2], [-1.7; 2]);
    let palms = |x: f32, z: f32| two(v(x, WRIST, z));
    let fold = Stance {
        hips: v(0.0, 0.92, -0.08),
        lean: [2.5, 2.9, 3.0],
        hands: two(v(0.15, 0.06, 0.12)),
        ..start
    };
    let pyramid = Stance {
        hips: v(0.0, 0.82, 0.0),
        lean: [2.0, 2.5, 2.8],
        hands: two(v(0.17, 0.05, 0.45)),
        feet: [v(0.09, ANKLE, 0.4), v(-0.09, ANKLE, -0.4)],
        ..start
    };
    let crescent = Stance {
        hips: v(0.0, 0.47, 0.0),
        lean: [0.1, -0.15, -0.2],
        hands: two(v(0.12, 1.42, 0.0)),
        feet: [v(0.1, ANKLE, 0.42), v(-0.1, 0.07, -0.64)],
        toes: [0.0, 2.5],
        ..start
    };
    let dog = Stance {
        hips: v(0.0, 0.76, -0.05),
        lean: [2.4, 2.4, 2.6],
        hands: palms(0.2, 0.58),
        flat: [1.0; 2],
        feet: two(v(0.1, 0.09, -0.59)),
        toes: [0.1; 2],
        ..start
    };
    let three_legs = Stance {
        feet: [dog.feet[0], v(-0.1, 1.36, -0.65)],
        toes: [0.1, 3.5],
        ..dog
    };
    let pigeon = Stance {
        hips: v(0.0, 0.13, 0.0),
        lean: [0.6, 0.15, 0.0],
        hands: two(v(0.33, 0.06, 0.08)),
        flat: [0.5; 2],
        feet: [v(-0.02, 0.06, 0.28), v(-0.1, 0.07, -0.84)],
        toes: [0.6, 2.5],
        knees: [0.9, 0.1],
        ..start
    };
    let sags = Stance {
        hips: v(0.0, 0.5, -0.2),
        lean: [1.8, 1.15, 0.5],
        hands: palms(0.18, 0.25),
        flat: [1.0; 2],
        feet: two(v(0.1, 0.06, -0.63)),
        toes: back,
        ..start
    };
    let arches = Stance {
        lean: [1.2, 1.75, 2.5],
        hands: palms(0.18, 0.21),
        ..sags
    };
    let child = Stance {
        hips: v(0.0, 0.27, -0.36),
        lean: [1.75, 1.7, 1.9],
        hands: palms(0.16, 0.62),
        feet: two(v(0.09, 0.07, -0.4)),
        ..sags
    };
    let cobra = Stance {
        hips: v(0.0, 0.11, -0.1),
        lean: [1.3, 0.5, -0.2],
        hands: palms(0.2, 0.3),
        feet: two(v(0.1, 0.07, -0.96)),
        ..sags
    };
    let bow = Stance {
        hips: v(0.0, 0.13, 0.0),
        lean: [1.3, 0.7, 0.0],
        hands: two(v(0.17, 0.52, -0.18)),
        flat: [0.0; 2],
        feet: two(v(0.12, 0.56, -0.14)),
        toes: [3.7; 2],
        ..start
    };
    let camel = Stance {
        hips: v(0.0, 0.48, -0.08),
        lean: [-0.55, -1.4, -2.0],
        hands: two(v(0.13, 0.2, -0.42)),
        feet: two(v(0.11, 0.07, -0.44)),
        toes: back,
        ..start
    };
    let seated = Stance {
        hips: v(0.0, 0.11, 0.0),
        lean: [0.86, 1.63, 1.95],
        hands: two(v(0.1, 0.15, 0.78)),
        feet: two(v(0.09, 0.08, 0.86)),
        toes: up,
        ..start
    };
    let fish = Stance {
        lean: [-1.0, -1.7, -2.4],
        hands: palms(0.22, 0.1),
        flat: [1.0; 2],
        ..seated
    };
    let bridge = Stance {
        hips: v(0.0, 0.42, 0.0),
        lean: [-2.3, -2.1, -1.5],
        hands: palms(0.25, 0.05),
        feet: two(v(0.11, ANKLE, 0.5)),
        toes: [0.0; 2],
        ..fish
    };
    let candle = Stance {
        hips: v(0.0, 0.11, 0.0),
        lean: [-1.57, -1.57, -1.5],
        hands: palms(0.3, 0.0),
        feet: two(v(0.08, 0.97, 0.0)),
        toes: [-3.0; 2],
        ..fish
    };
    let plow = Stance {
        hips: v(0.0, 0.58, 0.0),
        lean: [-3.3, -2.9, -1.7],
        hands: palms(0.2, 0.45),
        feet: two(v(0.09, 0.135, -0.68)),
        toes: [1.25; 2],
        ..fish
    };
    let twist = Stance {
        lean: [-1.57, -1.57, -1.5],
        hands: palms(0.6, -0.4),
        feet: [v(-0.3, 0.18, 0.3), v(-0.3, 0.08, 0.26)],
        toes: [0.5; 2],
        twist: 1.2,
        ..candle
    };
    let ears = Stance {
        hips: v(0.0, 0.54, -0.1),
        lean: [-3.35, -2.6, -1.7],
        hands: palms(0.08, 0.5),
        feet: two(v(0.19, 0.06, -0.63)),
        toes: [-3.8; 2],
        ..plow
    };
    let straddle = Stance {
        hips: v(0.0, 0.15, 0.0),
        lean: [-2.1, -1.15, -0.3],
        hands: two(v(0.52, 0.38, -0.5)),
        flat: [0.0; 2],
        feet: two(v(0.59, 0.35, -0.54)),
        points: [0.8; 2],
        ..seated
    };
    let sits_wide = Stance {
        hips: v(0.0, 0.11, 0.0),
        lean: [-0.5, -0.15, 0.0],
        hands: two(v(0.45, 0.63, 0.24)),
        feet: two(v(0.52, 0.76, 0.3)),
        points: [0.6; 2],
        ..straddle
    };
    let crow = Stance {
        hips: v(0.0, 0.66, -0.13),
        lean: [1.85, 2.0, 1.4],
        hands: palms(0.17, 0.0),
        flat: [1.0; 2],
        feet: two(v(0.12, 0.42, -0.32)),
        toes: [2.3; 2],
        knees: [0.45; 2],
        ..start
    };
    let scorpion = Stance {
        hips: v(0.0, 0.7, -0.02),
        lean: [3.5, 2.5, 1.4],
        hands: palms(0.15, 0.25),
        flat: [1.0; 2],
        feet: two(v(0.08, 0.45, 0.38)),
        toes: [1.2; 2],
        ..start
    };
    let kick = Stance {
        hips: v(-0.036, 0.92, -0.06),
        lean: [-0.32, -0.12, 0.07],
        side: [-1.1, -0.5, -0.1],
        hands: [v(0.16, 1.01, 0.42), v(-0.24, 1.22, 0.2)],
        fists: [1.0; 2],
        feet: [v(0.43, 1.59, 0.41), start.feet[1] - v(0.0, 0.0, 0.05)],
        points: [0.8, 0.0],
        ..start
    };
    [
        ("Forward Fold", fold),
        ("Pyramid Pose", pyramid),
        ("Crescent Lunge", crescent),
        ("Downward Dog Pose", dog),
        ("Three-Legged Downward Dog Pose", three_legs),
        ("Pigeon Pose", pigeon),
        ("Cat Pose", sags),
        ("Cow Pose", arches),
        ("Child's Pose", child),
        ("Cobra Pose", cobra),
        ("Bow Pose", bow),
        ("Camel Pose", camel),
        ("Seated Forward Fold", seated),
        ("Fish Pose", fish),
        ("Bridge Pose", bridge),
        ("Legs Up The Wall", candle),
        ("Plow Pose", plow),
        ("Ear Pressure Pose", ears),
        ("Spinal Twist", twist),
        ("Reclined Straddle", straddle),
        ("Seated Straddle Balance", sits_wide),
        ("Crow Pose", crow),
        ("Scorpion Pose", scorpion),
        ("High Kick", kick),
    ]
}
