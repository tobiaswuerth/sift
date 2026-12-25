use std::error::Error;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::Args;
use sift_core::time::{Clock, Deadline};
use sift_infer::engine_sizes::{GpuBench, Ladder};
use sift_infer::pack::{engine, engine_at};
use sift_infer::session::{Runtime, check_provider};
use sift_infer::trial::EngineTrying;
use sift_model::libraries::ModelRoute;
use sift_model::package::{Package, Trust};
use sift_model::rung::Rung;
use sift_model::trial::TRIAL_RECORD;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::publish::cleared;

use crate::place::RuntimePlace;

const ENGINE_CONTEXT: &str = "context.onnx";
const PACKAGE_OPENING: Duration = Duration::from_mins(5);

#[derive(Args)]
pub(crate) struct EngineArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The TensorRT command-line builder, such as trtexec")]
    pub(crate) builder: PathBuf,
    #[arg(long, help = "The most rows the engine takes at once; fewer rows hold less of the GPU's memory")]
    pub(crate) rows: Option<u32>,
    #[arg(
        long,
        conflicts_with = "rows",
        help = "Build the sizes from few rows to many, try each on this GPU, and end where the next has no room or runs far slower, which is then removed"
    )]
    pub(crate) fit: bool,
}

#[derive(Args)]
pub(crate) struct TrialArguments {
    #[arg(long, help = "The package folder, named by the hash of its contents")]
    pub(crate) package: PathBuf,
    #[arg(long, help = "The folder of one engine of that package, which holds its context")]
    pub(crate) engine: PathBuf,
}

pub(crate) fn run_engine(
    wanted: &EngineArguments,
    located: &RuntimePlace,
    shown: &mut dyn Write,
) -> Result<(), Box<dyn Error>> {
    let (package, builder) = (wanted.package.as_path(), wanted.builder.as_path());
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    if wanted.fit {
        check_provider(ModelRoute::TensorRt, &located.providers)?;
        let deadline = Deadline::within(clock.as_ref(), PACKAGE_OPENING);
        let opened = Package::open(&files, package, Trust::Contents, deadline)?;
        let RuntimePlace { program: trying, gpu, .. } = located;
        let (runtime, libraries) = (located.runtime.as_deref(), located.libraries.as_deref());
        let bench = GpuBench { gpu, builder, package, trying, runtime, libraries, clock: clock.as_ref() };
        let (kind, tokens) = (opened.formula().kind, opened.formula().longest_row());
        let ladder = Ladder { kind, tokens, files: &files, bench: &bench };
        return Ok(ladder.climb(shown)?);
    }
    let built = wanted.rows.map_or_else(|| engine(package, builder), |rows| engine_at(package, builder, rows))?;
    cleared(&files, &built.folder.join(TRIAL_RECORD))?;
    writeln!(shown, "{}", built.folder.display())?;
    Ok(())
}

pub(crate) fn try_engine(
    trial: &TrialArguments,
    located: &RuntimePlace,
    shown: &mut dyn Write,
) -> Result<(), Box<dyn Error>> {
    check_provider(ModelRoute::TensorRt, &located.providers)?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), PACKAGE_OPENING);
    let package = Package::open(&files, &trial.package, Trust::Contents, deadline)?;
    let runtime = Runtime::open(&located.library)?.provided(&located.providers);
    let context = trial.engine.join(ENGINE_CONTEXT);
    let reckoned = Rung::beside(&files, &context, deadline)?.needs(package.formula().kind);
    let free = || located.gpu.free(clock.as_ref());
    let trying =
        EngineTrying { files: &files, clock: clock.as_ref(), formula: package.formula(), free: &free, reckoned };
    Ok(trying.note(&trial.engine, || runtime.engine(&package, &context), shown)?)
}
