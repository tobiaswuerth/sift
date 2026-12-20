use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

mod program;

use crate::program::{WorkerArguments, run};

fn main() -> ExitCode {
    let arguments = WorkerArguments::parse();
    let library = std::env::var_os("ORT_DYLIB_PATH").map(PathBuf::from);
    match run(&arguments, library.as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let written = writeln!(std::io::stderr(), "sift-model: {error}");
            drop(written);
            ExitCode::FAILURE
        }
    }
}
