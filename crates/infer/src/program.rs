use std::error::Error;
use std::io::{self, Write};
use std::net::TcpListener;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use clap::{Args, Parser, Subcommand, ValueEnum};
use sift_core::time::{Clock, Deadline};
use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::board::Board;
use sift_fetch::https::secure;
use sift_fetch::named::{Bringing, CHECK_PATIENCE, STALL_PATIENCE, Wish, announce};
use sift_fetch::screen::Screen;
use sift_infer::listening::{ModelDoor, Runnable, WorkerLog};
use sift_infer::loaded::Loaded;
use sift_infer::page_door::{ReadingService, ReadyPlaces};
use sift_infer::pages::{IDLE_SIGN, PageServing};
use sift_infer::serve::{MOST_TOKEN, ModelServing};
use sift_infer::session::staffing::Staffing;
use sift_infer::session::{Runtime, check_provider};
use sift_infer::tether::{CutOff, Vigil, WayOut, attended};
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::offered;
use sift_model::package::{Package, Trust};
use sift_model::provided::PROVIDED;
use sift_model::reading_package::ReadingPackage;
use sift_proto::message::{Message, Model, ModelWork};
use sift_proto::stream::send;
use sift_sched::pool::spawned;
use sift_start::SEARCH_PATH;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_tls::identity::{Presented, Sourced};
use sift_tls::mistrust::Mistrust;
use sift_tls::pem::pem;

use crate::scanning::ScanPreparing;

const CALL_PATIENCE: Duration = Duration::from_mins(10);
const NEEDS_LAYOUT: &str =
    "a reading model finds a page's regions with its layout model: give --layout FOLDER, the package of that model";

#[cfg(windows)]
const fn library_name() -> &'static str {
    "onnxruntime.dll"
}

#[cfg(not(windows))]
const fn library_name() -> &'static str {
    "libonnxruntime.so.1.32.0"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum RouteChoice {
    Tensorrt,
    Rtx,
    Cpu,
}

impl From<RouteChoice> for ModelRoute {
    fn from(route: RouteChoice) -> Self {
        match route {
            RouteChoice::Tensorrt => Self::TensorRt,
            RouteChoice::Rtx => Self::Rtx,
            RouteChoice::Cpu => Self::Cpu,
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
    #[arg(
        long,
        requires = "package",
        help = "The folder of the layout model's package, with which a reading model finds a page's regions"
    )]
    pub(crate) layout: Option<PathBuf>,
    #[arg(
        long,
        requires = "layout",
        help = "The folder of the line model's package, which reads the text of a page line by line in place of the reading model"
    )]
    pub(crate) lines: Option<PathBuf>,
    #[arg(long, default_value = "", help = "The token a caller must present")]
    pub(crate) token: String,
    #[arg(long, requires_all = ["package", "token", "certificate", "key"], help = "Answer other machines on this address (host:port), over TLS, instead of the caller that started it")]
    pub(crate) listen: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        requires = "listen",
        help = "The certificate a listening worker shows, with its chain, in PEM, no authority's"
    )]
    pub(crate) certificate: Option<PathBuf>,
    #[arg(long, value_name = "FILE", requires = "listen", help = "That certificate's private key, in PEM")]
    pub(crate) key: Option<PathBuf>,
    #[arg(long, value_enum, default_value = "cpu", help = "Run the model on this route, and on no other")]
    pub(crate) device: RouteChoice,
    #[arg(long, help = "The folder of the route's libraries, which must be on the system's search path for libraries")]
    pub(crate) libraries: Option<PathBuf>,
    #[arg(
        long,
        value_name = "COUNT",
        help = "The most threads the model takes on the processor (default: one for each core)"
    )]
    pub(crate) threads: Option<NonZeroU32>,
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
    #[arg(long, help = "The most rows the engine takes at once; fewer rows hold less of the GPU's memory")]
    pub(crate) rows: Option<u32>,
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

#[derive(Clone)]
pub(crate) struct RuntimePlace {
    library: PathBuf,
    providers: PathBuf,
}

pub(crate) fn located(
    arguments: &WorkerArguments,
    exe: io::Result<PathBuf>,
    searched: &[PathBuf],
) -> io::Result<RuntimePlace> {
    let own = if let Some(folder) = &arguments.runtime {
        folder.clone()
    } else {
        let here = PathBuf::from(".");
        exe?.parent().map_or(here, Path::to_path_buf)
    };
    let Some(folder) = &arguments.libraries else {
        return Ok(RuntimePlace { library: own.join(library_name()), providers: own });
    };
    if !searched.contains(folder) {
        let folder = folder.display();
        let unsought = format!("the system does not search {folder} for libraries: put it into {SEARCH_PATH} first");
        return Err(io::Error::new(io::ErrorKind::InvalidInput, unsought));
    }
    let brought = folder.join(library_name());
    let library = if brought.is_file() { brought } else { own.join(library_name()) };
    Ok(RuntimePlace { library, providers: folder.clone() })
}

pub(crate) fn run(arguments: &WorkerArguments, located: &RuntimePlace, ending: WayOut) -> Result<(), Box<dyn Error>> {
    if arguments.command.is_some() && (arguments.package.is_some() || !arguments.token.is_empty()) {
        let twofold = "a command runs no model: give --package, --listen and --token without one";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, twofold).into());
    }
    if arguments.token.len() > MOST_TOKEN {
        let long = format!("the token has {} bytes: give one of at most {MOST_TOKEN}", arguments.token.len());
        return Err(io::Error::new(io::ErrorKind::InvalidInput, long).into());
    }
    match &arguments.command {
        Some(PackCommand::Entry(entry)) => print_entry(entry),
        Some(PackCommand::Pack(pack)) => pack_model(pack, located, ending),
        Some(PackCommand::Engine(engine)) => run_engine(engine),
        Some(PackCommand::Fetch(fetch)) => fetch_package(fetch),
        None => {
            let Some(folder) = &arguments.package else {
                let missing = "give --package FOLDER to run a model or the pack subcommand";
                return Err(io::Error::new(io::ErrorKind::InvalidInput, missing).into());
            };
            worker(arguments, folder, located, ending)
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

fn run_engine(engine: &EngineArguments) -> Result<(), Box<dyn Error>> {
    let (package, builder) = (engine.package.as_path(), engine.builder.as_path());
    let built = match engine.rows {
        Some(rows) => sift_infer::pack::engine_at(package, builder, rows)?,
        None => sift_infer::pack::engine(package, builder)?,
    };
    let mut shown = io::stdout().lock();
    writeln!(shown, "{}", built.folder.display())?;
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

struct Preparing<'a> {
    folder: &'a Path,
    located: &'a RuntimePlace,
    route: ModelRoute,
    staffing: Staffing,
    clock: &'a Arc<dyn Clock>,
}

impl Preparing<'_> {
    fn runnable(&self) -> Result<Runnable, Box<dyn Error + Send + Sync>> {
        check_provider(self.route, &self.located.providers)?;
        let runtime = self.staffing.staff(&Runtime::open(&self.located.library)?.provided(&self.located.providers));
        let files = Disk::from(Arc::clone(self.clock));
        let deadline = Deadline::within(self.clock.as_ref(), CALL_PATIENCE);
        let package = Package::open(&files, self.folder, Trust::Contents, deadline).map_err(|unfit| {
            let reads = ReadingPackage::is_one(&files, self.folder, deadline);
            let lone = io::Error::new(io::ErrorKind::InvalidInput, NEEDS_LAYOUT);
            if matches!(reads, Ok(true)) { Box::<dyn Error + Send + Sync>::from(lone) } else { unfit.into() }
        })?;
        let model = Loaded::load(&package, &runtime, self.route)?;
        let timing = model.measure(self.clock.as_ref())?;
        let formula = package.formula();
        let described = Model {
            front: package.name(),
            weights: package.name(),
            width: formula.width,
            most_tokens: formula.longest_row(),
            most_rows: model.most_rows(),
            work: match formula.kind {
                Purpose::Embedding => ModelWork::Embeds,
                Purpose::Ranking => ModelWork::Ranks,
            },
            device: self.staffing.told(self.route, model.device(), &runtime),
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

fn presented(certificate: &Path, key: &Path, clock: &Arc<dyn Clock>) -> Result<Presented, Mistrust> {
    let files = Disk::from(Arc::clone(clock));
    let (shown, proof) = (pem(&files, clock.as_ref(), certificate)?, pem(&files, clock.as_ref(), key)?);
    Presented::read(&Sourced { file: certificate, bytes: &shown }, &Sourced { file: key, bytes: &proof })
}

fn door(
    arguments: &WorkerArguments,
    clock: &Arc<dyn Clock>,
    ending: WayOut,
) -> Result<Option<ModelDoor>, Box<dyn Error>> {
    let WorkerArguments { listen: Some(address), certificate: Some(certificate), key: Some(key), .. } = arguments
    else {
        return Ok(None);
    };
    let token = arguments.token.clone();
    if token.is_empty() {
        let reason = "other machines are answered only with a token: give --token";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, reason).into());
    }
    let presented = presented(certificate, key, clock)?;
    let listener = TcpListener::bind(address)?;
    let log: WorkerLog = Arc::new(Mutex::new(Box::new(io::stderr())));
    Ok(Some(ModelDoor { listener, token, presented, clock: Arc::clone(clock), log, ending }))
}

fn scan_worker(
    scans: ScanPreparing,
    door: Option<ModelDoor>,
    token: String,
    ending: WayOut,
) -> Result<(), Box<dyn Error>> {
    if let Some(door) = door {
        return door.serve(|| ReadingService::load(Box::new(move || scans.ready()))).map_err(untied);
    }
    let (clock, serving) = (Arc::clone(&scans.clock), Arc::clone(&scans.clock));
    let cutting = CutOff { log: &mut io::stderr(), ending };
    let load = move || scans.ready();
    let served = attended(io::stdin(), &clock, cutting, load, move |held: &mut ReadyPlaces, calls| {
        let ReadyPlaces { places, described } = held;
        let decoder = places.as_mut();
        let reading = PageServing { decoder, described, clock: &serving, journal: None, idle_sign: IDLE_SIGN };
        reading.serve(&token, calls, &mut io::stdout().lock())
    })?;
    served.map_err(untied)
}

fn worker(
    arguments: &WorkerArguments,
    folder: &Path,
    located: &RuntimePlace,
    ending: WayOut,
) -> Result<(), Box<dyn Error>> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let (token, route) = (arguments.token.clone(), arguments.device.into());
    let staffing = Staffing { most: arguments.threads };
    let door = door(arguments, &clock, ending)?;
    if let Some(layout) = arguments.layout.clone() {
        let (reader, library) = (folder.to_owned(), located.library.clone());
        let scans = ScanPreparing { reader, layout, lines: arguments.lines.clone(), library, route, staffing, clock };
        return scan_worker(scans, door, token, ending);
    }
    if let Some(door) = door {
        let served = door.serve(|| Preparing { folder, located, route, staffing, clock: &clock }.runnable());
        return served.map_err(untied);
    }
    let (folder, located) = (folder.to_owned(), located.clone());
    let (loading, serving) = (Arc::clone(&clock), Arc::clone(&clock));
    let cutting = CutOff { log: &mut io::stderr(), ending };
    let load = move || Preparing { folder: &folder, located: &located, route, staffing, clock: &loading }.runnable();
    let served = attended(io::stdin(), &clock, cutting, load, move |held: &mut Runnable, calls| {
        let Runnable { model, described } = held;
        ModelServing { model, described, clock: &serving, journal: None }.serve(&token, calls, &mut io::stdout().lock())
    })?;
    served.map_err(untied)
}
