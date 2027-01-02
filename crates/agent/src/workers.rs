use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::Clock;
use sift_plan::hosting::DevicePlace;
use sift_start::{LibraryPath, OnDevice, Watched, await_end, spawn_on, watched};

use crate::grouping::floats_in;
use crate::known::WorkerKey;

const PIPELESS: &str = "the model worker was started without its pipes";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkerLeave {
    AtOnce,
    InOrder,
}

pub struct WorkerWires {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
    pub end: Box<dyn FnMut(WorkerLeave) + Send>,
    pub worked: Box<dyn Fn() -> Option<u64> + Send>,
}

pub trait WorkerStarter: Send {
    fn start(&self, worker: WorkerKey) -> io::Result<WorkerWires>;
}

pub struct ProgramStarter {
    pub program: PathBuf,
    pub runtime: Option<PathBuf>,
    pub libraries: Option<PathBuf>,
    pub checks: Option<PathBuf>,
    pub searched: Option<OsString>,
    pub clock: Arc<dyn Clock>,
}

impl WorkerStarter for ProgramStarter {
    fn start(&self, worker: WorkerKey) -> io::Result<WorkerWires> {
        let mut arguments: Vec<OsString> = Vec::new();
        let folders = [("--runtime", &self.runtime), ("--libraries", &self.libraries), ("--checks", &self.checks)];
        for (flag, folder) in folders {
            if let Some(folder) = folder {
                arguments.extend([OsString::from(flag), folder.clone().into_os_string()]);
            }
        }
        let card = match worker.device.place {
            DevicePlace::Card(number) => Some(number),
            DevicePlace::Processor => None,
        };
        let sought =
            self.libraries.as_deref().map(|folder| LibraryPath { folder, inherited: self.searched.as_deref() });
        let on = OnDevice { sought, card, floats: floats_in(worker.group) };
        let mut child = spawn_on(&self.program, &arguments, &on).map_err(io::Error::other)?;
        let seen = watched(&child);
        let used = move || seen.as_ref().and_then(Watched::worked);
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (to, from) = pipes.ok_or_else(|| io::Error::other(PIPELESS))?;
        let clock = Arc::clone(&self.clock);
        let end = move |leave: WorkerLeave| {
            if leave == WorkerLeave::InOrder {
                await_end(clock.as_ref(), &mut || child.try_wait().is_ok_and(|ended| ended.is_none()));
            }
            drop(child.kill());
            await_end(clock.as_ref(), &mut || child.try_wait().is_ok_and(|ended| ended.is_none()));
        };
        Ok(WorkerWires { to: Box::new(to), from: Box::new(from), end: Box::new(end), worked: Box::new(used) })
    }
}
