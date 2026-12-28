//! Explicit, contact-free single-cycle probe for tests and capture tools.
//! These inputs are never selected by a regular contact.
use knorke_touch::{Feeling, Params, Person};
use knorke_types::Seed;

/// The standard probe with a fixed seed.
pub fn fixture() -> Feeling {
    // Source-only fixture from knorke-touch/tests/feeling.rs with a slower build
    // so the plateau has time to settle before the next phase.
    let mut person = Person::relaxed();
    person.more = Params {
        mental_preference: Some(1.0),
        visual_preference: Some(1.0),
        audio_preference: Some(1.0),
        sexual_context: Some(1.0),
        receptivity: Some(1.0),
        inhibition: Some(0.0),
        orgasm_enabled: Some(true),
        mental_orgasm_enabled: Some(true),
        orgasm_threshold: Some(0.5),
        orgasm_build_seconds: Some(120.0),
        // Longer capture fixture only. Leave regular contact defaults alone.
        orgasm_duration: Some(34.0),
        recovery_seconds: Some(46.0),
        variability: Some(0.0),
        ..Params::default()
    };
    Feeling::new(person, Seed(41))
}

/// Ticks per second of the recording.
pub const HZ: u32 = 60;
/// Fixed time step.
pub const DT: f64 = 1. / HZ as f64;

/// Step one tick. Disable inputs on the tick following the first event.
pub fn sample(f: &mut Feeling, tick: u32, active: bool) -> knorke_touch::Reaction {
    // Two seconds at rest, ten seconds of smooth onset. On the first event
    // remove only the sources. The same model must finish the cycle unaided.
    let x = ((f64::from(tick) * DT - 2.) / 10.).clamp(0., 1.);
    let input = if active { x * x * (3. - 2. * x) } else { 0.0 };
    let p = &mut f.person.more;
    p.fantasy_stimulus = Some(input);
    p.visual_stimulus = Some(input);
    p.audio_stimulus = Some(input);
    f.step(&[], DT).unwrap()
}
