use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::package::{Device as PackageDevice, Package};
use sift_model::prepared_rows::FullCalls;
use sift_model::prepared_shapes::ROWS_PART;
use sift_model::profile::{Compiler, profile};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;

use super::opening::{BULK_PART, PartSession, PreparedParts, lies, named};
use super::padding::Bounds;
use super::shapes_met::AsideTold;
use super::{
    Breakdown, CONTEXT_FILE, CPU_PLAN, RTX_PLAN, RoutePlan, Runtime, Session, Shaping, TENSORRT_PLAN, exact, filled,
    largest, prepared_rows, session_builder, verify,
};

const RECORD_PATIENCE: Duration = Duration::from_secs(10);

pub struct SearchSessions {
    pub first: Session,
    pub beside: Vec<Session>,
}

pub enum RowSessions {
    Together(Session),
    Apart { bulk: Session, searches: SearchSessions },
    Searched(SearchSessions),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapesMade {
    pub made: usize,
    pub of: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preparing {
    Kept,
    Anew,
}

pub struct RowsPreparing<'a> {
    pub parts: &'a PreparedParts,
    pub preparing: Preparing,
    pub told: &'a dyn Fn(ShapesMade),
    pub searched: &'a AsideTold,
}

struct RowsOpening<'a> {
    plan: RoutePlan,
    bounds: Bounds,
    graph: PathBuf,
    prepared: Option<&'a Path>,
    record: Option<&'a Path>,
}

impl RowSessions {
    #[must_use]
    pub const fn limits(&self) -> Bounds {
        match self {
            Self::Together(session)
            | Self::Apart { bulk: session, .. }
            | Self::Searched(SearchSessions { first: session, .. }) => session.limits(),
        }
    }
}

pub(super) fn engine_at(runtime: &Runtime, package: &Package, context: &Path) -> Result<Session, Breakdown> {
    let bounds = exact(package.formula(), sized(runtime, package, context)?.rows);
    let graph = context.to_owned();
    let asked = RowsOpening { plan: TENSORRT_PLAN, bounds, graph, prepared: None, record: None };
    verified(open_on(runtime, package, &asked)?, package)
}

pub(super) fn cpu(runtime: &Runtime, package: &Package) -> Result<Session, Breakdown> {
    let (formula, graph) = (package.formula(), package.files(PackageDevice::Cpu).graph);
    let bounds = exact(formula, formula.most_rows());
    let asked = RowsOpening { plan: CPU_PLAN, bounds, graph, prepared: None, record: None };
    verified(open_on(runtime, package, &asked)?, package)
}

fn verified(mut session: Session, package: &Package) -> Result<Session, Breakdown> {
    verify(&mut session, package).map(|()| session)
}

struct RowsPlace<'a> {
    package: &'a Package,
    folder: &'a Path,
    searched: &'a AsideTold,
}

impl RowsPlace<'_> {
    fn open(&self, runtime: &Runtime, part: &str, calls: &FullCalls) -> Result<Session, Breakdown> {
        let Self { package, folder, .. } = *self;
        let (rows, kernels) = (folder.join(ROWS_PART), folder.join(part));
        let context = rows.join(CONTEXT_FILE);
        let (graph, record) = if lies(runtime, &context)? {
            (context, None)
        } else {
            (package.files(PackageDevice::Gpu).graph, Some(rows.as_path()))
        };
        let bounds = filled(package.formula(), calls);
        let asked = RowsOpening { plan: RTX_PLAN, bounds, graph, prepared: Some(&kernels), record };
        verified(open_on(runtime, package, &asked).map_err(|failure| named(&asked.graph, failure))?, package)
    }

    fn search_session(&self, runtime: &Runtime, told: &dyn Fn()) -> Result<Session, Breakdown> {
        let (alone, calls) = (runtime.telling(self.searched), prepared_rows(self.package.formula()).searches);
        let mut session = self.open(&alone, ROWS_PART, &calls)?;
        session.make_ready(told).map(|()| session)
    }

    fn searches(&self, runtime: &Runtime) -> Result<SearchSessions, Breakdown> {
        let sessions = prepared_rows(self.package.formula()).searches.sessions;
        let first = self.search_session(runtime, &|| ())?;
        let beside = (1..sessions).map(|_| self.search_session(runtime, &|| ())).collect::<Result<_, _>>()?;
        Ok(SearchSessions { first, beside })
    }

    fn bulk(&self, runtime: &Runtime) -> Result<Option<Session>, Breakdown> {
        let calls = prepared_rows(self.package.formula()).bulk;
        calls.map(|calls| self.open(runtime, BULK_PART, &calls)).transpose()
    }

    fn prepare(&self, runtime: &Runtime, told: &dyn Fn()) -> Result<(), Breakdown> {
        drop(self.search_session(runtime, told)?);
        self.bulk(runtime)?.map_or(Ok(()), |mut bulk| bulk.make_ready(told))
    }
}

pub(super) fn rtx(runtime: &Runtime, package: &Package, asked: &RowsPreparing<'_>) -> Result<RowSessions, Breakdown> {
    let place = RowsPlace { package, folder: &asked.parts.folder, searched: asked.searched };
    if asked.preparing == Preparing::Anew {
        let (made, of) = (Cell::new(0_usize), asked.parts.ahead.len());
        place.prepare(runtime, &|| {
            (asked.told)(ShapesMade { made: made.get(), of });
            made.set(made.get().saturating_add(1));
        })?;
    }
    let searches = place.searches(runtime)?;
    Ok(match place.bulk(runtime)? {
        Some(bulk) => RowSessions::Apart { bulk, searches },
        None => RowSessions::Searched(searches),
    })
}

fn sized(runtime: &Runtime, package: &Package, graph: &Path) -> Result<Rung, Breakdown> {
    let deadline = Deadline::within(runtime.clock.as_ref(), RECORD_PATIENCE);
    let rung = Rung::beside(runtime.files.as_ref(), graph, deadline).map_err(Breakdown::Unrecorded)?;
    let longest = package.formula().longest_row();
    if rung.tokens < longest {
        let what = format!("says rows of {} tokens, where a row of this model holds up to {longest}", rung.tokens);
        return Err(Breakdown::Unrecorded(Unfit::Record(what)));
    }
    Ok(rung)
}

fn open_on(runtime: &Runtime, package: &Package, asked: &RowsOpening<'_>) -> Result<Session, Breakdown> {
    let RowsOpening { plan, bounds, ref graph, prepared, record } = *asked;
    let formula = package.formula();
    let shaping =
        Shaping { record, kernels: prepared, profile: profile(formula.kind, largest(formula), Compiler::Rtx) };
    let builder = session_builder(runtime, plan, shaping)?;
    let inner = PartSession::open(runtime, builder, graph)?;
    Ok(Session { inner, route: plan.route, output: formula.output.clone(), bounds })
}
