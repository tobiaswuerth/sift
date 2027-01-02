use std::path::Path;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::checks::CheckRecords;
use sift_model::package::Trust;
use sift_model::prepared_record::PreparedFor;
use sift_model::unfit::Unfit;
use sift_proto::worker::{LoadAt, ModelFacts, ModelForm, ModelLoad};
use sift_store::files::Files;

use crate::places::{PlaceHeld, first_free};
use crate::prepared::{PreparedOn, PreparedOpened, kept_or_anew};
use crate::session::opening::PreparedParts;
use crate::session::{Breakdown, Preparing, Runtime};
use crate::work::held::{HeldModel, ModelOpened, ModelShelved};
use crate::work::signs::WorkSigns;

const LOAD_STEPS: u32 = 3;
const PACKAGE_OPENING: Duration = Duration::from_mins(5);

pub(super) struct ModelOpening<'a> {
    pub(super) runtime: &'a Runtime,
    pub(super) providers: &'a Path,
    pub(super) files: &'a dyn Files,
    pub(super) clock: &'a dyn Clock,
    pub(super) checks: Option<&'a CheckRecords>,
    pub(super) signs: &'a WorkSigns,
}

impl ModelOpening<'_> {
    pub(super) fn deadline(&self) -> Deadline {
        Deadline::within(self.clock, PACKAGE_OPENING)
    }

    pub(super) fn step(&self, model: u32, step: u32) {
        self.signs.step(LoadAt { model, step, steps: LOAD_STEPS, prepares: false });
    }

    pub(super) fn trust(&self) -> Trust<'_> {
        self.checks.map_or(Trust::Contents, Trust::Recorded)
    }
}

pub(super) struct PackageLoading<'a> {
    pub(super) opening: &'a ModelOpening<'a>,
    pub(super) load: &'a ModelLoad,
    pub(super) package: ContentHash,
}

pub(super) enum RouteAsked<'a> {
    Engine(&'a Path),
    Prepared { parts: &'a PreparedParts, preparing: Preparing },
    Graph { threads: usize },
}

pub(super) struct ModelKept<T> {
    pub(super) model: T,
    pub(super) place: Option<PlaceHeld>,
    pub(super) notes: Vec<String>,
}

impl<T> ModelKept<T> {
    const fn placeless(model: T) -> Self {
        Self { model, place: None, notes: Vec::new() }
    }

    pub(super) fn with<U>(self, made: impl FnOnce(T) -> U) -> ModelKept<U> {
        ModelKept { model: made(self.model), place: self.place, notes: self.notes }
    }
}

impl ModelKept<HeldModel> {
    pub(super) fn opened(self, facts: ModelFacts) -> ModelOpened {
        ModelOpened::shelved(ModelShelved { held: self.model, place: self.place }, facts, self.notes)
    }
}

pub(super) fn kept_checked<T>(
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

pub(super) fn kept<T>(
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
    let PackageLoading { opening: ModelOpening { files, clock, .. }, .. } = *loading;
    let on =
        PreparedOn { files: *files, folder: place.folder(), made_for: &made_for, clock: *clock, deadline: &deadline };
    let prepared = kept_or_anew(&on, |preparing| {
        if preparing == Preparing::Anew {
            opening.signs.prepare(load.model);
        }
        open(RouteAsked::Prepared { parts: &parts, preparing })
    });
    prepared.map(|PreparedOpened { opened, notes }| ModelKept { model: opened, place: Some(place), notes })
}
