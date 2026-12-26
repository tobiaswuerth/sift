use std::fmt;
use std::io::{self, Write};
use std::path::Path;

use sift_core::num::{at, wide};
use sift_core::time::Clock;
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::formula::{Formula, Purpose};
use sift_model::gpu::gigabytes;
use sift_model::reading_recipe::ReadingRecipe;
use sift_model::trial::{EngineTrial, TRIAL_RECORD};
use sift_model::unfit::Unfit;
use sift_proto::page::PIXEL_BYTES;
use sift_start::{Consulted, StartFault};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::publish::cleared;

use crate::patches::Raster;
use crate::profile::{Compiler, profile};
use crate::prompting::ReadingAsk;
use crate::reader_engines::{DESCRIBING_ROWS, READING_ROWS};
use crate::regions::{ReadingSeats, RegionAsked, RegionReader};
use crate::session::{Breakdown, Session};

pub const BATCH_RUNS: u32 = 5;
pub const SEATS_RUNS: u32 = 1;
pub const FILLED_WORDS: u32 = 64;
const TRIED_TOKEN: u32 = 1;
pub(crate) const TRIED_SHADE: u8 = 128;
const FAR_OFF: u64 = 2;
const TRIAL_DRAFT: &str = "trial.new";
const MICROS_A_SECOND: u128 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsualMemory {
    About(u64),
    AtLeast(u64),
}

impl UsualMemory {
    const fn holds(self, held: u64) -> bool {
        match self {
            Self::About(reckoned) => held >= reckoned / FAR_OFF && held <= reckoned.saturating_mul(FAR_OFF),
            Self::AtLeast(least) => held >= least,
        }
    }
}

impl fmt::Display for UsualMemory {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::About(reckoned) => write!(shown, "about {}", gigabytes(*reckoned)),
            Self::AtLeast(least) => write!(shown, "at least {}", gigabytes(*least)),
        }
    }
}

#[derive(Debug)]
pub enum TrialFault {
    Driver(StartFault),
    Session(Breakdown),
    Unlike { held: u64, usual: UsualMemory },
    Unfit(Unfit),
    Lacking(Failure),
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
            Self::Unlike { held, usual } => write!(
                shown,
                "the GPU's free memory fell by {} while the engine was loaded, where {usual} are usual: another \
                 program took or gave back memory in that moment, so measure again",
                gigabytes(*held)
            ),
            Self::Unfit(unfit) => write!(shown, "{unfit}"),
            Self::Lacking(failure) => write!(shown, "the engines are not whole: {failure}: build them again"),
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

impl From<Unfit> for TrialFault {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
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
    pub free: &'a dyn Fn() -> Result<u64, StartFault>,
    pub usual: UsualMemory,
    pub runs: u32,
}

impl EngineTrying<'_> {
    pub fn tried<R>(&self, open: impl FnOnce() -> Result<R, Breakdown>) -> Result<EngineTrial, TrialFault>
    where
        R: FnMut() -> Result<u64, Breakdown>,
    {
        let before = (self.free)()?;
        let mut run = open()?;
        run()?;
        let began = self.clock.now();
        let mut answered = 0_u64;
        for _ in 0..self.runs {
            answered = answered.saturating_add(run()?);
        }
        let took = self.clock.now().since(began).as_micros().max(1);
        let held = before.saturating_sub((self.free)()?);
        drop(run);
        if !self.usual.holds(held) {
            return Err(TrialFault::Unlike { held, usual: self.usual });
        }
        let speed = u128::from(answered).saturating_mul(MICROS_A_SECOND).div_euclid(took);
        Ok(EngineTrial::measured(held, u32::try_from(speed).unwrap_or(u32::MAX)))
    }

    pub fn note<R>(
        &self,
        engine: &Path,
        open: impl FnOnce() -> Result<R, Breakdown>,
        shown: &mut dyn Write,
    ) -> Result<(), TrialFault>
    where
        R: FnMut() -> Result<u64, Breakdown>,
    {
        let written = self.tried(open)?.written();
        let draft = engine.join(TRIAL_DRAFT);
        cleared(self.files, &draft)?;
        self.files.write(&draft, written.as_bytes())?;
        self.files.rename(&draft, &engine.join(TRIAL_RECORD))?;
        writeln!(shown, "{written}").map_err(TrialFault::Unsaid)
    }
}

pub fn rows_run(mut session: Session, formula: &Formula) -> impl FnMut() -> Result<u64, Breakdown> + use<> {
    let (kind, usual) = (formula.kind, profile(formula, Compiler::TensorRt).optimal);
    let rows = vec![vec![TRIED_TOKEN; at(usual.tokens)]; at(usual.rows).min(session.rows())];
    let tokens = rows.iter().map(|row| wide(row.len())).fold(0, u64::saturating_add);
    move || {
        match kind {
            Purpose::Embedding => session.embed(&rows).map(drop)?,
            Purpose::Ranking => session.score(&rows).map(drop)?,
        }
        Ok(tokens)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatsAsked {
    pub rows: u32,
    pub side: u32,
}

impl SeatsAsked {
    #[must_use]
    pub const fn of_reader(recipe: &ReadingRecipe) -> Self {
        Self { rows: READING_ROWS, side: recipe.most_pixels.isqrt() }
    }

    #[must_use]
    pub const fn of_describer(recipe: &DescribingRecipe) -> Self {
        Self { rows: DESCRIBING_ROWS, side: recipe.longest }
    }
}

pub fn seats_run(reader: RegionReader, asked: SeatsAsked) -> impl FnMut() -> Result<u64, Breakdown> {
    let mut reader = reader.bounded(at(FILLED_WORDS));
    let (rows, side) = (at(asked.rows), at(asked.side));
    let pixels = vec![TRIED_SHADE; side.saturating_mul(side).saturating_mul(at(PIXEL_BYTES))];
    move || {
        let raster = Raster { height: side, width: side, pixels: &pixels };
        let regions: Vec<RegionAsked<'_>> = (0..rows).map(|_| RegionAsked { raster, ask: ReadingAsk::Text }).collect();
        let mut seats = ReadingSeats::begin(&mut reader, rows, &[])?;
        let mut read = seats.turn(&mut reader, &regions)?;
        while !seats.idle() {
            read.extend(seats.turn(&mut reader, &[])?);
        }
        Ok(read.iter().map(|region| wide(region.words.len())).fold(0, u64::saturating_add))
    }
}

pub fn trial_told(consulted: Result<Consulted, StartFault>) -> Result<EngineTrial, TrialFault> {
    match consulted? {
        Consulted { code: Some(0), output } => EngineTrial::read(&output).map_err(TrialFault::Unreadable),
        Consulted { code, .. } => Err(TrialFault::Unended(code)),
    }
}
