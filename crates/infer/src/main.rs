use std::error::Error;
use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

mod program;

use crate::program::{WorkerArguments, run, runtime_library};

fn main() -> ExitCode {
    let arguments = WorkerArguments::parse();
    let outcome: Result<(), Box<dyn Error>> = runtime_library(&arguments, std::env::current_exe())
        .map_err(Into::into)
        .and_then(|library| run(&arguments, &library));
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let written = writeln!(std::io::stderr(), "sift-model: {error}");
            drop(written);
            ExitCode::FAILURE
        }
    }
}
