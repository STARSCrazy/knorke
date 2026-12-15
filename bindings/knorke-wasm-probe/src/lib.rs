//! Browser probe (plan 17.19 P3, step C): one headless run of the stealth yard, the same as
//! `knorke execute crates/knorke-stealth/scenes/guard_yard.json --ticks N --orders <bold>`,
//! callable from JavaScript over a plain C ABI (no wasm-bindgen).
//!
//! `knorke_run(ticks)` runs the yard and returns the final-state checksum (the `checksum`
//! field of `execute`); `knorke_answer_ptr/len` give the whole JSON answer (UTF-8) for
//! comparison with the native CLI. Not shipped, nothing depends on it.

pub mod town;

use knorke_agent::{Order, execute};
use knorke_scene::Scene;
use knorke_stealth::Stealth;
use std::sync::Mutex;

const SCENE: &str = include_str!("../../../crates/knorke-stealth/scenes/guard_yard.json");
/// The orders of the agent tests (`bold()` in `knorke-agent/tests/cli.rs`).
const ORDERS: &str = r#"[{"tick":2,"goto":[6,5]},{"tick":18,"goto":[13,8]}]"#;

static ANSWER: Mutex<String> = Mutex::new(String::new());

/// Runs the yard for `ticks` ticks: the checksum and the answer JSON (as `execute` gives it).
///
/// # Errors
/// The scene or the orders do not parse, or the scene does not build.
pub fn run(ticks: u64) -> Result<(u64, String), String> {
    let scene = Scene::from_text(SCENE).map_err(|d| format!("{d:?}"))?;
    let orders: Vec<Order<Stealth>> = serde_json::from_str(ORDERS).map_err(|e| e.to_string())?;
    let (answer, _) =
        execute::<Stealth>(&scene, &orders, ticks, false).map_err(|d| format!("{d:?}"))?;
    let checksum = answer["checksum"]
        .as_str()
        .and_then(|s| u64::from_str_radix(s, 16).ok())
        .ok_or("no checksum")?;
    Ok((checksum, answer.to_string()))
}

/// Runs the stealth yard for `ticks` ticks and returns the checksum of the final state
/// (0 if the scene failed to build).
#[allow(unsafe_code)] // export boundary: `no_mangle` is an unsafe attribute
#[unsafe(no_mangle)]
pub extern "C" fn knorke_run(ticks: u32) -> u64 {
    let (checksum, answer) = run(u64::from(ticks)).unwrap_or_else(|e| (0, e));
    if let Ok(mut slot) = ANSWER.lock() {
        *slot = answer;
    }
    checksum
}

/// Address of the last answer (valid until the next `knorke_run`).
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_answer_ptr() -> *const u8 {
    ANSWER.lock().map_or(std::ptr::null(), |s| s.as_ptr())
}

/// Length in bytes of the last answer.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_answer_len() -> u32 {
    ANSWER
        .lock()
        .map_or(0, |s| u32::try_from(s.len()).unwrap_or(0))
}

// ---- town experiment: C ABI over `town::Town` (one global town, wasm is single-threaded) ----

static TOWN: Mutex<Option<town::Town>> = Mutex::new(None);
static BUF: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn with_town<R>(default: R, f: impl FnOnce(&mut town::Town) -> R) -> R {
    TOWN.lock()
        .ok()
        .and_then(|mut t| t.as_mut().map(f))
        .unwrap_or(default)
}

fn fill_buf(f: impl FnOnce(&town::Town, &mut Vec<u8>)) -> u32 {
    let (Ok(town), Ok(mut buf)) = (TOWN.lock(), BUF.lock()) else {
        return 0;
    };
    town.as_ref().map_or(0, |t| {
        f(t, &mut buf);
        u32::try_from(buf.len()).unwrap_or(0)
    })
}

/// A new town with `n` residents; `script` != 0 blocks a street 08:00 to 12:00 every day.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_new(n: u32, script: u32) {
    if let Ok(mut t) = TOWN.lock() {
        *t = Some(town::Town::new(n as usize, town::SEED, script != 0));
    }
}

/// Runs `count` ticks (game minutes).
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_tick(count: u32) {
    with_town((), |t| (0..count).for_each(|_| t.tick()));
}

/// Toggles the roadblock on street tile `x`, `y`.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_toggle(x: i32, y: i32) {
    with_town((), |t| t.toggle(x, y));
}

/// Checksum of tick count and all resident positions.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_checksum() -> u64 {
    with_town(0, |t| t.checksum())
}

/// Residents at home (0), work (1), tavern (2), walking (3), stuck (4); 5 = ticks run.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_stat(i: u32) -> u32 {
    with_town(0, |t| match i {
        0..5 => t.counts()[i as usize],
        _ => u32::try_from(t.ticks()).unwrap_or(u32::MAX),
    })
}

/// Fills the shared buffer with the 64x64 tile kinds; returns its length.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_map() -> u32 {
    fill_buf(|t, b| *b = t.map())
}

/// Fills the shared buffer with `x, y, state` per resident; returns its length.
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_render() -> u32 {
    fill_buf(|t, b| t.render(b))
}

/// Address of the shared buffer (valid until the next fill).
#[allow(unsafe_code)] // export boundary
#[unsafe(no_mangle)]
pub extern "C" fn knorke_town_buf() -> *const u8 {
    BUF.lock().map_or(std::ptr::null(), |b| b.as_ptr())
}

#[cfg(test)]
mod tests {
    #[test]
    fn runs_and_is_repeatable() {
        let a = super::run(60).unwrap();
        assert_ne!(a.0, 0);
        assert_eq!(a, super::run(60).unwrap());
    }
}
