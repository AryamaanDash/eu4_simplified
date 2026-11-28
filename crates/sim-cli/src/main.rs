//! Headless runner: `run`, `batch`, `explain`, `trace`, `validate`, `bench` (from M1).

use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("--version") => {
            println!("sim-cli {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("sim-cli: no commands yet (headless runs arrive in M1). Try --version.");
            ExitCode::from(2)
        }
    }
}
