//! What stands in the playground. Places are in the world of the yard (y up); [`phys`] turns
//! them into those of `knorke-physics` (z up).

use knorke_math::{Aabb2, At, GridFrame, GridFrame3, Quat, Vec2, Vec3, det};
use knorke_physics::liquid::{Liquid, LiquidHeightfield, Material, Options};
use knorke_physics::rod::{Hole, Rod, RodMaterial};
use knorke_physics::{
    Axis3, BodyDesc, BodyHandle, CupShape, CupWater, D3, JointDesc, JointHandle, Shape3, Spring,
    ThermalBody, World,
};
use knorke_types::{HandleMap, splitmix64, unit_f32};

use super::{Look, Prop};
use crate::arena::{self, HALF, PILLAR_HEIGHT, SIDES, WALL_HEIGHT};
use crate::stroll::CRATES;

pub(super) type Body = BodyHandle<D3>;

/// Bodies the figure can take hold of; all others belong to group 1 alone.
pub(super) const LOOSE: u32 = 4;
/// The figure's own body.
pub(super) const FIGURE: u32 = 2;

/// Edge of one voxel of water.
pub const DROP: f32 = 0.2;
/// The basin: its lowest inner corner and how many voxels it has along x, z and up.
pub const POOL: (Vec3, [usize; 3]) = (Vec3::new(-17.6, 0.0, -15.6), [35, 25, 15]);
const POOL_DEPTH: f32 = 0.3;
const RIM: f32 = 0.38;
/// Where cups stand in the basin: middle and half size of their table.
const TABLE: (Vec3, Vec3) = (Vec3::new(-16.6, 0.4, -14.6), Vec3::new(0.6, 0.4, 0.6));

/// The slime: where the top of its slope begins, lowest x and largest z, and how many cells of
/// [`DROP`] it has along x and down the slope, away along -z.
pub const SLIME_AT: (Vec3, [usize; 2]) = (Vec3::new(16.0, 0.0, -9.6), [24, 58]);
/// So far along it the pool begins at the foot of the slope, and ends at a steep wall.
pub(crate) const SLIME_POOL: [f32; 2] = [DECK, 10.2];
/// How deep the pool is, and its rim.
const SLIME_DEEP: f32 = 0.44;
const SLIME_RIM: f32 = 0.57;
/// Steps out of it at its lowest x: up to where along x, how high; and from where to where.
const SLIME_STEPS: ([(f32, f32); 2], [f32; 2]) = ([(0.4, 0.38), (0.8, 0.19)], [5.6, 7.2]);
/// Thick as honey that has just begun to set: 40 Pa s. Chosen, not measured.
const THICK: Material = Material {
    density: 1000.0,
    viscosity: 40.0,
    surface_tension: 0.0,
    adhesion: 0.02,
    cohesion: 0.0,
    friction_ratio: 0.12,
};

/// The wall with holes: its middle on the floor and its half size.
const HOLED: (Vec3, Vec3) = (Vec3::new(6.75, 0.0, 17.2), Vec3::new(1.65, 1.0, 0.15));
/// Rings of rubber around holes in it: where along x, how high, the radius of the hole. All are
/// narrower than their lance; the last is for the thick one.
const RINGS: [(f32, f32, f32); HOLES] = [
    (-1.05, 1.05, 0.015),
    (-0.35, 1.25, 0.018),
    (0.35, 1.0, 0.0212),
    (1.05, 1.1, 0.03),
];
pub(super) const HOLES: usize = 4;
/// Young's modulus of the soft rubber of rings and lance in Pa.
const RUBBER: f32 = 1.75e5;
/// The lances for them: thick rubber around a thin core that keeps it from bending much. Chosen, so
/// that one can aim them. The thick one is twice as thick, and as much stiffer as its hole holds
/// it harder: it bows as the thin one does.
const LANCES: [RodMaterial; 2] = [
    LANCE,
    RodMaterial {
        radius: 0.044,
        mass: 0.6,
        stiff: 13.5,
        long: 3400.0,
        ..LANCE
    },
];
const LANCE: RodMaterial = RodMaterial {
    radius: 0.022,
    mass: 0.3,
    stiff: 6.0,
    long: 1500.0,
    soft: RUBBER,
    friction: 0.9,
};

/// The plates to step on, on the floor: lets the wrecking ball go; opens the hopper.
pub const PLATES: [Vec3; 2] = [Vec3::new(-10.5, 0.0, 12.5), Vec3::new(8.6, 0.0, 16.0)];
/// Half the edge of a plate.
pub const PLATE: f32 = 0.6;
/// A trampoline: its middle on the floor and half its edge.
pub const SPRINGBOARD: (Vec3, f32) = (Vec3::new(-6.0, 0.0, -2.0), 0.8);
/// The lift: its middle on the floor, how high its top gets.
pub const LIFT: (Vec3, f32) = (Vec3::new(0.0, 0.0, -5.4), 3.2);
/// The ferry between balcony and tower: from and to where its middle goes.
pub(super) const FERRY: [f32; 2] = [4.0, 8.4];
/// The balcony's height; also that of the tower with the slides.
const DECK: f32 = 3.2;
/// The blower: its mouth, and speed, reach and width of its air.
pub const BLOWER: (Vec3, f32, f32, f32) = (Vec3::new(-13.0, 0.1, -3.0), 15.0, 7.0, 1.1);
/// The fire and the cold: middle, radius, kelvin.
pub const ZONES: [(Vec3, f32, f32); 2] = [
    (Vec3::new(18.0, 0.3, -2.5), 1.4, 1300.0),
    (Vec3::new(14.0, 0.3, -4.0), 1.6, 210.0),
];
/// Where the lane of stones begins.
pub const TRAIL: Vec3 = Vec3::new(20.9, 0.0, 21.0);
/// The lower edge of the bar beside it.
const LOW_BAR: f32 = 1.45;
/// The haunted corner, as (x, z): between the pillars and the wall in the south.
pub const HAUNTED: Aabb2 = Aabb2 {
    min: Vec2::new(-22.0, 17.5),
    max: Vec2::new(-3.0, HALF),
};
/// The laser: where it starts; it shines along +x.
pub const LASER: Vec3 = Vec3::new(12.2, 0.45, 1.5);
/// Kelvin of the yard, at which ice melts and at which a charge goes off.
pub const HEAT: [f32; 3] = [293.0, 273.15, 480.0];

/// A station and what to do there: where its sign stands, the way that looks, and the text.
pub const SIGNS: [(Vec3, f32, &str); 15] = [
    (
        Vec3::new(-9.2, 0.0, 11.4),
        0.5,
        "Abrissbirne\nStell dich auf die Platte",
    ),
    (
        Vec3::new(10.2, 0.0, 15.0),
        -0.5,
        "Bälle-Trichter\nStell dich auf die Platte",
    ),
    (
        Vec3::new(12.0, 0.0, 10.4),
        -0.4,
        "Sprengkisten\nWirf etwas dagegen oder drück X",
    ),
    (
        Vec3::new(-9.8, 0.0, 3.4),
        0.3,
        "Seil, Stab und Feder\nRenn hinein oder wirf",
    ),
    (
        Vec3::new(3.0, 0.0, 3.6),
        -0.2,
        "Wippe und Pendeltür\nLauf darüber und hindurch",
    ),
    (Vec3::new(-7.6, 0.0, -1.2), 0.4, "Trampolin\nSpring drauf"),
    (
        Vec3::new(-11.0, 0.0, -1.6),
        0.3,
        "Gebläse\nStell dich in den Luftstrom",
    ),
    (
        Vec3::new(-10.0, 0.0, -9.6),
        0.4,
        "Wasserbecken\nWaten, Kisten schwimmen lassen",
    ),
    (
        Vec3::new(1.7, 0.0, -3.8),
        0.0,
        "Aufzug, Fähre, Rutschen\nOben: Kisten auf Eis, Holz, Gummi",
    ),
    (
        Vec3::new(11.2, 0.0, 2.6),
        -0.4,
        "Laser, Feuer, Kälte\nNimm die Kiste aus dem Strahl",
    ),
    (
        Vec3::new(9.3, 0.0, 17.6),
        -0.3,
        "Gummilanzen ins Loch\nE nimmt eine, Schleim hilft",
    ),
    (
        Vec3::new(15.0, 0.0, -17.6),
        -0.8,
        "Schleimwand und Becken\nTreppe hoch und rutschen",
    ),
    (
        Vec3::new(-5.4, 0.0, -14.4),
        0.2,
        "Dominosteine\nStups den ersten an",
    ),
    (
        Vec3::new(-6.5, 0.0, 17.0),
        core::f32::consts::PI,
        "Gruselecke\nLauf hinein, wenn du dich traust",
    ),
    (
        Vec3::new(17.0, 0.0, 21.6),
        -0.3,
        "Steinpfad und Schrägen\nE nimmt die Stange mit",
    ),
];

/// A place or a way of the yard in the world of the physics.
pub(super) const fn phys(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}

/// The other way round.
pub(crate) const fn seen(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

/// Half sizes: no sign to turn.
const fn sizes(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, v.y)
}

/// A turn in the yard as one in the physics.
const fn turned(q: Quat) -> Quat {
    Quat {
        x: q.x,
        y: -q.z,
        z: q.y,
        w: q.w,
    }
}

/// What a level hands over besides its bodies.
pub(super) struct Level {
    pub(super) world: World<D3>,
    pub(super) props: HandleMap<knorke_physics::Body<D3>, Prop>,
    pub(super) pool: Liquid,
    pub(super) slime: LiquidHeightfield,
    pub(super) fixed: Fixed,
    pub(super) catch: JointHandle<D3>,
}

/// Bodies the machines move or watch. The same in every level, so not part of a snapshot.
#[derive(Clone, Debug)]
pub(super) struct Fixed {
    pub(super) figure: Body,
    pub(super) plates: [Body; 2],
    pub(super) springboard: Body,
    pub(super) lift: Body,
    pub(super) ferry: Body,
    pub(super) flap: Body,
    pub(super) ropes: Vec<(JointHandle<D3>, Look)>,
}

struct Builder {
    world: World<D3>,
    props: HandleMap<knorke_physics::Body<D3>, Prop>,
    ropes: Vec<(JointHandle<D3>, Look)>,
}

impl Builder {
    fn add(&mut self, desc: &BodyDesc<D3>, look: Option<Look>) -> Body {
        let body = self.world.insert(desc).expect("a valid body of the level");
        if let Some(look) = look {
            self.props.insert(body, Prop::new(look));
        }
        body
    }

    /// A box that stays, with friction.
    fn block(&mut self, look: Look, at: Vec3, half: Vec3, friction: f32) -> Body {
        let desc = BodyDesc::fixed(Shape3::cuboid(sizes(half))).at(phys(at));
        self.add(&desc.material(1.0, friction, 0.0), Some(look))
    }

    /// A box to push, `mass` in kilograms.
    fn case(&mut self, look: Look, at: Vec3, half: Vec3, mass: f32) -> Body {
        let density = mass / (8.0 * half.x * half.y * half.z);
        self.loose(look, Shape3::cuboid(sizes(half)), at, density, 0.6, 0.05)
    }

    fn loose(
        &mut self,
        look: Look,
        shape: Shape3,
        at: Vec3,
        density: f32,
        friction: f32,
        bounce: f32,
    ) -> Body {
        let desc = BodyDesc::dynamic(shape)
            .at(phys(at))
            .material(density, friction, bounce)
            .rolling_resistance(0.02)
            .filter(1 | LOOSE, u32::MAX);
        self.add(&desc, Some(look))
    }

    fn tie(&mut self, desc: &JointDesc<D3>, look: Option<Look>) -> JointHandle<D3> {
        let joint = self.world.insert_joint(desc).expect("a valid joint");
        if let Some(look) = look {
            self.ropes.push((joint, look));
        }
        joint
    }

    /// Hangs `body` in the world by two points close together, which leaves it to turn about
    /// the line through them: a hinge.
    fn hinge(&mut self, body: Body, [a, b]: [Vec3; 2]) {
        for p in [a, b] {
            let p = phys(p);
            let desc = JointDesc::rope(body, None, p, p, 0.02);
            self.tie(&desc, None);
        }
    }

    /// The yard itself; drawn elsewhere.
    fn yard(&mut self) {
        let mut wall = |at: Vec3, half: Vec3| {
            let desc = BodyDesc::fixed(Shape3::cuboid(sizes(half))).at(phys(at));
            self.add(&desc, None);
        };
        wall(Vec3::new(0.0, -0.5, 0.0), Vec3::new(30.0, 0.5, 30.0));
        for n in SIDES {
            let half = Vec3::new(
                if n.x == 0.0 { 30.0 } else { 1.0 },
                WALL_HEIGHT,
                if n.z == 0.0 { 30.0 } else { 1.0 },
            );
            let out = n * -(HALF + 1.0 - arena::RELIEF_MAX);
            wall(out + Vec3::new(0.0, WALL_HEIGHT, 0.0), half);
        }
        for at in arena::pillars() {
            let half = 0.5 * PILLAR_HEIGHT;
            let shaft = Shape3::capsule(Axis3::Z, half, 0.42);
            let foot = Shape3::cuboid(Vec3::new(0.52, 0.52, 0.2));
            for (shape, y) in [(shaft, half), (foot, 0.2)] {
                let desc = BodyDesc::fixed(shape).at(phys(Vec3::new(at.x, y, at.y)));
                self.add(&desc, None);
            }
        }
        for c in &CRATES {
            let half = Vec3::new(c.half.x, 0.5 * c.height, c.half.y);
            self.block(Look::Wood, Vec3::new(c.at.x, half.y, c.at.y), half, 0.6);
        }
    }

    /// A wall of bricks and a ball that swings into it.
    fn wrecking_ball(&mut self) -> JointHandle<D3> {
        for row in 0..7_u8 {
            // every other row ends in half bricks
            let odd = row % 2 == 1;
            for k in 0..if odd { 9 } else { 8_u8 } {
                let cut = odd && k % 8 == 0;
                let x = 0.61 * (f32::from(k) - if odd { 4.0 } else { 3.5 });
                let x = if cut { 0.9385 * x } else { x };
                let half = Vec3::new(if cut { 0.15 } else { 0.3 }, 0.2, 0.15);
                let at = Vec3::new(x - 15.0, 0.2 + 0.4 * f32::from(row), 6.0);
                self.case(Look::Brick, at, half, 46.0 * half.x);
            }
        }
        let beam = Vec3::new(-15.0, 7.5, 8.0);
        for x in [-18.4, -11.6] {
            let post = Vec3::new(x, 3.8, 8.0);
            self.block(Look::Metal, post, Vec3::new(0.14, 3.8, 0.14), 0.6);
        }
        self.block(
            Look::Metal,
            beam + Vec3::new(0.0, 0.14, 0.0),
            Vec3::new(3.5, 0.14, 0.14),
            0.6,
        );
        self.block(
            Look::Metal,
            Vec3::new(-15.0, 2.8, 15.4),
            Vec3::new(0.14, 2.8, 0.14),
            0.6,
        );
        let start = beam + Vec3::new(0.0, -3.0, 5.2);
        let shape = Shape3::sphere(0.55);
        let ball = self.loose(Look::Iron, shape, start, 1000.0, 0.4, 0.1);
        let (at, up) = (phys(start), phys(beam));
        self.tie(
            &JointDesc::rope(ball, None, at, up, (up - at).length()),
            Some(Look::Rope),
        );
        let catch = phys(Vec3::new(-15.0, 5.5, 15.4));
        self.tie(
            &JointDesc::rope(ball, None, at, catch, (catch - at).length()),
            Some(Look::Rope),
        )
    }

    /// Red cases that blow up among wooden ones, and a wall that shields one.
    fn charges(&mut self) {
        for (row, n) in [4_u8, 3, 2, 1].into_iter().enumerate() {
            for k in 0..n {
                let x = 15.0 + 0.64 * (f32::from(k) - 0.5 * f32::from(n - 1));
                let y = 0.3 + 0.6 * row as f32;
                let half = Vec3::new(0.3, 0.3, 0.3);
                self.case(Look::Wood, Vec3::new(x, y, 7.0), half, 12.0);
            }
        }
        for (x, z) in [(13.6, 8.4), (15.2, 8.0), (16.6, 8.6), (15.4, 11.6)] {
            self.charge(Vec3::new(x, 0.35, z));
        }
        let shield = Vec3::new(18.6, 1.0, 7.8);
        self.block(Look::Stone, shield, Vec3::new(0.15, 1.0, 1.6), 0.6);
        let behind = Vec3::new(19.4, 0.3, 7.8);
        self.case(Look::Wood, behind, Vec3::new(0.3, 0.3, 0.3), 12.0);
    }

    fn charge(&mut self, at: Vec3) {
        let half = Vec3::new(0.35, 0.35, 0.35);
        self.case(Look::Charge, at, half, 25.0);
    }

    /// Weights on a rope, a rod and a spring.
    fn hanging(&mut self) {
        let y = 3.3;
        for x in [-9.6, -2.6] {
            let post = Vec3::new(x, 0.5 * y, 1.5);
            self.block(Look::Metal, post, Vec3::new(0.1, 0.5 * y, 0.1), 0.6);
        }
        self.block(
            Look::Metal,
            Vec3::new(-6.1, y + 0.1, 1.5),
            Vec3::new(3.6, 0.1, 0.1),
            0.6,
        );
        let top = |x: f32| phys(Vec3::new(x, y, 1.5));
        let bag = Shape3::capsule(Axis3::Z, 0.4, 0.26);
        let a = self.loose(
            Look::Rubber,
            bag,
            Vec3::new(-8.4, 1.3, 1.5),
            130.0,
            0.6,
            0.1,
        );
        let hook = phys(Vec3::new(-8.4, 1.96, 1.5));
        self.tie(
            &JointDesc::rope(a, None, hook, top(-8.4), y - 1.96),
            Some(Look::Rope),
        );
        let ball = Shape3::sphere(0.36);
        let at = Vec3::new(-6.1, 1.2, 1.5);
        let b = self.loose(Look::Iron, ball, at, 200.0, 0.5, 0.3);
        self.tie(
            &JointDesc::rod(b, None, phys(at), top(-6.1)),
            Some(Look::Metal),
        );
        let at = Vec3::new(-3.8, 1.3, 1.5);
        let c = self.loose(Look::Beach, ball, at, 80.0, 0.5, 0.3);
        self.tie(
            &JointDesc::Distance {
                a: c,
                b: None,
                anchor_a: phys(at),
                anchor_b: top(-3.8),
                length: 1.7,
                min_length: 0.3,
                max_length: 3.0,
                spring: Some(Spring {
                    hertz: 1.1,
                    damping_ratio: 0.06,
                }),
            },
            Some(Look::Charge),
        );
    }

    /// A seesaw, a swinging door and a stack.
    fn turning(&mut self) {
        let x = 5.0;
        let foot = Vec3::new(x, 0.14, 0.6);
        self.block(Look::Metal, foot, Vec3::new(0.08, 0.14, 0.4), 0.6);
        let at = Vec3::new(x, 0.36, 0.6);
        // too heavy to run through
        let plank = self.case(Look::Wood, at, Vec3::new(1.9, 0.05, 0.55), 85.0);
        self.hinge(plank, [-0.5, 0.5].map(|z| at + Vec3::new(0.0, 0.0, z)));
        // keeps the end down where one comes from
        let weight = Vec3::new(x - 1.6, 0.62, 0.95);
        self.case(Look::Wood, weight, Vec3::new(0.18, 0.18, 0.18), 7.0);

        let z = -1.8;
        for x in [3.9, 6.1] {
            let post = Vec3::new(x, 1.2, z);
            self.block(Look::Stone, post, Vec3::new(0.15, 1.2, 0.15), 0.6);
        }
        let lintel = Vec3::new(5.0, 2.55, z);
        self.block(Look::Stone, lintel, Vec3::new(1.25, 0.15, 0.15), 0.6);
        let door = self.case(
            Look::Wood,
            Vec3::new(5.0, 1.18, z),
            Vec3::new(0.84, 1.1, 0.04),
            18.0,
        );
        self.hinge(door, [0.2, 2.15].map(|y| Vec3::new(4.12, y, z)));

        for row in 0..5_u8 {
            for k in 0..3_u8 {
                let at = Vec3::new(8.2 + 0.52 * f32::from(k), 0.25 + 0.5 * f32::from(row), 4.0);
                self.case(Look::Wood, at, Vec3::new(0.25, 0.25, 0.25), 8.0);
            }
        }
    }

    /// Balls to pick up: a heavy, a bouncy and a light one.
    fn balls(&mut self) {
        for (look, r, x, density, bounce) in [
            (Look::Iron, 0.16, 2.2, 700.0, 0.05),
            (Look::Rubber, 0.16, 2.9, 90.0, 0.85),
            (Look::Beach, 0.32, 3.9, 6.0, 0.6),
        ] {
            let at = Vec3::new(x, r, 15.0);
            self.loose(look, Shape3::sphere(r), at, density, 0.5, bounce);
        }
        let half = Vec3::new(0.25, 0.25, 0.25);
        self.case(Look::Wood, Vec3::new(-2.0, 0.25, 15.0), half, 10.0);
        // one that costs an effort
        let half = Vec3::new(0.22, 0.2, 0.2);
        self.case(Look::Metal, Vec3::new(-3.1, 0.2, 14.2), half, 30.0);
        // too heavy to lift, not to drag
        let half = Vec3::new(0.45, 0.45, 0.45);
        self.case(Look::Metal, Vec3::new(-4.0, 0.45, 16.0), half, 75.0);
    }

    /// Two lanes to walk, away along -z: stones and a hump; and a slope across the way, a beam to
    /// step over, a bar to duck under and a sheet of ice. A pole to carry lies between them.
    fn trail(&mut self) {
        let [x, z] = [TRAIL.x, TRAIL.z];
        for k in 0..42_u64 {
            let random = |n: u64| unit_f32(splitmix64(splitmix64(k) ^ n));
            let (row, column) = (k / 3, k % 3);
            let half = Vec3::new(
                0.12 + 0.12 * random(0),
                0.03 + 0.05 * random(1),
                0.1 + 0.1 * random(2),
            );
            let at = Vec3::new(
                x + 0.5 * (column as f32 - 1.0) + 0.16 * (random(3) - 0.5),
                half.y * (0.4 + 0.6 * random(4)),
                z - 0.27 * row as f32 + 0.1 * (random(5) - 0.5),
            );
            let lies = Vec3::new(random(6) - 0.5, 0.0, random(7) - 0.5) * 0.35;
            let turn = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 6.0 * random(8));
            let tilt = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), lies.x)
                * Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), lies.z);
            let desc = BodyDesc::fixed(Shape3::cuboid(sizes(half)))
                .at(phys(at))
                .rotated(turned(tilt * turn))
                .material(1.0, 0.6, 0.0);
            self.add(&desc, Some(Look::Stone));
        }
        let on = |x: f32, y: f32, along: f32| Vec3::new(x, y, z - along);
        let (high, half) = (0.8, [0.8, 0.06]);
        for ends in [
            [on(x, 0.0, 4.0), on(x, high, 6.2)],
            [on(x, high, 6.2), on(x, high, 7.0)],
            [on(x, high, 7.0), on(x, 0.0, 9.4)],
        ] {
            self.board(Look::Wood, ends, half, 0.6);
        }

        let x = x - 2.5;
        let tilt = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 0.24);
        let desc = BodyDesc::fixed(Shape3::cuboid(sizes(Vec3::new(0.8, 0.06, 1.6))))
            .at(phys(on(x, 0.14, 1.4)))
            .rotated(turned(tilt))
            .material(1.0, 0.6, 0.0);
        self.add(&desc, Some(Look::Stone));
        let beam = Vec3::new(0.8, 0.09, 0.06);
        self.block(Look::Wood, on(x, beam.y, 4.0), beam, 0.6);
        let bar = Vec3::new(0.9, 0.05, 0.05);
        self.block(Look::Metal, on(x, LOW_BAR + bar.y, 5.4), bar, 0.6);
        for side in [-0.9, 0.9] {
            let post = Vec3::new(0.05, 0.5 * LOW_BAR + 0.05, 0.05);
            self.block(Look::Metal, on(x + side, post.y, 5.4), post, 0.6);
        }
        let sheet = Vec3::new(0.8, 0.02, 1.4);
        self.block(Look::Ice, on(x, 0.01, 8.0), sheet, 0.004);
        let along = Vec3::new(0.12, 0.09, 1.2);
        self.block(Look::Wood, on(x + 1.25, along.y, 3.2), along, 0.6);

        let at = on(x + 1.25, 0.03, 0.4);
        let pole = Shape3::capsule(Axis3::Y, 0.95, 0.022);
        self.loose(Look::Wood, pole, at, 1000.0, 0.6, 0.05);
    }

    /// Balls in a box with a flap for a floor.
    fn hopper(&mut self) -> Body {
        let at = Vec3::new(11.6, 3.6, 17.0);
        for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let half = Vec3::new(
                if dx == 0.0 { 0.95 } else { 0.06 },
                0.6,
                if dz == 0.0 { 0.95 } else { 0.06 },
            );
            let side = at + Vec3::new(0.9 * dx, 0.0, 0.9 * dz);
            self.block(Look::Metal, side, half, 0.3);
        }
        for (dx, dz) in [(0.9, 0.9), (-0.9, 0.9), (0.9, -0.9), (-0.9, -0.9)] {
            let post = Vec3::new(at.x + dx, 1.45, at.z + dz);
            self.block(Look::Metal, post, Vec3::new(0.07, 1.45, 0.07), 0.6);
        }
        for k in 0..27_u8 {
            let (i, j, h) = (k % 3, k / 3 % 3, k / 9);
            let place = at
                + Vec3::new(
                    0.5 * (f32::from(i) - 1.0),
                    -0.32 + 0.38 * f32::from(h),
                    0.5 * (f32::from(j) - 1.0) + 0.05 * f32::from(h),
                );
            let look = [Look::Beach, Look::Rubber, Look::Charge][usize::from(k % 3)];
            // red ones here are only paint
            let look = if look == Look::Charge {
                Look::Red
            } else {
                look
            };
            self.loose(look, Shape3::sphere(0.17), place, 60.0, 0.4, 0.75);
        }
        let desc = BodyDesc::kinematic(Shape3::cuboid(Vec3::new(0.95, 0.95, 0.05)))
            .at(phys(at + Vec3::new(0.0, -0.66, 0.0)));
        self.add(&desc, Some(Look::Metal))
    }

    /// Lift, balcony with stairs, ferry, and a tower with three slides: ice, wood and rubber.
    fn heights(&mut self) -> [Body; 2] {
        let half = Vec3::new(1.0, 0.1, 1.0);
        let up = |look| (BodyDesc::kinematic(Shape3::cuboid(sizes(half))), look);
        let (desc, look) = up(Look::Metal);
        let lift = self.add(
            &desc.at(phys(LIFT.0 + Vec3::new(0.0, 0.1, 0.0))),
            Some(look),
        );
        let (desc, look) = up(Look::Metal);
        let ferry = Vec3::new(FERRY[0], DECK - 0.1, -8.0);
        let ferry = self.add(&desc.at(phys(ferry)), Some(look));

        let deck = |x: f32| Vec3::new(x, DECK - 0.1, -8.0);
        self.block(Look::Stone, deck(0.0), Vec3::new(2.95, 0.1, 1.55), 0.6);
        self.block(Look::Stone, deck(12.0), Vec3::new(2.5, 0.1, 1.55), 0.6);
        for (x, z) in [(-2.7, -9.2), (2.7, -9.2), (-2.7, -6.8), (2.7, -6.8)] {
            for middle in [0.0, 12.0] {
                let x = middle + x * if middle > 0.0 { 0.85 } else { 1.0 };
                let half = Vec3::new(0.12, 0.5 * DECK - 0.1, 0.12);
                self.block(Look::Stone, Vec3::new(x, half.y, z), half, 0.6);
            }
        }
        for k in 0..17_u8 {
            let high = (DECK - 0.02) * f32::from(17 - k) / 18.0;
            let x = -3.1 - 0.3 * f32::from(k);
            let half = Vec3::new(0.15, 0.5 * high, 0.8);
            self.block(Look::Stone, Vec3::new(x, half.y, -8.0), half, 0.6);
        }
        let long = 7.0;
        let angle = det::atan2(DECK, 6.2);
        let (s, c) = det::sin_cos(angle);
        // down along -z
        let turn = turned(Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), -angle));
        for (k, (look, friction)) in [(Look::Ice, 0.004), (Look::Wood, 0.3), (Look::Rubber, 1.3)]
            .into_iter()
            .enumerate()
        {
            let x = 10.4 + 1.6 * k as f32;
            let top = Vec3::new(x, DECK, -9.55);
            let along = Vec3::new(0.0, -s, -c) * (0.5 * long);
            let into = Vec3::new(0.0, -c, s) * 0.08;
            let half = Vec3::new(0.75, 0.08, 0.5 * long);
            let desc = BodyDesc::fixed(Shape3::cuboid(sizes(half)))
                .at(phys(top + along + into))
                .rotated(turn)
                .material(1.0, friction, 0.0);
            self.add(&desc, Some(look));
            let case = Vec3::new(x, DECK + 0.22, -8.9);
            self.case(Look::Wood, case, Vec3::new(0.22, 0.22, 0.22), 9.0);
        }
        // a sheet of ice to slide on
        let sheet = Vec3::new(10.4, 0.01, -18.6);
        self.block(Look::Ice, sheet, Vec3::new(0.75, 0.02, 2.4), 0.004);
        [lift, ferry]
    }

    /// Light balls over a blower; a laser, a fire and ice.
    fn air_and_heat(&mut self) {
        let mouth = BLOWER.0;
        self.block(
            Look::Metal,
            Vec3::new(mouth.x, 0.04, mouth.z),
            Vec3::new(1.0, 0.04, 1.0),
            0.6,
        );
        for (x, z) in [(-0.3, 0.2), (0.35, -0.1), (0.0, -0.4)] {
            let at = mouth + Vec3::new(x, 0.6, z);
            self.loose(Look::Beach, Shape3::sphere(0.24), at, 8.0, 0.4, 0.6);
        }
        let stand = LASER + Vec3::new(-0.3, -0.05, 0.0);
        self.block(Look::Metal, stand, Vec3::new(0.25, 0.4, 0.2), 0.6);
        let half = Vec3::new(0.3, 0.35, 0.3);
        self.case(Look::Wood, LASER + Vec3::new(2.2, -0.1, 0.0), half, 14.0);
        self.charge(Vec3::new(19.6, 0.35, LASER.z));
        for k in 0..4_u8 {
            let (i, j) = (f32::from(k % 2), f32::from(k / 2));
            let at = Vec3::new(13.7 + 0.55 * i, 0.25 + 0.5 * j, -4.0);
            let at = self.case(Look::Ice, at, Vec3::new(0.25, 0.25, 0.25), 11.0);
            let prop = self.props.get_mut(at).expect("just put there");
            prop.heat = ThermalBody::new(240.0, 700.0);
        }
        for k in 0..6_u8 {
            // the logs of the fire
            let (s, c) = det::sin_cos(f32::from(k) * core::f32::consts::TAU / 6.0);
            let at = ZONES[0].0 + Vec3::new(0.95 * s, -0.2, 0.95 * c);
            self.block(Look::Stone, at, Vec3::new(0.16, 0.1, 0.16), 0.6);
        }
    }

    fn dominoes(&mut self) {
        for k in 0..26_u8 {
            let t = f32::from(k);
            let bend = 1.3 * det::sin(t * 0.24);
            // each looks along the line
            let slope = 1.3 * 0.24 * det::cos(t * 0.24) / 0.36;
            let turn = turned(Quat::from_axis_angle(
                Vec3::new(0.0, 1.0, 0.0),
                -det::atan2(slope, 1.0),
            ));
            let at = Vec3::new(-4.4 + 0.36 * t, 0.35, -15.6 + bend);
            let desc = BodyDesc::dynamic(Shape3::cuboid(Vec3::new(0.05, 0.2, 0.35)))
                .at(phys(at))
                .rotated(turn)
                .material(180.0, 0.4, 0.0)
                .filter(1 | LOOSE, u32::MAX);
            let look = [Look::Red, Look::Beach][usize::from(k % 2)];
            self.add(&desc, Some(look));
        }
    }

    /// The basin with what swims in it, and cups on a table.
    fn pool(&mut self) -> Liquid {
        let (low, [nx, nz, ny]) = POOL;
        let size = Vec3::new(nx as f32, 0.0, nz as f32) * DROP;
        let middle = low + size * 0.5;
        let thick = 0.15;
        for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let side = Vec3::new(
                dx * (0.5 * size.x + thick),
                0.5 * RIM,
                dz * (0.5 * size.z + thick),
            );
            let half = Vec3::new(
                if dx == 0.0 {
                    0.5 * size.x + 2.0 * thick
                } else {
                    thick
                },
                0.5 * RIM,
                if dz == 0.0 { 0.5 * size.z } else { thick },
            );
            self.block(Look::Stone, middle + side, half, 0.6);
        }
        // steps over the rim
        for (x, half) in [(0.45, 0.15), (-0.2, 0.2)] {
            let at = Vec3::new(low.x + size.x + x, 0.095, middle.z + 1.2);
            self.block(Look::Stone, at, Vec3::new(half, 0.095, 0.7), 0.6);
        }
        self.block(Look::Stone, TABLE.0, TABLE.1, 0.6);
        let frame = GridFrame3::cube(phys(low + Vec3::new(0.0, 0.0, size.z)), DROP);
        let mut solid = vec![false; nx * nz * ny];
        for (i, solid) in solid.iter_mut().enumerate() {
            let at = [i % nx, i / nx % nz, i / (nx * nz)].map(|k| (k as f32 + 0.5) * DROP);
            let p = seen(frame.origin + Vec3::new(at[0], at[1], at[2])) - TABLE.0;
            let half = TABLE.1;
            *solid = p.x.abs() < half.x && p.y.abs() < half.y && p.z.abs() < half.z;
        }
        let options = Options {
            parcel_substeps: 2,
            ..Options::default()
        };
        let mut pool = Liquid::new(frame, [nx, nz, ny], &solid[..], Material::WATER, options)
            .expect("a valid basin")
            .with_inertial_flow()
            .with_impact_spray(true)
            .with_parcel_capacity(400);
        for (i, solid) in solid.iter().enumerate() {
            let k = [i % nx, i / nx % nz, i / (nx * nz)];
            let full = (POOL_DEPTH / DROP - k[2] as f32).clamp(0.0, 1.0);
            if *solid || full == 0.0 {
                continue;
            }
            let at = k.map(|k| (k as f32 + 0.5) * DROP);
            let at = frame.origin + Vec3::new(at[0], at[1], at[2]);
            pool.pour_at(At::new(at), full * DROP * DROP * DROP)
                .expect("inside the basin");
        }

        for (x, z) in [(1.6, 0.6), (2.4, -1.2), (-0.4, 1.5)] {
            let at = middle + Vec3::new(x, 0.4, z);
            self.case(Look::Wood, at, Vec3::new(0.25, 0.2, 0.25), 28.0);
        }
        let at = middle + Vec3::new(0.8, 0.5, -1.0);
        self.loose(Look::Beach, Shape3::sphere(0.3), at, 40.0, 0.4, 0.5);

        let cup = CupShape::new(0.16, 0.36, 0.025).expect("a valid cup");
        for (x, z, y) in [(-0.2, 0.0, 0.0), (0.2, 0.0, 0.0), (0.0, 0.0, 0.36)] {
            let foot = TABLE.0 + Vec3::new(x, TABLE.1.y + y, z);
            let at = foot + Vec3::new(0.0, 0.001 - cup.bottom_z(), 0.0);
            let body = self.loose(Look::Beach, Shape3::Cup(cup), at, 400.0, 0.6, 0.05);
            let prop = self.props.get_mut(body).expect("just put there");
            prop.water = CupWater::new(cup, 0.8 * cup.capacity());
        }
        pool
    }

    /// A board so thick below the line from `from` down or up to `to`, both in the middle of it.
    fn board(&mut self, look: Look, [from, to]: [Vec3; 2], half: [f32; 2], friction: f32) {
        let way = to - from;
        let angle = det::atan2(way.y, -way.z);
        let turn = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), angle);
        let into = turn.rotate(Vec3::new(0.0, -half[1], 0.0));
        let size = Vec3::new(half[0], half[1], 0.5 * way.length());
        let desc = BodyDesc::fixed(Shape3::cuboid(sizes(size)))
            .at(phys((from + to) * 0.5 + into))
            .rotated(turned(turn))
            .material(1.0, friction, 0.0);
        self.add(&desc, Some(look));
    }

    /// A slope and a steep wall that slime runs down, into the pool between them. One gets up
    /// from the tower or by stairs.
    fn slime(&mut self) -> LiquidHeightfield {
        let (top, [nx, nz]) = SLIME_AT;
        let (wide, long) = (nx as f32 * DROP, nz as f32 * DROP);
        let middle = top.x + 0.5 * wide;
        let at = |x: f32, along: f32, y: f32| Vec3::new(x, y, top.z - along);
        let on = |x: f32, along: f32| at(x, along, slime_ground(0.0, along));

        let deck = Vec3::new(18.4, DECK - 0.1, top.z + 1.6);
        self.block(Look::Stone, deck, Vec3::new(3.9, 0.1, 1.6), 0.6);
        for (x, z) in [(14.8, -6.7), (22.0, -6.7), (15.4, -9.3), (18.4, -6.7)] {
            let half = Vec3::new(0.12, 0.5 * DECK - 0.1, 0.12);
            self.block(Look::Stone, Vec3::new(x, half.y, z), half, 0.6);
        }
        for k in 0..17_u8 {
            let high = (DECK - 0.02) * f32::from(17 - k) / 18.0;
            let step = at(21.7, 0.15 + 0.3 * f32::from(k), 0.5 * high);
            self.block(Look::Stone, step, Vec3::new(0.6, 0.5 * high, 0.15), 0.6);
        }

        let [foot, wall] = SLIME_POOL;
        let edge = 0.12;
        for ends in [[0.0, foot], [wall, long]] {
            self.board(
                Look::Stone,
                ends.map(|d| on(middle, d)),
                [0.5 * wide, 0.08],
                0.6,
            );
            for x in [top.x - edge, top.x + wide + edge] {
                let up = Vec3::new(0.0, 0.18, 0.0);
                self.board(Look::Metal, ends.map(|d| on(x, d) + up), [edge, 0.12], 0.6);
            }
        }
        for x in [top.x - edge, top.x + wide + edge] {
            let half = Vec3::new(edge, 0.5 * SLIME_RIM, 0.5 * (wall - foot) + 0.25);
            self.block(Look::Stone, at(x, 0.5 * (foot + wall), half.y), half, 0.6);
        }
        // what lets it out
        for (along, y) in [(-0.1, DECK), (long + 0.1, slime_ground(0.0, long))] {
            let half = Vec3::new(0.5 * wide, 0.06, 0.1);
            self.block(Look::Metal, at(middle, along, y + half.y), half, 0.6);
        }
        let (steps, [from, to]) = SLIME_STEPS;
        for (x, high) in steps {
            let half = Vec3::new(0.5 * x, 0.5 * high, 0.5 * (to - from));
            for x in [half.x, -2.0 * edge - half.x] {
                let place = at(top.x + x, 0.5 * (from + to), half.y);
                self.block(Look::Stone, place, half, 0.6);
            }
        }

        let ground: Vec<f32> = (0..nx * nz)
            .map(|i| slime_ground(cell(i % nx), cell(i / nx)))
            .collect();
        // the physics have their y where the yard has -z, so down the slope
        let start = phys(top);
        let frame = GridFrame::square(Vec2::new(start.x, start.y), DROP);
        let mut slime = LiquidHeightfield::new(frame, nx, &ground, THICK, Options::default())
            .expect("a valid pool")
            .with_creeping_flow();
        for (i, ground) in ground.into_iter().enumerate() {
            let deep = det::max(SLIME_DEEP - ground, 0.045);
            let place = At::new(knorke_math::IVec2::new((i % nx) as i32, (i / nx) as i32));
            (slime.pour(place, deep * DROP * DROP)).expect("inside the pool");
        }

        for (x, along) in [(1.6, 7.0), (3.4, 8.2)] {
            let half = Vec3::new(0.25, 0.2, 0.25);
            self.case(Look::Wood, at(top.x + x, along, 0.6), half, 28.0);
        }
        let ball = at(top.x + 3.6, 5.4, 0.8);
        self.loose(Look::Beach, Shape3::sphere(0.3), ball, 40.0, 0.4, 0.5);
        // this one sinks
        let ball = at(top.x + 2.4, 5.0, 1.0);
        self.loose(Look::Iron, Shape3::sphere(0.2), ball, 1800.0, 0.4, 0.05);
        for x in [1.2, 3.6] {
            let half = Vec3::new(0.22, 0.22, 0.22);
            self.case(Look::Wood, at(top.x + x, -0.6, DECK + 0.22), half, 9.0);
        }
        slime
    }

    fn sensor(&mut self, at: Vec3, half: f32) -> Body {
        let shape = Shape3::cuboid(Vec3::new(half, half, 0.15));
        let desc = BodyDesc::fixed(shape).at(phys(at + Vec3::new(0.0, 0.2, 0.0)));
        self.add(&desc.sensor(), None)
    }
}

/// The holes of the wall in the space of the physics, with the slime in them (`films`).
pub(super) fn holes(films: [f32; HOLES]) -> [Hole; HOLES] {
    let mut films = films.into_iter();
    RINGS.map(|(x, high, radius)| Hole {
        at: phys(HOLED.0 + Vec3::new(x, high, HOLED.1.z)),
        way: phys(Vec3::new(0.0, 0.0, -1.0)),
        deep: 2.0 * HOLED.1.z,
        wide: if radius < 0.025 { 0.035 } else { 0.06 },
        // the ring is the wider the wider its hole
        radius: [radius, if radius < 0.025 { 0.06 } else { 0.12 }],
        soft: RUBBER,
        film: films.next().unwrap_or(0.0),
    })
}

/// The lances lie before the wall, each before its holes.
pub(super) fn lances() -> [Rod; 2] {
    [(-0.7, LANCES[0]), (0.9, LANCES[1])].map(|(x, material)| {
        let at = HOLED.0 + Vec3::new(x, material.radius + 0.002, 1.3);
        let ends = [-0.6, 0.6].map(|x| phys(at + Vec3::new(x, 0.0, 0.0)));
        Rod::new(ends, 12, material)
    })
}

/// The middle of the `i`-th cell of the slime, from its start.
fn cell(i: usize) -> f32 {
    (i as f32 + 0.5) * DROP
}

/// Height of what the slime lies on, `x` and `along` from its start.
pub(crate) fn slime_ground(x: f32, along: f32) -> f32 {
    let [foot, wall] = SLIME_POOL;
    let (steps, [from, to]) = SLIME_STEPS;
    if along < foot {
        // half a right angle steep
        DECK - along
    } else if along > wall {
        1.732 * (along - wall)
    } else if (from..to).contains(&along) {
        steps.iter().find(|s| x < s.0).map_or(0.0, |s| s.1)
    } else {
        0.0
    }
}

/// Lets slime run down both slopes, here more and there less, and takes it out of the pool.
pub(super) fn pump(slime: &mut LiquidHeightfield, tick: u64) {
    /// Cubic metres for each cell at the top in a tick, on average.
    const MUCH: f32 = 1.6e-5;
    let [nx, nz] = SLIME_AT.1;
    let at = |x: usize, row: usize| At::new(knorke_math::IVec2::new(x as i32, row as i32));
    // beside the steps, where it is deep
    let from = ((SLIME_POOL[0] + 1.0) / DROP) as usize;
    // whole turns of a wave in 32 seconds: a clock for a sine must not grow
    let turn = (tick % 1920) as f32 * (core::f32::consts::TAU / 1920.0);
    for x in 0..nx {
        for (row, way) in [(0, 1.0), (nz - 1, -1.0)] {
            let u = x as f32 * way;
            let wave = det::sin(0.9 * u + 3.0 * turn) * det::sin(0.37 * u - 2.0 * turn);
            let much = MUCH * det::max(1.0 + 1.6 * wave, 0.05);
            let taken = slime.drain(at(x, from), much).unwrap_or(0.0);
            let _ = slime.pour(at(x, row), taken);
        }
    }
}

/// Where the water of the basin is drawn from for the fountain, and where that starts.
pub(super) fn fountain() -> [Vec3; 2] {
    let (low, [nx, nz, _]) = POOL;
    let middle = low + Vec3::new(nx as f32, 0.0, nz as f32) * (0.5 * DROP);
    [
        middle + Vec3::new(0.1, 0.1, 0.1),
        middle + Vec3::new(0.0, 0.7, 0.0),
    ]
}

/// The whole playground around a figure of `height` and `radius`.
pub(super) fn build(mut world: World<D3>, figure: &BodyDesc<D3>) -> Level {
    let figure = world.insert(figure).expect("the figure's body");
    let mut b = Builder {
        world,
        props: HandleMap::default(),
        ropes: Vec::new(),
    };
    b.yard();
    let catch = b.wrecking_ball();
    b.charges();
    b.hanging();
    b.turning();
    b.balls();
    b.trail();
    let flap = b.hopper();
    let [lift, ferry] = b.heights();
    b.air_and_heat();
    b.dominoes();
    let pool = b.pool();
    let slime = b.slime();
    let (at, half) = HOLED;
    b.block(Look::Stone, at + Vec3::new(0.0, half.y, 0.0), half, 0.8);
    let foot = fountain()[1] - Vec3::new(0.0, 0.4, 0.0);
    b.block(Look::Stone, foot, Vec3::new(0.12, 0.3, 0.12), 0.6);
    for at in PLATES {
        let low = at + Vec3::new(0.0, 0.03, 0.0);
        b.block(Look::Red, low, Vec3::new(PLATE, 0.03, PLATE), 0.6);
    }
    let (at, half) = SPRINGBOARD;
    let mat = BodyDesc::fixed(Shape3::cuboid(Vec3::new(half, half, 0.05)))
        .at(phys(at + Vec3::new(0.0, 0.05, 0.0)))
        .material(1.0, 0.8, 0.95);
    b.add(&mat, Some(Look::Rubber));
    let fixed = Fixed {
        figure,
        plates: PLATES.map(|at| b.sensor(at, PLATE)),
        springboard: b.sensor(at, half),
        lift,
        ferry,
        flap,
        ropes: b.ropes,
    };
    Level {
        world: b.world,
        props: b.props,
        pool,
        slime,
        fixed,
        catch,
    }
}
