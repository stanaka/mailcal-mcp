pub mod authorization;
pub mod availability;
pub mod config;
pub mod derived;
pub mod draft_access;
pub mod mcp;
pub mod policy;
pub mod references;

use std::{env, process::ExitCode};

fn main() -> ExitCode {
    if env::args_os().skip(1).eq(["--version"]) {
        println!("mailcal-mcp {}", env!("CARGO_PKG_VERSION"));
        ExitCode::SUCCESS
    } else {
        eprintln!("Usage: mailcal-mcp --version");
        ExitCode::FAILURE
    }
}
