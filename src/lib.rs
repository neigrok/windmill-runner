pub mod domain;

use std::process::ExitCode;

pub fn start() -> ExitCode {
    eprintln!("windmill-runner: it cannot take a node yet");

    ExitCode::FAILURE
}
