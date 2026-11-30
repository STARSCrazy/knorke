//! `knorke`: the agent plane as a command line for the built-in game, the stealth yard
//! (ADR 0031). One JSON object on stdout per call.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (code, answer) = knorke_agent::run::<knorke_stealth::Stealth>(&args);
    println!("{answer:#}");
    ExitCode::from(code as u8)
}
