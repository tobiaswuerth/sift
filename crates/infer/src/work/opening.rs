use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::{thin, wide};
use sift_model::checks::CheckRecords;
use sift_model::describing_package::DescribingPackage;
use sift_model::layout_package::LayoutPackage;
use sift_model::libraries::ModelRoute;
use sift_model::lines_package::LinesPackage;
use sift_model::package::Device;
use sift_model::reading_package::ReadingPackage;
use sift_proto::worker::{ModelFacts, ModelForm, ModelKind, ModelLoad};

use crate::line_reader::LinesReader;
use crate::outlines::PageOutliner;
use crate::prepared_parts::{layout_parts, line_parts, prepared_layout, prepared_lines, prepared_reader, reader_parts};
use crate::regions::{RegionReader, seats_of};
use crate::seated_package::SeatedPackage;
use crate::session::{Breakdown, check_provider};
use crate::work::desk::DecoderDesk;
use crate::work::held::{HeldModel, ModelOpened, WorkFault, page_facts};
use crate::work::keeping::{ModelKept, ModelOpening, PackageLoading, RouteAsked, kept_checked};
use crate::work::page_desk::PageDesk;
use crate::work::rows_opening::open_rows;
use crate::work::window::{PicturesTaken, window_of};

const PROCESSOR_ROOM: usize = 8;
const RECORD_STAYS: &str = "the record of the package's check could not be removed, so a load may believe it again";

fn layout(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    let package = LayoutPackage::open(opening.files, Path::new(&load.package), opening.trust(), opening.deadline())?;
    opening.step(load.model, 2);
    let open = |route: RouteAsked<'_>| match route {
        RouteAsked::Engine(folder) => PageOutliner::on_engine(opening.runtime, &package, folder),
        RouteAsked::Graph { .. } => PageOutliner::of(opening.runtime, &package, Device::Cpu),
        RouteAsked::Prepared { parts, .. } => prepared_layout(opening.runtime, &package, parts),
    };
    let check = |outliner: PageOutliner| outliner.checked(package.reference());
    let loading = PackageLoading { opening, load, package: package.name() };
    let kept = kept_checked(&loading, |folder| Ok(layout_parts(folder)), open, check)?;
    let window = window_of(&load.form, PicturesTaken::Pages);
    let facts = ModelFacts { window, ..page_facts(package.name(), 1) };
    let desk = |outliner| HeldModel::Pages(Box::new(PageDesk::new(outliner, package.recipe().labels.clone())));
    Ok(kept.with(desk).opened(facts))
}

fn lines(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    let package = LinesPackage::open(opening.files, Path::new(&load.package), opening.trust(), opening.deadline())?;
    opening.step(load.model, 2);
    let open = |route: RouteAsked<'_>| match route {
        RouteAsked::Engine(folder) => LinesReader::on_engines(opening.runtime, &package, folder),
        RouteAsked::Graph { .. } => LinesReader::of(opening.runtime, &package),
        RouteAsked::Prepared { parts, .. } => prepared_lines(opening.runtime, &package, parts),
    };
    let check = |reader: LinesReader| reader.checked(&package);
    let loading = PackageLoading { opening, load, package: package.name() };
    let kept = kept_checked(&loading, |folder| Ok(line_parts(folder)), open, check)?;
    Ok(kept.with(HeldModel::Lines).opened(page_facts(package.name(), 1)))
}

fn reading(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    let package = ReadingPackage::open(opening.files, Path::new(&load.package), opening.trust(), opening.deadline())?;
    opening.step(load.model, 2);
    let kept = decoder(&PackageLoading { opening, load, package: package.name() }, SeatedPackage::Reading(&package))?;
    let most_words = usize::try_from(package.recipe().most_words).unwrap_or(usize::MAX);
    Ok(seated(kept.with(|reader| reader.bounded(most_words)), load, package.name()))
}

fn describing(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    let package =
        DescribingPackage::open(opening.files, Path::new(&load.package), opening.trust(), opening.deadline())?;
    opening.step(load.model, 2);
    let kept =
        decoder(&PackageLoading { opening, load, package: package.name() }, SeatedPackage::Describing(&package))?;
    Ok(seated(kept, load, package.name()))
}

fn of_its_kind(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    match load.kind {
        ModelKind::Embedding | ModelKind::Ranking => open_rows(opening, load),
        ModelKind::Layout => layout(opening, load),
        ModelKind::Lines => lines(opening, load),
        ModelKind::Reading => reading(opening, load),
        ModelKind::Describing => describing(opening, load),
    }
}

pub(super) fn open_model(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    opening.step(load.model, 1);
    let provided = require_provider(&load.form, opening.providers).map_err(WorkFault::Broke);
    let opened = provided.and_then(|()| of_its_kind(opening, load).map_err(|fault| distrusted(opening, load, fault)));
    opening.signs.settle(load.model);
    opened
}

fn decoder(loading: &PackageLoading<'_>, package: SeatedPackage<'_>) -> Result<ModelKept<RegionReader>, Breakdown> {
    let (runtime, rows) = (loading.opening.runtime, loading.load.size);
    let asked = |folder: &Path| reader_parts(package, folder, rows);
    let open = |route: RouteAsked<'_>| match route {
        RouteAsked::Engine(folder) => package.on_engines(runtime, folder),
        RouteAsked::Graph { .. } => package.on_processor(runtime, PROCESSOR_ROOM),
        RouteAsked::Prepared { parts, .. } => prepared_reader(runtime, package, parts, rows),
    };
    kept_checked(loading, asked, open, |reader| reader.checked(package.reference()))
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

fn seated(kept: ModelKept<RegionReader>, load: &ModelLoad, package: ContentHash) -> ModelOpened {
    let seats = seats_of(&kept.model, usize::try_from(load.size.max(1)).unwrap_or(1));
    let window = window_of(&load.form, PicturesTaken::Crops { seats: thin(seats) });
    let facts = ModelFacts { sizes: vec![wide(seats)], window, ..page_facts(package, seats) };
    kept.with(|reader| HeldModel::Decoder(Box::new(DecoderDesk::new(reader, seats)))).opened(facts)
}
