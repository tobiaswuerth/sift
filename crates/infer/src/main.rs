use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

mod program;

use crate::program::{WorkerArguments, run};

fn main() -> ExitCode {
    match run(&WorkerArguments::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let written = writeln!(std::io::stderr(), "sift-model: {error}");
            drop(written);
            ExitCode::FAILURE
        }
    }
}
