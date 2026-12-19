mod words;
mod start;
mod outcome;
mod arguments;
mod settle;
mod run;

use std::process::ExitCode;

use clap::Parser;
use mimalloc::MiMalloc;

use crate::arguments::Arguments;
use crate::outcome::finish;
use crate::run::run;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

fn main() -> ExitCode {
    if finish(run(Arguments::parse())) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
