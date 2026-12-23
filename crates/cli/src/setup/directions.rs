use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::BTreeSet;

use sift_core::time::Deadline;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_fetch::libraries::RouteLibraries;
use sift_fetch::named::CHECK_PATIENCE;
use sift_model::gpu::Gpu;
use sift_model::libraries::{Libraries, ModelRoute, Needed};
use sift_model::package::Trust;
use sift_model::supplied::HERE;

pub type GpuProbe<'a> = &'a dyn Fn() -> Result<Gpu, Fault>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Supplies<'a> {
    pub(crate) libraries: &'a Libraries,
    pub(crate) needed: Vec<Needed>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Course<'a> {
    Kept { route: ModelRoute, why: Option<String> },
    Set { route: ModelRoute, why: Option<String> },
    Supplied(Supplies<'a>),
    Owed(Supplies<'a>),
    Open(Supplies<'a>),
}

pub(crate) struct Unoffered {
    pub(crate) route: ModelRoute,
    pub(crate) why: String,
}

#[derive(Default)]
pub(crate) struct Routes<'a> {
    pub(crate) gpu: Option<Gpu>,
    pub(crate) offered: Vec<Supplies<'a>>,
    pub(crate) unoffered: Vec<Unoffered>,
    absent: Option<String>,
}

pub(crate) struct Directions<'a> {
    pub(crate) home: &'a Home,
    pub(crate) tables: &'a [Libraries],
    pub(crate) probe: GpuProbe<'a>,
    pub(crate) trust: Trust,
    pub(crate) set: Option<ModelRoute>,
    pub(crate) found: OnceCell<Routes<'a>>,
}

impl Supplies<'_> {
    pub(crate) const fn route(&self) -> ModelRoute {
        self.libraries.route
    }

    pub(crate) fn bytes(&self) -> u64 {
        self.needed.iter().map(|needed| needed.library.packed).fold(0, u64::saturating_add)
    }

    pub(crate) fn disk(&self) -> u64 {
        self.needed.iter().map(|needed| needed.library.length).fold(0, u64::saturating_add)
    }
}

impl<'a> Routes<'a> {
    fn on(gpu: Gpu, tables: Vec<&'a Libraries>) -> Self {
        let (mut offered, mut unoffered) = (Vec::new(), Vec::new());
        for libraries in tables {
            match libraries.fit(&gpu) {
                Ok(()) => offered.push(Supplies { libraries, needed: libraries.needed(&gpu.generation) }),
                Err(misfit) => unoffered.push(Unoffered { route: libraries.route, why: misfit.to_string() }),
            }
        }
        Self { gpu: Some(gpu), offered, unoffered, absent: None }
    }

    pub(crate) fn hindrance(&self) -> String {
        let told = |unoffered: &Unoffered| format!("{} is not offered: {}", unoffered.route.word(), unoffered.why);
        let unoffered = self.unoffered.iter().map(told);
        self.absent.iter().cloned().chain(unoffered).collect::<Vec<String>>().join("; ")
    }

    fn offer(&self, route: ModelRoute) -> Option<&Supplies<'a>> {
        self.offered.iter().find(|supplies| supplies.route() == route)
    }

    fn barred(&self, route: ModelRoute) -> String {
        let unoffered = self.unoffered.iter().find(|unoffered| unoffered.route == route);
        unoffered.map(|unoffered| unoffered.why.clone()).or_else(|| self.absent.clone()).unwrap_or_default()
    }
}

impl<'a> Directions<'a> {
    fn tables(&self) -> Vec<&'a Libraries> {
        let mut tables: Vec<&Libraries> = self.tables.iter().filter(|libraries| libraries.system == HERE).collect();
        tables.sort_by_key(|libraries| Reverse(libraries.speed));
        tables
    }

    pub(crate) fn routes(&self) -> &Routes<'a> {
        self.found.get_or_init(|| match (self.probe)() {
            Ok(gpu) => Routes::on(gpu, self.tables()),
            Err(fault) => Routes { absent: Some(fault.to_string()), ..Routes::default() },
        })
    }

    pub(crate) fn lying(&self, route: ModelRoute) -> Result<Option<Supplies<'a>>, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), CHECK_PATIENCE);
        let runtimes = self.home.folder.join(RUNTIMES);
        let tables = self.tables().into_iter().filter(|libraries| libraries.route == route);
        let kinds = |libraries| Libraries::kinds(libraries).into_iter().map(|needed| Supplies { libraries, needed });
        for supplies in tables.flat_map(kinds) {
            let wanted = RouteLibraries::new(route, &supplies.needed);
            let lies = wanted.lies(self.home.files.as_ref(), &runtimes, self.trust, deadline);
            if lies.map_err(Fault::failed)? {
                return Ok(Some(supplies));
            }
        }
        Ok(None)
    }

    pub(crate) fn usual(&self, accepted: &BTreeSet<String>) -> Result<Option<ModelRoute>, Fault> {
        if self.set.is_some() {
            return Ok(None);
        }
        let offered = &self.routes().offered;
        for supplies in offered {
            let agreed = supplies.libraries.wheels.iter().all(|wheel| accepted.contains(wheel.terms.name));
            if agreed || self.lying(supplies.route())?.is_some() {
                return Ok(Some(supplies.route()));
            }
        }
        Ok(offered.first().map(Supplies::route))
    }

    pub(crate) fn course(&self, answer: Option<ModelRoute>) -> Result<Course<'a>, Fault> {
        let route = answer.or(self.set);
        let Some(route) = route.filter(|route| *route != ModelRoute::Cpu) else {
            return Ok(self.plain(route));
        };
        if let Some(supplies) = self.lying(route)? {
            return Ok(Course::Supplied(supplies));
        }
        if let Some(supplies) = self.routes().offer(route) {
            return Ok(Course::Owed(supplies.clone()));
        }
        let (word, why) = (route.word(), self.routes().barred(route));
        if self.set == Some(route) {
            let why = format!("its libraries do not lie in this home, and sift has none to bring: {why}");
            return Ok(Course::Kept { route, why: Some(why) });
        }
        Err(Fault::Refused(format!("the route `{word}` is not offered here: {why}: give another route, as cpu")))
    }

    fn plain(&self, route: Option<ModelRoute>) -> Course<'a> {
        match route {
            Some(route) if self.set == Some(route) => Course::Kept { route, why: None },
            Some(route) => Course::Set { route, why: None },
            None => {
                let routes = self.routes();
                let bare = || Course::Set { route: ModelRoute::Cpu, why: Some(routes.hindrance()) };
                routes.offered.first().map_or_else(bare, |supplies| Course::Open(supplies.clone()))
            }
        }
    }
}
