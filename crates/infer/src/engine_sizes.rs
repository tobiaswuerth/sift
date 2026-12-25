use std::ffi::OsString;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::formula::Purpose;
use sift_model::gpu::{Misfit, gigabytes};
use sift_model::rung::{Rung, rungs, usual};
use sift_model::trial::{EngineTrial, TRIAL_RECORD};
use sift_start::{Consulting, StartFault, consult};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::publish::cleared;

use crate::pack::{PackFault, engine_at};
use crate::room::GpuAsked;
use crate::trial::{TrialFault, trial_told};

const BUILDS_A_SIZE: usize = 2;
const SLOW_PARTS: u32 = 4;
const TRIAL_PATIENCE: Duration = Duration::from_mins(5);
const MOST_TRIAL_SAID: usize = 4 << 10;

#[derive(Debug)]
pub enum FitFault {
    Driver(StartFault),
    Unbuilt(PackFault),
    Untried(TrialFault),
    Unremoved(Failure),
    Roomless(Misfit),
    Unsaid(io::Error),
}

impl fmt::Display for FitFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Driver(fault) => {
                write!(shown, "the driver does not say how much of the GPU's memory is free: {fault}")
            }
            Self::Unbuilt(fault) => write!(shown, "{fault}"),
            Self::Untried(fault) => write!(shown, "{fault}"),
            Self::Unremoved(failure) => {
                write!(shown, "what lies beside an engine from before cannot be removed: {failure}")
            }
            Self::Roomless(misfit) => write!(shown, "no engine fits this GPU now: of the smallest one, {misfit}"),
            Self::Unsaid(error) => write!(shown, "what was built cannot be told: {error}"),
        }
    }
}

impl std::error::Error for FitFault {}

pub trait EngineBench {
    fn free(&self) -> Result<u64, StartFault>;

    fn build(&self, rows: u32) -> Result<PathBuf, PackFault>;

    fn tried(&self, engine: &Path) -> Result<EngineTrial, TrialFault>;
}

pub struct GpuBench<'a> {
    pub gpu: &'a GpuAsked,
    pub builder: &'a Path,
    pub package: &'a Path,
    pub trying: &'a Path,
    pub runtime: Option<&'a Path>,
    pub libraries: Option<&'a Path>,
    pub clock: &'a dyn Clock,
}

impl EngineBench for GpuBench<'_> {
    fn free(&self) -> Result<u64, StartFault> {
        self.gpu.free(self.clock)
    }

    fn build(&self, rows: u32) -> Result<PathBuf, PackFault> {
        engine_at(self.package, self.builder, rows).map(|built| built.folder)
    }

    fn tried(&self, engine: &Path) -> Result<EngineTrial, TrialFault> {
        let folders = [("--runtime", self.runtime), ("--libraries", self.libraries)];
        let given = folders.into_iter().filter_map(|(option, folder)| Some([OsString::from(option), folder?.into()]));
        let asked = ["trial".into(), "--package".into(), self.package.into(), "--engine".into(), engine.into()];
        let arguments: Vec<OsString> = given.flatten().chain(asked).collect();
        let deadline = Deadline::within(self.clock, TRIAL_PATIENCE);
        trial_told(consult(self.trying, &arguments, &Consulting { clock: self.clock, deadline, most: MOST_TRIAL_SAID }))
    }
}

#[derive(Clone, Copy)]
pub struct Ladder<'a> {
    pub kind: Purpose,
    pub tokens: u32,
    pub files: &'a dyn Files,
    pub bench: &'a dyn EngineBench,
}

impl Ladder<'_> {
    pub fn climb(self, shown: &mut dyn Write) -> Result<(), FitFault> {
        let mut best: Option<EngineTrial> = None;
        for rows in rungs(self.kind).iter().copied().filter(|rows| *rows <= usual(self.kind)) {
            let free = self.bench.free().map_err(FitFault::Driver)?;
            if let Err(misfit) = (Rung { rows, tokens: self.tokens }).fits(self.kind, free) {
                best.ok_or_else(|| FitFault::Roomless(misfit.clone()))?;
                return writeln!(shown, "{rows} rows: not built, since {misfit}").map_err(FitFault::Unsaid);
            }
            let Some(trial) = self.sound(rows, best)? else {
                let said =
                    "built twice and removed, since it ran far slower than a smaller one; no larger size was tried";
                return writeln!(shown, "{rows} rows: {said}").map_err(FitFault::Unsaid);
            };
            let (held, speed) = (gigabytes(trial.needs()), trial.tokens_a_second);
            writeln!(shown, "{rows} rows: {held} of the GPU's memory, {speed} tokens a second")
                .map_err(FitFault::Unsaid)?;
            best = best.filter(|best| best.tokens_a_second > speed).or(Some(trial));
        }
        Ok(())
    }

    fn sound(self, rows: u32, best: Option<EngineTrial>) -> Result<Option<EngineTrial>, FitFault> {
        for build in 1..=BUILDS_A_SIZE {
            let engine = self.bench.build(rows).map_err(FitFault::Unbuilt)?;
            cleared(self.files, &engine.join(TRIAL_RECORD)).map_err(FitFault::Unremoved)?;
            let trial = self.bench.tried(&engine).map_err(FitFault::Untried)?;
            let least = best.map_or(0, |best| best.tokens_a_second.saturating_sub(best.tokens_a_second / SLOW_PARTS));
            if trial.tokens_a_second >= least {
                return Ok(Some(trial));
            }
            if build == BUILDS_A_SIZE {
                self.files.erase(&engine).map_err(FitFault::Unremoved)?;
            }
        }
        Ok(None)
    }
}
