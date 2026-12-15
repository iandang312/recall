use std::io;
use std::process::ExitCode;

use recall::config::Config;

/// Prints a readable error and exits with code 1 on failure. Returning the error from
/// `main` instead would print its `Debug` form (e.g. `Os { code: 10048, .. }`).
#[tokio::main]
async fn main() -> ExitCode {
    match start().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Recall core failed to start: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn start() -> io::Result<()> {
    let config = Config::from_env()?;
    recall::run(config).await
}
