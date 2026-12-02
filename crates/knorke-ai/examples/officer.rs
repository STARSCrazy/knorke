// Ported from Sagax (https://github.com/STARSCrazy/sagax), revision fab00c0, crates/sagax-decide/examples/officer.rs.
//! An officer recipe built only from the generic memory blocks and the state
//! machine: a witness chases (on a stall it ignores the actor and searches
//! as if lost), calls for help, loses sight and searches; seeing the actor
//! again it chases again, and after three losses in a row it gives up on him
//! for a while; the three nearest free officers come to help; the table
//! forgets. Guards alarm the guards near them.
//! `cargo run -p knorke-ai --example officer`
//!
//! This is an example: the numbers and their meaning are the rules of one game
//! (Syndicate's police, `game/police.h` of revised d002042), not part of the
//! library. The scene runs at 17 ticks per second on a plain grid. Who sees
//! what is scripted; walking moves at most `SPEED` per axis and tick.
//!
//! Blocks used: [`Knowledge`] (each officer's own target fact, and a shared
//! table of 8 that forgets), [`supersedes`] (a target is kept 5 s unless a
//! clearly greater threat comes), [`Outbox`] and [`route`] (the radio: delay
//! 102 = 6 s, cooldown 170, the three nearest free officers), [`Progress`]
//! (does the chase still get closer), [`Streak`] (three losses of one target,
//! each within 15 s of the last: give up), [`Timers`] (ignore a stalled or
//! given-up target), [`Interval`] (report again every 255), [`points_around`]
//! with [`Sine::Coarse`] (where to search) and [`Route::Closer`] (guards
//! closer than 12 cells hear an alarm).

use knorke_ai::memory::{
    Evict, Fact, Interval, Knowledge, Message, Metric, Outbox, PointPattern, Pos, Progress, Route,
    SOURCE_OWN, SOURCE_TOLD, Sine, Streak, Timers, points_around, route, supersedes,
};
use knorke_ai::state::{StateMachine, Transition};
use knorke_types::Tick;

/// State: nothing to do.
pub const IDLE: u32 = 0;
/// State: walking to a search point.
pub const WALK: u32 = 1;
/// State: looking around at a search point.
pub const LOOK: u32 = 2;
/// State: chasing the actor.
pub const CHASE: u32 = 3;
const NAMES: [&str; 4] = ["Idle", "Walk", "Look", "Chase"];

const F_LOST: u64 = 1;
const F_STALLED: u64 = 2;
const F_ARRIVED: u64 = 4;
const F_GIVE_UP: u64 = 8;

/// Id of the actor.
pub const ACTOR: u32 = 7;
/// Kind of fact: "the actor was seen here".
const SEEN: u32 = 1;
const CRIME_TICK: u64 = 1;
const VISIBLE_UNTIL: u64 = 40;
const SPEED: i32 = 16;
const SIGHT_EVERY: u64 = 4;
const LOST_AT: u32 = 34;
const STALL_TICKS: u32 = 85;
const STALL_GAIN: i32 = 0x80;
const IGNORE_TICKS: u32 = 170;
/// 6 s at 17 ticks per second.
const RADIO_DELAY: u32 = 102;
const RADIO_COOLDOWN: u32 = 170;
const REPORT_EVERY: u32 = 255;
const FORGET_TICKS: u32 = 2040;
const TABLE_SIZE: usize = 8;
/// How many free officers a call brings.
pub const HELPERS: usize = 3;
const LOOK_SENT: u32 = 170;
const LOOK_AFTER_CHASE: u32 = 51;
const LOOK_LATER: u32 = 51;
const WALK_FIRST: u32 = 1020;
const WALK_LATER: u32 = 340;
const SEARCH_TOTAL: u32 = 1020;
const LAST_STEP: usize = 3;
const ARRIVE: i32 = 0x180;
const CLOSE: i32 = 0x100;
/// A loss counts toward giving up this long (15 s) ...
const LOST_WINDOW: u32 = 255;
/// ... and this many losses in a row give up.
const LOST_GIVE_UP: u32 = 3;
/// A held target is kept this long (5 s) against equal or lesser threats.
pub const SUSPECT_HOLD: u32 = 85;
/// Threat ranks (the fact's strength): fired a weapon < hit somebody < hit
/// an officer.
pub const THREAT_SHOT: u32 = 0;
/// See [`THREAT_SHOT`].
pub const THREAT_HIT: u32 = 1;
/// See [`THREAT_SHOT`].
pub const THREAT_POLICE: u32 = 2;
/// Guards closer than this (12 cells of 256, exact units) ...
pub const GUARD_ALARM_RANGE: i32 = 0xc00;
/// ... and less than this far up or down hear an alarm.
pub const GUARD_ALARM_HEIGHT: i32 = 0x200;

/// What happened, for the trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// An officer changed state.
    State {
        /// Tick.
        t: u64,
        /// Officer index.
        officer: u32,
        /// State left.
        from: u32,
        /// State entered.
        to: u32,
    },
    /// An officer started a call.
    RadioSent {
        /// Tick.
        t: u64,
        /// Officer index.
        officer: u32,
    },
    /// A call was delivered.
    Helpers {
        /// Tick.
        t: u64,
        /// Helpers chosen, nearest first.
        ids: [u32; HELPERS],
    },
    /// An officer lost the same target too often and leaves it alone.
    GaveUp {
        /// Tick.
        t: u64,
        /// Officer index.
        officer: u32,
    },
    /// The table forgot an id.
    Forgotten {
        /// Tick.
        t: u64,
        /// Id forgotten.
        id: u32,
    },
}

struct Search {
    centre: Pos,
    step: usize,
    target: Pos,
    walked: u32,
    searched: u32,
}

struct Officer {
    pos: Pos,
    sm: StateMachine,
    /// The one target this officer knows about (capacity 1).
    known: Knowledge,
    report: Interval,
    progress: Progress,
    ignore: Timers,
    /// Losses of one target in a row.
    lost: Streak,
    radio: Outbox,
    search: Option<Search>,
}

/// The search pattern of the reference behaviour: default numbers, coarse sine.
fn pattern() -> PointPattern {
    PointPattern {
        sine: Sine::Coarse,
        min: (0, 0),
        max: (32767, 32767),
        ..PointPattern::default()
    }
}

/// "The actor was seen at `pos` at `t`", by the officer itself (a shot).
fn seen(pos: Pos, t: u64) -> Fact {
    Fact {
        subject: ACTOR,
        kind: SEEN,
        pos,
        seen_at: Tick(t),
        strength: THREAT_SHOT,
        source: SOURCE_OWN,
        ..Fact::default()
    }
}

/// Learns `fact` as the officer's one target if it may take the place of the
/// held one ([`supersedes`]); the same target is refreshed, keeping its
/// greater threat. Returns whether the officer now has `fact`'s subject.
pub fn learn_target(known: &mut Knowledge, now: Tick, mut fact: Fact) -> bool {
    let held = known.iter().next().copied();
    match held {
        Some(h) if (h.subject, h.kind) == (fact.subject, fact.kind) => {
            fact.strength = fact.strength.max(h.strength);
        }
        _ if !supersedes(held.as_ref(), &fact, now, SUSPECT_HOLD) => return false,
        _ => {}
    }
    known.learn(now, fact);
    true
}

/// A lost target is chased again only when seen, not on a mere alarm, while the
/// loss is recent.
pub fn may_react(lost: &Streak, target: u32, now: Tick, visible: bool) -> bool {
    visible || !lost.recent(target, now, LOST_WINDOW)
}

/// The guards (`(id, pos)`) that hear an alarm raised at `at`: closer than
/// [`GUARD_ALARM_RANGE`] in the plane and less than [`GUARD_ALARM_HEIGHT`] up
/// or down. Their ids go to `out` in guard order.
pub fn alarmed_guards(at: Pos, guards: &[(u32, Pos)], out: &mut Vec<u32>) {
    let level: Vec<(u32, i32, i32)> = guards
        .iter()
        .filter(|(_, p)| (p[2] - at[2]).abs() < GUARD_ALARM_HEIGHT)
        .map(|&(id, p)| (id, p[0], p[1]))
        .collect();
    route(
        Route::Closer(GUARD_ALARM_RANGE.into()),
        (at[0], at[1]),
        &level,
        Metric::Euclid,
        1,
        out,
    );
}

/// What this officer last knew about the actor.
fn target(o: &Officer) -> Option<&Fact> {
    o.known.get(ACTOR, SEEN)
}

fn cheb(a: Pos, b: Pos) -> i32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

fn walk(from: Pos, to: Pos) -> Pos {
    let s = |a: i32, b: i32| a + (b - a).clamp(-SPEED, SPEED);
    [s(from[0], to[0]), s(from[1], to[1]), to[2]]
}

/// The actor runs along +x until `VISIBLE_UNTIL`, then stays.
fn actor_at(t: u64) -> Pos {
    [4000 + 8 * t.min(VISIBLE_UNTIL) as i32, 4000, 0]
}

/// The first scene: the actor hides at `VISIBLE_UNTIL` for good.
fn hides(t: u64) -> bool {
    t <= VISIBLE_UNTIL
}

/// The second scene: the actor shows himself again now and then.
fn peeks(t: u64) -> bool {
    t <= VISIBLE_UNTIL
        || [(100, 120), (200, 220), (300, 320), (450, 470)]
            .iter()
            .any(|&(a, b)| (a..=b).contains(&t))
}

fn officer(pos: Pos) -> Officer {
    let mut sm = StateMachine::new(4, IDLE).unwrap();
    sm.add_transition(Transition::new(CHASE, WALK, F_LOST))
        .unwrap();
    sm.add_transition(Transition::new(CHASE, WALK, F_STALLED))
        .unwrap();
    sm.add_transition(Transition::new(WALK, IDLE, F_GIVE_UP))
        .unwrap();
    sm.add_transition(Transition::new(WALK, LOOK, F_ARRIVED))
        .unwrap();
    Officer {
        pos,
        sm,
        known: Knowledge::new(1, Evict::Oldest).unwrap(),
        report: Interval::default(),
        progress: Progress::default(),
        ignore: Timers::new(1).unwrap(),
        lost: Streak::default(),
        // One call at a time: a second post is refused while one waits.
        radio: Outbox::new(1).unwrap(),
        search: None,
    }
}

/// Starts searching around `centre`: walk to step 0, look `look` there.
fn begin_search(o: &mut Officer, me: u32, centre: Pos, look: u32) {
    o.sm.set_timeout(LOOK, look, WALK).unwrap();
    o.search = Some(Search {
        centre,
        step: 0,
        target: points_around(me, 0, centre, &pattern()).unwrap(),
        walked: 0,
        searched: 0,
    });
}

/// Starts a call if the report is due and the radio accepts it.
fn report(o: &mut Officer, me: u32, at: Pos, t: u64, ev: &mut Vec<Event>) {
    let call = Message {
        kind: SEEN,
        subject: ACTOR,
        pos: at,
        seen_at: Tick(t),
        sender: me,
        // A radio call is lost when its sender is gone (the game calls
        // `Outbox::sender_gone`); nobody leaves in this scene.
        keep_if_sender_gone: 0,
        ..Message::default()
    };
    if o.report.due(Tick(t), REPORT_EVERY)
        && o.radio
            .post(Tick(t), call, RADIO_DELAY, RADIO_COOLDOWN)
            .is_ok()
    {
        o.report.mark(Tick(t));
        ev.push(Event::RadioSent { t, officer: me });
    }
}

/// Runs the first scene for ticks `1 ..= end` and returns what happened.
pub fn run_scene(end: u64) -> Vec<Event> {
    run(end, hides)
}

/// Runs the second scene (the actor shows himself again) for ticks `1 ..= end`.
pub fn run_lost_scene(end: u64) -> Vec<Event> {
    run(end, peeks)
}

/// Starts a chase of the actor seen at `actor` (witness or seen again).
fn begin_chase(o: &mut Officer, me: u32, actor: Pos, t: u64, ev: &mut Vec<Event>) {
    o.progress.start(cheb(o.pos, actor), Tick(t));
    o.search = None;
    let c = o.sm.set_state(CHASE, Tick(t)).unwrap();
    ev.push(Event::State {
        t,
        officer: me,
        from: c.from,
        to: c.to,
    });
}

fn run(end: u64, visible: fn(u64) -> bool) -> Vec<Event> {
    let mut ev = Vec::new();
    let mut table = Knowledge::new(TABLE_SIZE, Evict::Oldest).unwrap();
    let mut officers = [
        officer([3000, 4000, 0]),
        officer([6008, 4000, 0]),
        officer([4008, 3000, 0]),
        officer([4008, 6000, 0]),
    ];
    let mut picked = Vec::new();
    let mut calls = Vec::new();
    for t in 1..=end {
        let actor = actor_at(t);
        table.expire(Tick(t), FORGET_TICKS, |f| {
            ev.push(Event::Forgotten { t, id: f.subject });
            for o in officers.iter_mut() {
                o.known.remove_subject(f.subject);
            }
        });
        for i in 0..officers.len() {
            let me = i as u32;
            let sees = me == 0 && visible(t);
            let sight = (t + u64::from(me)).is_multiple_of(SIGHT_EVERY);
            let o = &mut officers[i];
            let mut flags = 0;
            if t == CRIME_TICK && sees && !o.ignore.active(ACTOR, Tick(t)) {
                // Witness: remember, report at once, chase.
                table.learn(Tick(t), seen(actor, t));
                learn_target(&mut o.known, Tick(t), seen(actor, t));
                report(o, me, actor, t, &mut ev);
                begin_chase(o, me, actor, t, &mut ev);
            } else if o.sm.state() != CHASE
                && sight
                && sees
                && target(o).is_some()
                && !o.ignore.active(ACTOR, Tick(t))
                && may_react(&o.lost, ACTOR, Tick(t), sees)
            {
                // Watching for the known target: seen again, chase again.
                table.learn(Tick(t), seen(actor, t));
                learn_target(&mut o.known, Tick(t), seen(actor, t));
                report(o, me, actor, t, &mut ev);
                begin_chase(o, me, actor, t, &mut ev);
            } else if o.sm.state() == CHASE {
                // "Lost" is the age of the own fact, checked only on sight
                // ticks; that equals a counter of missed sight ticks.
                let mut lost = false;
                if sight {
                    if sees {
                        o.known.learn(Tick(t), seen(actor, t));
                        table.learn(Tick(t), seen(actor, t));
                        report(o, me, actor, t, &mut ev);
                    }
                    lost = Tick(t).age(target(o).unwrap().seen_at) >= u64::from(LOST_AT);
                }
                let last = target(o).unwrap().pos;
                let d = cheb(o.pos, last);
                if lost {
                    flags |= F_LOST;
                } else if d >= CLOSE {
                    o.progress.update(d, Tick(t), STALL_GAIN);
                    if o.progress.stalled(Tick(t), STALL_TICKS) {
                        o.ignore.set(ACTOR, Tick(t), IGNORE_TICKS);
                        flags |= F_STALLED;
                    }
                } else {
                    o.progress.start(d, Tick(t));
                }
                o.pos = walk(o.pos, last);
            } else if let Some(s) = o.search.as_mut() {
                if s.step > 0 {
                    s.searched += 1;
                }
                if o.sm.state() == WALK {
                    s.walked += 1;
                    o.pos = walk(o.pos, s.target);
                    let limit = if s.step == 0 { WALK_FIRST } else { WALK_LATER };
                    if s.walked > limit || s.searched > SEARCH_TOTAL {
                        flags |= F_GIVE_UP;
                    } else if cheb(o.pos, s.target) <= ARRIVE {
                        flags |= F_ARRIVED;
                    }
                }
            }
            if let Some(c) = o.sm.update(Tick(t), flags) {
                ev.push(Event::State {
                    t,
                    officer: me,
                    from: c.from,
                    to: c.to,
                });
                match (c.from, c.to) {
                    // Lost or stalled: search around the last seen place. Lost
                    // too often in a row: leave him alone for a while.
                    (CHASE, WALK) => {
                        if o.lost.note(ACTOR, Tick(t), LOST_WINDOW) >= LOST_GIVE_UP {
                            o.lost.reset();
                            o.ignore.set(ACTOR, Tick(t), IGNORE_TICKS);
                            ev.push(Event::GaveUp { t, officer: me });
                        }
                        let centre = target(o).unwrap().pos;
                        begin_search(o, me, centre, LOOK_AFTER_CHASE);
                    }
                    (LOOK, WALK) => {
                        let s = o.search.as_mut().unwrap();
                        if s.step >= LAST_STEP || s.searched >= SEARCH_TOTAL {
                            o.search = None;
                            let back = o.sm.set_state(IDLE, Tick(t)).unwrap();
                            ev.push(Event::State {
                                t,
                                officer: me,
                                from: back.from,
                                to: back.to,
                            });
                        } else {
                            s.step += 1;
                            s.walked = 0;
                            s.target = points_around(me, s.step, s.centre, &pattern()).unwrap();
                            o.sm.set_timeout(LOOK, LOOK_LATER, WALK).unwrap();
                        }
                    }
                    (_, IDLE) => o.search = None,
                    _ => {}
                }
            }
            // The call goes out in the sender's own tick, to the nearest
            // officers free at that moment, measured from where the call was
            // made. The message is refreshed first, so they search where the
            // sender now thinks the actor is.
            officers[i].radio.due(Tick(t), &mut calls);
            for mut call in calls.drain(..) {
                let origin = (call.pos[0], call.pos[1]);
                if let Some(f) = target(&officers[i]) {
                    call.pos = f.pos;
                    call.seen_at = f.seen_at;
                }
                let free: Vec<(u32, i32, i32)> = officers
                    .iter()
                    .enumerate()
                    .filter(|(j, c)| *j != i && c.sm.state() == IDLE)
                    .map(|(j, c)| (j as u32, c.pos[0], c.pos[1]))
                    .collect();
                route(
                    Route::Nearest(HELPERS),
                    origin,
                    &free,
                    Metric::Euclid,
                    16,
                    &mut picked,
                );
                let mut ids = [u32::MAX; HELPERS];
                ids[..picked.len()].copy_from_slice(&picked);
                ev.push(Event::Helpers { t, ids });
                for &h in &picked {
                    let c = &mut officers[h as usize];
                    // Learning by radio does not refresh the shared table; a held
                    // target of its own is kept (`learn_target`), the call still
                    // sends the helper there.
                    learn_target(&mut c.known, Tick(t), call.to_fact(SOURCE_TOLD));
                    c.report.mark(Tick(t));
                    begin_search(c, h, call.pos, LOOK_SENT);
                    let ch = c.sm.set_state(WALK, Tick(t)).unwrap();
                    ev.push(Event::State {
                        t,
                        officer: h,
                        from: ch.from,
                        to: ch.to,
                    });
                }
            }
        }
    }
    ev
}

fn main() {
    for e in run_scene(2100).into_iter().chain(run_lost_scene(600)) {
        match e {
            Event::State {
                t,
                officer,
                from,
                to,
            } => println!(
                "t={t:>4}  officer {officer}: {} -> {}",
                NAMES[from as usize], NAMES[to as usize]
            ),
            Event::RadioSent { t, officer } => println!("t={t:>4}  officer {officer}: radio sent"),
            Event::Helpers { t, ids } => println!("t={t:>4}  radio delivered, helpers {ids:?}"),
            Event::GaveUp { t, officer } => println!("t={t:>4}  officer {officer}: gives up"),
            Event::Forgotten { t, id } => println!("t={t:>4}  table forgets {id}"),
        }
    }
}
