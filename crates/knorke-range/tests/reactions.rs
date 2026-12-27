//! Presentation of explicit touch samples using the same clock as the playground.
#![cfg(feature = "sound")]
use knorke_animation::{FACE, Face, Mood};
use knorke_audio::{Mixer, Pcm};
use knorke_integration::performance::Cue;
use knorke_range::{
    nerves::{Nerves, mood},
    play::Play,
    view::sound,
};
use knorke_touch::{Feel, Person};
use knorke_types::Seed;

#[test]
fn breathing_changes_colour_and_keeps_a_pause() {
    let clips = sound::clips();
    for (cue, clip) in [Cue::Breath, Cue::Pant, Cue::Sigh, Cue::Puff]
        .into_iter()
        .zip(&clips[8..])
    {
        let (up, down) = cue.breath_times();
        let at = |t: f32| (t * sound::RATE as f32) as usize;
        assert_eq!(clip.len(), at(cue.duration()));
        let pause = &clip[at(up + 0.002)..at(up + 0.038)];
        assert!(pause.iter().all(|s| s.abs() < 0.0001));
        // Normalised first difference is larger for the brighter inhale.
        let brightness = |samples: &[f32]| {
            let energy = samples.iter().map(|s| s * s).sum::<f32>();
            assert!(energy > 0.1);
            samples
                .windows(2)
                .map(|p| (p[1] - p[0]) * (p[1] - p[0]))
                .sum::<f32>()
                / energy
        };
        let inhale = &clip[..at(up)];
        let exhale = &clip[at(up + 0.04)..at(up + 0.04 + 0.8 * down)];
        assert!(brightness(inhale) > brightness(exhale), "{cue:?}");
    }
}

#[test]
fn reactions_drive_face_pose_and_mixer_on_the_same_tick() {
    let play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    let mut face = Face::new(Seed(41));
    let clips = sound::clips();
    let pcm = clips.each_ref().map(|samples| Pcm {
        samples,
        rate: sound::RATE,
        stereo: false,
    });
    let mut mixer = Mixer::new(sound::CONFIG);
    let mut samples = vec![0.; sound::RATE as usize / 60 * 2];
    let mut cues = Vec::new();
    let mut laughed = false;
    let mut sheltered = false;
    let mut recovered = false;
    for t in 0..600 {
        nerves.sample(match t {
            30..150 => 't',
            222..242 => 'r',
            360..540 => 'y',
            _ => '.',
        });
        let r = nerves.step(&play.figure);
        let e = nerves.performance.expression;
        if let Some(cue) = nerves.cue {
            cues.push(cue);
            mixer.apply(sound::vocalize(cue));
        }
        mixer.render(&pcm[..], &mut samples);
        assert!(samples.iter().all(|v| v.is_finite() && v.abs() <= 1.));
        let audible = samples.iter().any(|v| v.abs() > 0.001);
        face.feel(mood(&r).unwrap_or(Mood::Neutral));
        face.step(1. / 60., [0.; 2]);
        face.express(e);
        assert!(face.weights().iter().all(|v| (0.0..=1.0).contains(v)));
        let weight = |name: &str| face.weights()[FACE.iter().position(|&n| n == name).unwrap()];
        match r.feel {
            Feel::Ticklish => {
                laughed |= audible
                    && weight("jawOpen") > 0.38
                    && weight("mouthSmileLeft") > 0.6
                    && e.twist.abs() > 0.04
            }
            Feel::Hurt => {
                sheltered |= audible
                    && weight("eyeSquintLeft") > 0.6
                    && e.crouch > 0.35
                    && e.tremor.abs() > 0.001
            }
            Feel::Content => {
                recovered |= !audible && weight("mouthSmileLeft") > 0.3 && e.shelter().is_none()
            }
            _ => {}
        }
    }
    assert!(laughed && sheltered && recovered);
    assert_eq!(
        cues,
        [Cue::Gasp, Cue::Laugh, Cue::Laugh, Cue::Groan, Cue::Breath]
    );
}

#[test]
fn the_peak_reads_on_the_face_even_between_breaths() {
    let play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    nerves.preview_cycle(8952).unwrap();
    let mut face = Face::new(Seed(41));
    let mut held = 0;
    for _ in 0..180 {
        nerves.step(&play.figure);
        let e = nerves.performance.expression;
        face.step(1. / 60., [0.; 2]);
        face.express(e);
        let weight = |name: &str| face.weights()[FACE.iter().position(|&n| n == name).unwrap()];
        if e.awe > 0.9 {
            assert!(weight("jawOpen") > 0.45);
            assert!(weight("browInnerUp") > 0.5);
            assert!(weight("mouthLowerDownLeft") > 0.08);
            assert!(weight("mouthLowerDownRight") > 0.08);
            held += 1;
        }
    }
    assert!(held >= 12);
}

#[test]
fn breathing_drives_the_face_and_mixer_from_the_same_preview_tick() {
    let play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    assert!(nerves.preview_cycle(18001).is_err());
    let mut mixer = Mixer::new(sound::CONFIG);
    let clips = sound::clips();
    let pcm = clips.each_ref().map(|samples| Pcm {
        samples,
        rate: sound::RATE,
        stereo: false,
    });
    let mut samples = vec![0.; sound::RATE as usize / 60 * 2];
    for (offset, expected) in [(8952, Cue::Pant), (10176, Cue::Sigh)] {
        nerves.preview_cycle(offset).unwrap();
        let mut face = Face::new(Seed(41));
        let mut elapsed = None;
        let mut heard = false;
        let mut rose = false;
        let mut fell = false;
        for _ in 0..210 {
            nerves.step(&play.figure);
            if let Some(cue) = nerves.cue {
                if elapsed.is_some() {
                    break;
                }
                if cue == expected {
                    mixer.apply(sound::vocalize(cue));
                    elapsed = Some(0.);
                }
            }
            let Some(t) = elapsed else { continue };
            mixer.render(&pcm[..], &mut samples);
            assert!(samples.iter().all(|v| v.is_finite() && v.abs() <= 1.));
            let e = nerves.performance.expression;
            face.step(1. / 60., [0.; 2]);
            face.express(e);
            assert!(face.weights().iter().all(|v| (0.0..=1.0).contains(v)));
            let jaw = face.weights()[FACE.iter().position(|&n| n == "jawOpen").unwrap()];
            if expected.envelope(t) > 0.65 {
                assert!(jaw > 0.08 && samples.iter().any(|v| v.abs() > 0.001));
                heard = true;
            }
            rose |= e.inhale > 0.6 && e.lift > 0.012;
            fell |= rose && e.inhale < 0.1;
            elapsed = Some(t + 1. / 60.);
        }
        assert!(heard && rose && fell, "{expected:?} {heard} {rose} {fell}");
    }
}
