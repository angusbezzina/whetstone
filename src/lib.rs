pub mod act;
pub mod annotations;
mod ast;
pub mod catalogue;
mod cli;
pub mod compile;
pub mod contract;
pub mod coverage;
pub mod date;
pub mod domain;
pub mod execution;
pub mod gates;
pub mod guidance;
pub mod layout;
mod output;
pub mod probe;
pub mod projection;
pub mod proof;
pub mod retire;
pub mod rulebook;
pub mod scripts;
pub mod service;
pub mod starter;
pub mod suppressions;
pub mod templates;
pub mod tui;
pub mod wire;

pub fn run() -> i32 {
    cli::run()
}

/// The clap definition of `wh`: what a documented invocation is parsed
/// against, so the Skill and the agent contract cannot drift from the CLI.
pub fn cli_command() -> clap::Command {
    cli::command()
}
