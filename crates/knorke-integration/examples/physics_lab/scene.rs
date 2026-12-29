//! Scripted stations. Time advances in fixed solver ticks. Visual guides are derived from
//! the current world and never participate in physics.

use knorke_math::{Quat, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::{
    Axis3, BodyDesc, BodyHandle, CharacterSettings, D3, Event, Explosion, JointDesc, JointHandle,
    QueryFilter, Settings, Shape3, Spring, World,
};
use knorke_types::{EventCursor, EventQueue, Serial, Tick};

type Body = BodyHandle<D3>;
type Joint = JointHandle<D3>;

use crate::elastic::{Elastic, Tool};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Demo {
    Stack,
    Wall,
    Sensor,
    Ccd,
    Joints,
    Grab,
    Walk,
    Blast,
    Raycast,
    ShapeCast,
    Overlap,
    RubberBand,
    Hose,
    HoseBall,
    SoftOpening,
}

impl Demo {
    pub(super) const ALL: [Self; 15] = [
        Self::Stack,
        Self::Wall,
        Self::Sensor,
        Self::Ccd,
        Self::Joints,
        Self::Grab,
        Self::Walk,
        Self::Blast,
        Self::Raycast,
        Self::ShapeCast,
        Self::Overlap,
        Self::RubberBand,
        Self::Hose,
        Self::HoseBall,
        Self::SoftOpening,
    ];

    pub(super) fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Stack => (
                "01-stack",
                "Stapel und Stoß",
                "Eine schwere Kugel trifft einen Kistenstapel. Eine Kapsel fällt in die Szene. Rote Punkte markieren Kontakte.",
            ),
            Self::Wall => (
                "11-wall",
                "Einschlag in eine Wand aus 140 Klötzen",
                "Federnde Fugen halten 140 Klötze zusammen. Die Kugel überdehnt die Fugen am Einschlag. Erst dort lösen sich die Teile.",
            ),
            Self::Sensor => (
                "02-sensor",
                "Sensor",
                "Die Kugel fällt durch den Rahmen. Türkis wird gelb, solange die Kugel im Sensor ist. Beim Verlassen wechselt die Farbe zurück.",
            ),
            Self::Ccd => (
                "03-ccd",
                "Kontinuierliche Kollision (CCD)",
                "Eine Kugel mit 400 m/s bleibt vor einer nur 2 cm dicken Platte. Die Zeitlupe zeigt den Stopp.",
            ),
            Self::Joints => (
                "04-joints",
                "Seil, Stab und Feder",
                "Von links nach rechts: oranges Seil, türkisfarbener Stab und gelbe Feder halten drei Gewichte. Alle starten ausgelenkt.",
            ),
            Self::Grab => (
                "05-grab",
                "Greifen, Tragen und Werfen",
                "Das Greifgelenk hebt die Kiste an, zieht sie zur Seite und lässt sie mit der erreichten Geschwindigkeit los.",
            ),
            Self::Walk => (
                "06-character",
                "Figur, Stufe und Wand",
                "Die Kapsel steigt über die flache Stufe, trifft schräg auf die Wand und gleitet daran entlang.",
            ),
            Self::Blast => (
                "07-blast",
                "Explosion mit Abschirmung",
                "Am orangefarbenen Ursprung löst die Explosion aus. Die freie Kugel hebt ab und prallt von der linken Begrenzung zurück. Hinter der mittleren Wand bleibt die zweite Kugel liegen.",
            ),
            Self::Raycast => (
                "08-raycast",
                "Raycast · Was liegt auf der Linie?",
                "Der türkise Strahl läuft am seitlichen Block vorbei. Der rote Punkt markiert seinen ersten Treffer auf der Wand dahinter.",
            ),
            Self::ShapeCast => (
                "09-shape-cast",
                "Shape-Cast · Passt eine Kugel durch?",
                "Dieselbe Bahn, diesmal mit einer gelben Kugel. Sie berührt den seitlichen Block mit ihrem Rand. Der rote Punkt markiert diesen ersten Kontakt.",
            ),
            Self::Overlap => (
                "10-overlap",
                "Overlap · Welche Klötze liegen im Suchraum?",
                "Das violette Drahtgitter zeigt eine Suchkugel. Bei jeder Position färbt Knorke die Klötze gelb, die gerade in das Volumen hineinragen.",
            ),
            Self::RubberBand => (
                "12-rubber-band",
                "Gummiring am spitzen Stab",
                "Die lange Spitze fährt durch die enge Öffnung. Der Ring weitet sich und zieht sich nach dem Herausziehen zurück.",
            ),
            Self::Hose => (
                "13-hose",
                "Gummischlauch am spitzen Stab",
                "Die lange Spitze weitet den Schlauch von oben. Die dicke Wand schmiegt sich an den Stab an und wird beim Dehnen dünner.",
            ),
            Self::HoseBall => (
                "14-hose-ball",
                "Kugelkopf durch den Gummischlauch",
                "Der Antrieb drückt mit derselben Kraft. Trocken bleibt der Kugelkopf weit oben hängen. Beim gleitfähigen Kontakt kommt er unten heraus.",
            ),
            Self::SoftOpening => (
                "15-soft-opening",
                "Penis, Vulva und Vaginalkanal",
                "Im Beckenschnitt folgt die Vaginalwand der Biegung des Schafts. Modellmaße sind 13,1 cm Penislänge, 11,7 cm Schaftumfang, etwa 3 cm Eichellänge und 8,1 cm entlang der Kanalachse im Ruhezustand.",
            ),
        }
    }

    pub(super) fn ticks_per_frame(self) -> u64 {
        match self {
            Self::Ccd => 1,
            Self::Blast | Self::Wall => 2,
            _ => 3,
        }
    }

    pub(super) fn poster_frame(self) -> u32 {
        match self {
            Self::Stack => 25,
            Self::Wall => 39,
            Self::Sensor => 15,
            Self::Ccd => 37,
            Self::Joints => 14,
            Self::Grab => 36,
            Self::Walk => 36,
            Self::Blast => 35,
            Self::Raycast | Self::ShapeCast => 42,
            Self::Overlap => 29,
            Self::RubberBand | Self::Hose => 51,
            Self::HoseBall | Self::SoftOpening => 51,
        }
    }
}

pub(super) struct Lab {
    pub(super) demo: Demo,
    pub(super) world: World,
    pub(super) tick: u64,
    pub(super) elastic: Option<Elastic>,
    pub(super) links: Vec<(Body, Vec3, usize)>,
    pub(super) focus: Option<Body>,
    pub(super) sensor_active: bool,
    pub(super) blast_hits: usize,
    pub(super) cracks: Vec<(u64, Vec3)>,
    mortar: Vec<Joint>,
    sensor_changes: usize,
    ccd_fired: bool,
    events: EventQueue<Event<D3>>,
    cursor: EventCursor,
    grab: Option<Joint>,
    pub(super) hand: Vec3,
}

const RIGHT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
pub(super) const UP: Vec3 = Vec3::new(0.0, 0.0, 1.0);
pub(super) const BLAST: Vec3 = Vec3::new(-0.65, 0.0, 0.045);
pub(super) const QUERY_START: Vec3 = Vec3::new(-4.0, -0.75, 0.65);
pub(super) const CCD_START: Vec3 = Vec3::new(-5.0, 0.0, 0.85);
pub(super) const QUERY_RADIUS: f32 = 0.64;

impl Lab {
    pub(super) fn new(demo: Demo) -> Self {
        let gravity = if matches!(
            demo,
            Demo::Ccd | Demo::Raycast | Demo::ShapeCast | Demo::Overlap
        ) {
            Vec3::ZERO
        } else {
            -UP * 10.0
        };
        let events = EventQueue::default();
        let mut lab = Self {
            demo,
            world: World::<D3>::new(Settings::new(gravity)),
            tick: 0,
            elastic: match demo {
                Demo::RubberBand => Some(Elastic::new(false, Tool::Point)),
                Demo::Hose => Some(Elastic::new(true, Tool::Point)),
                Demo::HoseBall => Some(Elastic::new(true, Tool::Ball)),
                Demo::SoftOpening => Some(Elastic::new(true, Tool::Rounded)),
                _ => None,
            },
            links: Vec::new(),
            focus: None,
            sensor_active: false,
            blast_hits: 0,
            cracks: Vec::new(),
            mortar: Vec::new(),
            sensor_changes: 0,
            ccd_fired: false,
            cursor: events.cursor_at_end(),
            events,
            grab: None,
            hand: Vec3::ZERO,
        };
        lab.fixed(Vec3::new(6.6, 3.2, 0.2), Vec3::new(0.0, 0.0, -0.2));
        match demo {
            Demo::Stack => {
                for row in 0..5 {
                    for col in 0..3 {
                        lab.dynamic(
                            Shape3::cuboid(Vec3::splat(0.39)),
                            Vec3::new(2.0, (col as f32 - 1.0) * 0.82, 0.4 + row as f32 * 0.8),
                        );
                    }
                }
                lab.dynamic(
                    Shape3::capsule(Axis3::Z, 0.5, 0.27),
                    Vec3::new(-2.2, 1.0, 4.0),
                );
            }
            Demo::Wall => {
                let mut blocks = Vec::new();
                for row in 0..10 {
                    for column in 0..14 {
                        let at =
                            Vec3::new((column as f32 - 6.5) * 0.61, 0.7, 0.3 + row as f32 * 0.6);
                        let brick = lab.dynamic(Shape3::cuboid(Vec3::splat(0.3)), at);
                        // Tie both faces. A single central spring would act as a hinge.
                        for offset in [1, 14] {
                            if (offset == 1 && column == 0) || (offset == 14 && row == 0) {
                                continue;
                            }
                            let other = blocks[blocks.len() - offset];
                            let there = lab.world.body(other).unwrap().position();
                            for side in [-0.24, 0.24] {
                                let arm = Vec3::new(0.0, side, 0.0);
                                let mut joint =
                                    JointDesc::rod(brick, Some(other), at + arm, there + arm);
                                if let JointDesc::Distance { spring, .. } = &mut joint {
                                    *spring = Some(knorke_physics::Spring {
                                        hertz: 19.0,
                                        damping_ratio: 0.65,
                                    });
                                }
                                lab.mortar.push(lab.world.insert_joint(&joint).unwrap());
                            }
                        }
                        blocks.push(brick);
                    }
                }
            }
            Demo::Sensor => {
                lab.add(
                    BodyDesc::fixed(Shape3::cuboid(Vec3::new(1.35, 1.0, 0.36)))
                        .at(Vec3::new(0.0, 0.0, 1.9))
                        .sensor(),
                );
                lab.focus = Some(lab.dynamic(Shape3::sphere(0.34), Vec3::new(0.0, 0.0, 4.8)));
            }
            Demo::Ccd => {
                lab.fixed(Vec3::new(0.01, 1.35, 1.1), Vec3::new(3.0, 0.0, 1.1));
                lab.focus = Some(
                    lab.add(
                        BodyDesc::dynamic(Shape3::sphere(0.19))
                            .at(CCD_START)
                            .damping(0.0, 0.0),
                    ),
                );
            }
            Demo::Joints => {
                for (i, x) in [-3.6, 0.0, 3.6].into_iter().enumerate() {
                    let anchor = Vec3::new(x, 0.0, 4.0);
                    let start = anchor + Vec3::new(1.05, 0.3, -1.65);
                    let bob = lab.dynamic(Shape3::sphere(0.38), start);
                    let desc = match i {
                        0 => JointDesc::rope(bob, None, start, anchor, 2.0),
                        1 => JointDesc::rod(bob, None, start, anchor),
                        _ => JointDesc::Distance {
                            a: bob,
                            b: None,
                            anchor_a: start,
                            anchor_b: anchor,
                            length: 1.4,
                            min_length: 0.0,
                            max_length: 3.1,
                            spring: Some(Spring {
                                hertz: 1.5,
                                damping_ratio: 0.2,
                            }),
                        },
                    };
                    lab.world.insert_joint(&desc).expect("valid distance joint");
                    lab.links.push((bob, anchor, i));
                }
            }
            Demo::Grab => {
                lab.focus = Some(lab.dynamic(
                    Shape3::cuboid(Vec3::splat(0.42)),
                    Vec3::new(-3.8, 0.0, 0.42),
                ));
            }
            Demo::Walk => {
                lab.fixed(Vec3::new(0.75, 1.8, 0.10), Vec3::new(-1.5, 0.0, 0.10));
                lab.fixed(Vec3::new(0.2, 1.55, 1.0), Vec3::new(2.15, 0.15, 1.0));
                lab.focus = Some(
                    lab.add(
                        BodyDesc::kinematic(Shape3::capsule(Axis3::Z, 0.42, 0.33))
                            .at(Vec3::new(-4.6, -0.45, 0.76)),
                    ),
                );
            }
            Demo::Blast => {
                lab.fixed(Vec3::new(0.17, 1.15, 0.8), Vec3::new(-5.8, 0.0, 0.8));
                lab.fixed(Vec3::new(0.17, 1.05, 1.1), Vec3::new(1.4, 0.0, 1.1));
                lab.dynamic(Shape3::sphere(0.35), Vec3::new(-1.6, 0.0, 0.35));
                lab.focus = Some(lab.dynamic(Shape3::sphere(0.35), Vec3::new(2.5, 0.0, 0.35)));
            }
            Demo::Raycast | Demo::ShapeCast => {
                lab.fixed(Vec3::new(0.30, 0.20, 0.65), Vec3::new(-0.2, -0.05, 0.65));
                lab.fixed(Vec3::new(0.24, 1.3, 0.8), Vec3::new(3.4, 0.0, 0.8));
            }
            Demo::Overlap => {
                for x in [-1.4, 0.0, 1.4] {
                    lab.fixed(Vec3::splat(0.33), Vec3::new(x, 1.7, 0.4));
                }
            }
            Demo::RubberBand | Demo::Hose | Demo::HoseBall | Demo::SoftOpening => {}
        }
        lab
    }

    fn add(&mut self, desc: BodyDesc<D3>) -> Body {
        self.world.insert(&desc).expect("valid lab body")
    }

    fn fixed(&mut self, half: Vec3, at: Vec3) -> Body {
        self.add(BodyDesc::fixed(Shape3::cuboid(half)).at(at))
    }

    fn dynamic(&mut self, shape: Shape3, at: Vec3) -> Body {
        self.add(BodyDesc::dynamic(shape).at(at))
    }

    pub(super) fn grabbing(&self) -> bool {
        self.grab.is_some()
    }

    pub(super) fn advance(&mut self, count: u64) {
        for _ in 0..count {
            self.script();
            if let Some(elastic) = &mut self.elastic {
                elastic.step(self.tick + 1);
            }
            let tick = Tick(self.tick);
            self.world
                .step(tick, &Serial, &mut NoProbe, &mut self.events);
            self.mortar.retain(|&h| {
                if let Some(at) = self.world.break_stretched(h, 0.045) {
                    self.cracks.push((self.tick, at));
                    false
                } else {
                    true
                }
            });
            for &event in self
                .events
                .read(&mut self.cursor)
                .since()
                .expect("unread lab events retained")
            {
                match event {
                    Event::Entered { visitor, .. } if Some(visitor) == self.focus => {
                        self.sensor_active = true;
                        self.sensor_changes += 1;
                    }
                    Event::Left { visitor, .. } if Some(visitor) == self.focus => {
                        self.sensor_active = false;
                        self.sensor_changes += 1;
                    }
                    _ => {}
                }
            }
            self.events.keep_ticks(tick, 1);
            self.tick += 1;
        }
    }

    fn script(&mut self) {
        match (self.demo, self.tick) {
            (Demo::Stack, 36) => {
                self.add(
                    BodyDesc::dynamic(Shape3::sphere(0.42))
                        .at(Vec3::new(-4.9, 0.0, 1.25))
                        .moving(Vec3::new(18.0, 0.0, 0.8), Vec3::ZERO)
                        .material(5.0, 0.4, 0.15),
                );
            }
            (Demo::Wall, 54) => {
                self.focus = Some(
                    self.add(
                        BodyDesc::dynamic(Shape3::sphere(0.8))
                            .at(Vec3::new(0.0, -3.4, 2.95))
                            .moving(Vec3::new(0.0, 29.0, 0.0), Vec3::ZERO)
                            .material(6.0, 0.3, 0.1),
                    ),
                );
            }
            (Demo::Ccd, 31) => {
                self.world
                    .set_velocity(self.focus.unwrap(), RIGHT * 400.0, Vec3::ZERO)
                    .unwrap();
                self.ccd_fired = true;
            }
            (Demo::Grab, 26) => {
                let body = self.focus.unwrap();
                let b = self.world.body(body).unwrap();
                self.hand = b.position() + UP * 0.42;
                self.grab = Some(
                    self.world
                        .insert_joint(&JointDesc::grab(
                            body,
                            self.hand,
                            self.hand,
                            b.mass() * 200.0,
                        ))
                        .unwrap(),
                );
            }
            (Demo::Grab, 27..=119) => {
                let lift = ((self.tick - 26) as f32 / 42.0).clamp(0.0, 1.0);
                let progress = self.tick.saturating_sub(60) as f32 / 60.0;
                let carry = progress * progress;
                self.hand = Vec3::new(-3.8 + carry * 5.2, 0.0, 0.83 + lift * 2.0);
                self.world
                    .set_grab_target(self.grab.unwrap(), self.hand)
                    .unwrap();
            }
            (Demo::Grab, 120) => {
                self.world.remove_joint(self.grab.take().unwrap());
            }
            (Demo::Walk, 18..=140) => {
                let side = if self.tick < 82 { 0.0 } else { -0.042 };
                self.world
                    .drive_character(
                        self.focus.unwrap(),
                        Vec3::new(0.083, side, -0.035),
                        UP,
                        &CharacterSettings {
                            step_height: 0.28,
                            ..CharacterSettings::default()
                        },
                        &QueryFilter::all(),
                    )
                    .unwrap();
            }
            (Demo::Blast, 61) => {
                self.blast_hits = self
                    .world
                    .explode(&Explosion::new(BLAST, 4.0, 3.8).occluded());
            }
            _ => {}
        }
    }

    pub(super) fn summary(&self) -> String {
        match self.demo {
            Demo::Wall => format!(
                "{} broken ties, {} intact",
                self.cracks.len(),
                self.mortar.len()
            ),
            Demo::Sensor => format!("{} occupancy transitions", self.sensor_changes),
            Demo::Ccd if self.ccd_fired => format!(
                "ball stopped at x={:.3} (plate x=3)",
                self.world.body(self.focus.unwrap()).unwrap().position().x
            ),
            Demo::Blast => format!("{} bodies received blast impulse", self.blast_hits),
            _ => format!("{} bodies, {} ticks", self.world.len(), self.tick),
        }
    }

    pub(super) fn cast_marks(&self) -> (Vec3, Vec3) {
        let filter = QueryFilter::all();
        let hit = if self.demo == Demo::Raycast {
            self.world.raycast(QUERY_START, RIGHT, 9.0, &filter)
        } else {
            self.world.shape_cast(
                &Shape3::sphere(QUERY_RADIUS),
                QUERY_START,
                Quat::IDENTITY,
                RIGHT,
                9.0,
                &filter,
            )
        }
        .expect("cast station has a target");
        (hit.point, QUERY_START + RIGHT * hit.t)
    }

    pub(super) fn overlap_at(&self, out: &mut Vec<Body>) -> Vec3 {
        let center = Vec3::new((self.tick as f32 / 30.0 - 2.0).clamp(-2.0, 2.0), 1.7, 0.75);
        self.world.overlap(
            &Shape3::sphere(QUERY_RADIUS),
            center,
            Quat::IDENTITY,
            &QueryFilter::all(),
            out,
        );
        center
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripted_effects_are_visible_in_their_stations() {
        let mut sensor = Lab::new(Demo::Sensor);
        sensor.advance(45);
        assert!(sensor.sensor_active);
        sensor.advance(90);
        assert_eq!(sensor.sensor_changes, 2);
        assert!(!sensor.sensor_active);

        let mut ccd = Lab::new(Demo::Ccd);
        ccd.advance(96);
        assert!(ccd.ccd_fired);
        let x = ccd.world.body(ccd.focus.unwrap()).unwrap().position().x;
        assert!((2.5..3.0).contains(&x), "CCD ball at {x}");

        let mut grab = Lab::new(Demo::Grab);
        grab.advance(109);
        let crate_ = grab.focus.unwrap();
        assert!(grab.world.body(crate_).unwrap().position().z > 1.5);
        grab.advance(12);
        assert!(!grab.grabbing());
        assert!(grab.world.body(crate_).unwrap().linear_velocity().x > 2.0);

        let mut walk = Lab::new(Demo::Walk);
        walk.advance(60);
        let hero = walk.focus.unwrap();
        assert!(walk.world.body(hero).unwrap().position().z > 0.88);
        walk.advance(45);
        let p = walk.world.body(hero).unwrap().position();
        assert!(p.y < -1.0 && p.x < 1.95, "character at {p:?}");

        let mut blast = Lab::new(Demo::Blast);
        blast.advance(65);
        assert!(
            blast
                .world
                .bodies()
                .any(|(_, b)| b.position().x < -1.7 && b.position().z > 0.45)
        );
        blast.advance(15);
        assert_eq!(blast.blast_hits, 1);
        assert!((blast.world.body(blast.focus.unwrap()).unwrap().position().x - 2.5).abs() < 0.01);

        let (ray, _) = Lab::new(Demo::Raycast).cast_marks();
        let (_, cast) = Lab::new(Demo::ShapeCast).cast_marks();
        let mut query = Lab::new(Demo::Overlap);
        query.advance(60);
        let mut overlap = Vec::new();
        query.overlap_at(&mut overlap);
        assert!(cast.x < ray.x - 1.0);
        assert_eq!(overlap.len(), 1);
    }

    #[test]
    fn gentle_contact_does_not_break_the_wall() {
        let mut lab = Lab::new(Demo::Wall);
        lab.advance(54);
        // Skip the heavy scripted launch. Start just in front of one brick.
        lab.tick += 1;
        let ball = lab.add(
            BodyDesc::dynamic(Shape3::sphere(0.2))
                .at(Vec3::new(0.305, 0.19, 0.9))
                .moving(Vec3::new(0., 0.6, 0.), Vec3::ZERO),
        );
        lab.advance(10);
        assert!(lab.world.body(ball).unwrap().linear_velocity().y < 0.1);
        assert!(lab.cracks.is_empty());
        assert_eq!(lab.mortar.len(), 512);
    }

    #[test]
    fn wall_breaks_apart_after_impact() {
        let mut lab = Lab::new(Demo::Wall);
        lab.advance(54);
        assert!(lab.cracks.is_empty());
        assert_eq!(lab.world.len(), 141);
        assert!(
            lab.world
                .bodies()
                .filter(|(_, b)| b.position().z > 5.0)
                .count()
                >= 26
        );
        lab.advance(62);
        assert!(!lab.cracks.is_empty() && !lab.mortar.is_empty());
        assert!(lab.cracks[0].1.x.abs() < 2.0);
        assert_eq!(lab.cracks.len() + lab.mortar.len(), 512);
        let scattered = lab
            .world
            .bodies()
            .filter(|(h, b)| {
                h.index() != 0 && Some(*h) != lab.focus && (b.position().y - 0.7).abs() > 0.8
            })
            .count();
        assert!(scattered >= 35, "{scattered} displaced blocks");
    }
}
