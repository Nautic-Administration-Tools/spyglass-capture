//! `spyglass-ai`: reads, describes and transcribes on this computer. See `docs/ai-plan.md`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    spyglass_ai::run(std::env::args_os().skip(1).collect())
}
