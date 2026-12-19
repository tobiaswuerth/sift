use std::process::ExitCode;

use clap::Parser;
use mimalloc::MiMalloc;
use sift_cli::arguments::Arguments;
use sift_cli::outcome::finish;
use sift_cli::run::run;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

fn main() -> ExitCode {
    if finish(run(Arguments::parse())) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
