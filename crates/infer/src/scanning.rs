use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_infer::describer::{describing_on_engines, describing_reader};
use sift_infer::journal::Journal;
use sift_infer::line_reader::LinesReader;
use sift_infer::outlines::PageOutliner;
use sift_infer::page_door::{LoadFault, LoadedPlaces, ReadyPlaces, accompanied};
use sift_infer::reader_engines::{DESCRIBING_ROWS, READING_ROWS};
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_infer::session::Runtime;
use sift_infer::session::rungs::{first_rung, noting};
use sift_infer::session::sparing::GpuRoom;
use sift_infer::session::staffing::Staffing;
use sift_model::describing_package::DescribingPackage;
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::needs::usual_need;
use sift_model::package::{Device, Trust};
use sift_model::reading_folder::joined_names;
use sift_model::reading_package::ReadingPackage;
use sift_proto::message::{Model, ModelWork, Timing};
use sift_proto::reading::{ReadingPlaces, SCAN_LONGEST};
use sift_store::disk::Disk;

const SCAN_PATIENCE: Duration = Duration::from_mins(10);
const SCAN_PLACES: u32 = 8;
const SCAN_ROWS: u32 = 8;
const SCAN_ROOM: usize = 8;
const LINE_MODEL: &str = "a line model";
const DESCRIBING_MODEL: &str = "a describing model";
const NOT_A_READER: &str = "--layout goes with the package of a reading model, and the package given is none";
const NO_RTX_READING: &str = "a reading model runs on TensorRT or on the processor: give one of them as --device";
const NOT_A_LAYOUT: &str = "the folder given as --layout holds no package of a layout model";
const NO_LINES: &str = "the folder given as --lines holds no package of a line model";
const NO_DESCRIBER: &str = "the folder given as --describer holds no package of a describing model";

pub(crate) struct ScanPreparing {
    pub(crate) reader: PathBuf,
    pub(crate) layout: PathBuf,
    pub(crate) lines: Option<PathBuf>,
    pub(crate) describer: Option<PathBuf>,
    pub(crate) library: PathBuf,
    pub(crate) route: ModelRoute,
    pub(crate) staffing: Staffing,
    pub(crate) room: GpuRoom,
    pub(crate) journal: Journal,
    pub(crate) clock: Arc<dyn Clock>,
}

struct NetworksReady {
    outliner: PageOutliner,
    reader: RegionReader,
    rows: u32,
}

struct LinesReady {
    reader: LinesReader,
    name: ContentHash,
}

struct DescriberReady {
    reader: RegionReader,
    name: ContentHash,
    rows: u32,
}

fn odd(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what)
}

impl ScanPreparing {
    fn lined(&self, runtime: &Runtime, files: &Disk, deadline: Deadline) -> Result<Option<LinesReady>, LoadFault> {
        let Some(folder) = &self.lines else { return Ok(None) };
        if !LinesPackage::is_one(files, folder, deadline)? {
            return Err(odd(NO_LINES).into());
        }
        let package = LinesPackage::open(files, folder, Trust::Contents, deadline)?;
        let reader = match self.route {
            ModelRoute::TensorRt => {
                first_rung(runtime, folder, |rung| LinesReader::on_engines(runtime, &package, rung))?
            }
            ModelRoute::Cpu | ModelRoute::Rtx => LinesReader::of(runtime, &package)?,
        };
        let reader = reader.checked(&package)?;
        Ok(Some(LinesReady { reader, name: package.name() }))
    }

    fn after_describer(&self, files: &Disk, deadline: Deadline) -> u64 {
        let later = [&self.layout, &self.reader].into_iter();
        later.map(|folder| usual_need(files, folder, deadline).unwrap_or(0)).fold(0, u64::saturating_add)
    }

    fn described(
        &self,
        runtime: &Runtime,
        files: &Disk,
        deadline: Deadline,
    ) -> Result<Option<DescriberReady>, LoadFault> {
        let Some(folder) = &self.describer else { return Ok(None) };
        if !DescribingPackage::is_one(files, folder, deadline)? {
            return Err(odd(NO_DESCRIBER).into());
        }
        let package = DescribingPackage::open(files, folder, Trust::Contents, deadline)?;
        let on_engines = self.route == ModelRoute::TensorRt;
        let reader = if on_engines {
            let sparing = runtime.roomed(self.room.beside(self.after_describer(files, deadline)));
            first_rung(&sparing, folder, |rung| describing_on_engines(runtime, &package, rung))?
        } else {
            describing_reader(runtime, &package, Device::Cpu, ReaderBatching::whole(SCAN_ROOM))?
        };
        let rows = if on_engines { DESCRIBING_ROWS } else { SCAN_ROWS };
        Ok(Some(DescriberReady { reader: reader.checked(package.reference())?, name: package.name(), rows }))
    }

    fn networks(
        &self,
        runtime: &Runtime,
        reading: &ReadingPackage,
        layout: &LayoutPackage,
    ) -> Result<NetworksReady, LoadFault> {
        let on_engines = match self.route {
            ModelRoute::TensorRt => true,
            ModelRoute::Cpu => false,
            ModelRoute::Rtx => return Err(odd(NO_RTX_READING).into()),
        };
        let outliner = if on_engines {
            first_rung(runtime, &self.layout, |rung| PageOutliner::on_engine(runtime, layout, rung))
        } else {
            PageOutliner::of(runtime, layout, Device::Cpu)
        };
        let reader = if on_engines {
            first_rung(runtime, &self.reader, |rung| RegionReader::on_engines(runtime, reading, rung))
        } else {
            RegionReader::of(runtime, reading, Device::Cpu, ReaderBatching::whole(SCAN_ROOM))
        };
        Ok(NetworksReady {
            outliner: outliner?.checked(layout.reference())?,
            reader: reader?.checked(reading.reference())?,
            rows: if on_engines { READING_ROWS } else { SCAN_ROWS },
        })
    }

    pub(crate) fn ready(&self) -> LoadedPlaces {
        let runtime = self.staffing.staff(&Runtime::open(&self.library)?).roomed(self.room.clone());
        let runtime = noting(&runtime, self.journal.clone());
        let files = Disk::from(Arc::clone(&self.clock));
        let deadline = Deadline::within(self.clock.as_ref(), SCAN_PATIENCE);
        if !ReadingPackage::is_one(&files, &self.reader, deadline)? {
            return Err(odd(NOT_A_READER).into());
        }
        if !LayoutPackage::is_one(&files, &self.layout, deadline)? {
            return Err(odd(NOT_A_LAYOUT).into());
        }
        let reading = ReadingPackage::open(&files, &self.reader, Trust::Contents, deadline)?;
        let layout = LayoutPackage::open(&files, &self.layout, Trust::Contents, deadline)?;
        let lines = self.lined(&runtime, &files, deadline)?;
        let pictures = self.described(&runtime, &files, deadline)?;
        let NetworksReady { outliner, reader, rows } = self.networks(&runtime, &reading, &layout)?;
        let recipe = reading.recipe();
        let sizes = ScanSizes {
            places: usize::try_from(SCAN_PLACES)?,
            rows: usize::try_from(rows)?,
            region_words: usize::try_from(recipe.most_words)?,
        };
        let mut scans = ScanReader::new(outliner, reader, layout.recipe().labels.clone(), sizes);
        let (mut parts, mut beside) = (vec![reading.name(), layout.name()], Vec::new());
        if let Some(lines) = lines {
            parts.push(lines.name);
            beside.push(LINE_MODEL);
            scans = scans.lined(lines.reader);
        }
        if let Some(pictures) = pictures {
            parts.push(pictures.name);
            beside.push(DESCRIBING_MODEL);
            scans = scans.described(pictures.reader, usize::try_from(pictures.rows)?);
        }
        let described = Model {
            front: reading.name(),
            weights: joined_names(&parts),
            width: 0,
            most_tokens: recipe.most_words,
            most_rows: rows,
            work: ModelWork::Reads(ReadingPlaces { count: SCAN_PLACES, longest: SCAN_LONGEST }),
            device: self.staffing.told(self.route, self.route.word(), &runtime) + &accompanied(&beside),
            timing: Timing::default(),
        };
        Ok(ReadyPlaces { places: Box::new(scans), described })
    }
}
