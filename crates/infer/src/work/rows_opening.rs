use std::path::Path;

use sift_core::num::{thin, wide};
use sift_model::package::Package;
use sift_proto::calls::MOST_ROWS;
use sift_proto::worker::{LoadAt, ModelFacts, ModelLoad, PictureWindow};

use crate::loaded::Loaded;
use crate::prepared_parts::row_parts;
use crate::session::padding::Bounds;
use crate::session::shapes_met::AsideTold;
use crate::session::{RowSessions, RowsPreparing, ShapesMade};
use crate::work::held::{HeldModel, ModelOpened, ModelShelved, SearchesHeld, WorkFault};
use crate::work::keeping::{ModelKept, ModelOpening, PackageLoading, RouteAsked, kept};

const LEAST_AREA: u64 = 1 << 10;

fn areas(bounds: Bounds) -> Vec<u64> {
    if let Some(filling) = bounds.filled {
        return vec![wide(filling.area)];
    }
    let most = wide(bounds.rows).saturating_mul(wide(bounds.most())).max(LEAST_AREA);
    let doubled = std::iter::successors(Some(LEAST_AREA), |area| area.checked_mul(2));
    doubled.take_while(|area| *area <= most).collect()
}

pub(super) fn open_rows(opening: &ModelOpening<'_>, load: &ModelLoad) -> Result<ModelOpened, WorkFault> {
    let (runtime, model) = (opening.runtime, load.model);
    let package = Package::open(opening.files, Path::new(&load.package), opening.trust(), opening.deadline())?;
    opening.step(model, 2);
    let told = |ShapesMade { made, of }: ShapesMade| {
        opening.signs.step(LoadAt { model, step: thin(made), steps: thin(of), prepares: true });
    };
    let open = |route: RouteAsked<'_>| match route {
        RouteAsked::Engine(folder) => runtime.engine(&package, folder).map(RowSessions::Together),
        RouteAsked::Graph { threads } => runtime.staffed(threads).processor(&package).map(RowSessions::Together),
        RouteAsked::Prepared { parts, preparing } => {
            let searched = &AsideTold::default();
            runtime.prepared(&package, &RowsPreparing { parts, preparing, told: &told, searched })
        }
    };
    let asked = |folder: &Path| Ok(row_parts(package.formula(), folder));
    let loading = PackageLoading { opening, load, package: package.name() };
    let ModelKept { model: sessions, place, notes } = kept(&loading, asked, open)?;
    let bounds = sessions.limits();
    let loaded = |session| Box::new(Loaded::of(session, &package));
    let searching =
        |searches| Some(Box::new(SearchesHeld { loaded: Loaded::searching(searches, &package), place: place.clone() }));
    let (held, searches) = match sessions {
        RowSessions::Together(session) => (HeldModel::Rows(loaded(session)), None),
        RowSessions::Apart { bulk, searches } => (HeldModel::Rows(loaded(bulk)), searching(searches)),
        RowSessions::Searched(searches) => (HeldModel::Searched, searching(searches)),
    };
    let most_rows = if matches!(held, HeldModel::Searched) { MOST_ROWS } else { wide(bounds.rows) };
    let facts = ModelFacts {
        package: package.name(),
        width: package.formula().width,
        lengths: bounds.lengths,
        most_rows: u32::try_from(most_rows).unwrap_or(u32::MAX),
        sizes: areas(bounds),
        window: PictureWindow::default(),
        apart: searches.is_some(),
    };
    Ok(ModelOpened { shelved: ModelShelved { held, place }, searches, facts, notes })
}
