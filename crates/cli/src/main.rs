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
use sift_encode::Encoder;
use sift_encode::worker::Worker;
use sift_index::collection::Collection;
use sift_model::package::Package;
use sift_sched::pool::{Pool, cores};
use sift_search::answer::Request;
use sift_search::read::read;
use sift_search::search;
use sift_store::disk::{Disk, SystemClock};
use sift_store::files::Files;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;
use sift_sync::meaning::encoded;
use sift_sync::{Plan, ROOMS, sync};

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

const DEADLINE: Duration = Duration::from_millis(100);
const SEGMENT_ROWS: usize = 1 << 15;
const EVERY: Duration = Duration::from_secs(2);
const ATTACH: Duration = Duration::from_secs(30);
const LOADING: Duration = Duration::from_secs(600);

#[derive(Parser)]
#[command(name = "sift", version, about = "Indexes documents and answers retrieval calls by their words")]
struct Arguments {
    #[arg(long, help = "The folder that holds the store")]
    store: PathBuf,
    #[arg(long, help = "The folder of the embedding model; without it only words are searched")]
    model: Option<PathBuf>,
    #[arg(
        long,
        help = "A model worker on another machine, as token@host:port; the model folder is still needed for its tokenizer"
    )]
    worker: Option<String>,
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
    let collection = Arc::new(Collection::open(Arc::clone(&files), Arc::clone(&clock), &arguments.store)?);
    let encoder = || {
        arguments
            .model
            .as_deref()
            .map(|model| started(files.as_ref(), clock.as_ref(), (model, arguments.worker.as_deref())))
            .transpose()
    };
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
            let meaning = encoder()?.map(|encoder| encoded(&pool, &collection, &encoder, ATTACH)).transpose()?;
            let whole = report.failed.is_empty() && meaning.as_ref().is_none_or(|meaning| meaning.failed.is_none());
            Ok((shown::report(&report, meaning.as_ref()), whole))
        }
        Command::Search { query, size } => {
            let deadline = Deadline::within(clock.as_ref(), DEADLINE);
            let encoder = encoder()?;
            let deadline = if encoder.is_some() { Deadline::within(clock.as_ref(), LOADING) } else { deadline };
            let answer = search(&pool, &collection, &Request { query, size }, deadline, encoder.as_ref())?;
            Ok((shown::answer(&answer), true))
        }
        Command::Read { pointer, size } => {
            let deadline = Deadline::within(clock.as_ref(), DEADLINE);
            Ok((shown::lines(&read(&collection, &pointer, size, deadline)?), true))
        }
        Command::Status => Ok((shown::status(&collection.snapshot()), true)),
    }
}

fn started(
    files: &dyn Files,
    clock: &dyn Clock,
    (model, remote): (&std::path::Path, Option<&str>),
) -> Result<Arc<dyn Encoder>, Box<dyn Error>> {
    let package = Package::open(files, model, Deadline::within(clock, LOADING))?;
    if let Some(remote) = remote {
        let (token, address) = remote.split_once('@').ok_or("write the worker as token@host:port")?;
        return Ok(Arc::new(Worker::joined(address, token, &package)?));
    }
    let beside = std::env::current_exe()?.with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    Ok(Arc::new(Worker::start(&beside, &package)?))
}
