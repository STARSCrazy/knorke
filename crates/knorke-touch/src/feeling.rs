//! The model for a game: a [`Person`] is touched, a [`Feeling`] keeps what that does to it, and
//! every tick gives a [`Reaction`] to show on a body or to act on.
//!
//! How a reaction follows from the model is taken from the figure of TouchLab
//! (`src/character/character.js`); the thresholds are design assumptions like the rest.
//! [`Feel`] has no word for arousal: its course is in the numbers of [`Reaction`] and in
//! [`Reaction::output`], for the rules of a game, not for a picture.

use crate::data::Region;
use crate::experiments::defaults;
use crate::math::{clamp, max, smooth};
use crate::state::ClimaxPhase;
use crate::systems::contacts::ContactOut;
use crate::{Model, Options, Output, Params, StepError, StepInput};
use knorke_types::{Reader, Seed, Snapshot, SnapshotError, SnapshotValue, Writer};

/// What somebody is like.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    /// How much it trusts whoever touches it, 0 to 1.
    pub trust: f64,
    /// How readily it lets itself be touched, 0 to 1.
    pub openness: f64,
    /// Everyday stress, 0 to 1.
    pub stress: f64,
    /// How finely it feels, 0.25 to 2.
    pub sensitivity: f64,
    /// How ticklish it is, 0.25 to 2.
    pub ticklish: f64,
    /// How long it takes to settle again, 1 is usual.
    pub settles: f64,
    /// Everything else the model knows of a person and its situation (tiredness, distraction,
    /// what it sees and hears, how arousal builds up); what is `None` keeps the model's default.
    pub more: Params,
}

impl Person {
    fn new([trust, openness, stress, sensitivity, ticklish, settles]: [f64; 6]) -> Self {
        Self {
            trust,
            openness,
            stress,
            sensitivity,
            ticklish,
            settles,
            more: Params::default(),
        }
    }

    /// At ease.
    pub fn relaxed() -> Self {
        Self::new([0.8, 0.82, 0.13, 1.0, 0.95, 1.0])
    }

    /// Very ticklish.
    pub fn ticklish() -> Self {
        Self::new([0.8, 0.8, 0.16, 1.08, 1.75, 1.25])
    }

    /// Reserved: trusts slowly and feels finely.
    pub fn cautious() -> Self {
        Self::new([0.5, 0.38, 0.32, 1.25, 0.85, 1.6])
    }

    /// Whether it welcomes a friendly touch there.
    pub fn welcomes(&self, region: Region) -> bool {
        0.55 * self.openness + 0.45 * self.trust - 0.5 * region.spec().privacy > 0.12
    }
}

/// One touch during a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// Where.
    pub region: Region,
    /// On the left (true) or the right of the body; `None` in its middle.
    pub left: Option<bool>,
    /// Newtons.
    pub force: f64,
    /// Square centimetres.
    pub area: f64,
    /// Centimetres a second over the skin.
    pub speed: f64,
    /// Presses so many times a second; 0: evenly.
    pub rhythm: f64,
    /// Degrees Celsius.
    pub warmth: f64,
    /// 0 smooth to 1 rough.
    pub rough: f64,
    /// How far it sees the touch coming, 0 to 1.
    pub expected: f64,
    /// A blow or a grip nobody would welcome.
    pub hostile: bool,
}

impl Touch {
    /// A hand laid there.
    pub fn hand(region: Region) -> Self {
        Self {
            region,
            left: None,
            force: 0.65,
            area: 5.0,
            speed: 0.0,
            rhythm: 0.0,
            warmth: 32.0,
            rough: 0.02,
            expected: 0.8,
            hostile: false,
        }
    }

    /// A blow with so many newtons on a fist's area.
    pub fn blow(region: Region, force: f64) -> Self {
        Self {
            force,
            expected: 0.0,
            hostile: true,
            ..Self::hand(region)
        }
    }

    fn params(&self, p: &Person, spent: f64) -> Params {
        let site = self.left.map(|left| {
            let side = if left { "left" } else { "right" };
            format!("{}-{side}", self.region.key())
        });
        Params {
            region: Some(self.region),
            site: Some(site),
            force: Some(self.force),
            area: Some(self.area),
            speed: Some(self.speed),
            rhythm: Some(self.rhythm),
            temp: Some(self.warmth),
            roughness: Some(self.rough),
            expected: Some(self.expected),
            wanted: Some(!self.hostile && spent < 0.75 && p.welcomes(self.region)),
            sensitivity: Some(p.sensitivity),
            tickle_sensitivity: Some(p.ticklish),
            ..p.more.clone()
        }
    }
}

macro_rules! feels {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {
        /// What it feels most, for a face, a posture or a line.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum Feel {
            $($(#[$doc])* $name),+
        }
        impl Feel {
            /// All of them.
            pub const ALL: &[Self] = &[$(Self::$name),+];
        }
    };
}
feels! {
    /// Nothing touches it.
    #[default]
    Idle,
    /// Notices a touch.
    Curious,
    /// Did not see it coming.
    Startled,
    /// A light tickle, as from a feather.
    Tingles,
    /// Has to laugh.
    Ticklish,
    /// Enjoys it and calms down.
    Content,
    /// Does not want this.
    Uneasy,
    /// It hurts.
    Hurt,
    /// Too much for too long.
    Overwhelmed,
    /// Comes to rest again.
    Settling,
}

impl Feel {
    /// Shows at once and not only when it lasts.
    fn urgent(self) -> bool {
        matches!(self, Self::Uneasy | Self::Hurt | Self::Overwhelmed)
    }
}

impl SnapshotValue for Feel {
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&(*self as u8));
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let i: u8 = r.get()?;
        (Self::ALL.get(usize::from(i)).copied()).ok_or(SnapshotError::Invalid("knorke.touch: feel"))
    }
}

/// What a tick has done to it. Without a unit: 0 to 1.
#[derive(Clone, Debug)]
pub struct Reaction {
    /// What it feels most.
    pub feel: Feel,
    /// Seconds it has felt so.
    pub since: f64,
    /// Where it feels most; `None`: nowhere.
    pub region: Option<Region>,
    /// How pleasant it is, -1 to 1.
    pub valence: f64,
    /// How much it wants to get away from the touch.
    pub withdraw: f64,
    /// How much it wants to look there.
    pub orient: f64,
    /// How far it is on its guard.
    pub guard: f64,
    /// How much faster than at rest it breathes.
    pub breath: f64,
    /// Stress that lingers.
    pub stress: f64,
    /// How much has become too much.
    pub spent: f64,
    /// Sexual arousal as it is felt; see [`Person::more`] for what lets it build up.
    pub arousal: f64,
    /// The same of the body, which need not agree.
    pub body_arousal: f64,
    /// Where the course of arousal is.
    pub climax: ClimaxPhase,
    /// All the model says.
    pub output: Output,
}

/// How somebody feels, from tick to tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Feeling {
    /// Who it is; belongs to the scene, not to the snapshot.
    pub person: Person,
    model: Model,
    feel: Feel,
    since: f64,
    next: Feel,
    next_since: f64,
    /// Seconds since it was last touched and since the touch began; endless: never.
    rests: f64,
    touched: f64,
    hurts: f64,
    spent: f64,
    guard: f64,
}

impl Feeling {
    /// Of somebody nothing has touched yet. `seed` makes its attention waver in its own way.
    pub fn new(person: Person, seed: Seed) -> Self {
        let options = Options {
            multisensory_novelty: true,
            seed: f64::from(seed.0 as u32),
            ..Options::default()
        };
        Self {
            person,
            model: Model::new(options),
            feel: Feel::Idle,
            since: 0.0,
            next: Feel::Idle,
            next_since: 0.0,
            rests: f64::INFINITY,
            touched: 0.0,
            hurts: 0.0,
            spent: 0.0,
            guard: 0.0,
        }
    }

    /// `dt` seconds (at most 0.2) with these touches, at most 20. On an error nothing changes.
    pub fn step(&mut self, touches: &[Touch], dt: f64) -> Result<Reaction, StepError> {
        let p = &self.person;
        let input = StepInput::Structured {
            contacts: (touches.iter()).map(|t| t.params(p, self.spent)).collect(),
            // all of it: the model would go on with the last value of what is missing
            person: defaults().merged(&Params {
                trust: Some(p.trust),
                stress: Some(clamp(p.stress + 0.2 * self.spent)),
                ..p.more.clone()
            }),
            situation: Params::default(),
        };
        let out = self.model.step(&input, dt, &Params::default())?;
        let mut most: Option<&ContactOut> = None;
        for c in &out.contacts {
            if most.is_none_or(|m| weight(c) > weight(m)) {
                most = Some(c);
            }
        }
        let settles = p.settles;
        if most.is_some() {
            self.touched = if self.rests > 0.0 {
                dt
            } else {
                self.touched + dt
            };
            self.rests = 0.0;
        } else {
            self.rests += dt;
        }
        let strain = crate::math::max0(out.contacts.iter().map(|c| {
            max(
                max(0.13 * c.gargalesis, 0.3 * c.nociception),
                if c.input.wanted { 0.0 } else { 0.16 },
            )
        }));
        let eases = if most.is_some() { 0.015 } else { 0.1 / settles };
        self.spent = clamp(self.spent + dt * (strain - eases));
        self.hurts = max(self.hurts - dt, 0.0);
        if most.is_some_and(|c| c.nociception > 0.2 || c.local_discomfort > 0.25) {
            self.hurts = 2.0 * settles;
        }
        self.turn(self.felt(most, &out), dt);
        let guard = max(max(out.threat, self.spent), out.physiology.local_discomfort);
        let quick = if guard > self.guard {
            0.1
        } else {
            0.65 * settles
        };
        self.guard = smooth(self.guard, guard, dt, quick);
        let stress = out.regulation.stress_trace;
        Ok(Reaction {
            feel: self.feel,
            since: self.since,
            region: most.map(|c| c.region),
            valence: out.valence,
            withdraw: out.withdraw,
            orient: out.orient,
            guard: self.guard,
            breath: clamp(0.55 * stress + 0.45 * out.sexual_subjective + 0.55 * self.guard),
            stress,
            spent: self.spent,
            arousal: out.sexual_subjective,
            body_arousal: out.sexual_body,
            climax: out.climax.phase,
            output: out,
        })
    }

    /// What the tick speaks for.
    fn felt(&self, most: Option<&ContactOut>, out: &Output) -> Feel {
        let Some(c) = most else {
            let rests = self.rests < 2.4 * self.person.settles || self.spent > 0.2;
            return if self.hurts > 0.0 || out.sources.threat > 0.2 {
                Feel::Uneasy
            } else if self.rests.is_finite() && (rests || out.threat > 0.08) {
                Feel::Settling
            } else {
                Feel::Idle
            };
        };
        if c.nociception > 0.2 {
            Feel::Hurt
        } else if self.spent > 0.64 {
            Feel::Overwhelmed
        } else if !c.input.wanted || c.local_discomfort > 0.25 {
            Feel::Uneasy
        } else if c.novelty > 0.3 && c.input.expected < 0.6 && self.touched < 0.5 {
            Feel::Startled
        } else if c.gargalesis > 0.12 {
            Feel::Ticklish
        } else if c.knismesis * knorke_math::det64::exp(-self.touched / 4.5) > 0.14 {
            Feel::Tingles
        } else if out.valence > 0.12 && self.touched > 0.55 {
            Feel::Content
        } else {
            Feel::Curious
        }
    }

    /// Feels `next` once that has lasted for a moment.
    fn turn(&mut self, next: Feel, dt: f64) {
        self.since += dt;
        if next == self.next {
            self.next_since += dt;
        } else {
            (self.next, self.next_since) = (next, 0.0);
        }
        let lasts = self.next_since > 0.15 && self.since > 0.35;
        if next != self.feel && (next.urgent() || lasts) {
            (self.feel, self.since) = (next, 0.0);
        }
    }
}

/// What counts most of several touches: pain, then what it does not want, then the strongest.
fn weight(c: &ContactOut) -> f64 {
    if c.nociception > 0.2 {
        6.0 + c.nociception
    } else if !c.input.wanted {
        4.0 + c.threat
    } else if c.local_discomfort > 0.25 {
        2.0 + c.local_discomfort
    } else {
        max(c.intensity, c.gargalesis)
    }
}

impl Snapshot for Feeling {
    const ID: &'static str = "knorke.touch.feeling";
    const VERSION: u16 = 1;

    fn save(&self, w: &mut Writer<'_>) {
        w.put(&self.feel);
        w.put(&self.next);
        for v in [
            self.since,
            self.next_since,
            self.rests,
            self.touched,
            self.hurts,
            self.spent,
            self.guard,
        ] {
            w.put(&v);
        }
        self.model.save(w);
    }

    fn restore(&mut self, version: u16, r: &mut Reader<'_>) -> Result<(), SnapshotError> {
        if version != Self::VERSION {
            return Err(SnapshotError::UnsupportedVersion {
                id: Self::ID,
                version,
            });
        }
        let (feel, next) = (r.get()?, r.get()?);
        let mut v = [0.0_f64; 7];
        for v in &mut v {
            *v = r.get()?;
        }
        if v.iter().any(|v| v.is_nan()) {
            return Err(SnapshotError::Invalid("knorke.touch: a feeling's numbers"));
        }
        self.model.restore(<Model as Snapshot>::VERSION, r)?;
        (self.feel, self.next) = (feel, next);
        [
            self.since,
            self.next_since,
            self.rests,
            self.touched,
            self.hurts,
            self.spent,
            self.guard,
        ] = v;
        Ok(())
    }
}
