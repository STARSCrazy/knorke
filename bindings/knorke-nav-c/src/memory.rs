//! `sx_knowledge_*`, `sx_outbox_*`, `sx_route`, `sx_timers_*`, the value structs
//! (`sx_progress_*`, `sx_interval_*`, `sx_alertness_*`) and the geometry helpers
//! (`sx_sine`, `sx_points_around`, `sx_sweep_heading`): world memory of `knorke_ai::memory`,
//! see `knorke_nav.h` (since version 17); `sx_middle`, `sx_leash` and `sx_rendezvous_*` since
//! version 18.
//! Origin of the form: Sagax fab00c0, `crates/sagax-ffi/src/memory.rs`,
//! `crates/sagax-ffi/include/sagax.h` and `crates/sagax-abi/src/convert.rs`.
//!
//! Times are the host's `uint32_t` ticks. The core counts in [`Tick`] (64 bit) with
//! saturating ages; Sagax used wrapping 32-bit ages. Both agree as long as no time stamp
//! lies after the `now` of a call, which holds until the host's counter wraps after 2^32
//! ticks (header: "Time"). Stamps handed back to C are the ones the host gave, so they fit.

use std::ffi::c_void;

use knorke_ai::memory::{
    AlertConfig, Alertness, Evict, Fact, Go, Interval, Knowledge, KnowledgeTrace, LOOK_OFFSETS,
    Message, MessageTrace, Metric, Outbox, Pace, PointPattern, Progress, Refused, Rendezvous,
    Route, Sine, Timers, TimersTrace, focus_target, in_line_of_fire, leash, middle, pace,
    points_around, route_into, sine, sweep_heading,
};
use knorke_observe::{CallbackSink, NoopSink};
use knorke_types::Tick;

use crate::{ERROR_ARGUMENT, create, destroy, guard, guarded, slice_mut, slice_of, to_i32};

/// `SX_EVICT_OLDEST`.
pub const EVICT_OLDEST: u32 = 0;
/// `SX_EVICT_WEAKEST`.
pub const EVICT_WEAKEST: u32 = 1;
/// `SX_POSTED`.
pub const POSTED: i32 = 0;
/// `SX_REFUSED_FULL`.
pub const REFUSED_FULL: i32 = 1;
/// `SX_REFUSED_COOLDOWN`.
pub const REFUSED_COOLDOWN: i32 = 2;
/// `SX_ROUTE_NEAREST`.
pub const ROUTE_NEAREST: u32 = 0;
/// `SX_ROUTE_IN_RANGE`.
pub const ROUTE_IN_RANGE: u32 = 1;
/// `SX_ROUTE_ALL`.
pub const ROUTE_ALL: u32 = 2;
/// `SX_ROUTE_TO`.
pub const ROUTE_TO: u32 = 3;
/// `SX_ROUTE_CLOSER` (Knorke, version 17): like `IN_RANGE` with `<` instead of `<=`.
pub const ROUTE_CLOSER: u32 = 4;
/// `SX_METRIC_EUCLID`.
pub const METRIC_EUCLID: u32 = 0;
/// `SX_METRIC_MANHATTAN`.
pub const METRIC_MANHATTAN: u32 = 1;
/// `SX_METRIC_CHEBYSHEV`.
pub const METRIC_CHEBYSHEV: u32 = 2;
/// `SX_METRIC_HEX`.
pub const METRIC_HEX: u32 = 3;
/// `SX_SINE_FINE`.
pub const SINE_FINE: u32 = 0;
/// `SX_SINE_COARSE`.
pub const SINE_COARSE: u32 = 1;
/// Entries of `sx_point_pattern.offsets` and `.distances`.
pub const PATTERN_MAX: usize = 8;

/// `SX_KNOWLEDGE_TRACE_ADDED`.
pub const KNOWLEDGE_TRACE_ADDED: u32 = 1;
/// `SX_KNOWLEDGE_TRACE_UPDATED`.
pub const KNOWLEDGE_TRACE_UPDATED: u32 = 2;
/// `SX_KNOWLEDGE_TRACE_STALE`.
pub const KNOWLEDGE_TRACE_STALE: u32 = 3;
/// `SX_KNOWLEDGE_TRACE_EVICTED`.
pub const KNOWLEDGE_TRACE_EVICTED: u32 = 4;
/// `SX_KNOWLEDGE_TRACE_EXPIRED`.
pub const KNOWLEDGE_TRACE_EXPIRED: u32 = 5;
/// `SX_KNOWLEDGE_TRACE_REMOVED`.
pub const KNOWLEDGE_TRACE_REMOVED: u32 = 6;
/// `SX_MESSAGE_TRACE_POSTED`.
pub const MESSAGE_TRACE_POSTED: u32 = 1;
/// `SX_MESSAGE_TRACE_REFUSED`.
pub const MESSAGE_TRACE_REFUSED: u32 = 2;
/// `SX_MESSAGE_TRACE_QUEUED` (inbox; not in this subset).
pub const MESSAGE_TRACE_QUEUED: u32 = 3;
/// `SX_MESSAGE_TRACE_DROPPED`.
pub const MESSAGE_TRACE_DROPPED: u32 = 4;
/// `SX_MESSAGE_TRACE_DELIVERED`.
pub const MESSAGE_TRACE_DELIVERED: u32 = 5;
/// `SX_TIMERS_TRACE_STARTED`.
pub const TIMERS_TRACE_STARTED: u32 = 1;
/// `SX_TIMERS_TRACE_RENEWED`.
pub const TIMERS_TRACE_RENEWED: u32 = 2;
/// `SX_TIMERS_TRACE_REPLACED`.
pub const TIMERS_TRACE_REPLACED: u32 = 3;

/// A host time as a core tick.
fn tick(now: u32) -> Tick {
    Tick(u64::from(now))
}

/// A core tick back as a host time. Every stamp the core keeps came from a host time,
/// so it fits; the cast only drops bits that are 0.
fn stamp(t: Tick) -> u32 {
    t.0 as u32
}

// ---- the C structs ------------------------------------------------------------------

/// `sx_fact`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxFact {
    /// What the fact is about.
    pub subject: u32,
    /// The game's kind number.
    pub kind: u32,
    /// Where it was observed.
    pub pos: [i32; 3],
    /// When it was observed.
    pub seen_at: u32,
    /// Certainty or importance (`SX_EVICT_WEAKEST`).
    pub strength: u32,
    /// Free for the game.
    pub data: u32,
    /// `SX_SOURCE_*` or a number of the game.
    pub source: u8,
}

impl SxFact {
    fn core(&self) -> Fact {
        Fact {
            subject: self.subject,
            kind: self.kind,
            pos: self.pos,
            seen_at: tick(self.seen_at),
            strength: self.strength,
            data: self.data,
            source: self.source,
        }
    }

    /// The C form of a fact.
    pub fn of(f: &Fact) -> Self {
        Self {
            subject: f.subject,
            kind: f.kind,
            pos: f.pos,
            seen_at: stamp(f.seen_at),
            strength: f.strength,
            data: f.data,
            source: f.source,
        }
    }
}

/// `sx_message`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxMessage {
    /// Becomes the fact's kind.
    pub kind: u32,
    /// Becomes the fact's subject.
    pub subject: u32,
    /// Where the subject was.
    pub pos: [i32; 3],
    /// When the subject was observed.
    pub seen_at: u32,
    /// Free for the game.
    pub strength: u32,
    /// Free for the game.
    pub data: u32,
    /// The game's id of the sender.
    pub sender: u32,
    /// 1: `sx_outbox_sender_gone` keeps it.
    pub keep_if_sender_gone: u8,
}

impl SxMessage {
    fn core(&self) -> Message {
        Message {
            kind: self.kind,
            subject: self.subject,
            pos: self.pos,
            seen_at: tick(self.seen_at),
            strength: self.strength,
            data: self.data,
            sender: self.sender,
            keep_if_sender_gone: self.keep_if_sender_gone,
        }
    }

    /// The C form of a message.
    pub fn of(m: &Message) -> Self {
        Self {
            kind: m.kind,
            subject: m.subject,
            pos: m.pos,
            seen_at: stamp(m.seen_at),
            strength: m.strength,
            data: m.data,
            sender: m.sender,
            keep_if_sender_gone: m.keep_if_sender_gone,
        }
    }
}

/// `sx_nearby` (a candidate of `sx_route`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxNearby {
    /// The game's id.
    pub id: u32,
    /// Place, x.
    pub x: i32,
    /// Place, y.
    pub y: i32,
}

/// `sx_point_pattern`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxPointPattern {
    /// Heading between neighbouring agents (256 = full turn).
    pub heading_step: i32,
    /// Distance of step 0 from the centre.
    pub first_distance: i32,
    /// Used entries of `offsets` and `distances`, at most 8.
    pub count: u32,
    /// Turn of each later step.
    pub offsets: [i32; PATTERN_MAX],
    /// Distance of each later step.
    pub distances: [i32; PATTERN_MAX],
    /// `SX_SINE_*`.
    pub sine: u32,
    /// Smallest allowed x.
    pub min_x: i32,
    /// Smallest allowed y.
    pub min_y: i32,
    /// Largest allowed x.
    pub max_x: i32,
    /// Largest allowed y.
    pub max_y: i32,
}

impl SxPointPattern {
    /// The pattern over this struct's lists; `None` for more than 8 entries or an
    /// unknown sine.
    fn pattern(&self) -> Option<PointPattern<&[i32]>> {
        let n = usize::try_from(self.count)
            .ok()
            .filter(|&n| n <= PATTERN_MAX)?;
        Some(PointPattern {
            heading_step: self.heading_step,
            first_distance: self.first_distance,
            offsets: &self.offsets[..n],
            distances: &self.distances[..n],
            sine: sine_kind(self.sine)?,
            min: (self.min_x, self.min_y),
            max: (self.max_x, self.max_y),
        })
    }
}

/// `sx_progress`: whether a chase still gets closer. Start zeroed.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxProgress {
    /// Smallest value reached so far.
    pub best: i32,
    /// Time it was reached.
    pub since: u32,
    /// 0 until `sx_progress_start`.
    pub started: u8,
}

impl SxProgress {
    fn core(&self) -> Progress {
        Progress {
            best: self.best,
            since: tick(self.since),
            started: self.started,
        }
    }

    fn set(&mut self, p: &Progress) {
        *self = Self {
            best: p.best,
            since: stamp(p.since),
            started: p.started,
        };
    }
}

/// `sx_interval`: "every N ticks". Start zeroed (counts as due).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxInterval {
    /// When it was last marked.
    pub last: u32,
    /// 0 until the first mark.
    pub started: u8,
}

impl SxInterval {
    fn core(&self) -> Interval {
        Interval {
            last: tick(self.last),
            started: self.started,
        }
    }

    fn set(&mut self, i: &Interval) {
        *self = Self {
            last: stamp(i.last),
            started: i.started,
        };
    }
}

/// `sx_alertness`: a value with levels. Start zeroed.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxAlertness {
    /// Current value.
    pub value: u32,
    /// Time of the last decay.
    pub last: u32,
    /// Time of the last stimulus.
    pub last_stimulus: u32,
    /// Current level.
    pub level: u8,
}

impl SxAlertness {
    fn core(&self) -> Alertness {
        Alertness::from_parts(
            self.value,
            tick(self.last),
            tick(self.last_stimulus),
            self.level,
        )
    }

    fn set(&mut self, a: &Alertness) {
        let (value, last, last_stimulus, level) = a.parts();
        *self = Self {
            value,
            last: stamp(last),
            last_stimulus: stamp(last_stimulus),
            level,
        };
    }
}

/// `sx_alert_config`: the core's [`AlertConfig`], whose layout is the C one (Sagax's
/// fields, then `decay_every`, added in version 17).
pub type SxAlertConfig = AlertConfig;

/// `sx_knowledge_trace`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxKnowledgeTrace {
    /// `SX_KNOWLEDGE_TRACE_*`.
    pub kind: u32,
    /// The fact concerned.
    pub fact: SxFact,
}

impl SxKnowledgeTrace {
    /// The C record of a knowledge trace.
    pub fn of(event: KnowledgeTrace) -> Self {
        let (kind, f) = match event {
            KnowledgeTrace::Added(f) => (KNOWLEDGE_TRACE_ADDED, f),
            KnowledgeTrace::Updated(f) => (KNOWLEDGE_TRACE_UPDATED, f),
            KnowledgeTrace::Stale(f) => (KNOWLEDGE_TRACE_STALE, f),
            KnowledgeTrace::Evicted(f) => (KNOWLEDGE_TRACE_EVICTED, f),
            KnowledgeTrace::Expired(f) => (KNOWLEDGE_TRACE_EXPIRED, f),
            KnowledgeTrace::Removed(f) => (KNOWLEDGE_TRACE_REMOVED, f),
        };
        Self {
            kind,
            fact: SxFact::of(&f),
        }
    }
}

/// `sx_message_trace`: fields that do not apply to the kind are 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxMessageTrace {
    /// `SX_MESSAGE_TRACE_*`.
    pub kind: u32,
    /// The message concerned.
    pub msg: SxMessage,
    /// `POSTED`: when it becomes due; `QUEUED`: when it arrives.
    pub at: u32,
    /// `REFUSED`: `SX_REFUSED_*`.
    pub refused: u32,
}

impl SxMessageTrace {
    /// The C record of a message trace.
    pub fn of(event: MessageTrace) -> Self {
        let of = |kind, m: Message| Self {
            kind,
            msg: SxMessage::of(&m),
            ..Self::default()
        };
        match event {
            MessageTrace::Posted { msg, due_at } => Self {
                at: stamp(due_at),
                ..of(MESSAGE_TRACE_POSTED, msg)
            },
            MessageTrace::Refused { msg, why } => Self {
                refused: refused(why) as u32,
                ..of(MESSAGE_TRACE_REFUSED, msg)
            },
            MessageTrace::Queued { msg, arrive_at } => Self {
                at: stamp(arrive_at),
                ..of(MESSAGE_TRACE_QUEUED, msg)
            },
            MessageTrace::Dropped { msg } => of(MESSAGE_TRACE_DROPPED, msg),
            MessageTrace::Delivered { msg } => of(MESSAGE_TRACE_DELIVERED, msg),
        }
    }
}

/// `sx_timers_trace`: fields that do not apply to the kind are 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxTimersTrace {
    /// `SX_TIMERS_TRACE_*`.
    pub kind: u32,
    /// The id set.
    pub id: u32,
    /// Its ticks.
    pub duration: u32,
    /// `REPLACED`: the id that gave way.
    pub old: u32,
    /// `REPLACED`: the ticks it had left.
    pub old_left: u32,
}

impl SxTimersTrace {
    /// The C record of a timers trace.
    pub fn of(event: TimersTrace) -> Self {
        match event {
            TimersTrace::Started { id, duration } => Self {
                kind: TIMERS_TRACE_STARTED,
                id,
                duration,
                ..Self::default()
            },
            TimersTrace::Renewed { id, duration } => Self {
                kind: TIMERS_TRACE_RENEWED,
                id,
                duration,
                ..Self::default()
            },
            TimersTrace::Replaced {
                id,
                duration,
                old,
                old_left,
            } => Self {
                kind: TIMERS_TRACE_REPLACED,
                id,
                duration,
                old,
                old_left,
            },
        }
    }
}

/// `sx_knowledge_trace_fn`.
pub type KnowledgeTraceFn = unsafe extern "C" fn(*mut c_void, *const SxKnowledgeTrace);
/// `sx_message_trace_fn`.
pub type MessageTraceFn = unsafe extern "C" fn(*mut c_void, *const SxMessageTrace);
/// `sx_timers_trace_fn`.
pub type TimersTraceFn = unsafe extern "C" fn(*mut c_void, *const SxTimersTrace);

// ---- codes ----------------------------------------------------------------------------

fn evict(code: u32) -> Option<Evict> {
    match code {
        EVICT_OLDEST => Some(Evict::Oldest),
        EVICT_WEAKEST => Some(Evict::Weakest),
        _ => None,
    }
}

fn refused(why: Refused) -> i32 {
    match why {
        Refused::Full => REFUSED_FULL,
        Refused::Cooldown => REFUSED_COOLDOWN,
    }
}

fn metric(code: u32) -> Option<Metric> {
    match code {
        METRIC_EUCLID => Some(Metric::Euclid),
        METRIC_MANHATTAN => Some(Metric::Manhattan),
        METRIC_CHEBYSHEV => Some(Metric::Chebyshev),
        METRIC_HEX => Some(Metric::Hex),
        _ => None,
    }
}

fn route_rule(code: u32, arg: i64) -> Option<Route> {
    match code {
        ROUTE_NEAREST => usize::try_from(arg).ok().map(Route::Nearest),
        ROUTE_IN_RANGE => Some(Route::InRange(arg)),
        ROUTE_ALL => Some(Route::All),
        ROUTE_TO => u32::try_from(arg).ok().map(Route::To),
        ROUTE_CLOSER => Some(Route::Closer(arg)),
        _ => None,
    }
}

fn sine_kind(code: u32) -> Option<Sine> {
    match code {
        SINE_FINE => Some(Sine::Fine),
        SINE_COARSE => Some(Sine::Coarse),
        _ => None,
    }
}

// ---- helpers --------------------------------------------------------------------------

/// The handle or value struct behind `$p`, or `return SX_ERROR_ARGUMENT` for NULL.
macro_rules! get {
    ($p:expr) => {
        // SAFETY: NULL or a live handle / an initialised value struct that nothing else
        // uses during the call (contract points 1, 2, 6).
        match unsafe { $p.as_mut() } {
            Some(v) => v,
            None => return ERROR_ARGUMENT,
        }
    };
}

/// The input struct behind `$p`, or `return SX_ERROR_ARGUMENT` for NULL.
macro_rules! input {
    ($p:expr) => {
        // SAFETY: NULL or an initialised input struct (contract point 2).
        match unsafe { $p.as_ref() } {
            Some(v) => v,
            None => return ERROR_ARGUMENT,
        }
    };
}

/// Runs `$call` with `$sink` bound to a no-op sink, or to one that hands each record,
/// converted by `$of`, to the trace callback `$trace` (`Option<(fn, context)>`).
macro_rules! traced {
    ($trace:expr, $of:expr, |$sink:ident| $call:expr) => {
        match $trace {
            None => {
                let $sink = &mut NoopSink;
                $call
            }
            Some((f, context)) => {
                let $sink = &mut CallbackSink(|event| {
                    let record = $of(event);
                    // SAFETY: callback and context valid while set (contract point 5);
                    // the record lives through the call.
                    unsafe { f(context, &record) };
                });
                $call
            }
        }
    };
}

/// Writes `value` to `out` unless it is NULL.
///
/// # Safety
/// `out` is NULL or valid for writing one value (contract point 3).
unsafe fn put<T>(out: *mut T, value: T) {
    if !out.is_null() {
        // SAFETY: non-null and writable (caller); `write` drops nothing.
        unsafe { out.write(value) };
    }
}

// ---- knowledge ------------------------------------------------------------------------

/// `sx_knowledge`: the table and its trace.
pub struct SxKnowledge {
    knowledge: Knowledge,
    trace: Option<(KnowledgeTraceFn, *mut c_void)>,
}

/// `sx_knowledge_new`: NULL if `capacity` is 0 or `evict` is not `SX_EVICT_*`.
#[unsafe(no_mangle)]
pub extern "C" fn sx_knowledge_new(capacity: u32, evict: u32) -> *mut SxKnowledge {
    create(|| {
        let knowledge = Knowledge::new(capacity as usize, self::evict(evict)?).ok()?;
        Some(SxKnowledge {
            knowledge,
            trace: None,
        })
    })
}

/// `sx_knowledge_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_free(k: *mut SxKnowledge) {
    // SAFETY: NULL or from `sx_knowledge_new`, not used again (contract point 1).
    unsafe { destroy(k) }
}

/// `sx_knowledge_set_trace`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_set_trace(
    k: *mut SxKnowledge,
    trace: Option<KnowledgeTraceFn>,
    context: *mut c_void,
) -> i32 {
    get!(k).trace = trace.map(|f| (f, context));
    0
}

/// Writes a fact dropped to make room to `evicted`; 1 if there was one, else 0.
///
/// # Safety
/// `evicted` is NULL or writable (contract point 3).
unsafe fn evicted_to(gone: Option<Fact>, evicted: *mut SxFact) -> i32 {
    match gone {
        Some(gone) => {
            // SAFETY: NULL or writable (caller).
            unsafe { put(evicted, SxFact::of(&gone)) };
            1
        }
        None => 0,
    }
}

/// `sx_knowledge_learn`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_learn(
    k: *mut SxKnowledge,
    now: u32,
    fact: *const SxFact,
    evicted: *mut SxFact,
) -> i32 {
    let (k, fact) = (get!(k), input!(fact).core());
    let gone = guard(None, || {
        traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .learn_traced(tick(now), fact, sink))
    });
    // SAFETY: `evicted` NULL or writable (contract point 3).
    unsafe { evicted_to(gone, evicted) }
}

/// `sx_knowledge_merge`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_merge(
    k: *mut SxKnowledge,
    now: u32,
    fact: *const SxFact,
    evicted: *mut SxFact,
) -> i32 {
    let (k, fact) = (get!(k), input!(fact).core());
    let gone = guard(None, || {
        traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .merge_traced(tick(now), fact, sink))
    });
    // SAFETY: `evicted` NULL or writable (contract point 3).
    unsafe { evicted_to(gone, evicted) }
}

/// `sx_knowledge_learn_message`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_learn_message(
    k: *mut SxKnowledge,
    now: u32,
    msg: *const SxMessage,
    source: u8,
    evicted: *mut SxFact,
) -> i32 {
    let (k, msg) = (get!(k), input!(msg).core());
    let gone = guard(None, || {
        traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .learn_message_traced(tick(now), &msg, source, sink))
    });
    // SAFETY: `evicted` NULL or writable (contract point 3).
    unsafe { evicted_to(gone, evicted) }
}

/// `sx_knowledge_merge_message`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_merge_message(
    k: *mut SxKnowledge,
    now: u32,
    msg: *const SxMessage,
    source: u8,
    evicted: *mut SxFact,
) -> i32 {
    let (k, msg) = (get!(k), input!(msg).core());
    let gone = guard(None, || {
        traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .merge_message_traced(tick(now), &msg, source, sink))
    });
    // SAFETY: `evicted` NULL or writable (contract point 3).
    unsafe { evicted_to(gone, evicted) }
}

/// `sx_knowledge_touch`: 1, or 0 if unknown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_touch(
    k: *mut SxKnowledge,
    subject: u32,
    kind: u32,
    now: u32,
) -> i32 {
    i32::from(get!(k).knowledge.touch(subject, kind, tick(now)))
}

/// `sx_knowledge_set_pos`: 1, or 0 if unknown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_set_pos(
    k: *mut SxKnowledge,
    subject: u32,
    kind: u32,
    x: i32,
    y: i32,
    z: i32,
) -> i32 {
    i32::from(get!(k).knowledge.set_pos(subject, kind, [x, y, z]))
}

/// `sx_knowledge_set_data`: 1, or 0 if unknown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_set_data(
    k: *mut SxKnowledge,
    subject: u32,
    kind: u32,
    data: u32,
) -> i32 {
    i32::from(get!(k).knowledge.set_data(subject, kind, data))
}

/// `sx_knowledge_set_strength`: 1, or 0 if unknown.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_set_strength(
    k: *mut SxKnowledge,
    subject: u32,
    kind: u32,
    strength: u32,
) -> i32 {
    i32::from(get!(k).knowledge.set_strength(subject, kind, strength))
}

/// `sx_knowledge_remove`: 1 if it was there.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_remove(k: *mut SxKnowledge, subject: u32, kind: u32) -> i32 {
    let k = get!(k);
    guarded(|| {
        i32::from(traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .remove_traced(subject, kind, sink)))
    })
}

/// `sx_knowledge_remove_subject`: how many were removed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_remove_subject(k: *mut SxKnowledge, subject: u32) -> i32 {
    let k = get!(k);
    guarded(|| {
        to_i32(traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .remove_subject_traced(subject, sink)))
    })
}

/// `sx_knowledge_get`: 1, or 0 if there is no such fact.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_get(
    k: *mut SxKnowledge,
    subject: u32,
    kind: u32,
    out: *mut SxFact,
) -> i32 {
    let k = get!(k);
    if out.is_null() {
        return ERROR_ARGUMENT;
    }
    match k.knowledge.get(subject, kind) {
        Some(f) => {
            // SAFETY: non-null and writable (contract point 3).
            unsafe { put(out, SxFact::of(f)) };
            1
        }
        None => 0,
    }
}

/// `sx_knowledge_count`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_count(k: *mut SxKnowledge) -> i32 {
    to_i32(get!(k).knowledge.len())
}

/// `sx_knowledge_at`: 1, or 0 if there is no fact in slot `index`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_at(k: *mut SxKnowledge, index: u32, out: *mut SxFact) -> i32 {
    let k = get!(k);
    if out.is_null() {
        return ERROR_ARGUMENT;
    }
    match k.knowledge.iter().nth(index as usize) {
        Some(f) => {
            // SAFETY: non-null and writable (contract point 3).
            unsafe { put(out, SxFact::of(f)) };
            1
        }
        None => 0,
    }
}

/// A `removed` callback for the expire calls: the first `cap` facts go to `removed`
/// (NULL: none), `n` counts all.
///
/// # Safety
/// `removed` is NULL or has room for `cap` facts (contract point 4).
unsafe fn collect(removed: *mut SxFact, cap: u32, n: &mut usize) -> impl FnMut(Fact) + '_ {
    move |fact| {
        if !removed.is_null() && *n < cap as usize {
            // SAFETY: within the `cap` facts of `removed` (caller).
            unsafe { removed.add(*n).write(SxFact::of(&fact)) };
        }
        *n += 1;
    }
}

/// `sx_knowledge_expire`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_expire(
    k: *mut SxKnowledge,
    now: u32,
    max_age: u32,
    removed: *mut SxFact,
    cap: u32,
) -> i32 {
    let k = get!(k);
    guarded(|| {
        let mut n = 0;
        // SAFETY: `removed` NULL or room for `cap` facts (contract point 4).
        let gone = unsafe { collect(removed, cap, &mut n) };
        traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .expire_traced(tick(now), max_age, gone, sink));
        to_i32(n)
    })
}

/// `sx_knowledge_expire_kind`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_expire_kind(
    k: *mut SxKnowledge,
    now: u32,
    kind: u32,
    max_age: u32,
    removed: *mut SxFact,
    cap: u32,
) -> i32 {
    let k = get!(k);
    guarded(|| {
        let mut n = 0;
        // SAFETY: `removed` NULL or room for `cap` facts (contract point 4).
        let gone = unsafe { collect(removed, cap, &mut n) };
        traced!(k.trace, SxKnowledgeTrace::of, |sink| k
            .knowledge
            .expire_kind_traced(tick(now), kind, max_age, gone, sink));
        to_i32(n)
    })
}

/// `sx_knowledge_clear`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_knowledge_clear(k: *mut SxKnowledge) -> i32 {
    get!(k).knowledge.clear();
    0
}

// ---- outbox ---------------------------------------------------------------------------

/// `sx_outbox`: the outbox, a buffer for due messages (reserved for the whole
/// capacity) and the trace.
pub struct SxOutbox {
    outbox: Outbox,
    due: Vec<Message>,
    trace: Option<(MessageTraceFn, *mut c_void)>,
}

/// `sx_outbox_new`: NULL if `capacity` is 0.
#[unsafe(no_mangle)]
pub extern "C" fn sx_outbox_new(capacity: u32) -> *mut SxOutbox {
    create(|| {
        let outbox = Outbox::new(capacity as usize).ok()?;
        Some(SxOutbox {
            outbox,
            due: Vec::with_capacity(capacity as usize),
            trace: None,
        })
    })
}

/// `sx_outbox_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_free(o: *mut SxOutbox) {
    // SAFETY: NULL or from `sx_outbox_new`, not used again (contract point 1).
    unsafe { destroy(o) }
}

/// `sx_outbox_set_trace`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_set_trace(
    o: *mut SxOutbox,
    trace: Option<MessageTraceFn>,
    context: *mut c_void,
) -> i32 {
    get!(o).trace = trace.map(|f| (f, context));
    0
}

/// `sx_outbox_post`: `SX_POSTED`, `SX_REFUSED_FULL` or `SX_REFUSED_COOLDOWN`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_post(
    o: *mut SxOutbox,
    now: u32,
    msg: *const SxMessage,
    delay: u32,
    cooldown: u32,
) -> i32 {
    let (o, msg) = (get!(o), input!(msg).core());
    guarded(|| {
        let posted = traced!(o.trace, SxMessageTrace::of, |sink| o.outbox.post_traced(
            tick(now),
            msg,
            delay,
            cooldown,
            sink
        ));
        posted.map_or_else(refused, |()| POSTED)
    })
}

/// `sx_outbox_due`: moves at most `cap` due messages to `out`; returns how many.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_due(
    o: *mut SxOutbox,
    now: u32,
    out: *mut SxMessage,
    cap: u32,
) -> i32 {
    let o = get!(o);
    if out.is_null() && cap > 0 {
        return ERROR_ARGUMENT;
    }
    guarded(|| {
        o.due.clear();
        let (outbox, due) = (&mut o.outbox, &mut o.due);
        traced!(o.trace, SxMessageTrace::of, |sink| outbox.due_max_traced(
            tick(now),
            cap as usize,
            due,
            sink
        ));
        for (i, m) in o.due.iter().enumerate() {
            // SAFETY: at most `cap` messages, room for them (contract point 4).
            unsafe { out.add(i).write(SxMessage::of(m)) };
        }
        to_i32(o.due.len())
    })
}

/// `sx_outbox_sender_gone`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_sender_gone(o: *mut SxOutbox) -> i32 {
    let o = get!(o);
    guarded(|| {
        traced!(o.trace, SxMessageTrace::of, |sink| o
            .outbox
            .sender_gone_traced(sink));
        0
    })
}

/// `sx_outbox_pending`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_pending(o: *mut SxOutbox) -> i32 {
    to_i32(get!(o).outbox.pending())
}

/// `sx_outbox_clear`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_outbox_clear(o: *mut SxOutbox) -> i32 {
    get!(o).outbox.clear();
    0
}

// ---- route ----------------------------------------------------------------------------

/// `sx_route`: the ids of the recipients go to `out` (room for `n`); returns how many.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_route(
    rule: u32,
    arg: i64,
    ox: i32,
    oy: i32,
    candidates: *const SxNearby,
    n: u32,
    metric: u32,
    divisor: i32,
    out: *mut u32,
) -> i32 {
    if n > 0 && (candidates.is_null() || out.is_null()) {
        return ERROR_ARGUMENT;
    }
    let (Some(metric), Some(rule)) = (self::metric(metric), route_rule(rule, arg)) else {
        return ERROR_ARGUMENT;
    };
    // SAFETY: `n` candidates and room for `n` ids, not overlapping (contract points 4, 6).
    let (given, out) = unsafe { (slice_of(candidates, n as usize), slice_mut(out, n as usize)) };
    guarded(|| {
        to_i32(route_into(
            rule,
            (ox, oy),
            given,
            |c| (c.id, c.x, c.y),
            metric,
            divisor,
            out,
        ))
    })
}

// ---- timers ---------------------------------------------------------------------------

/// `sx_timers`: the timers and their trace.
pub struct SxTimers {
    timers: Timers,
    trace: Option<(TimersTraceFn, *mut c_void)>,
}

/// `sx_timers_new`: NULL if `capacity` is 0.
#[unsafe(no_mangle)]
pub extern "C" fn sx_timers_new(capacity: u32) -> *mut SxTimers {
    create(|| {
        let timers = Timers::new(capacity as usize).ok()?;
        Some(SxTimers {
            timers,
            trace: None,
        })
    })
}

/// `sx_timers_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_free(t: *mut SxTimers) {
    // SAFETY: NULL or from `sx_timers_new`, not used again (contract point 1).
    unsafe { destroy(t) }
}

/// `sx_timers_set_trace`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_set_trace(
    t: *mut SxTimers,
    trace: Option<TimersTraceFn>,
    context: *mut c_void,
) -> i32 {
    get!(t).trace = trace.map(|f| (f, context));
    0
}

/// `sx_timers_set`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_set(t: *mut SxTimers, id: u32, now: u32, duration: u32) -> i32 {
    let t = get!(t);
    guarded(|| {
        traced!(t.trace, SxTimersTrace::of, |sink| t.timers.set_traced(
            id,
            tick(now),
            duration,
            sink
        ));
        0
    })
}

/// `sx_timers_active`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_active(t: *mut SxTimers, id: u32, now: u32) -> i32 {
    i32::from(get!(t).timers.active(id, tick(now)))
}

/// `sx_timers_left`: ticks left (0 if none), or `SX_ERROR_ARGUMENT`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_left(t: *mut SxTimers, id: u32, now: u32) -> i64 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    match unsafe { t.as_mut() } {
        Some(t) => i64::from(t.timers.left(id, tick(now))),
        None => i64::from(ERROR_ARGUMENT),
    }
}

/// `sx_timers_remove`: 1 if it was there.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_remove(t: *mut SxTimers, id: u32) -> i32 {
    i32::from(get!(t).timers.remove(id))
}

/// `sx_timers_count`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_count(t: *mut SxTimers) -> i32 {
    to_i32(get!(t).timers.len())
}

/// `sx_timers_clear`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_timers_clear(t: *mut SxTimers) -> i32 {
    get!(t).timers.clear();
    0
}

// ---- progress, interval, alertness -----------------------------------------------------

/// `sx_progress_start`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_progress_start(p: *mut SxProgress, value: i32, now: u32) -> i32 {
    let p = get!(p);
    let mut core = p.core();
    core.start(value, tick(now));
    p.set(&core);
    0
}

/// `sx_progress_update`: 1 if it counts as progress.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_progress_update(
    p: *mut SxProgress,
    value: i32,
    now: u32,
    min_gain: i32,
) -> i32 {
    let p = get!(p);
    let mut core = p.core();
    let gained = core.update(value, tick(now), min_gain);
    p.set(&core);
    i32::from(gained)
}

/// `sx_progress_stalled`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_progress_stalled(p: *mut SxProgress, now: u32, limit: u32) -> i32 {
    i32::from(get!(p).core().stalled(tick(now), limit))
}

/// `sx_progress_reset`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_progress_reset(p: *mut SxProgress) -> i32 {
    *get!(p) = SxProgress::default();
    0
}

/// `sx_interval_due`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_interval_due(i: *mut SxInterval, now: u32, every: u32) -> i32 {
    i32::from(get!(i).core().due(tick(now), every))
}

/// `sx_interval_mark`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_interval_mark(i: *mut SxInterval, now: u32) -> i32 {
    let i = get!(i);
    let mut core = i.core();
    core.mark(tick(now));
    i.set(&core);
    0
}

/// `sx_interval_reset`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_interval_reset(i: *mut SxInterval) -> i32 {
    *get!(i) = SxInterval::default();
    0
}

/// `sx_alertness_stimulus`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_alertness_stimulus(
    a: *mut SxAlertness,
    amount: u32,
    now: u32,
    cfg: *const SxAlertConfig,
) -> i32 {
    let (a, cfg) = (get!(a), input!(cfg));
    let mut core = a.core();
    core.stimulus(amount, tick(now), cfg);
    a.set(&core);
    0
}

/// `sx_alertness_update`: 1 if the level changed (old and new to `levels`, NULL or
/// room for 2), else 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_alertness_update(
    a: *mut SxAlertness,
    now: u32,
    cfg: *const SxAlertConfig,
    levels: *mut i32,
) -> i32 {
    let (a, cfg) = (get!(a), input!(cfg));
    let mut core = a.core();
    let changed = core.update(tick(now), cfg);
    a.set(&core);
    match changed {
        Some((from, to)) => {
            if !levels.is_null() {
                // SAFETY: room for 2 integers (contract point 4).
                unsafe {
                    levels.write(i32::from(from));
                    levels.add(1).write(i32::from(to));
                }
            }
            1
        }
        None => 0,
    }
}

/// `sx_alertness_value`: the value, or `SX_ERROR_ARGUMENT`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_alertness_value(a: *const SxAlertness) -> i64 {
    // SAFETY: NULL or an initialised value struct (contract point 2).
    match unsafe { a.as_ref() } {
        Some(a) => i64::from(a.value),
        None => i64::from(ERROR_ARGUMENT),
    }
}

/// `sx_alertness_level`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_alertness_level(a: *mut SxAlertness) -> i32 {
    i32::from(get!(a).level)
}

// ---- geometry -------------------------------------------------------------------------

/// `sx_sine`: an unknown `kind` counts as `SX_SINE_FINE`.
#[unsafe(no_mangle)]
pub extern "C" fn sx_sine(heading: i32, kind: u32) -> i32 {
    sine(heading, sine_kind(kind).unwrap_or(Sine::Fine))
}

/// `sx_points_around`: 1 and the point in `out` (3 integers), 0 past the last step.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_points_around(
    agent: u32,
    step: u32,
    cx: i32,
    cy: i32,
    cz: i32,
    pattern: *const SxPointPattern,
    out: *mut i32,
) -> i32 {
    if out.is_null() {
        return ERROR_ARGUMENT;
    }
    let centre = [cx, cy, cz];
    // SAFETY: NULL or an initialised pattern (contract point 2).
    let point = match unsafe { pattern.as_ref() } {
        None => points_around(agent, step as usize, centre, &PointPattern::STANDARD),
        Some(p) => match p.pattern() {
            Some(p) => points_around(agent, step as usize, centre, &p),
            None => return ERROR_ARGUMENT,
        },
    };
    match point {
        Some(pos) => {
            // SAFETY: room for 3 integers (contract point 4).
            unsafe { slice_mut(out, 3) }.copy_from_slice(&pos);
            1
        }
        None => 0,
    }
}

/// `sx_sweep_heading`: `offsets` NULL means the default look-around.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_sweep_heading(
    base: i32,
    elapsed: u32,
    step_ticks: u32,
    offsets: *const i32,
    count: u32,
) -> i32 {
    let offsets = if offsets.is_null() {
        &LOOK_OFFSETS[..]
    } else {
        // SAFETY: `count` integers (contract point 4).
        unsafe { slice_of(offsets, count as usize) }
    };
    sweep_heading(base, u64::from(elapsed), step_ticks, offsets)
}

/// `sx_middle` (version 18): the mean of `n` places (3 integers each) into `out`; 1, or 0
/// for `n == 0` (`out` untouched).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_middle(places: *const i32, n: u32, out: *mut i32) -> i32 {
    let Some(count) = (n as usize).checked_mul(3) else {
        return ERROR_ARGUMENT;
    };
    if out.is_null() || (count > 0 && places.is_null()) {
        return ERROR_ARGUMENT;
    }
    // SAFETY: `n` places of 3 integers (contract point 4).
    let places = unsafe { slice_of(places, count) };
    match middle(places.as_chunks::<3>().0.iter().copied()) {
        Some(m) => {
            // SAFETY: room for 3 integers (contract point 4).
            unsafe { slice_mut(out, 3) }.copy_from_slice(&m);
            1
        }
        None => 0,
    }
}

/// `sx_leash` (version 18): how far `x, y` is from the anchor in percent of a leash of
/// `length`; `SX_ERROR_ARGUMENT` for an unknown metric.
#[unsafe(no_mangle)]
pub extern "C" fn sx_leash(ax: i32, ay: i32, x: i32, y: i32, length: u32, metric_code: u32) -> i32 {
    match metric(metric_code) {
        Some(m) => leash(m, [ax, ay, 0], [x, y, 0], length),
        None => ERROR_ARGUMENT,
    }
}

/// `sx_line_of_fire` (version 19): the index of the first of `n` places (3 integers each)
/// within `margin` of the line from `fx, fy` to `tx, ty` (extended by `beyond_percent`),
/// or -1 if none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_line_of_fire(
    fx: i32,
    fy: i32,
    tx: i32,
    ty: i32,
    places: *const i32,
    n: u32,
    margin: u32,
    beyond_percent: u32,
) -> i32 {
    let Some(count) = (n as usize).checked_mul(3) else {
        return ERROR_ARGUMENT;
    };
    if count > 0 && places.is_null() {
        return ERROR_ARGUMENT;
    }
    // SAFETY: `n` places of 3 integers (contract point 4).
    let places = unsafe { slice_of(places, count) };
    let others = places.as_chunks::<3>().0.iter().copied();
    match in_line_of_fire([fx, fy, 0], [tx, ty, 0], others, margin, beyond_percent) {
        Some(i) => to_i32(i),
        None => -1,
    }
}

/// `sx_focus` (version 19): the common target among `n` candidates (`ids[k]` at
/// `places[3k..]`): `current` while it is one, else the nearest to `ax, ay`. 0 for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_focus(
    ax: i32,
    ay: i32,
    ids: *const u32,
    places: *const i32,
    n: u32,
    current: u32,
    metric_code: u32,
) -> u32 {
    let Some(m) = metric(metric_code) else {
        return 0;
    };
    let Some(count) = (n as usize).checked_mul(3) else {
        return 0;
    };
    if n > 0 && (ids.is_null() || places.is_null()) {
        return 0;
    }
    // SAFETY: `n` ids and `n` places of 3 integers (contract point 4).
    let (ids, places) = unsafe { (slice_of(ids, n as usize), slice_of(places, count)) };
    let candidates = ids
        .iter()
        .copied()
        .zip(places.as_chunks::<3>().0.iter().copied());
    let current = (current != 0).then_some(current);
    focus_target(
        [ax, ay, 0],
        candidates.filter(|(id, _)| *id != 0),
        current,
        m,
    )
    .unwrap_or(0)
}

/// `sx_pace` (version 20): the pace of each of `n` members (places of 3 integers) toward
/// `gx, gy`, written to `out` (`SX_PACE_*`); returns how many do not advance, or
/// `SX_ERROR_ARGUMENT`. At most 64 members.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_pace(
    gx: i32,
    gy: i32,
    places: *const i32,
    n: u32,
    spread: u32,
    metric_code: u32,
    out: *mut u8,
) -> i32 {
    const MAX: usize = 64;
    let Some(m) = metric(metric_code) else {
        return ERROR_ARGUMENT;
    };
    let n = n as usize;
    if n > MAX || (n > 0 && (places.is_null() || out.is_null())) {
        return ERROR_ARGUMENT;
    }
    // SAFETY: `n` places of 3 integers and room for `n` bytes (contract point 4).
    let (places, out) = unsafe { (slice_of(places, n * 3), slice_mut(out, n)) };
    let members = places.as_chunks::<3>().0;
    let mut paces = [Pace::Advance; MAX];
    let held = pace(m, [gx, gy, 0], members, spread, &mut paces[..n]);
    for (o, p) in out.iter_mut().zip(paces) {
        *o = p as u8;
    }
    to_i32(held)
}

/// `sx_rendezvous` (version 18): a meeting point with a time limit. Start zeroed or with
/// `sx_rendezvous_begin`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxRendezvous {
    /// Members still expected (bit n = member n).
    pub expected: u64,
    /// Expected members that have arrived.
    pub arrived: u64,
    /// Time of the first arrival, valid if `has_first` is 1.
    pub first: u32,
    /// Longest wait after the first arrival.
    pub max_wait: u32,
    /// 1 once someone arrived.
    pub has_first: u8,
    /// 0 waiting, else `SX_GO_*`.
    pub went: u8,
}

impl SxRendezvous {
    fn core(&self) -> Rendezvous {
        Rendezvous {
            expected: self.expected,
            arrived: self.arrived,
            first: tick(self.first),
            max_wait: self.max_wait,
            has_first: self.has_first,
            went: self.went,
        }
    }

    fn set(&mut self, r: &Rendezvous) {
        *self = Self {
            expected: r.expected,
            arrived: r.arrived,
            first: stamp(r.first),
            max_wait: r.max_wait,
            has_first: r.has_first,
            went: r.went,
        };
    }
}

/// `SX_GO_ALL_ARRIVED`: every member still expected has arrived.
pub const GO_ALL_ARRIVED: i32 = 1;
/// `SX_GO_TIMED_OUT`: the wait after the first arrival ran out.
pub const GO_TIMED_OUT: i32 = 2;

/// `sx_rendezvous_begin` (version 18): `members` are expected, none has arrived.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_rendezvous_begin(
    r: *mut SxRendezvous,
    members: u64,
    max_wait: u32,
) -> i32 {
    let r = get!(r);
    let mut core = Rendezvous::default();
    core.begin(members, max_wait);
    r.set(&core);
    0
}

/// `sx_rendezvous_arrive` (version 18): 1 if `member` was expected, else 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_rendezvous_arrive(r: *mut SxRendezvous, member: u32, now: u32) -> i32 {
    let r = get!(r);
    let mut core = r.core();
    let counted = core.arrive(member, tick(now));
    r.set(&core);
    i32::from(counted)
}

/// `sx_rendezvous_leave` (version 18): nobody waits for `member` any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_rendezvous_leave(r: *mut SxRendezvous, member: u32) -> i32 {
    let r = get!(r);
    let mut core = r.core();
    core.leave(member);
    r.set(&core);
    0
}

/// `sx_rendezvous_check` (version 18): 0 while waiting, else `SX_GO_*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_rendezvous_check(r: *mut SxRendezvous, now: u32) -> i32 {
    let r = get!(r);
    let mut core = r.core();
    let go = core.check(tick(now));
    r.set(&core);
    match go {
        None => 0,
        Some(Go::AllArrived) => GO_ALL_ARRIVED,
        Some(Go::TimedOut) => GO_TIMED_OUT,
    }
}
