//! Browser probe (plan 17.19 P3, step C): one headless run of the stealth yard, the same as
//! `knorke execute crates/knorke-stealth/scenes/guard_yard.json --ticks N --orders <bold>`,
//! callable from JavaScript over a plain C ABI (no wasm-bindgen).
//!
//! `knorke_run(ticks)` runs the yard and returns the final-state checksum (the `checksum`
//! field of `execute`); `knorke_answer_ptr/len` give the whole JSON answer (UTF-8) for
//! comparison with the native CLI. Not shipped, nothing depends on it.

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

#[cfg(test)]
mod tests {
    #[test]
    fn runs_and_is_repeatable() {
        let a = super::run(60).unwrap();
        assert_ne!(a.0, 0);
        assert_eq!(a, super::run(60).unwrap());
    }
}
