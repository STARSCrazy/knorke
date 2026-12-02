//! The memory blocks through the C functions give what the Rust core gives, refuse bad
//! arguments, trace, and the header declares exactly the exported functions.
// The test calls the `unsafe extern "C"` functions (ADR 0005).
#![allow(unsafe_code)]

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};

use knorke_ai::memory::{
    AlertConfig, Alertness, Evict, Fact, Interval, Knowledge, Message, Metric, Outbox,
    PointPattern, Progress, Route, Sine, Timers, points_around, route, sine, sweep_heading,
};
use knorke_nav::*;
use knorke_types::{Tick, splitmix64};

/// Deterministic numbers for the op sequences.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_add(1);
        (splitmix64(self.0) % u64::from(n)) as u32
    }
}

fn c_fact(f: &Fact) -> SxFact {
    SxFact::of(f)
}

fn c_msg(m: &Message) -> SxMessage {
    SxMessage::of(m)
}

#[test]
fn layout_matches_sagax_h() {
    assert_eq!(size_of::<SxFact>(), 36);
    assert_eq!(size_of::<SxMessage>(), 40);
    assert_eq!(size_of::<SxProgress>(), 12);
    assert_eq!(size_of::<SxInterval>(), 8);
    assert_eq!(size_of::<SxAlertness>(), 16);
    // Sagax's 52 bytes plus `decay_every` (version 17).
    assert_eq!(size_of::<SxAlertConfig>(), 56);
    assert_eq!(std::mem::offset_of!(SxAlertConfig, decay_every), 52);
    assert_eq!(size_of::<SxNearby>(), 12);
    assert_eq!(size_of::<SxPointPattern>(), 96);
    assert_eq!(size_of::<SxKnowledgeTrace>(), 40);
    assert_eq!(size_of::<SxMessageTrace>(), 52);
    assert_eq!(size_of::<SxTimersTrace>(), 20);
}

/// A random sequence of knowledge calls on the C handle and on the core table: same
/// answers, same facts.
#[test]
fn knowledge_matches_the_core() {
    for evict in [EVICT_OLDEST, EVICT_WEAKEST] {
        let mut rng = Rng(u64::from(evict) * 1000);
        let mut core = Knowledge::new(4, [Evict::Oldest, Evict::Weakest][evict as usize]).unwrap();
        // SAFETY: valid handle, structs and buffers throughout.
        unsafe {
            let k = sx_knowledge_new(4, evict);
            assert!(!k.is_null());
            let mut now = 0u32;
            for _ in 0..3000 {
                now += rng.below(5);
                let fact = Fact {
                    subject: rng.below(7),
                    kind: rng.below(2),
                    pos: [rng.below(100) as i32, -(rng.below(9) as i32), 3],
                    seen_at: Tick(u64::from(now.saturating_sub(rng.below(30)))),
                    strength: rng.below(4),
                    data: rng.below(50),
                    source: rng.below(3) as u8,
                };
                let mut gone = SxFact::default();
                match rng.below(9) {
                    0 => {
                        let got = sx_knowledge_learn(k, now, &c_fact(&fact), &mut gone);
                        let want = core.learn(Tick(now.into()), fact);
                        assert_eq!(got, i32::from(want.is_some()));
                        if let Some(w) = want {
                            assert_eq!(gone, c_fact(&w));
                        }
                    }
                    1 => {
                        let got = sx_knowledge_merge(k, now, &c_fact(&fact), &mut gone);
                        let want = core.merge(Tick(now.into()), fact);
                        assert_eq!(got, i32::from(want.is_some()));
                    }
                    2 => {
                        let m = Message {
                            kind: fact.kind,
                            subject: fact.subject,
                            pos: fact.pos,
                            seen_at: fact.seen_at,
                            strength: fact.strength,
                            data: fact.data,
                            sender: 1,
                            keep_if_sender_gone: 0,
                        };
                        let got = sx_knowledge_merge_message(k, now, &c_msg(&m), 2, null_mut());
                        let want = core.merge_message(Tick(now.into()), &m, 2);
                        assert_eq!(got, i32::from(want.is_some()));
                    }
                    3 => {
                        let got = sx_knowledge_touch(k, fact.subject, fact.kind, now);
                        assert_eq!(
                            got,
                            i32::from(core.touch(fact.subject, fact.kind, Tick(now.into())))
                        );
                    }
                    4 => {
                        let got = sx_knowledge_set_strength(k, fact.subject, fact.kind, 9);
                        assert_eq!(
                            got,
                            i32::from(core.set_strength(fact.subject, fact.kind, 9))
                        );
                    }
                    5 => {
                        let got = sx_knowledge_remove(k, fact.subject, fact.kind);
                        assert_eq!(got, i32::from(core.remove(fact.subject, fact.kind)));
                    }
                    6 => {
                        let got = sx_knowledge_remove_subject(k, fact.subject);
                        assert_eq!(got, core.remove_subject(fact.subject) as i32);
                    }
                    7 => {
                        let mut out = [SxFact::default(); 2];
                        let got = sx_knowledge_expire(k, now, 40, out.as_mut_ptr(), 2);
                        let mut want = Vec::new();
                        core.expire(Tick(now.into()), 40, |f| want.push(c_fact(&f)));
                        assert_eq!(got, want.len() as i32);
                        assert_eq!(&out[..want.len().min(2)], &want[..want.len().min(2)]);
                    }
                    _ => {
                        let got = sx_knowledge_expire_kind(k, now, 1, 20, null_mut(), 0);
                        let mut n = 0;
                        core.expire_kind(Tick(now.into()), 1, 20, |_| n += 1);
                        assert_eq!(got, n);
                    }
                }
                assert_eq!(sx_knowledge_count(k), core.len() as i32);
                for (i, f) in core.iter().enumerate() {
                    let mut at = SxFact::default();
                    assert_eq!(sx_knowledge_at(k, i as u32, &mut at), 1);
                    assert_eq!(at, c_fact(f));
                    let mut got = SxFact::default();
                    assert_eq!(sx_knowledge_get(k, f.subject, f.kind, &mut got), 1);
                    assert_eq!(got, c_fact(f));
                }
                assert_eq!(sx_knowledge_at(k, core.len() as u32, &mut gone), 0);
            }
            assert_eq!(sx_knowledge_clear(k), 0);
            assert_eq!(sx_knowledge_count(k), 0);
            sx_knowledge_free(k);
        }
    }
}

#[test]
fn outbox_timers_and_values_match_the_core() {
    let mut rng = Rng(77);
    let mut outbox = Outbox::new(3).unwrap();
    let mut timers = Timers::new(3).unwrap();
    let mut progress = Progress::default();
    let mut interval = Interval::default();
    let mut alert = Alertness::default();
    let mut thresholds = [0; 8];
    thresholds[..3].copy_from_slice(&[20, 45, 80]);
    let cfg = AlertConfig {
        max: 140,
        decay_per_tick: 1,
        hold: 30,
        hysteresis: 3,
        count: 3,
        thresholds,
        decay_every: 4,
    };
    let mut c_progress = SxProgress::default();
    let mut c_interval = SxInterval::default();
    let mut c_alert = SxAlertness::default();
    let mut due = Vec::new();
    // SAFETY: valid handles, structs and buffers throughout.
    unsafe {
        let o = sx_outbox_new(3);
        let t = sx_timers_new(3);
        let mut now = 0u32;
        for _ in 0..4000 {
            now += rng.below(4);
            let tick = Tick(now.into());
            let msg = Message {
                kind: 1,
                subject: rng.below(5),
                pos: [rng.below(300) as i32, 2, 3],
                seen_at: tick,
                sender: 9,
                keep_if_sender_gone: rng.below(2) as u8,
                ..Message::default()
            };
            match rng.below(4) {
                0 => {
                    let got = sx_outbox_post(o, now, &c_msg(&msg), 10, 15);
                    let want = match outbox.post(tick, msg, 10, 15) {
                        Ok(()) => POSTED,
                        Err(knorke_ai::memory::Refused::Full) => REFUSED_FULL,
                        Err(knorke_ai::memory::Refused::Cooldown) => REFUSED_COOLDOWN,
                    };
                    assert_eq!(got, want);
                }
                1 => {
                    let mut out = [SxMessage::default(); 2];
                    let got = sx_outbox_due(o, now, out.as_mut_ptr(), 2);
                    due.clear();
                    outbox.due_max(tick, 2, &mut due);
                    assert_eq!(got, due.len() as i32);
                    for (a, b) in out.iter().zip(&due) {
                        assert_eq!(*a, c_msg(b));
                    }
                }
                2 => {
                    sx_outbox_sender_gone(o);
                    outbox.sender_gone();
                }
                _ => {}
            }
            assert_eq!(sx_outbox_pending(o), outbox.pending() as i32);

            let id = rng.below(6);
            match rng.below(3) {
                0 => {
                    let d = rng.below(40);
                    sx_timers_set(t, id, now, d);
                    timers.set(id, tick, d);
                }
                1 => assert_eq!(sx_timers_remove(t, id), i32::from(timers.remove(id))),
                _ => {}
            }
            assert_eq!(
                sx_timers_active(t, id, now),
                i32::from(timers.active(id, tick))
            );
            assert_eq!(sx_timers_left(t, id, now), i64::from(timers.left(id, tick)));
            assert_eq!(sx_timers_count(t), timers.len() as i32);

            let v = rng.below(1000) as i32 - 500;
            match rng.below(5) {
                0 => {
                    sx_progress_start(&mut c_progress, v, now);
                    progress.start(v, tick);
                }
                1 => {
                    sx_progress_reset(&mut c_progress);
                    progress.reset();
                }
                _ => assert_eq!(
                    sx_progress_update(&mut c_progress, v, now, 20),
                    i32::from(progress.update(v, tick, 20))
                ),
            }
            assert_eq!(
                sx_progress_stalled(&mut c_progress, now, 25),
                i32::from(progress.stalled(tick, 25))
            );
            assert_eq!(
                sx_interval_due(&mut c_interval, now, 9),
                i32::from(interval.due(tick, 9))
            );
            if rng.below(3) == 0 {
                sx_interval_mark(&mut c_interval, now);
                interval.mark(tick);
            }

            if rng.below(15) == 0 {
                let amount = rng.below(50);
                sx_alertness_stimulus(&mut c_alert, amount, now, &cfg);
                alert.stimulus(amount, tick, &cfg);
            }
            let mut levels = [-1; 2];
            let got = sx_alertness_update(&mut c_alert, now, &cfg, levels.as_mut_ptr());
            let want = alert.update(tick, &cfg);
            assert_eq!(got, i32::from(want.is_some()));
            if let Some((from, to)) = want {
                assert_eq!(levels, [i32::from(from), i32::from(to)]);
            }
            assert_eq!(sx_alertness_value(&c_alert), i64::from(alert.value()));
            assert_eq!(sx_alertness_level(&mut c_alert), i32::from(alert.level()));
        }
        sx_outbox_clear(o);
        assert_eq!(sx_outbox_pending(o), 0);
        sx_timers_clear(t);
        assert_eq!(sx_timers_count(t), 0);
        sx_outbox_free(o);
        sx_timers_free(t);
    }
}

#[test]
fn route_matches_the_core() {
    let mut rng = Rng(5);
    let rules = [
        (ROUTE_NEAREST, 3, Route::Nearest(3)),
        (ROUTE_NEAREST, 0, Route::Nearest(0)),
        (ROUTE_IN_RANGE, 40, Route::InRange(40)),
        (ROUTE_CLOSER, 40, Route::Closer(40)),
        (ROUTE_ALL, 0, Route::All),
        (ROUTE_TO, 4, Route::To(4)),
    ];
    let metrics = [
        (METRIC_EUCLID, Metric::Euclid),
        (METRIC_MANHATTAN, Metric::Manhattan),
        (METRIC_CHEBYSHEV, Metric::Chebyshev),
        (METRIC_HEX, Metric::Hex),
    ];
    let mut want = Vec::new();
    for _ in 0..300 {
        let n = rng.below(9);
        let c: Vec<SxNearby> = (0..n)
            .map(|i| SxNearby {
                id: i,
                x: rng.below(2000) as i32 - 1000,
                y: rng.below(2000) as i32 - 1000,
            })
            .collect();
        let tuples: Vec<(u32, i32, i32)> = c.iter().map(|c| (c.id, c.x, c.y)).collect();
        for &(code, arg, rule) in &rules {
            for &(mcode, metric) in &metrics {
                let mut out = vec![u32::MAX; n as usize];
                // SAFETY: `n` candidates and room for `n` ids.
                let got = unsafe {
                    sx_route(code, arg, 3, -7, c.as_ptr(), n, mcode, 16, out.as_mut_ptr())
                };
                route(rule, (3, -7), &tuples, metric, 16, &mut want);
                assert_eq!(&out[..got as usize], &want[..]);
            }
        }
    }
    // SAFETY: n == 0 allows NULL; the rest are refused before any access.
    unsafe {
        assert_eq!(
            sx_route(ROUTE_ALL, 0, 0, 0, null(), 0, METRIC_EUCLID, 1, null_mut()),
            0
        );
        let one = [SxNearby::default()];
        let mut out = [0u32];
        assert_eq!(
            sx_route(ROUTE_ALL, 0, 0, 0, null(), 1, 0, 1, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_route(ROUTE_ALL, 0, 0, 0, one.as_ptr(), 1, 0, 1, null_mut()),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_route(9, 0, 0, 0, one.as_ptr(), 1, 0, 1, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_route(0, -1, 0, 0, one.as_ptr(), 1, 0, 1, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_route(
                ROUTE_TO,
                1 << 32,
                0,
                0,
                one.as_ptr(),
                1,
                0,
                1,
                out.as_mut_ptr()
            ),
            ERROR_ARGUMENT
        );
        assert_eq!(
            sx_route(0, 1, 0, 0, one.as_ptr(), 1, 4, 1, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
    }
}

#[test]
fn geometry_matches_the_core() {
    for h in -300..300 {
        assert_eq!(sx_sine(h, SINE_FINE), sine(h, Sine::Fine));
        assert_eq!(sx_sine(h, SINE_COARSE), sine(h, Sine::Coarse));
        assert_eq!(sx_sine(h, 7), sine(h, Sine::Fine));
    }
    let mut c = SxPointPattern {
        heading_step: 0x62,
        first_distance: 0x100,
        count: 3,
        sine: SINE_COARSE,
        min_x: 0,
        min_y: 0,
        max_x: 32767,
        max_y: 32767,
        ..SxPointPattern::default()
    };
    c.offsets[..3].copy_from_slice(&[0, 0x20, -0x20]);
    c.distances[..3].copy_from_slice(&[5 * 256, 9 * 256, 12 * 256]);
    let rust = PointPattern {
        sine: Sine::Coarse,
        min: (0, 0),
        max: (32767, 32767),
        ..PointPattern::default()
    };
    let mut out = [0i32; 3];
    // SAFETY: valid patterns and room for 3 integers.
    unsafe {
        for agent in 0..300 {
            for step in 0..5 {
                let centre = [(agent * 97) as i32 % 33000, 200, 7];
                let want = points_around(agent, step, centre, &rust);
                let got = sx_points_around(
                    agent,
                    step as u32,
                    centre[0],
                    centre[1],
                    7,
                    &c,
                    out.as_mut_ptr(),
                );
                assert_eq!(got, i32::from(want.is_some()));
                if let Some(w) = want {
                    assert_eq!(out, w);
                }
                let want = points_around(agent, step, centre, &PointPattern::default());
                let got = sx_points_around(
                    agent,
                    step as u32,
                    centre[0],
                    centre[1],
                    7,
                    null(),
                    out.as_mut_ptr(),
                );
                assert_eq!(got, i32::from(want.is_some()));
                if let Some(w) = want {
                    assert_eq!(out, w);
                }
            }
        }
        assert_eq!(
            sx_points_around(0, 0, 0, 0, 0, &c, null_mut()),
            ERROR_ARGUMENT
        );
        let bad = SxPointPattern { count: 9, ..c };
        assert_eq!(
            sx_points_around(0, 0, 0, 0, 0, &bad, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        let bad = SxPointPattern { sine: 2, ..c };
        assert_eq!(
            sx_points_around(0, 0, 0, 0, 0, &bad, out.as_mut_ptr()),
            ERROR_ARGUMENT
        );
        let own = [5, -5];
        for elapsed in 0..200u32 {
            assert_eq!(
                sx_sweep_heading(250, elapsed, 20, null(), 0),
                sweep_heading(250, elapsed.into(), 20, &knorke_ai::memory::LOOK_OFFSETS)
            );
            assert_eq!(
                sx_sweep_heading(3, elapsed, 0, own.as_ptr(), 2),
                sweep_heading(3, elapsed.into(), 0, &own)
            );
        }
    }
}

#[test]
fn null_handles_and_bad_arguments_are_refused() {
    let f = SxFact::default();
    let m = SxMessage::default();
    let cfg = SxAlertConfig::default();
    // SAFETY: NULL handles and pointers are part of the contract.
    unsafe {
        assert!(sx_knowledge_new(0, EVICT_OLDEST).is_null());
        assert!(sx_knowledge_new(1, 2).is_null());
        assert!(sx_outbox_new(0).is_null());
        assert!(sx_timers_new(0).is_null());
        assert_eq!(
            sx_knowledge_learn(null_mut(), 0, &f, null_mut()),
            ERROR_ARGUMENT
        );
        assert_eq!(sx_knowledge_count(null_mut()), ERROR_ARGUMENT);
        assert_eq!(sx_outbox_post(null_mut(), 0, &m, 0, 0), ERROR_ARGUMENT);
        assert_eq!(sx_timers_set(null_mut(), 0, 0, 0), ERROR_ARGUMENT);
        assert_eq!(sx_timers_left(null_mut(), 0, 0), i64::from(ERROR_ARGUMENT));
        assert_eq!(sx_progress_start(null_mut(), 0, 0), ERROR_ARGUMENT);
        assert_eq!(sx_interval_due(null_mut(), 0, 0), ERROR_ARGUMENT);
        assert_eq!(sx_alertness_value(null()), i64::from(ERROR_ARGUMENT));
        let mut a = SxAlertness::default();
        assert_eq!(sx_alertness_stimulus(&mut a, 1, 0, null()), ERROR_ARGUMENT);
        assert_eq!(sx_alertness_update(&mut a, 0, &cfg, null_mut()), 0);
        sx_knowledge_free(null_mut());
        sx_outbox_free(null_mut());
        sx_timers_free(null_mut());

        let k = sx_knowledge_new(1, EVICT_OLDEST);
        assert_eq!(sx_knowledge_learn(k, 0, null(), null_mut()), ERROR_ARGUMENT);
        assert_eq!(sx_knowledge_get(k, 0, 0, null_mut()), ERROR_ARGUMENT);
        assert_eq!(sx_knowledge_at(k, 0, null_mut()), ERROR_ARGUMENT);
        sx_knowledge_free(k);
        let o = sx_outbox_new(1);
        assert_eq!(sx_outbox_due(o, 0, null_mut(), 1), ERROR_ARGUMENT);
        assert_eq!(sx_outbox_due(o, 0, null_mut(), 0), 0);
        assert_eq!(sx_outbox_post(o, 0, null(), 0, 0), ERROR_ARGUMENT);
        sx_outbox_free(o);
    }
}

unsafe extern "C" fn keep_knowledge(context: *mut c_void, t: *const SxKnowledgeTrace) {
    // SAFETY: the test passes a `Vec<SxKnowledgeTrace>`; the record lives through the call.
    unsafe { (*context.cast::<Vec<SxKnowledgeTrace>>()).push(*t) };
}

unsafe extern "C" fn keep_message(context: *mut c_void, t: *const SxMessageTrace) {
    // SAFETY: as above, a `Vec<SxMessageTrace>`.
    unsafe { (*context.cast::<Vec<SxMessageTrace>>()).push(*t) };
}

unsafe extern "C" fn keep_timers(context: *mut c_void, t: *const SxTimersTrace) {
    // SAFETY: as above, a `Vec<SxTimersTrace>`.
    unsafe { (*context.cast::<Vec<SxTimersTrace>>()).push(*t) };
}

#[test]
fn traces_tell_what_happened() {
    let mut kt: Vec<SxKnowledgeTrace> = Vec::new();
    let mut mt: Vec<SxMessageTrace> = Vec::new();
    let mut tt: Vec<SxTimersTrace> = Vec::new();
    let fact = |subject, seen_at| SxFact {
        subject,
        seen_at,
        ..SxFact::default()
    };
    // SAFETY: valid handles; the trace vectors outlive the traced calls.
    unsafe {
        let k = sx_knowledge_new(1, EVICT_OLDEST);
        sx_knowledge_set_trace(k, Some(keep_knowledge), (&raw mut kt).cast());
        sx_knowledge_learn(k, 1, &fact(1, 1), null_mut());
        sx_knowledge_learn(k, 2, &fact(2, 2), null_mut());
        sx_knowledge_merge(k, 3, &fact(2, 1), null_mut());
        sx_knowledge_expire(k, 10, 5, null_mut(), 0);
        sx_knowledge_set_trace(k, None, null_mut());
        sx_knowledge_learn(k, 11, &fact(3, 11), null_mut());
        sx_knowledge_free(k);
        let kinds: Vec<(u32, u32)> = kt.iter().map(|t| (t.kind, t.fact.subject)).collect();
        assert_eq!(
            kinds,
            vec![
                (KNOWLEDGE_TRACE_ADDED, 1),
                (KNOWLEDGE_TRACE_EVICTED, 1),
                (KNOWLEDGE_TRACE_ADDED, 2),
                (KNOWLEDGE_TRACE_STALE, 2),
                (KNOWLEDGE_TRACE_EXPIRED, 2),
            ]
        );

        let o = sx_outbox_new(1);
        sx_outbox_set_trace(o, Some(keep_message), (&raw mut mt).cast());
        let msg = SxMessage {
            subject: 4,
            ..SxMessage::default()
        };
        sx_outbox_post(o, 1, &msg, 6, 0);
        sx_outbox_post(o, 2, &msg, 6, 0);
        let mut out = [SxMessage::default()];
        sx_outbox_due(o, 7, out.as_mut_ptr(), 1);
        sx_outbox_post(o, 8, &msg, 6, 0);
        sx_outbox_sender_gone(o);
        sx_outbox_free(o);
        let kinds: Vec<(u32, u32, u32)> = mt.iter().map(|t| (t.kind, t.at, t.refused)).collect();
        assert_eq!(
            kinds,
            vec![
                (MESSAGE_TRACE_POSTED, 7, 0),
                (MESSAGE_TRACE_REFUSED, 0, REFUSED_FULL as u32),
                (MESSAGE_TRACE_DELIVERED, 0, 0),
                (MESSAGE_TRACE_POSTED, 14, 0),
                (MESSAGE_TRACE_DROPPED, 0, 0),
            ]
        );

        let t = sx_timers_new(1);
        sx_timers_set_trace(t, Some(keep_timers), (&raw mut tt).cast());
        sx_timers_set(t, 1, 0, 10);
        sx_timers_set(t, 1, 2, 10);
        sx_timers_set(t, 2, 4, 5);
        sx_timers_free(t);
        assert_eq!(
            tt,
            vec![
                SxTimersTrace {
                    kind: TIMERS_TRACE_STARTED,
                    id: 1,
                    duration: 10,
                    ..SxTimersTrace::default()
                },
                SxTimersTrace {
                    kind: TIMERS_TRACE_RENEWED,
                    id: 1,
                    duration: 10,
                    ..SxTimersTrace::default()
                },
                SxTimersTrace {
                    kind: TIMERS_TRACE_REPLACED,
                    id: 2,
                    duration: 5,
                    old: 1,
                    old_left: 8,
                },
            ]
        );
    }
}

/// Time stamps: the C side keeps the host's 32-bit values; ages agree with 32-bit
/// wrap-around arithmetic while no stamp lies after `now` (header: "Time").
#[test]
fn times_up_to_u32_max_round_trip() {
    let mut i = SxInterval::default();
    let mut p = SxProgress::default();
    // SAFETY: valid value structs.
    unsafe {
        sx_interval_mark(&mut i, u32::MAX - 3);
        assert_eq!(i.last, u32::MAX - 3);
        assert_eq!(sx_interval_due(&mut i, u32::MAX, 3), 1);
        assert_eq!(sx_interval_due(&mut i, u32::MAX, 4), 0);
        sx_progress_start(&mut p, 10, u32::MAX - 1);
        assert_eq!(p.since, u32::MAX - 1);
        assert_eq!(sx_progress_stalled(&mut p, u32::MAX, 1), 1);
        // After a wrap the stamp lies "after" now: here age 0 (Sagax: 2^32 - 2).
        assert_eq!(sx_progress_stalled(&mut p, 0, 1), 0);
    }
}

/// Every `sx_*` function the header declares is exported here, and nothing else.
#[test]
fn header_declares_exactly_the_exports() {
    let header = include_str!("../include/knorke_nav.h");
    let declared: BTreeSet<&str> = header
        .lines()
        .filter(|l| !l.trim_start().starts_with("typedef") && !l.trim_start().starts_with('*'))
        .filter_map(|l| {
            // The name is the last `sx_` word before the first parenthesis.
            let head = &l[..l.find('(')?];
            let name = &head[head.rfind("sx_")?..];
            name.bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
                .then_some(name)
        })
        .collect();
    let sources = [
        include_str!("../src/lib.rs"),
        include_str!("../src/nav.rs"),
        include_str!("../src/decide.rs"),
        include_str!("../src/memory.rs"),
    ];
    let exported: BTreeSet<&str> = sources
        .iter()
        .flat_map(|s| s.split("extern \"C\" fn ").skip(1))
        .filter_map(|rest| rest.split('(').next())
        .collect();
    assert_eq!(declared, exported);
}

/// The meeting point (version 18): all arrive, or the wait after the first arrival runs out.
#[test]
fn rendezvous_goes_when_all_arrived_or_the_wait_ran_out() {
    assert_eq!(size_of::<SxRendezvous>(), 32);
    assert_eq!(std::mem::offset_of!(SxRendezvous, went), 25);
    let mut r = SxRendezvous::default();
    // SAFETY: `r` is a live value struct; NULL is refused.
    unsafe {
        assert_eq!(sx_rendezvous_check(&mut r, 0), 0, "nobody expected");
        assert_eq!(sx_rendezvous_begin(&mut r, 0b111, 10), 0);
        assert_eq!(sx_rendezvous_arrive(&mut r, 0, 5), 1);
        assert_eq!(sx_rendezvous_arrive(&mut r, 9, 5), 0);
        assert_eq!(sx_rendezvous_check(&mut r, 14), 0);
        assert_eq!(sx_rendezvous_check(&mut r, 15), GO_TIMED_OUT);
        sx_rendezvous_begin(&mut r, 0b11, 10);
        sx_rendezvous_arrive(&mut r, 1, 3);
        sx_rendezvous_leave(&mut r, 0);
        assert_eq!(sx_rendezvous_check(&mut r, 3), GO_ALL_ARRIVED);
        assert_eq!(
            sx_rendezvous_check(&mut r, 99),
            GO_ALL_ARRIVED,
            "keeps the answer"
        );
        assert_eq!(sx_rendezvous_check(std::ptr::null_mut(), 0), ERROR_ARGUMENT);
    }
}
