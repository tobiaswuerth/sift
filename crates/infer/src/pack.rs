use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::onnx::Flaw;
use sift_model::unfit::Unfit;
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::session::{Breakdown, Runtime};

mod text;
mod precision;
mod weights;
mod graph;
mod ops;
mod masks;
mod shapes;
mod rotary;
mod pooling;
mod output;
mod reference;
mod decoder;
mod encoder;
mod bert;
mod package;
mod engine;

pub use engine::BuiltEngine;
pub use precision::halved;

const PACK_PATIENCE: Duration = Duration::from_mins(30);
const ENGINE_PATIENCE: Duration = Duration::from_mins(30);

#[derive(Debug)]
pub struct PackedPackage {
    pub path: PathBuf,
    pub verdict: String,
}

#[derive(Debug)]
pub enum PackFault {
    Unreadable(Failure),
    Unfit(Unfit),
    Session(Breakdown),
    MissingWeight(String),
    WeightKind { name: String, kind: String },
    WeightExtent(String),
    Places { held: u64, needed: u64 },
    Width { asked: u32, available: u32 },
    Graph { graph: String, flaw: Flaw },
    HalfOverflow(String),
    Numberless(String),
    MissingEngine(PathBuf),
    BuilderUnstarted { program: String, cause: String },
    BuilderLate(String),
    BuilderFailed { program: String, code: Option<i32> },
    BuilderReport { program: String, missing: String },
}

impl fmt::Display for PackFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_earlier(shown)?;
        self.write_later(shown)
    }
}

impl PackFault {
    fn write_earlier(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(failure) => fmt::Display::fmt(failure, shown),
            Self::Unfit(unfit) => fmt::Display::fmt(unfit, shown),
            Self::Session(breakdown) => fmt::Display::fmt(breakdown, shown),
            Self::MissingWeight(name) => write!(shown, "the weights lack the tensor `{name}`"),
            Self::WeightKind { name, kind } => {
                write!(shown, "the weight `{name}` is stored as {kind}, which a 32-bit package cannot hold")
            }
            Self::WeightExtent(name) => write!(shown, "the weight `{name}` is too large to hold in a package"),
            Self::Places { held, needed } => {
                write!(shown, "the position table holds {held} rows, where the longest text needs {needed}")
            }
            Self::Width { asked, available } => {
                write!(shown, "a package of this model keeps between 1 and {available} dimensions, not {asked}")
            }
            Self::Graph { graph, flaw } => write!(shown, "the graph `{graph}` is malformed: {flaw}"),
            Self::HalfOverflow(_)
            | Self::Numberless(_)
            | Self::MissingEngine(_)
            | Self::BuilderUnstarted { .. }
            | Self::BuilderLate(_)
            | Self::BuilderFailed { .. }
            | Self::BuilderReport { .. } => Ok(()),
        }
    }

    fn write_later(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HalfOverflow(name) => {
                write!(shown, "the tensor `{name}` holds a value too large for a 16-bit float")
            }
            Self::Numberless(name) => write!(
                shown,
                "the weight `{name}` holds a value that is no finite number: the published files are damaged or \
                 unfinished, so fetch them again or choose another model"
            ),
            Self::MissingEngine(path) => {
                write!(shown, "the builder wrote no engine file at {}", path.display())
            }
            Self::BuilderUnstarted { program, cause } => {
                write!(shown, "the builder `{program}` could not run: {cause}")
            }
            Self::BuilderLate(program) => {
                write!(shown, "the builder `{program}` did not finish within its deadline: it was ended")
            }
            Self::BuilderFailed { program, code } => match code {
                Some(code) => write!(shown, "the builder `{program}` failed with exit code {code}"),
                None => write!(shown, "the builder `{program}` ended without an exit code"),
            },
            Self::BuilderReport { program, missing } => {
                write!(shown, "the builder `{program}` did not report {missing}")
            }
            Self::Unreadable(_)
            | Self::Unfit(_)
            | Self::Session(_)
            | Self::MissingWeight(_)
            | Self::WeightKind { .. }
            | Self::WeightExtent(_)
            | Self::Places { .. }
            | Self::Width { .. }
            | Self::Graph { .. } => Ok(()),
        }
    }
}

impl std::error::Error for PackFault {}

impl From<Flaw> for PackFault {
    fn from(flaw: Flaw) -> Self {
        Self::Graph { graph: String::from("sift"), flaw }
    }
}

impl From<Failure> for PackFault {
    fn from(failure: Failure) -> Self {
        Self::Unreadable(failure)
    }
}

impl From<Unfit> for PackFault {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
    }
}

impl From<Breakdown> for PackFault {
    fn from(breakdown: Breakdown) -> Self {
        Self::Session(breakdown)
    }
}

pub fn pack(from: &Path, to: &Path, width: u32, runtime: &Runtime) -> Result<PackedPackage, PackFault> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), PACK_PATIENCE);
    let request = package::PackRequest { from, to, width, runtime };
    package::assemble(&files, deadline, &request)
}

pub fn engine(package: &Path, builder: &Path) -> Result<BuiltEngine, PackFault> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), ENGINE_PATIENCE);
    build_engine(&files, clock.as_ref(), deadline, package, builder)
}

pub fn build_engine(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    package: &Path,
    builder: &Path,
) -> Result<BuiltEngine, PackFault> {
    engine::build(files, clock, deadline, package, builder)
}
