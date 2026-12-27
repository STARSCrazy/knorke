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
        if phase == Phase::Orgasm {
            peak_ticks += 1;
            // Keep the expression readable across a pause in breathing.
            if (12..=32).contains(&peak_ticks) {
                assert!(
                    e.jaw > 0.48 && e.lids > 0.45 && e.awe > 0.8,
                    "{tick}: {e:?}"
                );
                held += 1;
            }
            if peak_ticks > 180 {
                assert!(e.awe < 0.025 && e.jaw < 0.4);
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
                && (e.soften - prior.soften).abs() < 0.09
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
        // Observe the tail for a full minute, including ticks after the
        // recovery timer expires. The model must not restart.
        if tick > HZ * 240 {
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
                    && e.lids < 0.001
            );
        }
    }
    println!("Peak lift {peak_lift} m, {face} ticks with facial cues, {cues} sound starts");
    assert_eq!(events, 1);
    assert_eq!(held, 21);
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
