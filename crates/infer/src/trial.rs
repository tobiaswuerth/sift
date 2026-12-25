use std::fmt;
use std::io::{self, Write};
use std::path::Path;

use sift_core::num::{at, wide};
use sift_core::time::Clock;
use sift_model::formula::{Formula, Purpose};
use sift_model::gpu::gigabytes;
use sift_model::trial::{EngineTrial, TRIAL_RECORD};
use sift_model::unfit::Unfit;
use sift_start::{Consulted, StartFault};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::publish::cleared;

use crate::profile::{Compiler, profile};
use crate::session::{Breakdown, Session};

const TIMED_RUNS: u32 = 5;
const TRIED_TOKEN: u32 = 1;
const FAR_OFF: u64 = 2;
const TRIAL_DRAFT: &str = "trial.new";
const MICROS_A_SECOND: u128 = 1_000_000;

#[derive(Debug)]
pub enum TrialFault {
    Driver(StartFault),
    Session(Breakdown),
    Unlike { held: u64, reckoned: u64 },
    Unwritten(Failure),
    Unsaid(io::Error),
    Unended(Option<i32>),
    Unreadable(Unfit),
}

impl fmt::Display for TrialFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Driver(fault) => {
                write!(shown, "the driver does not say how much of the GPU's memory is free: {fault}")
            }
            Self::Session(breakdown) => write!(shown, "{breakdown}"),
            Self::Unlike { held, reckoned } => {
                let (held, reckoned) = (gigabytes(*held), gigabytes(*reckoned));
                write!(
                    shown,
                    "the GPU's free memory fell by {held} while the engine was loaded, where about {reckoned} are \
                     usual: another program took or gave back memory in that moment, so measure again"
                )
            }
            Self::Unwritten(failure) => write!(shown, "what was measured cannot be written: {failure}"),
            Self::Unsaid(error) => write!(shown, "what was measured cannot be told: {error}"),
            Self::Unended(Some(code)) => write!(shown, "the trial of the engine ended with the code {code}"),
            Self::Unended(None) => shown.write_str("the trial of the engine was cut off"),
            Self::Unreadable(unfit) => write!(shown, "the trial of the engine said what sift cannot read: {unfit}"),
        }
    }
}

impl std::error::Error for TrialFault {}

impl From<StartFault> for TrialFault {
    fn from(fault: StartFault) -> Self {
        Self::Driver(fault)
    }
}

impl From<Breakdown> for TrialFault {
    fn from(breakdown: Breakdown) -> Self {
        Self::Session(breakdown)
    }
}

impl From<Failure> for TrialFault {
    fn from(failure: Failure) -> Self {
        Self::Unwritten(failure)
    }
}

pub struct EngineTrying<'a> {
    pub files: &'a dyn Files,
    pub clock: &'a dyn Clock,
    pub formula: &'a Formula,
    pub free: &'a dyn Fn() -> Result<u64, StartFault>,
    pub reckoned: u64,
}

impl EngineTrying<'_> {
    pub fn tried(&self, open: impl FnOnce() -> Result<Session, Breakdown>) -> Result<EngineTrial, TrialFault> {
        let before = (self.free)()?;
        let mut session = open()?;
        let usual = profile(self.formula, Compiler::TensorRt).optimal;
        let rows = vec![vec![TRIED_TOKEN; at(usual.tokens)]; at(usual.rows).min(session.rows())];
        self.run(&mut session, &rows)?;
        let began = self.clock.now();
        (0..TIMED_RUNS).try_for_each(|_| self.run(&mut session, &rows))?;
        let took = self.clock.now().since(began).as_micros().max(1);
        let held = before.saturating_sub((self.free)()?);
        drop(session);
        let tokens = rows.iter().map(|row| wide(row.len())).fold(0, u64::saturating_add);
        let speed =
            u128::from(tokens).saturating_mul(u128::from(TIMED_RUNS)).saturating_mul(MICROS_A_SECOND).div_euclid(took);
        let reckoned = self.reckoned;
        if held < reckoned / FAR_OFF || held > reckoned.saturating_mul(FAR_OFF) {
            return Err(TrialFault::Unlike { held, reckoned });
        }
        Ok(EngineTrial::measured(held, u32::try_from(speed).unwrap_or(u32::MAX)))
    }

    pub fn note(
        &self,
        engine: &Path,
        open: impl FnOnce() -> Result<Session, Breakdown>,
        shown: &mut dyn Write,
    ) -> Result<(), TrialFault> {
        let written = self.tried(open)?.written();
        let draft = engine.join(TRIAL_DRAFT);
        cleared(self.files, &draft)?;
        self.files.write(&draft, written.as_bytes())?;
        self.files.rename(&draft, &engine.join(TRIAL_RECORD))?;
        writeln!(shown, "{written}").map_err(TrialFault::Unsaid)
    }

    fn run(&self, session: &mut Session, rows: &[Vec<u32>]) -> Result<(), Breakdown> {
        match self.formula.kind {
            Purpose::Embedding => session.embed(rows).map(drop),
            Purpose::Ranking => session.score(rows).map(drop),
        }
    }
}

pub fn trial_told(consulted: Result<Consulted, StartFault>) -> Result<EngineTrial, TrialFault> {
    match consulted? {
        Consulted { code: Some(0), output } => EngineTrial::read(&output).map_err(TrialFault::Unreadable),
        Consulted { code, .. } => Err(TrialFault::Unended(code)),
    }
}
