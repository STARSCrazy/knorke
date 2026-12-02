//! The memory functions of `knorke_nav` against the old `sagax.dll` (Sagax fab00c0, API 16),
//! loaded at run time: the same random call sequences give the same answers, facts,
//! messages and value structs. Windows only; needs `KNORKE_SAGAX_DLL` = path of a
//! `sagax.dll`, otherwise the test says so and passes without comparing.
//!
//! Times stay below 2^32 and no stamp lies after `now`: there both libraries agree by
//! design (header: "Time"). `SX_ROUTE_CLOSER` and `decay_every` are Knorke's and not
//! compared (`decay_every` is 0 here, Sagax reads the first 52 bytes of the config).
// The test calls the `unsafe extern "C"` functions and the DLL's (ADR 0005).
#![allow(unsafe_code)]
#![cfg(windows)]

use std::ffi::c_void;
use std::ptr::null;

use knorke_nav::*;
use knorke_types::splitmix64;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

/// Opaque Sagax handle.
type H = *mut c_void;

/// The Sagax functions used here, with the layouts of `sagax.h` (identical to ours).
struct Sagax {
    api_version: extern "C" fn() -> u32,
    knowledge_new: unsafe extern "C" fn(u32, u32) -> H,
    knowledge_free: unsafe extern "C" fn(H),
    knowledge_learn: unsafe extern "C" fn(H, u32, *const SxFact, *mut SxFact) -> i32,
    knowledge_merge: unsafe extern "C" fn(H, u32, *const SxFact, *mut SxFact) -> i32,
    knowledge_learn_message: unsafe extern "C" fn(H, u32, *const SxMessage, u8, *mut SxFact) -> i32,
    knowledge_touch: unsafe extern "C" fn(H, u32, u32, u32) -> i32,
    knowledge_set_strength: unsafe extern "C" fn(H, u32, u32, u32) -> i32,
    knowledge_remove: unsafe extern "C" fn(H, u32, u32) -> i32,
    knowledge_remove_subject: unsafe extern "C" fn(H, u32) -> i32,
    knowledge_count: unsafe extern "C" fn(H) -> i32,
    knowledge_at: unsafe extern "C" fn(H, u32, *mut SxFact) -> i32,
    knowledge_expire: unsafe extern "C" fn(H, u32, u32, *mut SxFact, u32) -> i32,
    knowledge_expire_kind: unsafe extern "C" fn(H, u32, u32, u32, *mut SxFact, u32) -> i32,
    outbox_new: unsafe extern "C" fn(u32) -> H,
    outbox_free: unsafe extern "C" fn(H),
    outbox_post: unsafe extern "C" fn(H, u32, *const SxMessage, u32, u32) -> i32,
    outbox_due: unsafe extern "C" fn(H, u32, *mut SxMessage, u32) -> i32,
    outbox_sender_gone: unsafe extern "C" fn(H) -> i32,
    outbox_pending: unsafe extern "C" fn(H) -> i32,
    route:
        unsafe extern "C" fn(u32, i64, i32, i32, *const SxNearby, u32, u32, i32, *mut u32) -> i32,
    timers_new: unsafe extern "C" fn(u32) -> H,
    timers_free: unsafe extern "C" fn(H),
    timers_set: unsafe extern "C" fn(H, u32, u32, u32) -> i32,
    timers_active: unsafe extern "C" fn(H, u32, u32) -> i32,
    timers_left: unsafe extern "C" fn(H, u32, u32) -> i64,
    timers_remove: unsafe extern "C" fn(H, u32) -> i32,
    timers_count: unsafe extern "C" fn(H) -> i32,
    progress_start: unsafe extern "C" fn(*mut SxProgress, i32, u32) -> i32,
    progress_update: unsafe extern "C" fn(*mut SxProgress, i32, u32, i32) -> i32,
    progress_stalled: unsafe extern "C" fn(*mut SxProgress, u32, u32) -> i32,
    interval_due: unsafe extern "C" fn(*mut SxInterval, u32, u32) -> i32,
    interval_mark: unsafe extern "C" fn(*mut SxInterval, u32) -> i32,
    alertness_stimulus:
        unsafe extern "C" fn(*mut SxAlertness, u32, u32, *const SxAlertConfig) -> i32,
    alertness_update:
        unsafe extern "C" fn(*mut SxAlertness, u32, *const SxAlertConfig, *mut i32) -> i32,
    sine: extern "C" fn(i32, u32) -> i32,
    points_around:
        unsafe extern "C" fn(u32, u32, i32, i32, i32, *const SxPointPattern, *mut i32) -> i32,
    sweep_heading: unsafe extern "C" fn(i32, u32, u32, *const i32, u32) -> i32,
}

impl Sagax {
    /// The library at `KNORKE_SAGAX_DLL`, or `None` (with a note) if unset or not loadable.
    fn load() -> Option<Self> {
        let Some(path) = std::env::var_os("KNORKE_SAGAX_DLL") else {
            eprintln!("sagax_compare: KNORKE_SAGAX_DLL not set, nothing compared");
            return None;
        };
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.encode_wide().chain([0]).collect();
        // SAFETY: a NUL-terminated wide path.
        let lib = unsafe { LoadLibraryW(wide.as_ptr()) };
        assert!(!lib.is_null(), "sagax_compare: cannot load {path:?}");
        macro_rules! sym {
            ($name:literal) => {{
                let name = concat!($name, "\0");
                // SAFETY: a live module and a NUL-terminated name.
                let p = unsafe { GetProcAddress(lib, name.as_ptr()) };
                assert!(!p.is_null(), "sagax.dll lacks {}", $name);
                // SAFETY: the symbol has the signature of `sagax.h`, which the field's
                // type repeats; a function pointer has the size of a data pointer.
                unsafe { std::mem::transmute_copy(&p) }
            }};
        }
        Some(Self {
            api_version: sym!("sx_api_version"),
            knowledge_new: sym!("sx_knowledge_new"),
            knowledge_free: sym!("sx_knowledge_free"),
            knowledge_learn: sym!("sx_knowledge_learn"),
            knowledge_merge: sym!("sx_knowledge_merge"),
            knowledge_learn_message: sym!("sx_knowledge_learn_message"),
            knowledge_touch: sym!("sx_knowledge_touch"),
            knowledge_set_strength: sym!("sx_knowledge_set_strength"),
            knowledge_remove: sym!("sx_knowledge_remove"),
            knowledge_remove_subject: sym!("sx_knowledge_remove_subject"),
            knowledge_count: sym!("sx_knowledge_count"),
            knowledge_at: sym!("sx_knowledge_at"),
            knowledge_expire: sym!("sx_knowledge_expire"),
            knowledge_expire_kind: sym!("sx_knowledge_expire_kind"),
            outbox_new: sym!("sx_outbox_new"),
            outbox_free: sym!("sx_outbox_free"),
            outbox_post: sym!("sx_outbox_post"),
            outbox_due: sym!("sx_outbox_due"),
            outbox_sender_gone: sym!("sx_outbox_sender_gone"),
            outbox_pending: sym!("sx_outbox_pending"),
            route: sym!("sx_route"),
            timers_new: sym!("sx_timers_new"),
            timers_free: sym!("sx_timers_free"),
            timers_set: sym!("sx_timers_set"),
            timers_active: sym!("sx_timers_active"),
            timers_left: sym!("sx_timers_left"),
            timers_remove: sym!("sx_timers_remove"),
            timers_count: sym!("sx_timers_count"),
            progress_start: sym!("sx_progress_start"),
            progress_update: sym!("sx_progress_update"),
            progress_stalled: sym!("sx_progress_stalled"),
            interval_due: sym!("sx_interval_due"),
            interval_mark: sym!("sx_interval_mark"),
            alertness_stimulus: sym!("sx_alertness_stimulus"),
            alertness_update: sym!("sx_alertness_update"),
            sine: sym!("sx_sine"),
            points_around: sym!("sx_points_around"),
            sweep_heading: sym!("sx_sweep_heading"),
        })
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_add(1);
        (splitmix64(self.0) % u64::from(n)) as u32
    }
}

#[test]
fn memory_matches_sagax_dll() {
    let Some(s) = Sagax::load() else {
        return;
    };
    assert_eq!(
        (s.api_version)(),
        16,
        "compare against Sagax API 16 (fab00c0)"
    );
    let mut calls = 0u64;
    // SAFETY: valid handles of each library, structs and buffers throughout.
    unsafe {
        // ---- knowledge, both eviction rules ----
        for evict in [EVICT_OLDEST, EVICT_WEAKEST] {
            let mut rng = Rng(100 + u64::from(evict));
            let (a, b) = (sx_knowledge_new(5, evict), (s.knowledge_new)(5, evict));
            let mut now = 0u32;
            for _ in 0..20_000 {
                now += rng.below(6);
                let fact = SxFact {
                    subject: rng.below(9),
                    kind: rng.below(3),
                    pos: [rng.below(500) as i32, rng.below(500) as i32 - 250, 1],
                    seen_at: now - rng.below(40).min(now),
                    strength: rng.below(5),
                    data: rng.below(99),
                    source: rng.below(3) as u8,
                };
                let msg = SxMessage {
                    kind: fact.kind,
                    subject: fact.subject,
                    pos: fact.pos,
                    seen_at: fact.seen_at,
                    strength: fact.strength,
                    data: fact.data,
                    sender: 3,
                    keep_if_sender_gone: 0,
                };
                let (mut ga, mut gb) = (SxFact::default(), SxFact::default());
                let (mut ra, mut rb) = ([SxFact::default(); 3], [SxFact::default(); 3]);
                let (x, y) = match rng.below(9) {
                    0 | 1 => (
                        sx_knowledge_learn(a, now, &fact, &mut ga),
                        (s.knowledge_learn)(b, now, &fact, &mut gb),
                    ),
                    2 => (
                        sx_knowledge_merge(a, now, &fact, &mut ga),
                        (s.knowledge_merge)(b, now, &fact, &mut gb),
                    ),
                    3 => (
                        sx_knowledge_learn_message(a, now, &msg, 2, &mut ga),
                        (s.knowledge_learn_message)(b, now, &msg, 2, &mut gb),
                    ),
                    4 => (
                        sx_knowledge_touch(a, fact.subject, fact.kind, now),
                        (s.knowledge_touch)(b, fact.subject, fact.kind, now),
                    ),
                    5 => (
                        sx_knowledge_set_strength(a, fact.subject, fact.kind, fact.data),
                        (s.knowledge_set_strength)(b, fact.subject, fact.kind, fact.data),
                    ),
                    6 => (
                        sx_knowledge_remove(a, fact.subject, fact.kind),
                        (s.knowledge_remove)(b, fact.subject, fact.kind),
                    ),
                    7 => (
                        sx_knowledge_remove_subject(a, fact.subject),
                        (s.knowledge_remove_subject)(b, fact.subject),
                    ),
                    _ => {
                        let max_age = 10 + rng.below(60);
                        if rng.below(2) == 0 {
                            (
                                sx_knowledge_expire(a, now, max_age, ra.as_mut_ptr(), 3),
                                (s.knowledge_expire)(b, now, max_age, rb.as_mut_ptr(), 3),
                            )
                        } else {
                            (
                                sx_knowledge_expire_kind(a, now, 1, max_age, ra.as_mut_ptr(), 3),
                                (s.knowledge_expire_kind)(b, now, 1, max_age, rb.as_mut_ptr(), 3),
                            )
                        }
                    }
                };
                assert_eq!(x, y, "knowledge answer at {now}");
                assert_eq!(ga, gb, "evicted fact at {now}");
                let n = x.clamp(0, 3) as usize;
                assert_eq!(ra[..n], rb[..n], "expired facts at {now}");
                let count = sx_knowledge_count(a);
                assert_eq!(count, (s.knowledge_count)(b));
                for i in 0..count as u32 {
                    let (mut fa, mut fb) = (SxFact::default(), SxFact::default());
                    sx_knowledge_at(a, i, &mut fa);
                    (s.knowledge_at)(b, i, &mut fb);
                    assert_eq!(fa, fb, "slot {i} at {now}");
                }
                calls += 1;
            }
            sx_knowledge_free(a);
            (s.knowledge_free)(b);
        }

        // ---- outbox, timers, progress, interval, alertness ----
        let mut rng = Rng(7);
        let (oa, ob) = (sx_outbox_new(3), (s.outbox_new)(3));
        let (ta, tb) = (sx_timers_new(4), (s.timers_new)(4));
        let (mut pa, mut pb) = (SxProgress::default(), SxProgress::default());
        let (mut ia, mut ib) = (SxInterval::default(), SxInterval::default());
        let (mut aa, mut ab) = (SxAlertness::default(), SxAlertness::default());
        let mut thresholds = [0; 8];
        thresholds[..3].copy_from_slice(&[20, 45, 80]);
        let cfg = SxAlertConfig {
            max: 140,
            decay_per_tick: 2,
            hold: 25,
            hysteresis: 5,
            count: 3,
            thresholds,
            decay_every: 0,
        };
        let mut now = 0u32;
        for _ in 0..50_000 {
            now += rng.below(5);
            let msg = SxMessage {
                kind: 1,
                subject: rng.below(6),
                pos: [rng.below(100) as i32, 0, 0],
                seen_at: now,
                sender: 2,
                keep_if_sender_gone: rng.below(2) as u8,
                ..SxMessage::default()
            };
            match rng.below(5) {
                0 | 1 => {
                    let (d, c) = (rng.below(20), rng.below(15));
                    assert_eq!(
                        sx_outbox_post(oa, now, &msg, d, c),
                        (s.outbox_post)(ob, now, &msg, d, c)
                    );
                }
                2 => {
                    let (mut ma, mut mb) = ([SxMessage::default(); 2], [SxMessage::default(); 2]);
                    let x = sx_outbox_due(oa, now, ma.as_mut_ptr(), 2);
                    assert_eq!(x, (s.outbox_due)(ob, now, mb.as_mut_ptr(), 2));
                    assert_eq!(ma[..x as usize], mb[..x as usize]);
                }
                3 => {
                    sx_outbox_sender_gone(oa);
                    (s.outbox_sender_gone)(ob);
                }
                _ => {}
            }
            assert_eq!(sx_outbox_pending(oa), (s.outbox_pending)(ob));

            let id = rng.below(7);
            match rng.below(3) {
                0 => {
                    let d = rng.below(60);
                    sx_timers_set(ta, id, now, d);
                    (s.timers_set)(tb, id, now, d);
                }
                1 => assert_eq!(sx_timers_remove(ta, id), (s.timers_remove)(tb, id)),
                _ => {}
            }
            assert_eq!(
                sx_timers_active(ta, id, now),
                (s.timers_active)(tb, id, now)
            );
            assert_eq!(sx_timers_left(ta, id, now), (s.timers_left)(tb, id, now));
            assert_eq!(sx_timers_count(ta), (s.timers_count)(tb));

            let v = rng.below(2000) as i32 - 1000;
            if rng.below(6) == 0 {
                sx_progress_start(&mut pa, v, now);
                (s.progress_start)(&mut pb, v, now);
            } else {
                assert_eq!(
                    sx_progress_update(&mut pa, v, now, 30),
                    (s.progress_update)(&mut pb, v, now, 30)
                );
            }
            assert_eq!(
                sx_progress_stalled(&mut pa, now, 40),
                (s.progress_stalled)(&mut pb, now, 40)
            );
            assert_eq!(pa, pb);
            assert_eq!(
                sx_interval_due(&mut ia, now, 11),
                (s.interval_due)(&mut ib, now, 11)
            );
            if rng.below(4) == 0 {
                sx_interval_mark(&mut ia, now);
                (s.interval_mark)(&mut ib, now);
            }
            assert_eq!(ia, ib);

            if rng.below(12) == 0 {
                let amount = rng.below(60);
                sx_alertness_stimulus(&mut aa, amount, now, &cfg);
                (s.alertness_stimulus)(&mut ab, amount, now, &cfg);
            }
            let (mut la, mut lb) = ([0i32; 2], [0i32; 2]);
            assert_eq!(
                sx_alertness_update(&mut aa, now, &cfg, la.as_mut_ptr()),
                (s.alertness_update)(&mut ab, now, &cfg, lb.as_mut_ptr())
            );
            assert_eq!((aa, la), (ab, lb), "alertness at {now}");
            calls += 1;
        }
        sx_outbox_free(oa);
        (s.outbox_free)(ob);
        sx_timers_free(ta);
        (s.timers_free)(tb);

        // ---- route (Sagax's four rules) ----
        let mut rng = Rng(9);
        for _ in 0..5_000 {
            let n = rng.below(12);
            let c: Vec<SxNearby> = (0..n)
                .map(|i| SxNearby {
                    id: 100 + i,
                    x: rng.below(4000) as i32 - 2000,
                    y: rng.below(4000) as i32 - 2000,
                })
                .collect();
            let rule = rng.below(4);
            let arg = match rule {
                ROUTE_TO => i64::from(100 + rng.below(14)),
                _ => i64::from(rng.below(80)),
            };
            let metric = rng.below(4);
            let divisor = rng.below(20) as i32 - 2;
            let (ox, oy) = (rng.below(400) as i32 - 200, rng.below(400) as i32 - 200);
            let (mut a, mut b) = (vec![0u32; n as usize], vec![0u32; n as usize]);
            let x = sx_route(
                rule,
                arg,
                ox,
                oy,
                c.as_ptr(),
                n,
                metric,
                divisor,
                a.as_mut_ptr(),
            );
            let y = (s.route)(
                rule,
                arg,
                ox,
                oy,
                c.as_ptr(),
                n,
                metric,
                divisor,
                b.as_mut_ptr(),
            );
            assert_eq!(x, y);
            assert_eq!(a[..x as usize], b[..x as usize]);
            calls += 1;
        }

        // ---- geometry ----
        for h in -1000..1000 {
            for kind in 0..3 {
                assert_eq!(sx_sine(h, kind), (s.sine)(h, kind));
            }
        }
        let mut pattern = SxPointPattern {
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
        pattern.offsets[..3].copy_from_slice(&[0, 0x20, -0x20]);
        pattern.distances[..3].copy_from_slice(&[5 * 256, 9 * 256, 12 * 256]);
        for agent in 0..512u32 {
            for step in 0..5 {
                let (cx, cy) = ((agent * 131 % 33000) as i32, (agent * 71 % 33000) as i32);
                for p in [&raw const pattern, null()] {
                    let (mut a, mut b) = ([0i32; 3], [0i32; 3]);
                    let x = sx_points_around(agent, step, cx, cy, 5, p, a.as_mut_ptr());
                    let y = (s.points_around)(agent, step, cx, cy, 5, p, b.as_mut_ptr());
                    assert_eq!((x, a), (y, b));
                }
            }
        }
        let own = [3, -9, 40];
        for elapsed in 0..400u32 {
            for step in [0, 1, 20] {
                assert_eq!(
                    sx_sweep_heading(200, elapsed, step, null(), 0),
                    (s.sweep_heading)(200, elapsed, step, null(), 0)
                );
                assert_eq!(
                    sx_sweep_heading(-7, elapsed, step, own.as_ptr(), 3),
                    (s.sweep_heading)(-7, elapsed, step, own.as_ptr(), 3)
                );
            }
        }
    }
    eprintln!("sagax_compare: {calls} call rounds equal");
}
