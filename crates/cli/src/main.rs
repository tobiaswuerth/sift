mod shown;

use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use mimalloc::MiMalloc;
use sift_core::passages::Policy;
use sift_core::time::{Clock, Deadline};
use sift_index::collection::Collection;
use sift_sched::pool::{Pool, cores};
use sift_search::answer::Request;
use sift_search::read::read;
use sift_search::search;
use sift_store::disk::{Disk, SystemClock};
use sift_store::files::Files;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;
use sift_sync::{Plan, ROOMS, sync};

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

const DEADLINE: Duration = Duration::from_millis(100);
const SEGMENT_ROWS: usize = 1 << 15;
const EVERY: Duration = Duration::from_secs(2);

#[derive(Parser)]
#[command(name = "sift", version, about = "Indexes documents and answers retrieval calls by their words")]
struct Arguments {
    #[arg(long, help = "The folder that holds the store")]
    store: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Bring the store in line with a folder of documents")]
    Sync {
        #[arg(help = "The folder to index")]
        source: PathBuf,
    },
    #[command(about = "Find the spans that match a query")]
    Search {
        #[arg(help = "Words to find; -word leaves out what holds it")]
        query: String,
        #[arg(long, default_value_t = 4000, help = "The most characters the answer may hold")]
        size: usize,
    },
    #[command(about = "Read lines of a document")]
    Read {
        #[arg(help = "A pointer from a hit: path:first-last")]
        pointer: String,
        #[arg(long, default_value_t = 4000, help = "The most characters the answer may hold")]
        size: usize,
    },
    #[command(about = "Show what the store holds")]
    Status,
}

fn main() -> ExitCode {
    match run(Arguments::parse()) {
        Ok((shown, whole)) => {
            writeln!(std::io::stdout(), "{shown}").ok();
            if whole { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(error) => {
            writeln!(std::io::stderr(), "sift: {error}").ok();
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Arguments) -> Result<(String, bool), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::new(Arc::clone(&clock)));
    let _lock = Lock::hold(&arguments.store)?;
    let collection = Arc::new(Collection::open(files, Arc::clone(&clock), &arguments.store)?);
    let pool = Pool::start(cores(), Arc::clone(&clock))?;
    match arguments.command {
        Command::Sync { source } => {
            let name = source.to_string_lossy().into_owned();
            let held = collection.snapshot().manifest().source.clone();
            if !held.is_empty() && held != name {
                return Err(
                    format!("this store holds {held}: sync that folder, or give {name} a store of its own").into()
                );
            }
            let plan =
                Plan { policy: Policy::STANDARD, segment_rows: SEGMENT_ROWS, every: EVERY, rooms: ROOMS, source: name };
            let report = sync(&pool, &collection, Arc::new(Folder::new(source)), plan)?;
            Ok((shown::report(&report), report.failed.is_empty()))
        }
        Command::Search { query, size } => {
            let deadline = Deadline::within(clock.as_ref(), DEADLINE);
            let answer = search(&pool, &collection, &Request { query, size }, deadline)?;
            Ok((shown::answer(&answer), true))
        }
        Command::Read { pointer, size } => {
            let deadline = Deadline::within(clock.as_ref(), DEADLINE);
            Ok((shown::lines(&read(&collection, &pointer, size, deadline)?), true))
        }
        Command::Status => Ok((shown::status(&collection.snapshot()), true)),
    }
}
