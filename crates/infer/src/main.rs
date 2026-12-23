use std::env;
use std::error::Error;
use std::io::{self, Write};
use std::process::ExitCode;

use clap::Parser;
use sift_infer::tether::{STUCK_EXIT, WayOut};

mod program;

use crate::program::{WorkerArguments, located, run, tell};

fn main() -> ExitCode {
    let arguments = WorkerArguments::parse();
    #[cfg(unix)]
    let silenced = if env::var_os(sift_start::RUNTIME_TELEMETRY).is_some_and(|set| set == sift_start::TURNED_OFF) {
        Ok(())
    } else {
        env::current_exe().and_then(|program| {
            let mut anew = std::process::Command::new(program);
            anew.args(env::args_os().skip(1)).env(sift_start::RUNTIME_TELEMETRY, sift_start::TURNED_OFF);
            Err(std::os::unix::process::CommandExt::exec(&mut anew))
        })
    };
    #[cfg(not(unix))]
    let silenced = Ok(());
    #[cfg(unix)]
    let ending = WayOut { leave: || sift_start::leave(STUCK_EXIT), last: std::process::abort };
    #[cfg(windows)]
    let ending = WayOut { leave: || sift_start::end(None, STUCK_EXIT), last: std::process::abort };
    let paths = env::var_os(sift_start::SEARCH_PATH).unwrap_or_default();
    let searched: Vec<_> = env::split_paths(&paths).collect();
    let located = silenced.and_then(|()| located(&arguments, env::current_exe(), &searched));
    let outcome: Result<(), Box<dyn Error>> =
        located.map_err(Into::into).and_then(|located| run(&arguments, &located, ending));
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let written = writeln!(io::stderr(), "sift-model: {error}");
            let told = tell(&arguments, error.as_ref(), &mut io::stdout().lock());
            drop((written, told));
            ExitCode::FAILURE
        }
    }
}
