use std::error::Error;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::time::{Clock, Deadline};
use sift_infer::line_reader::LinesReader;
use sift_infer::outlines::PageOutliner;
use sift_infer::reader_engines::READING_ROWS;
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_infer::session::Runtime;
use sift_infer::session::rungs::first_rung;
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{Device, Trust};
use sift_model::reading_package::ReadingPackage;
use sift_proto::message::{Model, ModelWork, Timing};
use sift_proto::reading::{ReadingPlaces, SCAN_LONGEST};
use sift_sched::pool::cores;
use sift_store::disk::Disk;

const SCAN_PATIENCE: Duration = Duration::from_mins(10);
const SCAN_PLACES: u32 = 8;
const SCAN_ROWS: u32 = 8;
const SCAN_ROOM: usize = 8;
const NOT_A_READER: &str = "--layout goes with the package of a reading model, and the package given is none";
const NO_RTX_READING: &str = "a reading model runs on TensorRT or on the processor: give one of them as --device";
const NOT_A_LAYOUT: &str = "the folder given as --layout holds no package of a layout model";
const NO_LINES: &str = "the folder given as --lines holds no package of a line model";

pub(crate) struct ScanPreparing<'a> {
    pub(crate) reader: &'a Path,
    pub(crate) layout: &'a Path,
    pub(crate) lines: Option<&'a Path>,
    pub(crate) library: &'a Path,
    pub(crate) route: ModelRoute,
    pub(crate) clock: &'a Arc<dyn Clock>,
}

type ScanFault = Box<dyn Error + Send + Sync>;

struct NetworksReady {
    outliner: PageOutliner,
    reader: RegionReader,
    rows: u32,
}

struct LinesReady {
    reader: LinesReader,
    name: ContentHash,
}

pub(crate) struct ScanServing {
    pub(crate) scans: ScanReader,
    pub(crate) described: Model,
}

fn joined(parts: &[ContentHash]) -> ContentHash {
    let mut hashing = Hashing::default();
    for part in parts {
        hashing.add(part.bytes());
    }
    hashing.done()
}

fn odd(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what)
}

impl ScanPreparing<'_> {
    fn lined(&self, runtime: &Runtime, files: &Disk, deadline: Deadline) -> Result<Option<LinesReady>, ScanFault> {
        let Some(folder) = self.lines else { return Ok(None) };
        if !LinesPackage::is_one(files, folder, deadline)? {
            return Err(odd(NO_LINES).into());
        }
        let package = LinesPackage::open(files, folder, Trust::Contents, deadline)?;
        let reader = LinesReader::of(runtime, &package)?.checked(&package)?;
        Ok(Some(LinesReady { reader, name: package.name() }))
    }

    fn networks(
        &self,
        runtime: &Runtime,
        reading: &ReadingPackage,
        layout: &LayoutPackage,
    ) -> Result<NetworksReady, ScanFault> {
        let on_engines = match self.route {
            ModelRoute::TensorRt => true,
            ModelRoute::Cpu => false,
            ModelRoute::Rtx => return Err(odd(NO_RTX_READING).into()),
        };
        let outliner = if on_engines {
            first_rung(self.layout, |rung| PageOutliner::on_engine(runtime, layout, rung))
        } else {
            PageOutliner::of(runtime, layout, Device::Cpu)
        };
        let reader = if on_engines {
            first_rung(self.reader, |rung| RegionReader::on_engines(runtime, reading, rung))
        } else {
            RegionReader::of(runtime, reading, Device::Cpu, ReaderBatching::whole(SCAN_ROOM))
        };
        Ok(NetworksReady {
            outliner: outliner?.checked(layout.reference())?,
            reader: reader?.checked(reading.reference())?,
            rows: if on_engines { READING_ROWS } else { SCAN_ROWS },
        })
    }

    pub(crate) fn ready(&self) -> Result<ScanServing, ScanFault> {
        let runtime = Runtime::open(self.library)?.staffed(cores());
        let files = Disk::from(Arc::clone(self.clock));
        let deadline = Deadline::within(self.clock.as_ref(), SCAN_PATIENCE);
        if !ReadingPackage::is_one(&files, self.reader, deadline)? {
            return Err(odd(NOT_A_READER).into());
        }
        if !LayoutPackage::is_one(&files, self.layout, deadline)? {
            return Err(odd(NOT_A_LAYOUT).into());
        }
        let reading = ReadingPackage::open(&files, self.reader, Trust::Contents, deadline)?;
        let layout = LayoutPackage::open(&files, self.layout, Trust::Contents, deadline)?;
        let lines = self.lined(&runtime, &files, deadline)?;
        let NetworksReady { outliner, reader, rows } = self.networks(&runtime, &reading, &layout)?;
        let recipe = reading.recipe();
        let sizes = ScanSizes {
            places: usize::try_from(SCAN_PLACES)?,
            rows: usize::try_from(rows)?,
            region_words: usize::try_from(recipe.most_words)?,
        };
        let mut scans = ScanReader::new(outliner, reader, layout.recipe().labels.clone(), sizes);
        let mut parts = vec![reading.name(), layout.name()];
        if let Some(lines) = lines {
            parts.push(lines.name);
            scans = scans.lined(lines.reader);
        }
        let described = Model {
            front: reading.name(),
            weights: joined(&parts),
            width: 0,
            most_tokens: recipe.most_words,
            most_rows: rows,
            work: ModelWork::Reads(ReadingPlaces { count: SCAN_PLACES, longest: SCAN_LONGEST }),
            device: self.route.word().to_owned(),
            timing: Timing::default(),
        };
        Ok(ScanServing { scans, described })
    }
}
