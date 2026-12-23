use std::error::Error;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sift_core::time::{Clock, Deadline};
use sift_fetch::https::secure;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, Wish, announce};
use sift_fetch::progress::{ProgressLines, Screen};
use sift_infer::loaded::Loaded;
use sift_infer::serve::{listen, serve};
use sift_infer::session::{Choice, Runtime};
use sift_infer::tether::{CutOff, Vigil, WayOut, tethered};
use sift_model::formula::Purpose;
use sift_model::offered;
use sift_model::package::{Package, Trust};
use sift_model::provided::PROVIDED;
use sift_proto::message::{Message, Model};
use sift_proto::stream::send;
use sift_sched::pool::{cores, spawned};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;

const CALL_PATIENCE: Duration = Duration::from_mins(10);

#[cfg(windows)]
const fn library_name() -> &'static str {
    "onnxruntime.dll"
}

#[cfg(not(windows))]
const fn library_name() -> &'static str {
    "libonnxruntime.so.1.32.0"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum DeviceChoice {
    Auto,
    Gpu,
    Cpu,
}

impl From<DeviceChoice> for Choice {
    fn from(device: DeviceChoice) -> Self {
        match device {
            DeviceChoice::Auto => Self::Auto,
            DeviceChoice::Gpu => Self::Gpu,
            DeviceChoice::Cpu => Self::Cpu,
        }
    }
}

#[derive(Parser)]
#[command(name = "sift-model", version, about = "Runs one model for sift: token ids in, vectors or scores out")]
pub(crate) struct WorkerArguments {
    #[command(subcommand)]
    pub(crate) command: Option<PackCommand>,
    #[arg(long, help = "The folder of the model package")]
    pub(crate) package: Option<PathBuf>,
    #[arg(long, default_value = "", help = "The token a caller must present")]
    pub(crate) token: String,
    #[arg(long, help = "Answer other machines on this address (host:port) instead of the caller that started it")]
    pub(crate) listen: Option<String>,
    #[arg(long, value_enum, default_value = "auto", help = "Run on this device: auto, gpu or cpu")]
    pub(crate) device: DeviceChoice,
    #[arg(long, global = true, help = "The folder holding ONNX Runtime (default: the program's own folder)")]
    pub(crate) runtime: Option<PathBuf>,
}

#[derive(Subcommand)]
pub(crate) enum PackCommand {
    #[command(about = "Pack a published model folder into a package")]
    Pack(PackArguments),
    #[command(about = "Print the provided-package table entry of a package on disk")]
    Entry(EntryArguments),
    #[command(about = "Build the TensorRT engine of a package under engines/")]
    Engine(EngineArguments),
    #[command(about = "Fetch a package that sift provides, by its name, and print the folder it lies in")]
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
pub(crate) struct EngineArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The TensorRT command-line builder, such as trtexec")]
    pub(crate) builder: PathBuf,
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
    #[arg(long, help = "The number of dimensions the package keeps")]
    pub(crate) width: u32,
}

pub(crate) fn runtime_library(arguments: &WorkerArguments, exe: io::Result<PathBuf>) -> io::Result<PathBuf> {
    let folder = if let Some(folder) = &arguments.runtime {
        folder.clone()
    } else {
        let here = PathBuf::from(".");
        exe?.parent().map_or(here, Path::to_path_buf)
    };
    Ok(folder.join(library_name()))
}

pub(crate) fn run(arguments: &WorkerArguments, library: &Path, ending: WayOut) -> Result<(), Box<dyn Error>> {
    match &arguments.command {
        Some(PackCommand::Entry(entry)) => print_entry(entry),
        Some(PackCommand::Pack(pack)) => pack_model(pack, &Runtime::open(library)?),
        Some(PackCommand::Engine(engine)) => run_engine(engine),
        Some(PackCommand::Fetch(fetch)) => fetch_package(fetch),
        None => {
            let Some(folder) = &arguments.package else {
                let missing = "give --package FOLDER to run a model or the pack subcommand";
                return Err(io::Error::new(io::ErrorKind::InvalidInput, missing).into());
            };
            worker(arguments, folder, library, ending)
        }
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

fn pack_model(pack: &PackArguments, runtime: &Runtime) -> Result<(), Box<dyn Error>> {
    let packed = sift_infer::pack::pack(&pack.from, &pack.to, pack.width, runtime)?;
    let mut shown = io::stdout().lock();
    writeln!(shown, "{}", packed.path.display())?;
    writeln!(shown, "reference check: {}", packed.verdict)?;
    Ok(())
}

fn run_engine(engine: &EngineArguments) -> Result<(), Box<dyn Error>> {
    let built = sift_infer::pack::engine(&engine.package, &engine.builder)?;
    let mut shown = io::stdout().lock();
    writeln!(shown, "{}", built.folder.display())?;
    Ok(())
}

fn fetch_package(fetch: &FetchArguments) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let stderr = io::stderr();
    let screen = if stderr.is_terminal() { Screen::Terminal } else { Screen::Pipe };
    let mut lines = ProgressLines::new(stderr.lock(), screen);
    let bringing = Bringing {
        files: &files,
        clock: clock.as_ref(),
        packages: &fetch.to,
        dial: &secure,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
    };
    let wish = Wish { entries: PROVIDED, name: &fetch.name, kind: None };
    Ok(announce(&bringing, &wish, &mut lines, &mut io::stdout().lock())?)
}

struct Runnable {
    model: Loaded,
    described: Model,
}

struct Preparing<'a> {
    folder: &'a Path,
    library: &'a Path,
    device: Choice,
    clock: &'a Arc<dyn Clock>,
}

impl Preparing<'_> {
    fn runnable(&self) -> Result<Runnable, Box<dyn Error + Send + Sync>> {
        let runtime = Runtime::open(self.library)?.staffed(cores());
        let files = Disk::from(Arc::clone(self.clock));
        let deadline = Deadline::within(self.clock.as_ref(), CALL_PATIENCE);
        let package = Package::open(&files, self.folder, Trust::Contents, deadline)?;
        let model = Loaded::load(&package, &runtime, self.device)?;
        let timing = model.measure(self.clock.as_ref())?;
        let formula = package.formula();
        let described = Model {
            front: package.name(),
            weights: package.name(),
            width: formula.width,
            most_tokens: formula.most_tokens,
            most_rows: model.most_rows(),
            ranks: formula.kind == Purpose::Ranking,
            device: model.device().to_owned(),
            timing,
        };
        Ok(Runnable { model, described })
    }
}

pub(crate) fn tell(arguments: &WorkerArguments, error: &dyn Error, to: &mut dyn Write) -> io::Result<()> {
    let WorkerArguments { command: None, package: Some(_), listen: None, .. } = arguments else { return Ok(()) };
    send(to, &Message::Failed { id: 0, reason: error.to_string() })
}

fn untied(error: Box<dyn Error + Send + Sync>) -> Box<dyn Error> {
    error
}

fn worker(arguments: &WorkerArguments, folder: &Path, library: &Path, ending: WayOut) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let (token, device) = (arguments.token.clone(), arguments.device.into());
    if let Some(address) = &arguments.listen {
        let vigil = Vigil::begin(&clock);
        let watch = vigil.watch();
        let watching = spawned("sift-model-vigil", move || watch.keep(CutOff { log: &mut io::stderr(), ending }))?;
        drop(watching);
        let loaded = Preparing { folder, library, device, clock: &clock }.runnable();
        let Runnable { model, described } = loaded.map_err(untied)?;
        return Ok(listen(&model.watched(vigil), &described, &token, address, &mut io::stderr())?);
    }
    let (folder, library, ticking) = (folder.to_owned(), library.to_owned(), Arc::clone(&clock));
    let cutting = CutOff { log: &mut io::stderr(), ending };
    let served = tethered(io::stdin(), &clock, cutting, move |calls| {
        let preparing = Preparing { folder: &folder, library: &library, device, clock: &ticking };
        let Runnable { model, described } = preparing.runnable()?;
        Ok(serve(&model, &described, &token, calls, &mut io::stdout().lock())?)
    })?;
    served.map_err(untied)
}
