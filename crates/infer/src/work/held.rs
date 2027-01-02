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
use sift_model::prepared_record::PreparedFor;
use sift_model::reading_package::ReadingPackage;
use sift_model::unfit::Unfit;
use sift_proto::worker::{LoadAt, ModelFacts, ModelForm, ModelKind, ModelLoad, PictureWindow, WorkerNews};
use sift_store::files::Files;

use crate::line_reader::LinesReader;
use crate::loaded::Loaded;
use crate::outlines::PageOutliner;
use crate::places::{PlaceHeld, first_free};
use crate::prepared::{PreparedOn, PreparedOpened, kept_or_anew};
use crate::prepared_parts::{
    layout_parts, line_parts, prepared_layout, prepared_lines, prepared_reader, reader_parts, row_parts,
};
use crate::regions::{RegionReader, seats_of};
use crate::seated_package::SeatedPackage;
use crate::session::opening::PreparedParts;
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

pub struct ModelShelved {
    pub held: HeldModel,
    pub place: Option<PlaceHeld>,
}

pub struct LoadLanded {
    pub model: u32,
    pub facts: ModelFacts,
    pub micros: u64,
    pub notes: Vec<String>,
}

impl LoadLanded {
    #[must_use]
    pub fn news(self) -> Vec<WorkerNews> {
        let Self { model, facts, micros, notes } = self;
        let noted = notes.into_iter().map(|note| WorkerNews::Noted { model, note });
        noted.chain(std::iter::once(WorkerNews::Loaded { model, facts, micros })).collect()
    }
}

pub struct ModelOpened {
    pub shelved: ModelShelved,
    pub facts: ModelFacts,
    pub notes: Vec<String>,
}

#[derive(Default)]
pub struct ModelShelf {
    models: BTreeMap<u32, ModelShelved>,
}

impl ModelShelf {
    pub fn put(&mut self, model: u32, shelved: ModelShelved) -> bool {
        let room = self.models.len() < MOST_MODELS_HELD || self.models.contains_key(&model);
        if room {
            self.models.insert(model, shelved);
        }
        room
    }

    pub fn take(&mut self, model: u32) -> Option<ModelShelved> {
        self.models.remove(&model)
    }

    pub fn model(&mut self, model: u32) -> Option<&mut HeldModel> {
        self.models.get_mut(&model).map(|shelved| &mut shelved.held)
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
        let asked = |folder: &Path| Ok(row_parts(package.formula(), folder));
        let open = |route: RouteAsked<'_>| match route {
            RouteAsked::Engine(folder) => self.runtime.engine(&package, folder),
            RouteAsked::Prepared(parts) => self.runtime.prepared(&package, parts),
            RouteAsked::Graph { threads } => self.runtime.staffed(threads).processor(&package),
        };
        let (formula, name) = (package.formula(), package.name());
        let kept = kept(&PackageLoading { opening: self, load, package: name }, asked, open)?;
        let mut kept = kept.with(|session| Loaded::of(session, &package));
        kept.model.meet_lone_rows()?;
        let rows = kept.model.rows();
        let facts = ModelFacts {
            package: name,
            width: formula.width,
            longest: formula.longest_row(),
            most_rows: u32::try_from(rows).unwrap_or(u32::MAX),
            sizes: areas(rows, formula.longest_row()),
            window: PictureWindow::default(),
        };
        Ok(kept.with(HeldModel::Rows).opened(facts))
    }

    fn layout(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = LayoutPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let open = |route: RouteAsked<'_>| match route {
            RouteAsked::Engine(folder) => PageOutliner::on_engine(self.runtime, &package, folder),
            RouteAsked::Graph { .. } => PageOutliner::of(self.runtime, &package, Device::Cpu),
            RouteAsked::Prepared(parts) => prepared_layout(self.runtime, &package, parts),
        };
        let check = |outliner: PageOutliner| outliner.checked(package.reference());
        let loading = PackageLoading { opening: self, load, package: package.name() };
        let kept = kept_checked(&loading, |folder| Ok(layout_parts(folder)), open, check)?;
        let window = window_of(&load.form, PicturesTaken::Pages);
        let facts = ModelFacts { window, ..facts(package.name(), 1) };
        let desk = |outliner| HeldModel::Pages(Box::new(PageDesk::new(outliner, package.recipe().labels.clone())));
        Ok(kept.with(desk).opened(facts))
    }

    fn lines(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = LinesPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let open = |route: RouteAsked<'_>| match route {
            RouteAsked::Engine(folder) => LinesReader::on_engines(self.runtime, &package, folder),
            RouteAsked::Graph { .. } => LinesReader::of(self.runtime, &package),
            RouteAsked::Prepared(parts) => prepared_lines(self.runtime, &package, parts),
        };
        let check = |reader: LinesReader| reader.checked(&package);
        let loading = PackageLoading { opening: self, load, package: package.name() };
        let kept = kept_checked(&loading, |folder| Ok(line_parts(folder)), open, check)?;
        Ok(kept.with(HeldModel::Lines).opened(facts(package.name(), 1)))
    }

    fn reading(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = ReadingPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let kept = decoder(
            &PackageLoading { opening: self, load, package: package.name() },
            SeatedPackage::Reading(&package),
        )?;
        let most_words = usize::try_from(package.recipe().most_words).unwrap_or(usize::MAX);
        Ok(seated(kept.with(|reader| reader.bounded(most_words)), load, package.name()))
    }

    fn describing(&self, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
        let package = DescribingPackage::open(self.files, Path::new(&load.package), self.trust(), self.deadline())?;
        self.step(load.model, 2);
        let kept = decoder(
            &PackageLoading { opening: self, load, package: package.name() },
            SeatedPackage::Describing(&package),
        )?;
        Ok(seated(kept, load, package.name()))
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

struct PackageLoading<'a> {
    opening: &'a ModelOpening<'a>,
    load: &'a ModelLoad,
    package: ContentHash,
}

fn kept_checked<T>(
    loading: &PackageLoading<'_>,
    asked: impl Fn(&Path) -> Result<PreparedParts, Breakdown>,
    open: impl Fn(RouteAsked<'_>) -> Result<T, Breakdown>,
    check: impl Fn(T) -> Result<T, Breakdown>,
) -> Result<ModelKept<T>, Breakdown> {
    kept(loading, asked, |route| {
        let opened = open(route)?;
        loading.opening.step(loading.load.model, LOAD_STEPS);
        check(opened)
    })
}

fn decoder(loading: &PackageLoading<'_>, package: SeatedPackage<'_>) -> Result<ModelKept<RegionReader>, Breakdown> {
    let (runtime, rows) = (loading.opening.runtime, loading.load.size);
    let asked = |folder: &Path| reader_parts(package, folder, rows);
    let open = |route: RouteAsked<'_>| match route {
        RouteAsked::Engine(folder) => package.on_engines(runtime, folder),
        RouteAsked::Graph { .. } => package.on_processor(runtime, PROCESSOR_ROOM),
        RouteAsked::Prepared(parts) => prepared_reader(runtime, package, parts, rows),
    };
    kept_checked(loading, asked, open, |reader| reader.checked(package.reference()))
}

enum RouteAsked<'a> {
    Engine(&'a Path),
    Prepared(&'a PreparedParts),
    Graph { threads: usize },
}

struct ModelKept<T> {
    model: T,
    place: Option<PlaceHeld>,
    notes: Vec<String>,
}

impl<T> ModelKept<T> {
    const fn placeless(model: T) -> Self {
        Self { model, place: None, notes: Vec::new() }
    }

    fn with<U>(self, made: impl FnOnce(T) -> U) -> ModelKept<U> {
        ModelKept { model: made(self.model), place: self.place, notes: self.notes }
    }
}

impl ModelKept<HeldModel> {
    fn opened(self, facts: ModelFacts) -> ModelOpened {
        let shelved = ModelShelved { held: self.model, place: self.place };
        ModelOpened { shelved, facts, notes: self.notes }
    }
}

fn kept<T>(
    loading: &PackageLoading<'_>,
    asked: impl Fn(&Path) -> Result<PreparedParts, Breakdown>,
    open: impl Fn(RouteAsked<'_>) -> Result<T, Breakdown>,
) -> Result<ModelKept<T>, Breakdown> {
    let PackageLoading { opening, load, package } = *loading;
    let (folder, device) = match &load.form {
        ModelForm::Engine { folder } => return open(RouteAsked::Engine(Path::new(folder))).map(ModelKept::placeless),
        ModelForm::Graph { threads } => {
            let threads = usize::try_from(*threads).unwrap_or(1).max(1);
            return open(RouteAsked::Graph { threads }).map(ModelKept::placeless);
        }
        ModelForm::Prepared { folder, device } => (folder, device),
    };
    let place = first_free(Path::new(folder)).map_err(|failure| Breakdown::Unrecorded(Unfit::Unreadable(failure)))?;
    let (parts, deadline) = (asked(place.folder())?, || opening.deadline());
    let libraries = opening.runtime.libraries(deadline())?;
    let made_for = PreparedFor { device: device.clone(), libraries, package, shapes: parts.shapes() };
    let on = PreparedOn { files: opening.files, folder: place.folder(), made_for: &made_for, deadline: &deadline };
    let prepared = kept_or_anew(&on, || open(RouteAsked::Prepared(&parts)));
    prepared.map(|PreparedOpened { opened, notes }| ModelKept { model: opened, place: Some(place), notes })
}

fn require_provider(form: &ModelForm, providers: &Path) -> Result<(), Breakdown> {
    let route = match form {
        ModelForm::Engine { .. } => ModelRoute::TensorRt,
        ModelForm::Prepared { .. } => ModelRoute::Rtx,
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

fn seated(kept: ModelKept<RegionReader>, load: &ModelLoad, package: ContentHash) -> ModelOpened {
    let seats = seats_of(&kept.model, usize::try_from(load.size.max(1)).unwrap_or(1));
    let window = window_of(&load.form, PicturesTaken::Crops { seats: thin(seats) });
    let facts = ModelFacts { sizes: vec![wide(seats)], window, ..facts(package, seats) };
    kept.with(|reader| HeldModel::Decoder(Box::new(DecoderDesk::new(reader, seats)))).opened(facts)
}
