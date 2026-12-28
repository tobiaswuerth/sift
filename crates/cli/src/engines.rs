use std::ffi::OsString;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, spanned};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_model::engines::has_engine;
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_model::reading_folder::{ReadingFolder, ReadingPart};
use sift_model::supplied::folders;
use sift_start::{Consulted, Consulting, consult};

use crate::watching::{Look, watched};

const BUILDING: Duration = Duration::from_mins(35);
const MOST_BUILT_SAYS: usize = 1 << 20;
const BUILDER: &str = "trtexec";
const NO_BUILDER: &str = "a GPU runs a reading model on engines that TensorRT's own builder makes from it, and none \
                          is here: name the program `trtexec` of TensorRT with `--builder FILE`";
const NOTHING_SAID: &str = "it said nothing";

pub struct EngineAsked<'a> {
    pub package: &'a Path,
    pub builder: &'a Path,
}

pub struct EngineMaker<'a> {
    pub probe: &'a dyn Fn() -> Result<Gpu, Fault>,
    pub builder: &'a dyn Fn() -> Result<PathBuf, Fault>,
    pub build: &'a dyn Fn(&EngineAsked<'_>) -> Result<(), Fault>,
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
    Ok(format!("{} built, {there} there before", lacking.len()))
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
    require_good_end(consult(program, &arguments, &consulting).map_err(Fault::failed)?)
}

fn require_good_end(Consulted { code, output }: Consulted) -> Result<(), Fault> {
    if code == Some(0) {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output);
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    Err(Fault::Failed(last.unwrap_or(NOTHING_SAID).to_owned()))
}
