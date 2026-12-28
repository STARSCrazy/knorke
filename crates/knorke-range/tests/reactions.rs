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
fn actor_audio_tracks_both_layers_without_dread() {
    use knorke_audio::{Command, VoiceId};
    use knorke_math::Vec3;
    use knorke_scene3d::Camera;
    let mut scene = sound::Sound::default();
    let mut mixer = Mixer::new(sound::CONFIG);
    let wave = vec![0.1; 8000];
    let pcm = [Pcm {
        samples: &wave,
        rate: sound::RATE,
        stereo: false,
    }];
    for voice in [VoiceId(103), VoiceId(104)] {
        mixer.apply(Command::Play {
            voice,
            play: Default::default(),
        });
        for (x, yaw, right) in [
            (2., 0., true),
            (-2., 0., false),
            (-2., core::f32::consts::PI, true),
        ] {
            let camera = Camera {
                yaw,
                ..Camera::default()
            };
            scene.hear(0., &camera, 0., |c| mixer.apply(c));
            sound::track_actor(camera.position + Vec3::new(x, 0., 0.), |c| mixer.apply(c));
            let mut out = [0.; 1600];
            mixer.render(&pcm[..], &mut out);
            let level = |ear| {
                out[800..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| f32::abs(p[ear]))
                    .sum::<f32>()
            };
            let (l, r) = (level(0), level(1));
            assert!(
                if right { r > 2. * l } else { l > 2. * r },
                "{voice:?} {l} {r}"
            );
        }
        mixer.apply(Command::Stop { voice, fade: 0 });
    }
}

#[test]
fn styles_preserve_simulation_and_replay_while_changing_hands_and_gaze() {
    use knorke_integration::performance::Style;
    let play = Play::new();
    let (mut banks, _) = sound::Banks::load(Vec::<std::path::PathBuf>::new()).unwrap();
    let mut actors = [Style::Balanced, Style::Quiet, Style::Expressive].map(|style| {
        let mut a = Nerves::new(Person::relaxed(), &play.figure);
        banks.bind(&mut a.performance);
        a.preview_cycle(9000).unwrap();
        assert_eq!(a.performance.style, style);
        banks.next_style();
        a
    });
    let mut replay = actors[2].clone();
    replay.preview_cycle(9500).unwrap();
    let mut look = [0_f32; 3];
    let mut hands = [0_f32; 3];
    let mut seal = [0_f32; 3];
    let mut cues = [0; 3];
    for tick in 9000..10600 {
        let mut phase = None;
        for (i, actor) in actors.iter_mut().enumerate() {
            let r = actor.step(&play.figure);
            assert_eq!(r.climax, *phase.get_or_insert(r.climax));
            let e = actor.performance.expression;
            if tick >= 9500 && i == 2 {
                replay.step(&play.figure);
                assert_eq!(actor.cue, replay.cue);
                assert_eq!(e, replay.performance.expression);
            }
            if actor.cue == Some(Cue::Held) {
                cues[i] += 1;
            }
            if tick == 9060 {
                hands[i] = e.curl[0] - e.curl[1];
            }
            if e.side_look.abs() > look[i].abs() {
                look[i] = e.side_look;
            }
            if e.seal > seal[i] {
                seal[i] = e.seal;
            }
            assert!((0.0..=1.0).contains(&e.rounding));
            assert!(e.tremor.abs() < 0.003 && e.shake.abs() < 0.034);
        }
    }
    assert!(hands[0] > 0.1 && hands[2] < -0.1, "{hands:?}");
    assert!(
        look[0] > 0.18 && look[1] < look[0] && look[2] < -0.2,
        "{look:?}"
    );
    assert!(seal.iter().all(|&x| x > 0.3), "{seal:?} {cues:?}");
    assert!(cues.iter().all(|n| (3..=4).contains(n)), "{cues:?}");
}

#[test]
fn short_accents_use_quieter_air_on_the_same_clock() {
    use knorke_audio::Command;
    let (banks, clips) = sound::Banks::load(Vec::<std::path::PathBuf>::new()).unwrap();
    let play = Play::new();
    let mut actor = Nerves::new(Person::relaxed(), &play.figure);
    actor.preview_cycle(8640).unwrap();
    let mut covered = [false; 2];
    for _ in 0..400 {
        actor.step(&play.figure);
        let Some(cue @ (Cue::Pant | Cue::Puff)) = actor.cue else {
            continue;
        };
        if actor.performance.layers().1 <= 0. {
            continue;
        }
        let [
            Command::Play { play: air, .. },
            Command::Play { play: voice, .. },
        ] = banks.commands(cue, &actor.performance)
        else {
            panic!("both tracks required")
        };
        let Command::Play { play: old, .. } = sound::actor_layers(cue, &actor.performance)[0]
        else {
            panic!("missing air")
        };
        assert_ne!(air.sound, old.sound);
        assert!(air.gain < old.gain);
        assert_eq!(air.pitch, voice.pitch);
        assert_eq!(
            clips[air.sound.0 as usize].len(),
            clips[voice.sound.0 as usize].len()
        );
        covered[usize::from(cue == Cue::Puff)] = true;
    }
    assert!(covered.into_iter().all(|v| v));
}

#[test]
fn full_breaths_rotate_without_affecting_the_air_pause() {
    use knorke_audio::Command;
    let (banks, clips) = sound::Banks::load(Vec::<std::path::PathBuf>::new()).unwrap();
    let play = Play::new();
    let mut actor = Nerves::new(Person::relaxed(), &play.figure);
    actor.preview_cycle(11016).unwrap();
    let mut ids = Vec::new();
    for _ in 0..1100 {
        actor.step(&play.figure);
        if actor.cue == Some(Cue::Breath) {
            let Command::Play { play, .. } = banks.commands(Cue::Breath, &actor.performance)[0]
            else {
                panic!("missing breath")
            };
            let pcm = &clips[play.sound.0 as usize];
            assert_eq!(pcm.len(), 55200);
            assert!(pcm[20256..21984].iter().all(|x| x.abs() < 0.0001));
            assert!(!ids.iter().rev().take(3).any(|s| *s == play.sound));
            ids.push(play.sound);
        }
    }
    assert!(ids.len() >= 4);
}

#[test]
fn local_banks_follow_the_actor_and_switch_only_the_voiced_layer() {
    use knorke_audio::{Command, SoundId};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/breath");
    assert!(sound::Banks::load([path.join("missing")]).is_err());
    let (mut banks, clips) = sound::Banks::load([&path, &path]).unwrap();
    assert_eq!(clips.len(), 63);
    for (cue, samples) in [Cue::Pant, Cue::Puff, Cue::Breath, Cue::Breath, Cue::Breath]
        .into_iter()
        .zip(&clips[58..])
    {
        let at = |t: f32| (t * sound::RATE as f32).round() as usize;
        assert_eq!(samples.len(), at(cue.duration()));
        let up = cue.breath_times().0;
        assert!(
            samples[at(up)..at(up + cue.pause())]
                .iter()
                .all(|&x| x == 0.)
        );
        assert!(samples[..at(up)].iter().any(|x| x.abs() > 0.05));
        assert!(
            samples[at(up + cue.pause())..]
                .iter()
                .any(|x| x.abs() > 0.1)
        );
    }
    let play = Play::new();
    let mut actor = Nerves::new(Person::relaxed(), &play.figure);
    banks.bind(&mut actor.performance);
    actor.preview_cycle(9000).unwrap();
    for _ in 0..60 {
        actor.step(&play.figure);
        if actor.cue == Some(Cue::Held) {
            break;
        }
    }
    assert_eq!(actor.cue, Some(Cue::Held));
    let take = actor.performance.layers().2 as u32;
    for (first, next) in [(40, 2), (55, 0), (25, 1)] {
        assert_eq!(actor.performance.contours.is_some(), first != 25);
        let [
            Command::Play { play: air, .. },
            Command::Play { play: tone, .. },
        ] = banks.commands(Cue::Held, &actor.performance)
        else {
            panic!("both layers must play")
        };
        assert_eq!(air.sound, SoundId(24));
        assert_eq!(tone.sound, SoundId(first + take));
        assert_eq!(banks.cycle(), next);
        banks.bind(&mut actor.performance);
    }
}

#[test]
fn voiced_layers_stay_inside_the_exhale() {
    let clips = sound::clips();
    for (i, cue) in [Cue::Breath, Cue::Pant, Cue::Sigh, Cue::Puff]
        .into_iter()
        .enumerate()
    {
        let start = ((cue.breath_times().0 + 0.04) * sound::RATE as f32).round() as usize;
        for layer in &clips[12 + i * 3..15 + i * 3] {
            assert_eq!(layer.len(), clips[8 + i].len());
            assert!(layer[..start].iter().all(|&s| s == 0.));
            assert!(layer[start..start + 17280].iter().any(|s| s.abs() > 0.15));
            assert!(layer[start + 17280..].iter().all(|&s| s == 0.));
        }
    }
}

#[test]
fn suspended_breath_keeps_both_tracks_quiet_then_releases() {
    let clips = sound::clips();
    let cue = Cue::Held;
    let at = |t: f32| (t * sound::RATE as f32).round() as usize;
    let up = cue.breath_times().0;
    let release = at(up + cue.pause());
    let air = &clips[24];
    assert!(air[..at(up)].iter().any(|v| v.abs() > 0.1));
    assert!(air[at(up)..release].iter().all(|v| *v == 0.));
    assert!(air[release..].iter().any(|v| v.abs() > 0.1));
    for (take, layer) in clips[25..].iter().enumerate() {
        let end = release + at(cue.tone_duration(take));
        assert_eq!(layer.len(), at(cue.duration()));
        assert!(layer[..release].iter().all(|v| *v == 0.));
        assert!(layer[release..end].iter().any(|v| v.abs() > 0.1));
        assert!(layer[end..].iter().all(|v| *v == 0.));
    }
}

#[test]
fn voice_profiles_follow_the_actor_across_a_seek() {
    use knorke_audio::{Command, VoiceId};
    let play = Play::new();
    let mut actor = Nerves::new(Person::relaxed(), &play.figure);
    let mut quiet = actor.clone();
    quiet.performance.timbre.tone = 0.;
    let mut earlier = actor.clone();
    earlier.preview_cycle(8850).unwrap();
    for _ in 0..150 {
        earlier.step(&play.figure);
    }
    for n in [&mut actor, &mut quiet] {
        n.preview_cycle(9000).unwrap();
    }
    let mut seen = [false; 3];
    let mut last = None;
    let mut unvoiced = false;
    let mut held_takes = Vec::new();
    for _ in 0..2140 {
        for n in [&mut actor, &mut quiet, &mut earlier] {
            n.step(&play.figure);
        }
        assert_eq!(actor.performance.layers(), earlier.performance.layers());
        assert_eq!(actor.performance.expression, earlier.performance.expression);
        assert_eq!(actor.cue, quiet.cue);
        let Some(cue) = actor.cue else { continue };
        assert!(matches!(
            sound::actor_layers(cue, &quiet.performance)[1],
            Command::Stop { .. }
        ));
        let pair = [VoiceId(200), VoiceId(201)];
        let [air, tone] = sound::layers(cue, &actor.performance, pair);
        let Command::Play { voice, play: a } = air else {
            panic!("missing breath")
        };
        assert_eq!(voice, pair[0]);
        if let Command::Play { voice, play: v } = tone {
            assert_eq!(voice, pair[1]);
            assert_eq!(a.pitch, v.pitch);
            assert!(a.gain > 0. && v.gain > 0.);
            let index = actor.performance.layers().2;
            if cue == Cue::Held {
                held_takes.push(index);
            } else {
                seen[index] = true;
            }
            assert_ne!(last, Some((cue == Cue::Held, index)));
            last = Some((cue == Cue::Held, index));
        } else {
            unvoiced = true;
        }
    }
    assert!(unvoiced && seen.iter().all(|&v| v));
    assert!(held_takes.len() >= 3);
    assert!(held_takes.windows(2).all(|pair| pair[0] != pair[1]));
}

#[test]
fn breathing_changes_colour_and_keeps_a_pause() {
    let clips = sound::clips();
    for (cue, clip) in [Cue::Breath, Cue::Pant, Cue::Sigh, Cue::Puff]
        .into_iter()
        .zip(&clips[8..])
    {
        let (up, down) = cue.breath_times();
        // 0.65 s corresponds to exactly 31,200 samples. Truncating the
        // floating point product instead loses one sample for the puff.
        let at = |t: f32| (t * sound::RATE as f32).round() as usize;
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
            for command in sound::actor_layers(cue, &nerves.performance) {
                mixer.apply(command);
            }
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
fn breath_variation_is_repeatable_when_seeking() {
    let play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    let mut capture = |offset, skip| {
        nerves.preview_cycle(offset).unwrap();
        for _ in 0..skip {
            nerves.step(&play.figure);
        }
        let mut starts = Vec::new();
        for tick in 0..480 {
            nerves.step(&play.figure);
            if let Some(cue @ (Cue::Pant | Cue::Puff)) = nerves.cue {
                let (speed, gain) = nerves.performance.delivery();
                assert!((0.94..=1.06).contains(&speed) && (0.50..=1.).contains(&gain));
                starts.push((tick, cue, speed, gain));
            }
        }
        starts
    };
    let sequence = capture(8952, 0);
    assert_eq!(sequence, capture(8892, 60));
    assert!(
        sequence.len() >= 4
            && sequence
                .windows(2)
                .any(|p| (p[0].2 - p[1].2).abs() > 0.02 && (p[0].3 - p[1].3).abs() > 0.03)
    );
}

#[test]
fn the_last_breath_finishes_before_the_weight_transfers() {
    let play = Play::new();
    let mut nerves = Nerves::new(Person::relaxed(), &play.figure);
    nerves.preview_cycle(10640).unwrap();
    let mut end = None;
    let mut release = None;
    for tick in 0..540 {
        nerves.step(&play.figure);
        match nerves.cue {
            Some(Cue::Breath) if release.is_none() => {
                let (speed, _) = nerves.performance.delivery();
                end = Some(tick as f32 + 60. * Cue::Breath.duration() / speed);
            }
            Some(Cue::Sigh) => {
                assert!(end.is_some_and(|t| t < tick as f32));
                release = Some(tick);
            }
            _ => {}
        }
        let Some(start) = release else { continue };
        let e = nerves.performance.expression;
        match tick - start {
            0..=5 => assert!(e.soften < 0.001 && e.smile < 0.001),
            17 => assert!(e.lids > 0.3 && e.soften < 0.15 && e.smile < 0.001),
            65 => assert!(e.soften > 0.65 && e.smile > 0.05),
            _ => {}
        }
    }
    assert!(release.is_some_and(|t| t + 65 < 540));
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
    for (offset, expected) in [(8880, Cue::Pant), (11016, Cue::Sigh)] {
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
                    for command in sound::actor_layers(cue, &nerves.performance) {
                        mixer.apply(command);
                    }
                    elapsed = Some((0., nerves.performance.delivery().0));
                }
            }
            let Some((t, speed)) = elapsed else { continue };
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
            elapsed = Some((t + speed / 60., speed));
        }
        assert!(heard && rose && fell, "{expected:?} {heard} {rose} {fell}");
    }
}
