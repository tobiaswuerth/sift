use std::ffi::{OsStr, OsString};
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, spanned};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_engine::routes::{WorkerFolders, worker_folders};
use sift_model::engines::has_engine;
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_model::reading_folder::{ReadingFolder, ReadingPart};
use sift_model::supplied::folders;
use sift_model::trial::untried;
use sift_start::{Consulted, Consulting, LibraryPath, consult, consult_beside};

use crate::watching::{Look, watched};

const BUILDING: Duration = Duration::from_mins(35);
const MEASURING: Duration = Duration::from_mins(10);
const MEASURED_KINDS: [&str; 2] = ["reading", "describing"];
const MOST_BUILT_SAYS: usize = 1 << 20;
const BUILDER: &str = "trtexec";
const NO_BUILDER: &str = "a GPU runs a reading model on engines that TensorRT's own builder makes from it, and none \
                          is here: name the program `trtexec` of TensorRT with `--builder FILE`";
const NOTHING_SAID: &str = "it said nothing";

pub struct EngineAsked<'a> {
    pub package: &'a Path,
    pub builder: &'a Path,
}

pub struct TrialAsked<'a> {
    pub package: &'a Path,
    pub engine: &'a Path,
}

pub struct TrialRunner<'a> {
    pub program: &'a Path,
    pub home: &'a Home,
    pub searched: Option<&'a OsStr>,
}

pub trait TrialRun {
    fn run(&self, asked: &TrialAsked<'_>) -> Result<(), Fault>;
}

pub struct EngineMaker<'a> {
    pub probe: &'a dyn Fn() -> Result<Gpu, Fault>,
    pub builder: &'a dyn Fn() -> Result<PathBuf, Fault>,
    pub build: &'a dyn Fn(&EngineAsked<'_>) -> Result<(), Fault>,
    pub measure: &'a dyn TrialRun,
    pub look: Look<'a>,
}

fn unshown(error: impl Display) -> Fault {
    Fault::Failed(format!("what sift has to say could not be written: {error}"))
}

impl EngineMaker<'_> {
    fn say(&mut self, text: &str) -> Result<(), Fault> {
        writeln!(self.look.said, "{text}").map_err(unshown)
    }

    fn build_part(&mut self, part: ReadingPart<'_>, builder: &Path, clock: &dyn Clock) -> Result<(), Fault> {
        let (package, began) = (part.folder, clock.now());
        let (act, look) = (self.build, Look { said: &mut *self.look.said, every: self.look.every });
        let ended = watched(look, clock, None, || act(&EngineAsked { package, builder })).map_err(unshown)?;
        ended.map_err(|why| {
            let named = format!("the {} package {}", part.kind, package.display());
            Fault::Failed(format!("the engine of {named} was not built, and nothing was set: {why}"))
        })?;
        let took = clock.now().since(began);
        self.say(&format!("  built in {}", spanned(Duration::from_secs(took.as_secs().max(1)))))
    }

    fn measure_set(&mut self, part: ReadingPart<'_>, engine: &Path, clock: &dyn Clock) -> Result<usize, Fault> {
        self.say(&format!("Measuring what the engine of the {} package holds of the GPU's memory", part.kind))?;
        let (act, look) = (self.measure, Look { said: &mut *self.look.said, every: self.look.every });
        let asked = TrialAsked { package: part.folder, engine };
        match watched(look, clock, None, || act.run(&asked)).map_err(unshown)? {
            Ok(()) => self.say("  measured").map(|()| 1),
            Err(why) => {
                let unsure = "not measured, and other models on this GPU may then take its room";
                self.say(&format!("  {unsure}: {why}")).map(|()| 0)
            }
        }
    }

    fn measure_parts(&mut self, home: &Home, parts: &[ReadingPart<'_>], gpu: &Gpu) -> Result<usize, Fault> {
        let mut measured = 0_usize;
        for part in parts.iter().filter(|part| MEASURED_KINDS.contains(&part.kind)) {
            for engine in untried(home.files.as_ref(), part.folder, &gpu.name)? {
                measured = measured.saturating_add(self.measure_set(*part, &engine, home.clock.as_ref())?);
            }
        }
        Ok(measured)
    }
}

pub(crate) fn make_ready(home: &Home, model: &ReadingFolder, maker: &mut EngineMaker<'_>) -> Result<String, Fault> {
    let gpu = (maker.probe)()?;
    let parts = model.parts();
    let mut lacking = Vec::new();
    for part in &parts {
        if !has_engine(home.files.as_ref(), part.folder, &gpu.name)? {
            lacking.push(*part);
        }
    }
    let there = parts.len().saturating_sub(lacking.len());
    if let Some(builder) = (!lacking.is_empty()).then(|| (maker.builder)()).transpose()? {
        for part in &lacking {
            maker.say(&format!("Building the engine of the {} package for the {}", part.kind, gpu.name))?;
            maker.build_part(*part, &builder, home.clock.as_ref())?;
        }
    }
    let built = format!("{} built, {there} there before", lacking.len());
    let measured = maker.measure_parts(home, &parts, &gpu)?;
    Ok(if measured == 0 { built } else { format!("{built}, {measured} measured") })
}

pub fn found_builder(home: &Home, named: Option<&Path>, searched: &[PathBuf]) -> Result<PathBuf, Fault> {
    if let Some(named) = named {
        return std::path::absolute(named).map_err(Fault::refused);
    }
    let runtimes = home.folder.join(RUNTIMES);
    let supplied = folders(ModelRoute::TensorRt).into_iter().map(|name| runtimes.join(name));
    let program = format!("{BUILDER}{}", std::env::consts::EXE_SUFFIX);
    let mut places = supplied.chain(searched.iter().cloned()).map(|folder| folder.join(&program));
    places.find(|place| place.is_file()).ok_or_else(|| Fault::Refused(NO_BUILDER.to_owned()))
}

pub fn run_builder(program: &Path, asked: &EngineAsked<'_>, clock: &dyn Clock) -> Result<(), Fault> {
    let named = [("--package", asked.package), ("--builder", asked.builder)];
    let given = named.into_iter().flat_map(|(option, path)| [OsString::from(option), path.as_os_str().to_owned()]);
    let arguments: Vec<OsString> = std::iter::once(OsString::from("engine")).chain(given).collect();
    let consulting = Consulting { clock, deadline: Deadline::within(clock, BUILDING), most: MOST_BUILT_SAYS };
    ended_well(consult(program, &arguments, &consulting).map_err(Fault::failed)?)
}

fn ended_well(Consulted { code, output }: Consulted) -> Result<(), Fault> {
    if code == Some(0) {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output);
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    Err(Fault::Failed(last.unwrap_or(NOTHING_SAID).to_owned()))
}

impl TrialRun for TrialRunner<'_> {
    fn run(&self, asked: &TrialAsked<'_>) -> Result<(), Fault> {
        run_trial(self, asked)
    }
}

fn run_trial(runner: &TrialRunner<'_>, asked: &TrialAsked<'_>) -> Result<(), Fault> {
    let clock = runner.home.clock.as_ref();
    let WorkerFolders { runtime, libraries } = worker_folders(runner.home, ModelRoute::TensorRt)?;
    let beside = [("--runtime", runtime.as_deref()), ("--libraries", libraries.as_deref())];
    let given = beside.into_iter().filter_map(|(option, folder)| Some([OsString::from(option), folder?.into()]));
    let named = [("--package", asked.package), ("--engine", asked.engine)];
    let tried = named.into_iter().flat_map(|(option, path)| [OsString::from(option), path.as_os_str().to_owned()]);
    let arguments: Vec<OsString> =
        given.flatten().chain(std::iter::once(OsString::from("trial"))).chain(tried).collect();
    let consulting = Consulting { clock, deadline: Deadline::within(clock, MEASURING), most: MOST_BUILT_SAYS };
    let sought = libraries.as_deref().map(|folder| LibraryPath { folder, inherited: runner.searched });
    let consulted = consult_beside(runner.program, &arguments, sought, &consulting);
    ended_well(consulted.map_err(Fault::failed)?)
}
