use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_model::libraries::ModelRoute;
use sift_model::supplied::folders;
use sift_start::{Consulted, Consulting, consult};

const BUILDING: Duration = Duration::from_mins(35);
const MOST_BUILT_SAYS: usize = 1 << 20;
const BUILDER: &str = "trtexec";
const NO_BUILDER: &str = "a GPU runs a model by TensorRT on engines that its own builder makes from it, and none is \
                          here: put the folder that holds the program `trtexec` of TensorRT on the search path";
const NOTHING_SAID: &str = "it said nothing";

pub struct EngineAsked<'a> {
    pub package: &'a Path,
    pub builder: &'a Path,
}

pub trait EngineMaker {
    fn builder(&self) -> Result<PathBuf, Fault>;

    fn build(&self, asked: &EngineAsked<'_>) -> Result<(), Fault>;
}

pub struct InstalledMaker<'a> {
    pub home: &'a Home,
    pub searched: OsString,
    pub worker: PathBuf,
    pub clock: &'a dyn Clock,
}

impl EngineMaker for InstalledMaker<'_> {
    fn builder(&self) -> Result<PathBuf, Fault> {
        let runtimes = self.home.folder.join(RUNTIMES);
        let supplied = folders(ModelRoute::TensorRt).into_iter().map(|name| runtimes.join(name));
        let program = format!("{BUILDER}{}", std::env::consts::EXE_SUFFIX);
        let mut places = supplied.chain(std::env::split_paths(&self.searched)).map(|folder| folder.join(&program));
        places.find(|place| place.is_file()).ok_or_else(|| Fault::Refused(NO_BUILDER.to_owned()))
    }

    fn build(&self, asked: &EngineAsked<'_>) -> Result<(), Fault> {
        let named = [("--package", asked.package), ("--builder", asked.builder)];
        let given = named.into_iter().flat_map(|(option, path)| [OsString::from(option), path.as_os_str().to_owned()]);
        let arguments: Vec<OsString> = std::iter::once(OsString::from("engine")).chain(given).collect();
        let deadline = Deadline::within(self.clock, BUILDING);
        let consulting = Consulting { clock: self.clock, deadline, most: MOST_BUILT_SAYS };
        require_good_end(consult(&self.worker, &arguments, &consulting).map_err(Fault::failed)?)
    }
}

fn require_good_end(Consulted { code, output }: Consulted) -> Result<(), Fault> {
    if code == Some(0) {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output);
    let last = said.lines().rev().find(|line| !line.trim().is_empty());
    Err(Fault::Failed(last.unwrap_or(NOTHING_SAID).to_owned()))
}
