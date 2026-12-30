use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let Err(error) = windmill_runner::run().await else {
        return ExitCode::SUCCESS;
    };

    eprintln!("windmill-runner: {error}");
    ExitCode::FAILURE
}
