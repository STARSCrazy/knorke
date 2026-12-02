//! `sx_decider_*`: utility decisions, see `knorke_nav.h`.
//! Origin: Sagax fab00c0, `crates/sagax-ffi/src/decide.rs` and `crates/sagax-abi/src/convert.rs`.
//! Version 18 adds `sx_decider_add_weighted` and `sx_decider_set_combine` (as Sagax 5, plus the
//! group applies), `sx_decider_last` and the `CHANGED` trace record (Knorke).

use std::ffi::c_void;

use knorke_ai::{
    Apply, Candidate, Choice, Combine, Consideration, Curve, DecideTrace, Decider, Decision, Pick,
};
use knorke_observe::{CallbackSink, NoopSink};
use knorke_types::Seed;

use crate::{ERROR_ARGUMENT, count_of, create, destroy, guarded, slice_mut, slice_of, to_i32};

/// `SX_ONE`: 1.0 in the fixed point of factors, weights and bonuses.
pub const ONE: u32 = knorke_ai::ONE;
/// `SX_DECIDE_TRACE_FACTOR`: a consideration of a candidate read an input.
pub const DECIDE_TRACE_FACTOR: u32 = 1;
/// `SX_DECIDE_TRACE_SCORED`: a candidate's score.
pub const DECIDE_TRACE_SCORED: u32 = 2;
/// `SX_DECIDE_TRACE_CHOSEN`: the winner.
pub const DECIDE_TRACE_CHOSEN: u32 = 3;
/// `SX_DECIDE_TRACE_RANKED`: mixed ranks, only this rank takes part.
pub const DECIDE_TRACE_RANKED: u32 = 4;
/// `SX_DECIDE_TRACE_CHANGED` (version 18): the action before ends; sent only after
/// `sx_decider_set_trace_changes(decider, 1)`.
pub const DECIDE_TRACE_CHANGED: u32 = 5;
/// `SX_ALL_OPTIONS`: `sx_decider_set_combine` for every option.
pub const ALL_OPTIONS: u32 = u32::MAX;
/// `SX_COMBINE_FOLLOW`: the option follows the decider's combine again.
pub const COMBINE_FOLLOW: u32 = u32::MAX;

/// `sx_consideration`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxConsideration {
    /// Index into the candidate's row of inputs.
    pub input: u32,
    /// `SX_CURVE_*`.
    pub curve: u32,
    /// Lower end.
    pub min: i32,
    /// Upper end.
    pub max: i32,
}

/// `sx_candidate`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxCandidate {
    /// Option number from `sx_decider_add_option`.
    pub option: u32,
    /// The game's own number, carried along.
    pub target: u32,
}

impl SxCandidate {
    fn core(self) -> Candidate {
        Candidate::new(self.option, self.target)
    }

    fn of(c: Candidate) -> Self {
        Self {
            option: c.option,
            target: c.target,
        }
    }
}

/// `sx_choice`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxChoice {
    /// Index of the chosen candidate, -1 for none.
    pub candidate: i32,
    /// Its score.
    pub score: u32,
}

/// `sx_decide_trace`: fields that do not apply to the kind are 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxDecideTrace {
    /// `SX_DECIDE_TRACE_*`.
    pub kind: u32,
    /// `FACTOR`, `SCORED`, `CHOSEN`: index of the candidate.
    pub candidate: i32,
    /// `FACTOR`: index of the consideration within its option.
    pub consideration: i32,
    /// `FACTOR`: the raw input.
    pub input: i32,
    /// `FACTOR`: the factor after its pull.
    pub value: u32,
    /// `SCORED`, `CHOSEN`: the score.
    pub score: u32,
    /// `SCORED`: the factors put together, before the weight.
    pub product: u32,
    /// `RANKED`: the rank that takes part.
    pub rank: u32,
    /// `SCORED`: 1 if a cooldown forced the score to 0.
    pub cooled: u8,
    /// `CHANGED`: `SX_CHANGE_*` (version 18; appended, as are the fields below).
    pub change: u8,
    /// `CHANGED`: always 1 (the action that ends is in `previous`).
    pub has_previous: u8,
    /// `CHANGED`: index of the runner-up of the winner's rank, -1 for none.
    pub second: i32,
    /// `CHANGED`: its score.
    pub second_score: u32,
    /// `CHANGED`: the action that ends.
    pub previous: SxCandidate,
}

impl SxDecideTrace {
    /// The C record of a decision trace.
    pub fn of(event: DecideTrace) -> Self {
        let of = |kind, candidate| Self {
            kind,
            candidate: to_i32(candidate),
            ..Self::default()
        };
        match event {
            DecideTrace::Factor {
                candidate,
                consideration,
                input,
                value,
            } => Self {
                consideration: to_i32(consideration),
                input,
                value,
                ..of(DECIDE_TRACE_FACTOR, candidate)
            },
            DecideTrace::Scored {
                candidate,
                product,
                score,
                cooled,
            } => Self {
                product,
                score,
                cooled: u8::from(cooled),
                ..of(DECIDE_TRACE_SCORED, candidate)
            },
            DecideTrace::Ranked { rank } => Self {
                rank,
                ..of(DECIDE_TRACE_RANKED, 0)
            },
            DecideTrace::Chosen { candidate, score } => Self {
                score,
                ..of(DECIDE_TRACE_CHOSEN, candidate)
            },
            DecideTrace::Changed {
                change,
                previous,
                chosen,
                runner_up,
                rank,
            } => {
                let (second, second_score) = second_of(runner_up);
                Self {
                    candidate: chosen.map_or(-1, to_i32),
                    rank,
                    change: change.to_u32() as u8,
                    has_previous: 1,
                    second,
                    second_score,
                    previous: SxCandidate::of(previous),
                    ..of(DECIDE_TRACE_CHANGED, 0)
                }
            }
        }
    }
}

/// `sx_decision` (version 18): what the last `sx_decider_decide` on a handle found.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SxDecision {
    /// `SX_CHANGE_*`: how the choice relates to the action before.
    pub change: u32,
    /// Index of the chosen candidate, -1 for none.
    pub candidate: i32,
    /// Its score.
    pub score: u32,
    /// Index of the runner-up of the winner's rank, -1 for none.
    pub second: i32,
    /// Its score.
    pub second_score: u32,
    /// Rank of the chosen option (0 without a choice).
    pub rank: u32,
    /// The action before (`sx_decider_set_current`), valid if `has_previous` is 1.
    pub previous: SxCandidate,
    /// 1 if an action before was set.
    pub has_previous: u8,
}

impl SxDecision {
    fn of(d: &Decision) -> Self {
        let (second, second_score) = second_of(d.runner_up);
        Self {
            change: d.change.to_u32(),
            candidate: d.choice.map_or(-1, |c| to_i32(c.candidate)),
            score: d.choice.map_or(0, |c| c.score),
            second,
            second_score,
            rank: d.rank,
            previous: d.previous.map_or(SxCandidate::default(), SxCandidate::of),
            has_previous: u8::from(d.previous.is_some()),
        }
    }
}

/// Index and score of a runner-up, `(-1, 0)` for none.
fn second_of(runner_up: Option<Choice>) -> (i32, u32) {
    runner_up.map_or((-1, 0), |c| (to_i32(c.candidate), c.score))
}

/// `sx_decide_trace_fn`.
pub type DecideTraceFn = unsafe extern "C" fn(*mut c_void, *const SxDecideTrace);

/// `sx_decider`: the decider and the buffers a decision reuses.
pub struct SxDecider {
    decider: Decider,
    candidates: Vec<Candidate>,
    scores: Vec<u32>,
    trace: Option<(DecideTraceFn, *mut c_void)>,
    trace_changes: bool,
    last: Decision,
}

/// `sx_decider_new`.
#[unsafe(no_mangle)]
pub extern "C" fn sx_decider_new() -> *mut SxDecider {
    create(|| {
        Some(SxDecider {
            decider: Decider::new(),
            candidates: Vec::new(),
            scores: Vec::new(),
            trace: None,
            trace_changes: false,
            last: Decision::default(),
        })
    })
}

/// `sx_decider_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_free(decider: *mut SxDecider) {
    // SAFETY: NULL or from `sx_decider_new`, not used again (contract point 1).
    unsafe { destroy(decider) }
}

/// The decider behind a handle, `None` for NULL.
///
/// # Safety
/// `decider` is NULL or live and not used elsewhere during `'a` (contract points 1, 6).
unsafe fn handle<'a>(decider: *mut SxDecider) -> Option<&'a mut SxDecider> {
    // SAFETY: see above.
    unsafe { decider.as_mut() }
}

/// 0 for `true`, `SX_ERROR_ARGUMENT` for `false` (an option that does not exist).
fn code(ok: bool) -> i32 {
    if ok { 0 } else { ERROR_ARGUMENT }
}

/// `sx_decider_add_option`: returns the option number (0, 1, ...).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_add_option(decider: *mut SxDecider, weight: u32) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    guarded(|| to_i32(d.decider.add_option(weight)))
}

/// `sx_decider_add_consideration`: returns 0, or `SX_ERROR_ARGUMENT` for a NULL pointer,
/// an unknown curve or an option that does not exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_add_consideration(
    decider: *mut SxDecider,
    option: u32,
    consideration: *const SxConsideration,
) -> i32 {
    // SAFETY: NULL or a live handle (points 1, 6); NULL or a valid struct (point 2).
    let (Some(d), Some(c)) = (unsafe { handle(decider) }, unsafe {
        consideration.as_ref()
    }) else {
        return ERROR_ARGUMENT;
    };
    let Some(curve) = Curve::from_u32(c.curve) else {
        return ERROR_ARGUMENT;
    };
    let c = Consideration::new(c.input, curve, c.min, c.max);
    guarded(|| code(d.decider.add_consideration(option, c)))
}

/// `sx_decider_add_weighted` (version 18, as Sagax 5): a consideration with its pull and
/// where it goes (`SX_APPLY_*`, including the groups `SX_APPLY_MAX(n)`, `SX_APPLY_OR(n)`).
/// Returns 0, or `SX_ERROR_ARGUMENT` for a NULL pointer, an unknown curve or apply or an
/// option that does not exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_add_weighted(
    decider: *mut SxDecider,
    option: u32,
    consideration: *const SxConsideration,
    pull: u32,
    apply: u32,
) -> i32 {
    // SAFETY: NULL or a live handle (points 1, 6); NULL or a valid struct (point 2).
    let (Some(d), Some(c)) = (unsafe { handle(decider) }, unsafe {
        consideration.as_ref()
    }) else {
        return ERROR_ARGUMENT;
    };
    let (Some(curve), Some(apply)) = (Curve::from_u32(c.curve), Apply::from_u32(apply)) else {
        return ERROR_ARGUMENT;
    };
    let c = Consideration::new(c.input, curve, c.min, c.max);
    guarded(|| code(d.decider.add_weighted(option, c, pull, apply)))
}

/// `sx_decider_set_combine` (version 18, as Sagax 5): `option` `SX_ALL_OPTIONS` sets the
/// decider's combine, otherwise that option's (`SX_COMBINE_FOLLOW` follows the decider).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_set_combine(
    decider: *mut SxDecider,
    option: u32,
    combine: u32,
) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    let how = Combine::from_u32(combine);
    code(match (option, how) {
        (ALL_OPTIONS, Some(how)) => {
            d.decider.set_combine(how);
            true
        }
        (ALL_OPTIONS, None) => false,
        (_, None) if combine != COMBINE_FOLLOW => false,
        (option, how) => d.decider.set_option_combine(option, how),
    })
}

/// `sx_decider_set_rank`: only candidates of the highest rank that still scores take part.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_set_rank(
    decider: *mut SxDecider,
    option: u32,
    rank: u32,
) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    code(d.decider.set_rank(option, rank))
}

/// `sx_decider_set_current`: the action going on now scores times `1 + bonus / SX_ONE`
/// (hysteresis against flicker); `current` NULL for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_set_current(
    decider: *mut SxDecider,
    current: *const SxCandidate,
    bonus: u32,
) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    // SAFETY: NULL or a valid candidate (contract point 2); copied out.
    let current = unsafe { current.as_ref() }.map(|c| c.core());
    d.decider.set_current(current, bonus);
    0
}

/// `sx_decider_set_trace`: `trace` gets every record of the following decisions with
/// `context`, on the calling thread; NULL turns it off. Returns 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_set_trace(
    decider: *mut SxDecider,
    trace: Option<DecideTraceFn>,
    context: *mut c_void,
) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    d.trace = trace.map(|f| (f, context));
    0
}

/// `sx_decider_set_trace_changes` (version 18): `on` 1 also sends `SX_DECIDE_TRACE_CHANGED`
/// records to the trace, 0 (the default) leaves them out, so a trace written for version 17
/// sees only the kinds it knows. Returns 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_set_trace_changes(decider: *mut SxDecider, on: u32) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    d.trace_changes = on != 0;
    0
}

/// `sx_decider_last` (version 18): what the last `sx_decider_decide` on this handle found,
/// into `out`; before the first one, change `SX_CHANGE_IDLE` and no candidate. Returns 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_last(decider: *mut SxDecider, out: *mut SxDecision) -> i32 {
    // SAFETY: NULL or a live handle (points 1, 6); NULL or valid for writing (point 3).
    let (Some(d), Some(out)) = (unsafe { handle(decider) }, unsafe { out.as_mut() }) else {
        return ERROR_ARGUMENT;
    };
    *out = SxDecision::of(&d.last);
    0
}

/// `sx_decider_decide`: scores `count` candidates from one row of `stride` inputs each and
/// chooses by `pick` (`SX_PICK_*`, `top` of the best, `seed` for the chance picks).
/// `scores` (NULL or room for `count`) gets every score. Returns 1 if chosen, 0 if every
/// score is 0, `SX_ERROR_ARGUMENT` for bad arguments (also an option or input that does
/// not exist).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sx_decider_decide(
    decider: *mut SxDecider,
    candidates: *const SxCandidate,
    count: i32,
    inputs: *const i32,
    stride: i32,
    pick: u32,
    top: u32,
    seed: u64,
    scores: *mut u32,
    choice: *mut SxChoice,
) -> i32 {
    // SAFETY: NULL or a live handle (contract points 1, 6).
    let Some(d) = (unsafe { handle(decider) }) else {
        return ERROR_ARGUMENT;
    };
    let (Some(count), Ok(stride), Some(pick)) = (
        count_of(candidates, count),
        usize::try_from(stride),
        Pick::from_u32(pick, top),
    ) else {
        return ERROR_ARGUMENT;
    };
    let Some(numbers) = count
        .checked_mul(stride)
        .filter(|&n| n == 0 || !inputs.is_null())
    else {
        return ERROR_ARGUMENT;
    };
    // SAFETY: `count` candidates and `count * stride` inputs (contract point 4).
    let (given, inputs) = unsafe { (slice_of(candidates, count), slice_of(inputs, numbers)) };
    guarded(|| {
        d.candidates.clear();
        d.candidates.extend(given.iter().map(|c| c.core()));
        let (decider, candidates, out) = (&mut d.decider, &d.candidates, &mut d.scores);
        let seed = Seed(seed);
        let decision = match d.trace {
            None => {
                decider.decide_detailed(candidates, inputs, stride, pick, seed, out, &mut NoopSink)
            }
            Some((trace, context)) => {
                let changes = d.trace_changes;
                let mut sink = CallbackSink(|event| {
                    if !changes && matches!(event, DecideTrace::Changed { .. }) {
                        return;
                    }
                    let record = SxDecideTrace::of(event);
                    // SAFETY: callback and context valid while set (contract point 5);
                    // the record lives through the call.
                    unsafe { trace(context, &record) };
                });
                decider.decide_detailed(candidates, inputs, stride, pick, seed, out, &mut sink)
            }
        };
        let Ok(decision) = decision else {
            return ERROR_ARGUMENT;
        };
        d.last = decision;
        let chosen = decision.choice;
        if !scores.is_null() {
            // SAFETY: room for `count` scores, not overlapping the inputs (points 4, 6).
            unsafe { slice_mut(scores, count) }.copy_from_slice(&d.scores);
        }
        // SAFETY: NULL or valid for writing (contract point 3).
        if let Some(choice) = unsafe { choice.as_mut() } {
            *choice = chosen.map_or(
                SxChoice {
                    candidate: -1,
                    score: 0,
                },
                |c| SxChoice {
                    candidate: to_i32(c.candidate),
                    score: c.score,
                },
            );
        }
        i32::from(chosen.is_some())
    })
}
