use std::error::Error;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::time::{Clock, Deadline};
use sift_infer::outlines::PageOutliner;
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_infer::session::Runtime;
use sift_model::layout_package::LayoutPackage;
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
const NOT_A_LAYOUT: &str = "the folder given as --layout holds no package of a layout model";

pub(crate) struct ScanPreparing<'a> {
    pub(crate) reader: &'a Path,
    pub(crate) layout: &'a Path,
    pub(crate) library: &'a Path,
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
        let outliner = PageOutliner::of(&runtime, &layout, Device::Cpu)?.checked(layout.reference())?;
        let batching = ReaderBatching::whole(SCAN_ROOM);
        let reader = RegionReader::of(&runtime, &reading, Device::Cpu, batching)?.checked(reading.reference())?;
        let recipe = reading.recipe();
        let sizes = ScanSizes {
            places: usize::try_from(SCAN_PLACES)?,
            rows: usize::try_from(SCAN_ROWS)?,
            region_words: usize::try_from(recipe.most_words)?,
        };
        let scans = ScanReader::new(outliner, reader, layout.recipe().labels.clone(), sizes);
        let described = Model {
            front: reading.name(),
            weights: paired(reading.name(), layout.name()),
            width: 0,
            most_tokens: recipe.most_words,
            most_rows: SCAN_ROWS,
            work: ModelWork::Reads(ReadingPlaces { count: SCAN_PLACES, longest: SCAN_LONGEST }),
            device: String::from("cpu"),
            timing: Timing::default(),
        };
        Ok(ScanServing { scans, described })
    }
}
