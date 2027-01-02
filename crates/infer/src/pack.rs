use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::describing_package::DescribingPackage;
use sift_model::layout_package::LayoutPackage;
use sift_model::lines_package::LinesPackage;
use sift_model::onnx::Flaw;
use sift_model::published_describer::PublishedDescriber;
use sift_model::published_layout::PublishedLayout;
use sift_model::published_lines::PublishedLines;
use sift_model::published_reader::PublishedReader;
use sift_model::reading_package::ReadingPackage;
use sift_model::unfit::Unfit;
use sift_model::weights::Layout;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::pack::drawing::PartsSource;
use crate::pack::output::PROJECTION_WEIGHT;
use crate::part_shapes::PictureSide;
use crate::places::MOST_AT_ONCE;
use crate::session::{Breakdown, Runtime};

mod maths;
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
mod reading;
mod layout;
mod unbuilt;
mod place;
mod package;
mod kinds;
mod drawing;
mod reader_parts;
mod layout_parts;
mod lines_parts;
mod describer_parts;
mod engine;
mod reader_engine;
mod layout_engine;
mod lines_engine;

pub use engine::{BuiltEngine, EngineWanted};
pub use package::PackRequest;
pub use precision::{halved, narrowed};
pub use unbuilt::BuilderFault;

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
    Width { asked: u32, available: u32 },
    Graph { graph: String, flaw: Flaw },
    HalfOverflow(String),
    Numberless(String),
    Biased(String),
    Unused(String),
    Unprojected(u64),
    Labelled(u64),
    Unlike(Breakdown),
    Crowded(PathBuf),
    Unbuilt(BuilderFault),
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
            Self::Width { asked: 0, available } => {
                let range = format!("between 1 and {available} dimensions");
                write!(shown, "a package of this model keeps {range}: name how many it shall keep")
            }
            Self::Width { asked, available } => {
                write!(shown, "a package of this model keeps between 1 and {available} dimensions, not {asked}")
            }
            Self::Graph { graph, flaw } => write!(shown, "the graph `{graph}` is malformed: {flaw}"),
            Self::HalfOverflow(_)
            | Self::Numberless(_)
            | Self::Biased(_)
            | Self::Unused(_)
            | Self::Unprojected(_)
            | Self::Labelled(_)
            | Self::Unlike(_)
            | Self::Crowded(_)
            | Self::Unbuilt(_) => Ok(()),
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
            Self::Biased(name) => {
                write!(
                    shown,
                    "the weights hold the bias `{name}`, which sift does not write: use a model without biases"
                )
            }
            Self::Unused(name) => write!(
                shown,
                "the weights hold `{name}`, which the graph that sift writes for this model does not use: its own code \
                 may compute with it, so sift does not pack such a model; use another one"
            ),
            Self::Unprojected(given) => write!(
                shown,
                "the weights hold a projection to {given} values (`{PROJECTION_WEIGHT}`), which the model's settings \
                 do not put to use: sift does not pack such a model, so use another one"
            ),
            Self::Labelled(scores) => write!(
                shown,
                "the ranking model gives {scores} scores for a pair of texts, where sift reads one: use a ranking \
                 model of one label"
            ),
            Self::Unlike(breakdown) => write!(
                shown,
                "the 16-bit graph does not answer like the 32-bit one, so the model would answer otherwise on a GPU \
                 ({breakdown}): use another model"
            ),
            Self::Crowded(staging) => {
                let staging = staging.display();
                write!(shown, "{MOST_AT_ONCE} other runs write under {staging} already: wait until one has ended")
            }
            Self::Unbuilt(unbuilt) => fmt::Display::fmt(unbuilt, shown),
            Self::Unreadable(_)
            | Self::Unfit(_)
            | Self::Session(_)
            | Self::MissingWeight(_)
            | Self::WeightKind { .. }
            | Self::WeightExtent(_)
            | Self::Width { .. }
            | Self::Graph { .. } => Ok(()),
        }
    }
}

impl fmt::Display for PackFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_earlier(shown)?;
        self.write_later(shown)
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

impl From<BuilderFault> for PackFault {
    fn from(unbuilt: BuilderFault) -> Self {
        Self::Unbuilt(unbuilt)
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
    build_package(&files, deadline, &PackRequest { from, to, width, runtime })
}

pub fn build_package(
    files: &dyn Files,
    deadline: Deadline,
    request: &PackRequest<'_>,
) -> Result<PackedPackage, PackFault> {
    if PublishedReader::is_one(files, request.from, deadline)? {
        let published = PublishedReader::open(files, request.from, deadline)?;
        let source = PartsSource::read(files, published.weights(), deadline)?;
        let making = reader_parts::ReaderMaking { source, published: &published };
        return kinds::assemble_kind(files, &making, request);
    }
    if PublishedLayout::is_one(files, request.from, deadline)? {
        let published = PublishedLayout::open(files, request.from, deadline)?;
        let layout = Layout::read(files, &published.weights(), deadline)?;
        let making = layout_parts::LayoutMaking { files, deadline, published: &published, layout: &layout };
        return kinds::assemble_kind(files, &making, request);
    }
    if PublishedDescriber::is_one(files, request.from, deadline)? {
        let published = PublishedDescriber::open(files, request.from, deadline)?;
        let source = PartsSource::read(files, published.weights(), deadline)?;
        let making = describer_parts::DescriberMaking { source, published: &published };
        return kinds::assemble_kind(files, &making, request);
    }
    if PublishedLines::is_one(files, request.from, deadline)? {
        let published = PublishedLines::open(files, request.from, deadline)?;
        return kinds::assemble_kind(
            files,
            &lines_parts::LinesMaking { files, deadline, published: &published },
            request,
        );
    }
    package::assemble(files, deadline, request)
}

pub fn engine(package: &Path, builder: &Path) -> Result<BuiltEngine, PackFault> {
    engine_wanted(&EngineWanted { package, builder, rows: None })
}

pub fn engine_at(package: &Path, builder: &Path, rows: u32) -> Result<BuiltEngine, PackFault> {
    engine_wanted(&EngineWanted { package, builder, rows: Some(rows) })
}

fn engine_wanted(wanted: &EngineWanted<'_>) -> Result<BuiltEngine, PackFault> {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    let deadline = Deadline::within(clock.as_ref(), ENGINE_PATIENCE);
    build_engine(&files, clock.as_ref(), deadline, wanted)
}

pub fn build_engine(
    files: &dyn Files,
    clock: &dyn Clock,
    deadline: Deadline,
    wanted: &EngineWanted<'_>,
) -> Result<BuiltEngine, PackFault> {
    if ReadingPackage::is_one(files, wanted.package, deadline)? {
        return reader_engine::build_seated(files, clock, deadline, wanted, PictureSide::Tapped);
    }
    if LayoutPackage::is_one(files, wanted.package, deadline)? {
        return layout_engine::build_layout(files, clock, deadline, wanted);
    }
    if DescribingPackage::is_one(files, wanted.package, deadline)? {
        return reader_engine::build_seated(files, clock, deadline, wanted, PictureSide::Towered);
    }
    if LinesPackage::is_one(files, wanted.package, deadline)? {
        return lines_engine::build_lines(files, clock, deadline, wanted);
    }
    engine::build(files, clock, deadline, wanted)
}
