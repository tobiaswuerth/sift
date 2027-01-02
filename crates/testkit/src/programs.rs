use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_agent::grouping::group_of;
use sift_agent::known::{MACHINE, WorkerKey};
use sift_agent::workers::{ProgramStarter, WorkerLeave, WorkerStarter, WorkerWires};
use sift_plan::hosting::{DeviceId, DevicePlace};
use sift_proto::stream::{receive, send};
use sift_proto::worker::{ModelForm, ModelKind, WorkerNews, WorkerOrder};
use sift_store::clock::SystemClock;

const SCRIPT_ENDING: &str = if cfg!(windows) { ".cmd" } else { "" };
const REACH: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Companion {
    name: &'static str,
    named: &'static str,
    package: &'static str,
}

pub const MODEL_WORKER: Companion = Companion { name: "sift-model", named: "SIFT_TEST_MODEL", package: "sift-infer" };
pub const CONVERT_WORKER: Companion =
    Companion { name: "sift-convert", named: "SIFT_TEST_CONVERT", package: "sift-convert" };

#[derive(Clone, Debug)]
pub struct Unbuilt {
    reason: String,
}

impl fmt::Display for Unbuilt {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(&self.reason)
    }
}

impl Error for Unbuilt {}

impl Companion {
    pub fn found(&self) -> Result<PathBuf, Unbuilt> {
        let named = std::env::var_os(self.named).map(PathBuf::from);
        let tests = std::env::current_exe().unwrap_or_default();
        self.located(named.as_deref(), &tests)
    }

    pub fn located(&self, named: Option<&Path>, tests: &Path) -> Result<PathBuf, Unbuilt> {
        let Self { name, named: variable, package } = self;
        let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let beside = tests.ancestors().skip(1).take(REACH).map(|folder| folder.join(&file));
        let lying = named.map(Path::to_path_buf).into_iter().chain(beside).find(|path| path.is_file());
        lying.ok_or_else(|| Unbuilt {
            reason: format!(
                "{name} is not built: run `cargo build --locked -p {package} --bin {name}`, or name the program by \
                 {variable}"
            ),
        })
    }
}

#[cfg(windows)]
fn script(says: &str, code: u8) -> String {
    format!("@echo {says}\r\n@exit /b {code}\r\n")
}

#[cfg(unix)]
fn script(says: &str, code: u8) -> String {
    format!("#!/bin/sh\necho '{says}'\nexit {code}\n")
}

pub fn standing_in(folder: &Path, name: &str, says: &str, code: u8) -> Result<PathBuf, std::io::Error> {
    let place = folder.join(format!("{name}{SCRIPT_ENDING}"));
    fs::write(&place, script(says, code))?;
    allow(&place)?;
    Ok(place)
}

#[cfg(unix)]
pub const PROGRAM_AS_INPUT: &str = "/proc/self/fd/0";

#[cfg(unix)]
pub fn vanished(program: &Path, folder: &Path) -> Result<fs::File, std::io::Error> {
    let copy = folder.join("vanished");
    fs::copy(program, &copy)?;
    let opened = fs::File::open(&copy)?;
    fs::remove_file(&copy)?;
    Ok(opened)
}

#[cfg(unix)]
fn allow(place: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(place, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn allow(place: &Path) -> std::io::Result<()> {
    fs::metadata(place).map(drop)
}

pub struct WorkerTalk {
    wires: WorkerWires,
}

impl WorkerTalk {
    #[must_use]
    pub const fn over(wires: WorkerWires) -> Self {
        Self { wires }
    }

    pub fn started(program: &Path, runtime: Option<&Path>) -> io::Result<Self> {
        let starter = ProgramStarter {
            program: program.to_path_buf(),
            runtime: runtime.map(Path::to_path_buf),
            libraries: None,
            checks: None,
            searched: None,
            clock: Arc::new(SystemClock::default()),
        };
        let device = DeviceId { machine: MACHINE, place: DevicePlace::Processor };
        starter
            .start(WorkerKey { group: group_of(ModelKind::Embedding, &ModelForm::Graph { threads: 1 }), device })
            .map(Self::over)
    }

    pub fn tell(&mut self, order: &WorkerOrder) -> io::Result<()> {
        send(&mut self.wires.to, order)
    }

    pub fn hear(&mut self) -> io::Result<Option<WorkerNews>> {
        loop {
            let news = receive::<WorkerNews>(&mut self.wires.from)?;
            if !matches!(news, Some(WorkerNews::Sign(_))) {
                return Ok(news);
            }
        }
    }
}

impl Drop for WorkerTalk {
    fn drop(&mut self) {
        (self.wires.end)(WorkerLeave::AtOnce);
    }
}
