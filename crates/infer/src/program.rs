use std::error::Error;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use sift_core::time::{Clock, Deadline};
use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::board::Board;
use sift_fetch::https::secure;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, Wish, announce};
use sift_fetch::screen::Screen;
use sift_infer::session::Runtime;
use sift_infer::tether::{CutOff, Vigil, WayOut, tethered};
use sift_infer::work::serving::{NewsOut, WorkerMeans, serve};
use sift_model::checks::{CheckRecords, CheckTold};
use sift_model::offered;
use sift_model::provided::PROVIDED;
use sift_proto::stream::send;
use sift_proto::worker::WorkerNews;
use sift_sched::pool::spawned;
use sift_store::clock::{SystemClock, machine_calendar};
use sift_store::disk::Disk;
use sift_store::files::Files;

use crate::engines::{EngineArguments, run_engine};
use crate::place::RuntimePlace;

const CALL_PATIENCE: Duration = Duration::from_mins(10);

#[derive(Parser)]
#[command(
    name = "sift-model",
    version,
    about = "Runs models for sift's agent, which starts it: orders in, answers out. Its commands pack a model and build an engine"
)]
pub(crate) struct WorkerArguments {
    #[command(subcommand)]
    pub(crate) command: Option<PackCommand>,
    #[arg(
        long,
        global = true,
        help = "The folder of the libraries the models run on, which must be on the system's search path for libraries"
    )]
    pub(crate) libraries: Option<PathBuf>,
    #[arg(long, global = true, help = "The folder holding ONNX Runtime (default: the program's own folder)")]
    pub(crate) runtime: Option<PathBuf>,
    #[arg(
        long,
        help = "The folder for the records of the packages checked by their contents, which spare a later load the reading (default: every load reads its package whole)"
    )]
    pub(crate) checks: Option<PathBuf>,
}

#[derive(Subcommand)]
pub(crate) enum PackCommand {
    #[command(about = "Pack a published model folder into a package")]
    Pack(PackArguments),
    #[command(about = "Print the provided-package table entry of a package on disk")]
    Entry(EntryArguments),
    #[command(about = "Build a TensorRT engine for a package on this machine's GPU")]
    Engine(EngineArguments),
    #[command(about = "Fetch a provided package by its name")]
    Fetch(FetchArguments),
}

#[derive(Args)]
pub(crate) struct FetchArguments {
    #[arg(help = "The name of the package")]
    pub(crate) name: String,
    #[arg(long, help = "The folder to put the package into, under its hash")]
    pub(crate) to: PathBuf,
}

#[derive(Args)]
pub(crate) struct EntryArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The public name the package has in the table")]
    pub(crate) name: String,
}

#[derive(Args)]
pub(crate) struct PackArguments {
    #[arg(long, help = "The published model folder: config.json, tokenizer.json, model.safetensors")]
    pub(crate) from: PathBuf,
    #[arg(long, help = "The folder to write the package under its hash into")]
    pub(crate) to: PathBuf,
    #[arg(long, help = "The number of dimensions the package keeps: an embedding model needs it")]
    pub(crate) width: Option<u32>,
}

pub(crate) fn run(arguments: &WorkerArguments, located: &RuntimePlace, ending: WayOut) -> Result<(), Box<dyn Error>> {
    match &arguments.command {
        Some(PackCommand::Entry(entry)) => print_entry(entry),
        Some(PackCommand::Pack(pack)) => pack_model(pack, located, ending),
        Some(PackCommand::Engine(engine)) => run_engine(engine, &mut io::stdout().lock()),
        Some(PackCommand::Fetch(fetch)) => fetch_package(fetch),
        None => worker(located, arguments.checks.clone(), ending),
    }
}

fn unrecorded(out: &Arc<NewsOut>) -> CheckTold {
    let out = Arc::clone(out);
    Box::new(move |package, failure| {
        let package = package.to_string_lossy().into_owned();
        drop(out.tell(&WorkerNews::Unrecorded { package, reason: failure.to_string() }));
    })
}

fn worker(located: &RuntimePlace, checks: Option<PathBuf>, ending: WayOut) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files: Arc<dyn Files> = Arc::new(Disk::from(Arc::clone(&clock)));
    let out = Arc::new(NewsOut::new(Box::new(io::stdout())));
    let means = WorkerMeans {
        runtime: Runtime::open(&located.library)?.provided(&located.providers),
        providers: located.providers.clone(),
        files,
        clock: Arc::clone(&clock),
        checks: checks
            .map(|folder| Arc::new(CheckRecords { folder, calendar: machine_calendar(), told: unrecorded(&out) })),
        out: Arc::clone(&out),
    };
    let cutting = CutOff { log: &mut io::stderr(), ending };
    Ok(tethered(io::stdin(), &clock, cutting, move |orders| serve(orders, means))?)
}

pub(crate) fn tell(arguments: &WorkerArguments, error: &dyn Error, to: &mut dyn Write) -> io::Result<()> {
    match arguments.command {
        Some(PackCommand::Engine(_)) => writeln!(to, "{error}"),
        Some(PackCommand::Entry(_) | PackCommand::Pack(_) | PackCommand::Fetch(_)) => Ok(()),
        None => send(to, &WorkerNews::Failed { call: 0, model: 0, reason: error.to_string() }),
    }
}

fn print_entry(entry: &EntryArguments) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), CALL_PATIENCE);
    let shown = offered::entry(PROVIDED, &files, &entry.package, &entry.name, deadline)?;
    let mut written = io::stdout().lock();
    written.write_all(shown.as_bytes())?;
    Ok(())
}

fn pack_model(pack: &PackArguments, located: &RuntimePlace, ending: WayOut) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let vigil = Vigil::packing(&clock);
    let watch = vigil.watch();
    let watching = spawned("sift-model-vigil", move || watch.keep(CutOff { log: &mut io::stderr(), ending }))?;
    drop(watching);
    let runtime = Runtime::open(&located.library)?;
    let packed = sift_infer::pack::pack(&pack.from, &pack.to, pack.width.unwrap_or(0), &runtime)?;
    drop(vigil);
    let mut shown = io::stdout().lock();
    writeln!(shown, "{}", packed.path.display())?;
    writeln!(shown, "reference check: {}", packed.verdict)?;
    Ok(())
}

fn fetch_package(fetch: &FetchArguments) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let mut board = Board::new(io::stderr(), Screen::Lines);
    let bringing = Bringing {
        files: &files,
        clock: clock.as_ref(),
        dial: &secure,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
        at_once: FILES_AT_ONCE,
    };
    let wish = Wish { entries: PROVIDED, name: &fetch.name, kind: None, shelf: &fetch.to };
    Ok(announce(&bringing, &wish, &mut board, &mut io::stdout().lock())?)
}
