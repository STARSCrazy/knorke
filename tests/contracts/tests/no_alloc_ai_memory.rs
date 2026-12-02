//! Contract: the memory blocks of `knorke-ai` allocate nothing per tick once built:
//! `route_into` with a fixed output buffer, and `route` into a reused `Vec`, knowledge,
//! outbox (with a reused `Vec` for due messages), timers, alertness, progress, interval,
//! streak, `points_around` with a borrowed pattern (ADR 0006: steady-state paths do not
//! allocate). Own test binary with a single test, so the process-wide allocation counter is
//! not disturbed by other tests.

use knorke_ai::memory::{
    AlertConfig, Alertness, Evict, Fact, Interval, Knowledge, Message, Metric, Outbox,
    PointPattern, Progress, Route, Streak, Timers, points_around, route, route_into,
};
use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_types::Tick;

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn ai_memory_steady_state_allocates_nothing() {
    let candidates: Vec<(u32, i32, i32)> = (0..32)
        .map(|i| (i, (i as i32 * 37) % 500, (i as i32 * 91) % 700))
        .collect();
    let mut ids = [0u32; 32];
    let mut reused = Vec::with_capacity(candidates.len());
    let mut knowledge = Knowledge::new(8, Evict::Oldest).unwrap();
    let mut outbox = Outbox::new(4).unwrap();
    let mut due = Vec::with_capacity(4);
    let mut timers = Timers::new(4).unwrap();
    let cfg = AlertConfig {
        max: 140,
        decay_per_tick: 1,
        hold: 20,
        decay_every: 4,
        ..AlertConfig::default()
    };
    let mut alert = Alertness::default();
    let mut progress = Progress::default();
    let mut interval = Interval::default();
    let mut streak = Streak::default();
    let mut sum = 0u64;

    let before = allocations();
    for t in 0..5000u64 {
        let now = Tick(t);
        let origin = ((t % 400) as i32, (t % 600) as i32);
        for rule in [
            Route::Nearest(3),
            Route::InRange(20),
            Route::Closer(20),
            Route::All,
        ] {
            let n = route_into(
                rule,
                origin,
                &candidates,
                |c| *c,
                Metric::Euclid,
                16,
                &mut ids,
            );
            route(rule, origin, &candidates, Metric::Euclid, 16, &mut reused);
            sum += (n + reused.len()) as u64;
        }
        let fact = Fact {
            subject: (t % 13) as u32,
            seen_at: now,
            ..Fact::default()
        };
        knowledge.learn(now, fact);
        knowledge.expire(now, 40, |f| sum += u64::from(f.subject));
        let msg = Message {
            subject: (t % 5) as u32,
            seen_at: now,
            ..Message::default()
        };
        let _ = outbox.post(now, msg, 6, 2);
        due.clear();
        outbox.due(now, &mut due);
        sum += due.len() as u64;
        timers.set((t % 7) as u32, now, 10);
        if t % 50 == 0 {
            alert.stimulus(30, now, &cfg);
        }
        alert.update(now, &cfg);
        progress.update((t % 90) as i32, now, 5);
        if interval.due(now, 9) {
            interval.mark(now);
        }
        if streak.note((t / 100) as u32, now, 30) >= 3 {
            streak.reset();
        }
        let p = points_around(
            t as u32,
            (t % 4) as usize,
            [100, 100, 0],
            &PointPattern::STANDARD,
        );
        sum += p.map_or(0, |p| u64::from(p[0].unsigned_abs()));
    }
    assert_eq!(allocations() - before, 0, "memory blocks allocated");
    assert!(sum > 0);
}
