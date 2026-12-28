//! What blows do to the steered figure beyond the fall: `knorke-touch` feels them, and the face
//! shows it for as long as it lasts. The view also maps physical pressure to the posed skin.

use knorke_figure::stroll::{Stroller, heading};
use knorke_math::{Vec2, det};
use knorke_touch::data::Region;
use knorke_touch::{Feeling, Person, Reaction, Touch};
use knorke_types::Seed;

/// Ticks a blow presses on the skin.
const PRESSES: u32 = 6;
/// Newtons on a fist's area for each unit a second a blow gives the body. Chosen so that a
/// fist hurts, not measured.
const FORCE: f32 = 60.0;

/// The figure's feeling, one step a tick.
#[derive(Clone, Debug)]
pub struct Nerves {
    feeling: Feeling,
    preview: Option<(u32, bool)>,
    contacts: knorke_integration::touch::Contacts,
    /// Current movement and facial controls.
    pub performance: knorke_integration::performance::Performance,
    /// New voice start in this tick only.
    pub cue: Option<knorke_integration::performance::Cue>,
    manual: Option<Touch>,
    hits: u32,
    blow: Option<(Touch, u32)>,
}

impl Nerves {
    /// Of the figure as it is now; earlier blows do not count.
    pub fn new(person: Person, figure: &Stroller) -> Self {
        let mut performance = knorke_integration::performance::Performance::default();
        performance.profile = knorke_integration::performance::Profile::of(&person);
        performance.timbre = knorke_integration::performance::VoiceProfile::of(&person);
        Self {
            feeling: Feeling::new(person, Seed(0)),
            contacts: Default::default(),
            performance,
            preview: None,
            manual: None,
            cue: None,
            hits: figure.hits,
            blow: None,
        }
    }

    /// Select a single isolated test cycle, starting after the given number
    /// of simulated ticks. The normal playground never enables this on its own.
    pub fn preview_cycle(&mut self, offset: u32) -> Result<(), String> {
        if offset > 300 * knorke_integration::cycle::HZ {
            return Err("cycle offset exceeds 300 seconds".into());
        }
        self.feeling = knorke_integration::cycle::fixture();
        let timbre = self.performance.timbre;
        let contours = self.performance.contours;
        let style = self.performance.style;
        self.performance = Default::default();
        self.performance.timbre = timbre;
        self.performance.contours = contours;
        self.performance.style = style;
        self.performance.profile =
            knorke_integration::performance::Profile::of(&self.feeling.person);
        self.preview = Some((0, true));
        for _ in 0..offset {
            self.preview_step();
        }
        self.cue = None;
        Ok(())
    }

    fn preview_step(&mut self) -> Reaction {
        let (tick, on) = self.preview.as_mut().expect("preview enabled");
        *tick = tick.saturating_add(1);
        let r = knorke_integration::cycle::sample(&mut self.feeling, *tick, *on);
        *on &= !r.output.orgasm_event;
        self.cue = self
            .performance
            .step(&r, knorke_integration::cycle::DT as f32);
        r
    }

    /// Submit an explicit touch for the next tick.
    pub fn touch(&mut self, touch: Touch) {
        self.manual = Some(touch);
    }

    /// Three reproducible examples: tickle, impact, gentle stroke.
    pub fn sample(&mut self, key: char) {
        let input = match key {
            't' => Touch {
                force: 0.8,
                area: 2.,
                speed: 18.,
                rhythm: 4.,
                expected: 0.3,
                ..Touch::hand(Region::Abdomen)
            },
            'r' => Touch::blow(Region::Chest, 40.),
            'y' => Touch {
                speed: 3.,
                ..Touch::hand(Region::Forearm)
            },
            _ => return,
        };
        self.touch(input);
    }

    /// Use the last displayed pose for the contact sites. The game already
    /// scales the strongest blow, so do not feed that impulse a second time.
    #[cfg(feature = "view")]
    pub fn step_play(&mut self, play: &crate::play::Play, view: &crate::view::View) -> Reaction {
        if self.preview.is_some() {
            return self.preview_step();
        }
        let f = &play.figure;
        if self.hits != f.hits {
            let blow = Touch::blow(place(f), f64::from(f.hit.push.length() * FORCE));
            self.contacts.add(f.pos + f.hit.at, 0.35, blow);
            view.resolve_contacts(&mut self.contacts);
            let resolved = self.contacts.matches().next().map(|(_, touch)| touch);
            self.contacts.clear();
            self.blow = Some((resolved.unwrap_or(blow), PRESSES));
            self.hits = f.hits;
        } else {
            self.contacts
                .physics(play.world(), play.figure_body(), 0.20, |_, point, force| {
                    let mut touch = Touch::hand(Region::Abdomen);
                    touch.force = f64::from(force);
                    Some((crate::play::seen(point), touch))
                });
            view.resolve_contacts(&mut self.contacts);
        }
        self.step(f)
    }

    /// After each tick of the figure.
    pub fn step(&mut self, figure: &Stroller) -> Reaction {
        if self.preview.is_some() {
            return self.preview_step();
        }
        if self.hits != figure.hits {
            self.hits = figure.hits;
            let force = figure.hit.push.length() * FORCE;
            let touch = Touch::blow(place(figure), f64::from(force));
            self.blow = Some((touch, PRESSES));
        }
        let touch = self.blow.map(|b| b.0);
        self.blow = self.blow.and_then(|(t, n)| (n > 1).then(|| (t, n - 1)));
        let dt = 1.0 / crate::TICKS_PER_SECOND as f64;
        let manual = self.manual.take();
        let both;
        let extra = match (touch, manual) {
            (Some(a), Some(b)) => {
                both = [a, b];
                &both[..]
            }
            (Some(_), None) => touch.as_slice(),
            _ => manual.as_slice(),
        };
        let r = self
            .contacts
            .step(&mut self.feeling, extra, dt)
            .expect("finite touches and a fixed time step");
        self.cue = self.performance.step(&r, dt as f32);
        r
    }
}

/// Where its last blow hit it.
fn place(f: &Stroller) -> Region {
    let push = Vec2::new(f.hit.push.x, f.hit.push.z);
    let behind = heading(f.yaw).dot(push) > 0.5 * det::max(push.length(), 1e-6);
    match f.hit.at.y {
        y if y > 1.45 => Region::Forehead,
        y if y < 0.5 => Region::Shin,
        y if y < 0.85 => Region::Thigh,
        _ if behind => Region::Back,
        y if y > 1.2 => Region::Shoulder,
        _ => Region::Abdomen,
    }
}

/// The face for `reaction`; `None`: it does not show.
#[cfg(feature = "view")]
pub fn mood(reaction: &Reaction) -> Option<knorke_animation::Mood> {
    use knorke_animation::Mood;
    use knorke_touch::Feel;
    match reaction.feel {
        Feel::Hurt => Some(Mood::Pain),
        Feel::Startled => Some(Mood::Fear),
        Feel::Uneasy => Some(Mood::Angry),
        Feel::Overwhelmed => Some(Mood::Sad),
        Feel::Tingles | Feel::Ticklish | Feel::Content => Some(Mood::Happy),
        Feel::Idle | Feel::Curious | Feel::Settling => None,
    }
}
