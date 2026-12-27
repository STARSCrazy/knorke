//! What blows do to the steered figure beyond the fall: `knorke-touch` feels them, and the face
//! shows it for as long as it lasts. Only blows are connected, and only what they hurt or scare.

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
    hits: u32,
    blow: Option<(Touch, u32)>,
}

impl Nerves {
    /// Of the figure as it is now; earlier blows do not count.
    pub fn new(person: Person, figure: &Stroller) -> Self {
        Self {
            feeling: Feeling::new(person, Seed(0)),
            hits: figure.hits,
            blow: None,
        }
    }

    /// After each tick of the figure.
    pub fn step(&mut self, figure: &Stroller) -> Reaction {
        if self.hits != figure.hits {
            self.hits = figure.hits;
            let force = figure.hit.push.length() * FORCE;
            let touch = Touch::blow(place(figure), f64::from(force));
            self.blow = Some((touch, PRESSES));
        }
        let touch = self.blow.map(|b| b.0);
        self.blow = self.blow.and_then(|(t, n)| (n > 1).then(|| (t, n - 1)));
        self.feeling
            .step(touch.as_slice(), 1.0 / crate::TICKS_PER_SECOND as f64)
            .expect("the figure takes only finite blows")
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
