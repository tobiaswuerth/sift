use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::{thin, wide};
use sift_core::time::{Clock, Deadline};
use sift_model::checks::CheckRecords;
use sift_model::describing_package::DescribingPackage;
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::package::{Device, Package, Trust};
use sift_model::reading_package::ReadingPackage;
use sift_model::unfit::Unfit;
use sift_proto::worker::{LoadAt, ModelFacts, ModelForm, ModelKind, ModelLoad, PictureWindow};
use sift_store::files::Files;

use crate::batching::ReaderBatching;
use crate::describer::{describing_on_engines, describing_reader};
use crate::line_reader::LinesReader;
use crate::loaded::Loaded;
use crate::outlines::PageOutliner;
use crate::regions::{RegionReader, seats_of};
use crate::session::{Breakdown, Runtime, check_provider};
use crate::work::desk::DecoderDesk;
use crate::work::page_desk::PageDesk;
use crate::work::signs::WorkSigns;
use crate::work::window::{PicturesTaken, window_of};

pub const MOST_MODELS_HELD: usize = 16;
const PROCESSOR_ROOM: usize = 8;
const LOAD_STEPS: u32 = 3;
const PACKAGE_OPENING: Duration = Duration::from_mins(5);
const LEAST_AREA: u64 = 1 << 10;
const RECORD_STAYS: &str = "the record of the package's check could not be removed, so a load may believe it again";
const NO_PREPARED: &str = "only a model that embeds or ranks runs on the RTX provider";

#[derive(Debug)]
pub enum WorkFault {
    Unfit(Unfit),
    Broke(Breakdown),
    Odd(String),
}

impl fmt::Display for WorkFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let said: &dyn fmt::Display = match self {
            Self::Unfit(unfit) => unfit,
            Self::Broke(breakdown) => breakdown,
            Self::Odd(said) => said,
        };
        said.fmt(formatter)
    }
}

impl std::error::Error for WorkFault {}

impl From<Unfit> for WorkFault {
    fn from(unfit: Unfit) -> Self {
        Self::Unfit(unfit)
    }
}

impl From<Breakdown> for WorkFault {
    fn from(breakdown: Breakdown) -> Self {
        Self::Broke(breakdown)
    }
}

pub enum HeldModel {
    Rows(Loaded),
    Pages(Box<PageDesk>),
    Lines(LinesReader),
    Decoder(Box<DecoderDesk>),
}

impl HeldModel {
    #[must_use]
    pub fn waits(&self) -> bool {
        matches!(self, Self::Pages(desk) if desk.waits()) || matches!(self, Self::Decoder(desk) if desk.waits())
    }

    #[must_use]
    pub fn calls(&self) -> Vec<u64> {
        match self {
            Self::Rows(_) | Self::Lines(_) => Vec::new(),
            Self::Pages(desk) => desk.held(),
            Self::Decoder(desk) => desk.held(),
        }
    }
}

pub struct ModelOpened {
    pub held: HeldModel,
    pub facts: ModelFacts,
}

#[derive(Default)]
pub struct ModelShelf {
    models: BTreeMap<u32, HeldModel>,
}

impl ModelShelf {
    pub fn put(&mut self, model: u32, held: HeldModel) -> bool {
        let room = self.models.len() < MOST_MODELS_HELD || self.models.contains_key(&model);
        if room {
            self.models.insert(model, held);
        }
        room
    }

    pub fn take(&mut self, model: u32) -> Option<HeldModel> {
        self.models.remove(&model)
    }

    pub fn model(&mut self, model: u32) -> Option<&mut HeldModel> {
        self.models.get_mut(&model)
    }
}

pub struct ModelOpening<'a> {
    pub runtime: &'a Runtime,
    pub providers: &'a Path,
    pub files: &'a dyn Files,
    pub clock: &'a dyn Clock,
    pub checks: Option<&'a CheckRecords>,
    pub signs: &'a WorkSigns,
}

fn areas(rows: usize, longest: u32) -> Vec<u64> {
    let most = u64::try_from(rows).unwrap_or(u64::MAX).saturating_mul(u64::from(longest)).max(LEAST_AREA);
    let doubled = std::iter::successors(Some(LEAST_AREA), |area| area.checked_mul(2));
    doubled.take_while(|area| *area <= most).collect()
}

impl ModelOpening<'_> {
    fn deadline(&self) -> Deadline {
        Deadline::within(self.clock, PACKAGE_OPENING)
    }

    fn step(&self, model: u32, step: u32) {
        self.signs.step(LoadAt { model, step, steps: LOAD_STEPS });
    }

    fn trust(&self) -> Trust<'_> {
        self.checks.map_or(Trust::Contents, Trust::Recorded)
    }

    fn rows(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = Package::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let session = match &load.form {
            ModelForm::Engine { folder } => self.runtime.engine(&package, Path::new(folder)),
            ModelForm::Prepared => self.runtime.prepared(&package),
            ModelForm::Graph { threads } => {
                let staffed = self.runtime.staffed(usize::try_from(*threads).unwrap_or(1).max(1));
                staffed.processor(&package)
            }
        }?;
        let (formula, loaded) = (package.formula(), Loaded::of(session, &package));
        let facts = ModelFacts {
            package: package.name(),
            width: formula.width,
            longest: formula.longest_row(),
            most_rows: u32::try_from(loaded.rows()).unwrap_or(u32::MAX),
            sizes: areas(loaded.rows(), formula.longest_row()),
            window: PictureWindow::default(),
        };
        Ok(ModelOpened { held: HeldModel::Rows(loaded), facts })
    }

    fn layout(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = LayoutPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let outliner = match &load.form {
            ModelForm::Engine { folder } => PageOutliner::on_engine(self.runtime, &package, Path::new(folder)),
            ModelForm::Graph { .. } => PageOutliner::of(self.runtime, &package, Device::Cpu),
            ModelForm::Prepared => return Err(WorkFault::Odd(NO_PREPARED.to_owned())),
        }?;
        self.step(load.model, LOAD_STEPS);
        let outliner = outliner.checked(package.reference())?;
        let window = window_of(&load.form, PicturesTaken::Pages);
        let facts = ModelFacts { window, ..facts(package.name(), 1) };
        let desk = PageDesk::new(outliner, package.recipe().labels.clone());
        Ok(ModelOpened { held: HeldModel::Pages(Box::new(desk)), facts })
    }

    fn lines(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = LinesPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let reader = match &load.form {
            ModelForm::Engine { folder } => LinesReader::on_engines(self.runtime, &package, Path::new(folder)),
            ModelForm::Graph { .. } => LinesReader::of(self.runtime, &package),
            ModelForm::Prepared => return Err(WorkFault::Odd(NO_PREPARED.to_owned())),
        }?;
        self.step(load.model, LOAD_STEPS);
        Ok(ModelOpened { held: HeldModel::Lines(reader.checked(&package)?), facts: facts(package.name(), 1) })
    }

    fn reading(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = ReadingPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let reader = match &load.form {
            ModelForm::Engine { folder } => RegionReader::on_engines(self.runtime, &package, Path::new(folder)),
            ModelForm::Graph { .. } => {
                RegionReader::of(self.runtime, &package, Device::Cpu, ReaderBatching::whole(PROCESSOR_ROOM))
            }
            ModelForm::Prepared => return Err(WorkFault::Odd(NO_PREPARED.to_owned())),
        }?;
        self.step(load.model, LOAD_STEPS);
        let most_words = usize::try_from(package.recipe().most_words).unwrap_or(usize::MAX);
        let reader = reader.checked(package.reference())?.bounded(most_words);
        Ok(seated(reader, load, package.name()))
    }

    fn describing(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = DescribingPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let reader = match &load.form {
            ModelForm::Engine { folder } => describing_on_engines(self.runtime, &package, Path::new(folder)),
            ModelForm::Graph { .. } => {
                describing_reader(self.runtime, &package, Device::Cpu, ReaderBatching::whole(PROCESSOR_ROOM))
            }
            ModelForm::Prepared => return Err(WorkFault::Odd(NO_PREPARED.to_owned())),
        }?;
        self.step(load.model, LOAD_STEPS);
        Ok(seated(reader.checked(package.reference())?, load, package.name()))
    }

    fn of_its_kind(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        match load.kind {
            ModelKind::Embedding | ModelKind::Ranking => self.rows(load),
            ModelKind::Layout => self.layout(load),
            ModelKind::Lines => self.lines(load),
            ModelKind::Reading => self.reading(load),
            ModelKind::Describing => self.describing(load),
        }
    }

    pub fn opened(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        self.step(load.model, 1);
        let provided = require_provider(&load.form, self.providers).map_err(WorkFault::Broke);
        let opened = provided.and_then(|()| self.of_its_kind(load).map_err(|fault| distrusted(self, load, fault)));
        self.signs.settle(load.model);
        opened
    }
}

fn require_provider(form: &ModelForm, providers: &Path) -> Result<(), Breakdown> {
    let route = match form {
        ModelForm::Engine { .. } => ModelRoute::TensorRt,
        ModelForm::Prepared => ModelRoute::Rtx,
        ModelForm::Graph { .. } => ModelRoute::Cpu,
    };
    check_provider(route, providers)
}

fn distrusted(opening: &ModelOpening<'_>, load: &ModelLoad, fault: WorkFault) -> WorkFault {
    let forget = |checks: &CheckRecords| checks.forget(opening.files, Path::new(&load.package));
    match opening.checks.map_or(Ok(()), forget) {
        Ok(()) => fault,
        Err(failure) => WorkFault::Odd(format!("{fault}; {RECORD_STAYS}: {failure}")),
    }
}

fn facts(package: ContentHash, rows: usize) -> ModelFacts {
    ModelFacts {
        package,
        width: 0,
        longest: 0,
        most_rows: thin(rows),
        sizes: vec![1],
        window: PictureWindow::default(),
    }
}

fn seated(reader: RegionReader, load: &ModelLoad, package: ContentHash) -> ModelOpened {
    let seats = seats_of(&reader, usize::try_from(load.size.max(1)).unwrap_or(1));
    let window = window_of(&load.form, PicturesTaken::Crops { seats: thin(seats) });
    let facts = ModelFacts { sizes: vec![wide(seats)], window, ..facts(package, seats) };
    ModelOpened { held: HeldModel::Decoder(Box::new(DecoderDesk::new(reader, seats))), facts }
}
