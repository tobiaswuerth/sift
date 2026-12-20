use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::onnx::Flaw;
use sift_model::unfit::Unfit;
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;

use crate::session::{Breakdown, Runtime};

mod text;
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

const PACK_PATIENCE: Duration = Duration::from_mins(30);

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
    Width { asked: u32, available: u32 },
    Graph { graph: String, flaw: Flaw },
}

impl fmt::Display for PackFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(failure) => failure.fmt(shown),
            Self::Unfit(unfit) => unfit.fmt(shown),
            Self::Session(breakdown) => breakdown.fmt(shown),
            Self::MissingWeight(name) => write!(shown, "the weights lack the tensor `{name}`"),
            Self::WeightKind { name, kind } => {
                write!(shown, "the weight `{name}` is stored as {kind}, which a 32-bit package cannot hold")
            }
            Self::WeightExtent(name) => write!(shown, "the weight `{name}` is too large to hold in a package"),
            Self::Width { asked, available } => {
                write!(shown, "a package of this model keeps between 1 and {available} dimensions, not {asked}")
            }
            Self::Graph { graph, flaw } => write!(shown, "the graph `{graph}` is malformed: {flaw}"),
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
