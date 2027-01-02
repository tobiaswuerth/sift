use std::collections::BTreeMap;
use std::path::Path;

use sift_model::formula::Formula;
use sift_model::layout_package::LayoutPackage;
use sift_model::lines_package::LinesPackage;
use sift_model::package::Device;
use sift_model::prepared_shapes::{ShapesAsked, row_shapes};

use crate::batching::ReaderBatching;
use crate::line_reader::{LinesReader, require_strips};
use crate::outlines::PageOutliner;
use crate::part_shapes::{sheet_range, strip_range};
use crate::reader_engines::{ENGINE_PARTS, EnginePart, ReaderBoxes};
use crate::reader_files::prepared_files;
use crate::regions::{RegionReader, seated};
use crate::rounding::Shapes;
use crate::seated_package::SeatedPackage;
use crate::session::lining::{DETECTOR_PART, Lining, RECOGNISER_PART};
use crate::session::opening::{PreparedParts, ReaderRoute};
use crate::session::outlining::{LAYOUT_PART, Outlining};
use crate::session::provider::GraphTaken;
use crate::session::staffing::threads;
use crate::session::{Breakdown, Runtime, largest};

const PAGES_SIDE: &str = "batch";
const MISCOMPUTED_OPERATOR: &str = "MaxPool";

#[must_use]
pub fn row_parts(formula: &Formula, folder: &Path) -> PreparedParts {
    let ShapesAsked { parts, ahead } = row_shapes(formula.kind, largest(formula));
    PreparedParts { folder: folder.to_owned(), parts, ahead }
}

#[must_use]
pub fn layout_parts(folder: &Path) -> PreparedParts {
    let taken = GraphTaken::Singly { side: PAGES_SIDE, left: MISCOMPUTED_OPERATOR };
    PreparedParts { folder: folder.to_owned(), parts: BTreeMap::from([(LAYOUT_PART, taken)]), ahead: Vec::new() }
}

#[must_use]
pub fn line_parts(folder: &Path) -> PreparedParts {
    let ranges = [(DETECTOR_PART, sheet_range()), (RECOGNISER_PART, strip_range())];
    let parts = ranges.into_iter().map(|(part, range)| (part, GraphTaken::Between(range))).collect();
    PreparedParts { folder: folder.to_owned(), parts, ahead: Vec::new() }
}

fn prepared_boxes(package: SeatedPackage<'_>, rows: u32) -> ReaderBoxes {
    let most = package.rungs().iter().copied().max().unwrap_or(1);
    package.boxes(rows.clamp(1, most)).laddered()
}

pub fn reader_parts(package: SeatedPackage<'_>, folder: &Path, rows: u32) -> Result<PreparedParts, Breakdown> {
    let (graphs, boxes) = (package.graphs(), prepared_boxes(package, rows));
    let taken = |part: EnginePart| Ok((part.folder(), GraphTaken::Between(graphs.range(part, boxes)?)));
    let parts = ENGINE_PARTS.into_iter().map(taken).collect::<Result<_, Breakdown>>()?;
    Ok(PreparedParts { folder: folder.to_owned(), parts, ahead: Vec::new() })
}

pub fn prepared_layout(
    runtime: &Runtime,
    package: &LayoutPackage,
    parts: &PreparedParts,
) -> Result<PageOutliner, Breakdown> {
    let graph = package.files(Device::Cpu).graph;
    let outlining = Outlining::open(runtime, &graph, ReaderRoute::Prepared(parts));
    outlining.map(|outlining| PageOutliner::around(outlining, package))
}

pub fn prepared_lines(
    runtime: &Runtime,
    package: &LinesPackage,
    parts: &PreparedParts,
) -> Result<LinesReader, Breakdown> {
    require_strips(package)?;
    let lining = Lining::open(runtime, &package.pieces(), ReaderRoute::Prepared(parts));
    lining.map(|lining| LinesReader::over(Box::new(lining), package, threads(runtime), Shapes::Laddered))
}

pub fn prepared_reader(
    runtime: &Runtime,
    package: SeatedPackage<'_>,
    parts: &PreparedParts,
    rows: u32,
) -> Result<RegionReader, Breakdown> {
    let boxes = prepared_boxes(package, rows);
    let batching = ReaderBatching { shapes: Shapes::Laddered, ..ReaderBatching::on_engines(&boxes, runtime) };
    seated(runtime, &prepared_files(&package.pieces(), parts), package.parts(batching)?)
}
