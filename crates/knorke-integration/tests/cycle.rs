//! A single isolated, contact-free cycle on the game clock.
#![cfg(feature = "touch")]
use knorke_integration::cycle::{DT, HZ, fixture, sample};
use knorke_integration::performance::{Cue, Performance, Profile};
use knorke_touch::state::{ClimaxPhase, CyclePhase};

#[test]
fn single_cycle_returns_to_rest() {
    use ClimaxPhase::{Building, Orgasm, Recovery};
    use CyclePhase as Phase;
    let mut f = fixture();
    let mut motion = Performance::default();
    let mut events = 0;
    let mut phases = Vec::new();
    let mut states = Vec::new();
    let mut remaining = 0.;
    let mut motor = false;
    let mut peak_lift = 0_f32;
    let mut previous = None;
    let mut cues = 0;
    let mut swallowed = 0;
    let mut was_swallowing = false;
    let mut hands_closed = false;
    let mut hands_opened = false;
    let mut warm = false;
    let mut tired = false;
    let mut breathing = false;
    let mut sighs = 0;
    let mut braced = [false; 2];
    let mut held = 0;
    let mut peak_ticks = 0;
    let mut suspended = 0;
    let mut half_closed = 0;
    let mut open_after_voice = false;
    let mut sustained_until = 0;
    let mut relaxed = false;
    let mut quiet = Performance::default();
    quiet.profile = Profile {
        depth: 0.6,
        shake: 0.,
        ease: 1.5,
        relief: 0.,
    };
    let mut prior = motion.expression;
    let mut face = 0;
    for tick in 1..=HZ * 300 {
        let r = sample(&mut f, tick, events == 0);
        let c = &r.output.climax;
        let phase = r.output.cycle.phase;
        let recovery = &r.output.recovery;
        if phases.last() != Some(&phase) {
            println!("{:.3}s {phase:?}", r.output.time);
            phases.push(phase);
        }
        let changed = states.last() != Some(&r.climax);
        if changed {
            states.push(r.climax);
        }
        assert_eq!(r.output.orgasm_event, changed && r.climax == Orgasm);
        events += u32::from(r.output.orgasm_event);
        assert!(events <= 1);
        assert_eq!(c.count, f64::from(events));
        assert_eq!(recovery.active, r.climax == Recovery);
        assert_eq!(phase == Phase::Orgasm, r.climax == Orgasm);
        assert_eq!(c.intensity > 0., r.climax == Orgasm);
        if c.motor_active == Some(true) {
            assert_eq!(r.climax, Orgasm);
            motor = true;
        }
        if recovery.active {
            assert_eq!(recovery.duration, 46.);
            assert_eq!(phase, Phase::Resolution);
            assert!(recovery.remaining > 0.);
            if !changed {
                assert!(recovery.remaining < remaining);
            }
        } else {
            assert_eq!(recovery.remaining, 0.);
        }
        remaining = recovery.remaining;
        assert!(r.output.contacts.is_empty());
        for v in [
            r.arousal,
            r.body_arousal,
            r.breath,
            c.intensity,
            c.charge,
            c.proximity,
        ] {
            assert!((0.0..=1.0).contains(&v), "{tick}: {v}");
        }
        let levels = [r.arousal, r.body_arousal, r.breath];
        if let Some(old) = previous
            && events == 1
            && !r.output.orgasm_event
        {
            for (now, before) in levels.into_iter().zip(old) {
                assert!(now <= before, "unexpected increase at tick {tick}");
            }
        }
        previous = Some(levels);
        let cue = motion.step(&r, DT as f32);
        if cue.is_some() {
            cues += 1;
        }
        if cue == Some(Cue::Sigh) {
            assert!(recovery.active && changed);
            sighs += 1;
        }
        quiet.step(&r, DT as f32);
        let q = quiet.expression;
        assert_eq!((q.shake, q.smile), (0., 0.));
        let e = motion.expression;
        assert!((0.0..=1.0).contains(&e.awe));
        assert!(e.tilt.abs() < 0.18 && e.chin.abs() < 0.42);
        assert!((e.chin - prior.chin).abs() < 0.04);
        assert!((0.0..=1.0).contains(&e.recline));
        assert!((0.0..=1.0).contains(&e.neck_arc));
        assert!((e.neck_arc - prior.neck_arc).abs() < 0.075);
        assert!((0.0..=1.0).contains(&e.upper_lip));
        assert!((e.jaw - prior.jaw).abs() < 0.034);
        assert!((e.lids - prior.lids).abs() < 0.056);
        if phase == Phase::Orgasm {
            peak_ticks += 1;
            assert_eq!(c.duration, Some(34.));
            if (60..=190).contains(&peak_ticks) {
                assert!(e.neck_arc > 0.95 && e.chin > 0.31);
            }
            // Eyelids lead. A larger pitch develops after the mouth opens.
            if peak_ticks == 12 {
                assert!(e.chin < 0.04 && e.lids > 0.45);
            }
            if (90..=130).contains(&peak_ticks) {
                assert!(e.recline > 0.80 && e.chin > 0.29 && e.upper_lip > 0.28);
            }
            if peak_ticks == 60 {
                assert!(e.chin > 0.25 && e.jaw > 0.35);
            }
            // Keep the expression readable across a pause in breathing.
            if (12..=32).contains(&peak_ticks) {
                assert!(
                    e.jaw > 0.48 && e.lids > 0.45 && e.awe > 0.8,
                    "{tick}: {e:?}"
                );
                held += 1;
            }
            if cue == Some(Cue::Held) {
                sustained_until = peak_ticks
                    + (Cue::Held.duration() * HZ as f32 / motion.delivery().0).ceil() as u32;
            }
            if motion.holding() {
                suspended += 1;
                assert!(e.jaw > 0.32 && e.inhale > 0.9 && e.lift > 0.02);
            }
            if (0.36..=0.64).contains(&e.lids) && e.jaw > 0.18 {
                half_closed += 1;
            }
            if peak_ticks == sustained_until + 5 && sustained_until > 0 {
                open_after_voice |= e.jaw > 0.25;
            }
            if peak_ticks > 180 {
                // A later voiced breath may reopen the jaw without
                // retriggering the initial expression.
                assert!(e.awe < 0.025 && e.jaw < 0.62);
                if peak_ticks > sustained_until + HZ / 2 {
                    assert!(e.jaw < 0.4);
                }
            }
        } else if events == 0 {
            assert_eq!(e.awe, 0.);
        }
        let k = match phase {
            Phase::Near => Some(0),
            Phase::Orgasm => Some(1),
            _ => None,
        };
        if let Some(i) = k {
            // The trunk must remain steadier than the extremities.
            assert!(e.tremor.abs() < 0.003 && e.shake.abs() < 0.034);
            braced[i] |= e.brace > 0.45 && e.shake.abs() > 0.01 && e.lids > 0.2 && e.inhale > 0.3;
        }
        relaxed |= recovery.active
            && e.soften > 0.45
            && e.smile > 0.3
            && e.glance > 0.1
            && e.lift > q.lift
            && e.brace < 0.08;
        assert!(
            (e.lift - prior.lift).abs() < 0.004
                && (e.soften - prior.soften).abs() < 0.03
                && (e.brace - prior.brace).abs() < 0.09,
            "jump at {tick}: {e:?}"
        );
        for x in [
            e.curl[0], e.curl[1], e.flush, e.sheen, e.nostrils, e.pupil, e.fatigue, e.swallow,
        ] {
            assert!((0.0..=1.0).contains(&x), "out of range at tick {tick}: {x}");
        }
        let swallowing = e.swallow > 0.1;
        if swallowing {
            assert!(recovery.active && e.jaw < 0.1 && e.inhale < 0.15);
            swallowed += u32::from(!was_swallowing);
        }
        was_swallowing = swallowing;
        hands_closed |= phase == Phase::Near && e.curl.iter().all(|&x| x > 0.4);
        hands_opened |= recovery.active && e.curl.iter().all(|&x| x < 0.03);
        warm |= phase == Phase::Orgasm && e.flush > 0.3 && e.sheen > 0.2 && e.pupil > 0.45;
        tired |= recovery.active && e.fatigue > 0.3 && e.brace < 0.03 && e.sheen > 0.1;
        breathing |= e.inhale > 0.3 && e.nostrils > 0.1;
        assert!((e.flush - prior.flush).abs() < 0.01 && (e.pupil - prior.pupil).abs() < 0.04);
        prior = e;
        if [e.strain, e.surprise, e.jaw, e.smile, e.lids]
            .iter()
            .any(|&v| v > 0.001)
        {
            face += 1;
        }
        assert!(e.bend.is_finite() && e.lift.is_finite());
        if e.lift.abs() > peak_lift {
            peak_lift = e.lift.abs();
        }
        // Observe the last half minute after the extended recovery expires.
        if tick > HZ * 270 {
            assert_eq!(phase, Phase::Rest);
            assert!(r.arousal < 0.01 && r.body_arousal < 0.03 && r.breath < 0.01);
            assert!(e.lift.abs() < 0.0001);
            assert!(
                e.curl[0] < 0.001
                    && e.curl[1] < 0.001
                    && e.flush < 0.01
                    && e.sheen < 0.002
                    && e.fatigue < 0.01
                    && e.pupil < 0.01
            );
            assert!(
                cue.is_none()
                    && e.soften < 0.001
                    && e.smile < 0.001
                    && e.brace < 0.001
                    && e.chin.abs() < 0.001
                    && e.tilt.abs() < 0.001
                    && e.lids < 0.001
            );
        }
    }
    println!("Peak lift {peak_lift} m, {face} ticks with facial cues, {cues} sound starts");
    assert_eq!(events, 1);
    assert_eq!(held, 21);
    assert!(suspended >= HZ && half_closed > HZ && open_after_voice);
    assert!(motor && peak_lift > 0.02);
    assert_eq!(braced, [true, true]);
    assert!(relaxed && face > 0);
    assert_eq!(sighs, 1);
    assert_eq!(swallowed, 1);
    assert!(hands_closed && hands_opened && warm && tired && breathing);
    assert_eq!(states, [Building, Orgasm, Recovery, Building]);
    assert_eq!(
        phases,
        [
            Phase::Rest,
            Phase::Excitement,
            Phase::Plateau,
            Phase::Near,
            Phase::Orgasm,
            Phase::Resolution,
            Phase::Rest
        ]
    );
}

#[test]
fn separate_drives_change_the_pose_without_requiring_a_new_phase() {
    let mut f = fixture();
    let mut r = sample(&mut f, 1, true);
    for tick in 2..=9000 {
        r = sample(&mut f, tick, true);
    }
    assert_eq!(r.output.cycle.phase, CyclePhase::Near);
    let response = |muscle, tension, breath| {
        let mut input = r.clone();
        input.output.autonomic.muscle_tension = muscle;
        input.output.climax.tension = tension;
        input.output.autonomic.breath_drive = breath;
        let mut actor = Performance::default();
        for _ in 0..15 {
            actor.step(&input, DT as f32);
        }
        actor.expression
    };
    let low = response(0., 0., 0.);
    for strong in [response(0.85, 0., 0.), response(0., 0.85, 0.)] {
        assert!(strong.brace > low.brace && strong.curl[0] > low.curl[0]);
    }
    assert!(response(0., 0., 0.8).nostrils > response(0., 0., -0.8).nostrils);
}

#[test]
fn disabled_event_stays_disabled_under_the_same_input() {
    let mut f = fixture();
    f.person.more.orgasm_enabled = Some(false);
    for tick in 1..=HZ * 180 {
        let r = sample(&mut f, tick, true);
        assert!(!r.output.orgasm_event);
        assert_eq!(r.output.climax.count, 0.);
        assert_eq!(r.climax, ClimaxPhase::Building);
    }
}

#[test]
fn approach_gathers_pace_before_the_event() {
    let mut f = fixture();
    let mut motion = Performance::default();
    let mut approach = Vec::new();
    for tick in 1..=HZ * 180 {
        let r = sample(&mut f, tick, true);
        let cue = motion.step(&r, DT as f32);
        if r.output.orgasm_event {
            break;
        }
        if r.output.cycle.phase == CyclePhase::Near {
            let e = motion.expression;
            let short = matches!(cue, Some(Cue::Pant | Cue::Puff));
            approach.push([
                e.jaw,
                e.lids,
                e.neck_arc,
                e.inhale,
                e.brace,
                motion.layers().1,
                if short { 1. } else { 0. },
            ]);
        }
    }
    // Compare equal windows, so the test tolerates individual rests and
    // different starting ticks. Take the middle window around halfway.
    let width = 6 * HZ as usize;
    assert!(approach.len() >= 3 * width);
    let sum = |start: usize, k: usize| {
        approach[start..start + width]
            .iter()
            .map(|row| row[k])
            .sum::<f32>()
    };
    for k in 0..7 {
        let first = sum(0, k);
        let mid = sum((approach.len() - width) / 2, k);
        let last = sum(approach.len() - width, k);
        assert!(
            first < mid && mid < last,
            "channel {k}: {first}, {mid}, {last}"
        );
    }
}
