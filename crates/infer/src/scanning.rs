use std::error::Error;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::time::{Clock, Deadline};
use sift_infer::outlines::PageOutliner;
use sift_infer::reader_engines::READING_ROWS;
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_infer::session::Runtime;
use sift_infer::session::rungs::first_rung;
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::package::{Device, Trust};
use sift_model::reading_package::ReadingPackage;
use sift_proto::message::{Model, ModelWork, Timing};
use sift_proto::reading::ReadingPlaces;
use sift_sched::pool::cores;
use sift_store::disk::Disk;

const SCAN_PATIENCE: Duration = Duration::from_mins(10);
const SCAN_PLACES: u32 = 8;
const SCAN_ROWS: u32 = 8;
const SCAN_ROOM: usize = 8;
const SCAN_LONGEST: u16 = 16_384;
const NOT_A_READER: &str = "--layout goes with the package of a reading model, and the package given is none";
const NO_RTX_READING: &str = "a reading model runs on TensorRT or on the processor: give one of them as --device";
const NOT_A_LAYOUT: &str = "the folder given as --layout holds no package of a layout model";

pub(crate) struct ScanPreparing<'a> {
    pub(crate) reader: &'a Path,
    pub(crate) layout: &'a Path,
    pub(crate) library: &'a Path,
    pub(crate) route: ModelRoute,
    pub(crate) clock: &'a Arc<dyn Clock>,
}

pub(crate) struct ScanServing {
    pub(crate) scans: ScanReader,
    pub(crate) described: Model,
}

fn paired(reader: ContentHash, layout: ContentHash) -> ContentHash {
    let mut hashing = Hashing::default();
    hashing.add(reader.bytes());
    hashing.add(layout.bytes());
    hashing.done()
}

impl ScanPreparing<'_> {
    pub(crate) fn ready(&self) -> Result<ScanServing, Box<dyn Error + Send + Sync>> {
        let runtime = Runtime::open(self.library)?.staffed(cores());
        let files = Disk::from(Arc::clone(self.clock));
        let deadline = Deadline::within(self.clock.as_ref(), SCAN_PATIENCE);
        let odd = |what: &str| io::Error::new(io::ErrorKind::InvalidInput, what);
        if !ReadingPackage::is_one(&files, self.reader, deadline)? {
            return Err(odd(NOT_A_READER).into());
        }
        if !LayoutPackage::is_one(&files, self.layout, deadline)? {
            return Err(odd(NOT_A_LAYOUT).into());
        }
        let reading = ReadingPackage::open(&files, self.reader, Trust::Contents, deadline)?;
        let layout = LayoutPackage::open(&files, self.layout, Trust::Contents, deadline)?;
        let on_engines = match self.route {
            ModelRoute::TensorRt => true,
            ModelRoute::Cpu => false,
            ModelRoute::Rtx => return Err(odd(NO_RTX_READING).into()),
        };
        let outliner = if on_engines {
            first_rung(self.layout, |rung| PageOutliner::on_engine(&runtime, &layout, rung))
        } else {
            PageOutliner::of(&runtime, &layout, Device::Cpu)
        };
        let reader = if on_engines {
            first_rung(self.reader, |rung| RegionReader::on_engines(&runtime, &reading, rung))
        } else {
            RegionReader::of(&runtime, &reading, Device::Cpu, ReaderBatching::whole(SCAN_ROOM))
        };
        let outliner = outliner?.checked(layout.reference())?;
        let reader = reader?.checked(reading.reference())?;
        let rows = if on_engines { READING_ROWS } else { SCAN_ROWS };
        let recipe = reading.recipe();
        let sizes = ScanSizes {
            places: usize::try_from(SCAN_PLACES)?,
            rows: usize::try_from(rows)?,
            region_words: usize::try_from(recipe.most_words)?,
        };
        let scans = ScanReader::new(outliner, reader, layout.recipe().labels.clone(), sizes);
        let described = Model {
            front: reading.name(),
            weights: paired(reading.name(), layout.name()),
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
