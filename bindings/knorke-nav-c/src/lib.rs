//! C interface of path search, utility decisions and world memory: the `sx_*` functions
//! of `include/knorke_nav.h`, a subset of the old Sagax C API (`sagax.h`, API version 16)
//! with the same names, structs and numbers, so Syndicate swaps only the DLL and the header
//! (ADR 0035). Version 17 adds the memory blocks (knowledge, outbox, route, timers, the
//! value structs, geometry) and two Knorke extensions (`SX_ROUTE_CLOSER`,
//! `sx_alert_config.decay_every`). Version 18 adds the end of an action and the runner-up of a
//! decision (`sx_decider_last`, the `CHANGED` trace record), groups of considerations as an
//! "or" (`sx_decider_add_weighted`, `sx_decider_set_combine`) and the leash (`sx_middle`,
//! `sx_leash`). The work is done by
//! [`knorke_navigation::nav::Navigator`], [`knorke_ai::Decider`] and
//! [`knorke_ai::memory`]; this crate only translates.
//!
//! Origin of the form: Sagax (<https://github.com/STARSCrazy/sagax>), revision fab00c0,
//! `crates/sagax-ffi/include/sagax.h`, `src/lib.rs`, `src/decide.rs` and
//! `crates/sagax-abi/src/convert.rs` (MIT OR Apache-2.0). Keep the header and the
//! `#[repr(C)]` structs in sync.
//!
//! # Safety
//!
//! Every `unsafe` `sx_*` function relies on the contract of `include/knorke_nav.h`; the
//! `// SAFETY:` comments below refer to its points:
//!
//! 1. a handle is NULL or was returned by an `sx_*_new` function and not yet passed to
//!    the matching free function;
//! 2. a pointer to an input struct (`sx_rules`, `sx_map`, `sx_consideration`,
//!    `sx_candidate`, `sx_fact`, `sx_message`, `sx_alert_config`, `sx_point_pattern`) or
//!    to a value struct the caller keeps (`sx_progress`, `sx_interval`, `sx_alertness`)
//!    is NULL or points to an initialised value of that type;
//! 3. an output pointer (`sx_result`, `sx_rules`, `sx_choice`, `sx_decision`, `sx_fact`) is NULL or
//!    valid for writing one value;
//! 4. an array that comes with a count is NULL (only allowed for count 0, or where the
//!    header says "may be 0") or holds that many elements: `goal_count` goals,
//!    `max_points` points, `count` candidates and scores, `count * stride` inputs, `cap`
//!    facts or messages, `n` route candidates and ids, `count` sweep offsets, 3 integers of
//!    a point, `3 * n` integers of `sx_middle`'s places, 2 levels;
//! 5. the callbacks of an `sx_map` and a trace callback with its context stay valid for
//!    the call (trace: while it is set); they run on the calling thread, inside the call;
//! 6. during the call no other thread uses the same handle, a callback does not call back
//!    into the same handle, and no output array overlaps an input array.
//!
//! The bodies check NULL and counts and otherwise only turn pointers into references or
//! slices of the documented length; what the contract promises cannot be checked here.
//! No panic crosses the boundary: each body runs under `catch_unwind` and answers
//! `SX_ERROR_INTERNAL` (or NULL for `_new`).
// FFI boundary (ADR 0005): unsafe code is allowed in this crate only; every unsafe operation
// sits in its own `unsafe` block with a `// SAFETY:` comment (enforced by the lint table).
#![allow(unsafe_code)]
// The `sx_*` functions share one contract (crate docs above) instead of a `# Safety`
// section each; their names and argument lists are fixed by `sagax.h`.
#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::panic::{AssertUnwindSafe, catch_unwind};

mod decide;
mod memory;
mod nav;

pub use decide::*;
pub use memory::*;
pub use nav::*;

/// `SX_API_VERSION`: 16 was Sagax's value when this subset began; 17 adds the memory
/// blocks, 18 the decision details (ended action, runner-up, groups) and the leash, 19 the line of fire and the
/// common target (ADR 0035, Nachträge), 20 the pace of a moving group (`sx_pace`). Hosts that check `sx_api_version() >= 10` accept all; only the subset
/// in the header is there.
pub const API_VERSION: u32 = 20;

/// `SX_ERROR_ARGUMENT`: a pointer is 0 or a number is out of range.
pub const ERROR_ARGUMENT: i32 = -1;
/// `SX_ERROR_INTERNAL`: a bug in the library (a caught panic).
pub const ERROR_INTERNAL: i32 = -2;

/// `sx_api_version`.
#[unsafe(no_mangle)]
pub extern "C" fn sx_api_version() -> u32 {
    API_VERSION
}

/// `value` as `i32`, `i32::MAX` if it does not fit (counts and costs saturate in C).
fn to_i32<T: TryInto<i32>>(value: T) -> i32 {
    value.try_into().unwrap_or(i32::MAX)
}

/// A count from C: `None` if negative or if the array is NULL while the count is not 0.
fn count_of<T>(ptr: *const T, count: i32) -> Option<usize> {
    let count = usize::try_from(count).ok()?;
    (count == 0 || !ptr.is_null()).then_some(count)
}

/// The `count` elements at `ptr`; empty for 0 (then `ptr` may be NULL).
///
/// # Safety
/// `ptr` holds `count` initialised elements for `'a` (contract point 4).
unsafe fn slice_of<'a, T>(ptr: *const T, count: usize) -> &'a [T] {
    if count == 0 {
        return &[];
    }
    // SAFETY: non-null with `count` elements (caller, contract point 4).
    unsafe { std::slice::from_raw_parts(ptr, count) }
}

/// Room for `count` elements at `ptr`; empty for 0 (then `ptr` may be NULL).
///
/// # Safety
/// `ptr` has room for `count` elements for `'a` and overlaps nothing else in use
/// (contract points 4 and 6).
unsafe fn slice_mut<'a, T>(ptr: *mut T, count: usize) -> &'a mut [T] {
    if count == 0 {
        return &mut [];
    }
    // SAFETY: non-null with room for `count` elements, not aliased (caller, points 4, 6).
    unsafe { std::slice::from_raw_parts_mut(ptr, count) }
}

/// Runs `f`, turning a panic into `SX_ERROR_INTERNAL`.
fn guarded(f: impl FnOnce() -> i32) -> i32 {
    guard(ERROR_INTERNAL, f)
}

/// Runs `f`, turning a panic into `fallback`.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// Boxes what `f` makes; NULL if it gives `None` or panics.
fn create<T>(f: impl FnOnce() -> Option<T>) -> *mut T {
    catch_unwind(AssertUnwindSafe(f))
        .ok()
        .flatten()
        .map_or(std::ptr::null_mut(), |v| Box::into_raw(Box::new(v)))
}

/// Frees a handle made by [`create`].
///
/// # Safety
/// `ptr` is NULL or came from [`create`] and is not used again (contract point 1).
unsafe fn destroy<T>(ptr: *mut T) {
    if !ptr.is_null() {
        // SAFETY: from `Box::into_raw` in `create`, freed once (caller, point 1).
        drop(unsafe { Box::from_raw(ptr) });
    }
}
