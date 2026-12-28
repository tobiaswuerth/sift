use std::cell::OnceCell;
use std::cmp::Reverse;

use sift_core::time::Deadline;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_fetch::libraries::{RouteLibraries, labelled};
use sift_fetch::named::CHECK_PATIENCE;
use sift_model::gpu::Gpu;
use sift_model::libraries::{Libraries, ModelRoute, Needed};
use sift_model::package::Trust;
use sift_model::supplied::HERE;

use crate::arguments::Hardware;

pub type GpuProbe<'a> = &'a dyn Fn() -> Result<Gpu, Fault>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Supplies<'a> {
    pub(crate) libraries: &'a Libraries,
    pub(crate) needed: Vec<Needed>,
    pub(crate) here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Course<'a> {
    pub(crate) route: ModelRoute,
    pub(crate) supplies: Option<Supplies<'a>>,
    pub(crate) why: Option<String>,
}

struct Unoffered {
    route: ModelRoute,
    why: String,
}

#[derive(Default)]
pub(crate) struct Routes<'a> {
    pub(crate) gpu: Option<Gpu>,
    pub(crate) offered: Vec<Supplies<'a>>,
    unoffered: Vec<Unoffered>,
    absent: Option<String>,
}

pub struct Scout<'a> {
    tables: &'a [Libraries],
    probe: GpuProbe<'a>,
    found: OnceCell<Result<Gpu, Fault>>,
}

pub(crate) struct Directions<'a> {
    pub(crate) home: &'a Home,
    pub(crate) scout: &'a Scout<'a>,
    pub(crate) trust: Trust<'a>,
    pub(crate) set: Option<ModelRoute>,
    pub(crate) found: OnceCell<Routes<'a>>,
}

impl Supplies<'_> {
    pub(crate) const fn route(&self) -> ModelRoute {
        self.libraries.route
    }

    pub(crate) fn named(&self) -> String {
        labelled(self.route().word())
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
                Ok(()) => {
                    offered.push(Supplies { libraries, needed: libraries.needed(&gpu.generation), here: false });
                }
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
}

impl<'a> Scout<'a> {
    #[must_use]
    pub const fn new(tables: &'a [Libraries], probe: GpuProbe<'a>) -> Self {
        Self { tables, probe, found: OnceCell::new() }
    }

    fn tables(&self) -> impl Iterator<Item = &'a Libraries> {
        self.tables.iter().filter(|libraries| libraries.system == HERE)
    }

    fn gpu(&self) -> &Result<Gpu, Fault> {
        self.found.get_or_init(self.probe)
    }
}

impl<'a> Directions<'a> {
    pub(crate) fn routes(&self) -> &Routes<'a> {
        self.found.get_or_init(|| {
            let mut tables: Vec<&Libraries> =
                self.scout.tables().filter(|table| table.route != ModelRoute::Cpu).collect();
            tables.sort_by_key(|libraries| Reverse(libraries.speed));
            match self.scout.gpu() {
                Ok(gpu) => Routes::on(gpu.clone(), tables),
                Err(fault) => Routes { absent: Some(fault.to_string()), ..Routes::default() },
            }
        })
    }

    fn lying(&self, route: ModelRoute) -> Result<Option<Supplies<'a>>, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), CHECK_PATIENCE);
        let runtimes = self.home.folder.join(RUNTIMES);
        let kinds = |libraries| {
            Libraries::kinds(libraries).into_iter().map(|needed| Supplies { libraries, needed, here: true })
        };
        for supplies in self.scout.tables().filter(|libraries| libraries.route == route).flat_map(kinds) {
            let wanted = RouteLibraries::new(route, &supplies.needed);
            let lies = wanted.lies(self.home.files.as_ref(), &runtimes, self.trust, deadline);
            if lies.map_err(Fault::failed)? {
                return Ok(Some(supplies));
            }
        }
        Ok(None)
    }

    pub(crate) fn runtime(&self) -> Result<Option<Supplies<'a>>, Fault> {
        let lying = self.lying(ModelRoute::Cpu)?;
        let wanted = || {
            let libraries = self.scout.tables().find(|libraries| libraries.route == ModelRoute::Cpu)?;
            let needed = libraries.kinds().into_iter().next()?;
            Some(Supplies { libraries, needed, here: false })
        };
        Ok(lying.or_else(wanted))
    }

    pub(crate) fn usual(&self) -> Hardware {
        let on_gpu = self.set.map_or_else(|| !self.routes().offered.is_empty(), |route| route != ModelRoute::Cpu);
        if on_gpu { Hardware::Gpu } else { Hardware::Cpu }
    }

    pub(crate) fn course(&self, device: Hardware) -> Result<Course<'a>, Fault> {
        match device {
            Hardware::Gpu => self.on_gpu(),
            Hardware::Cpu => {
                let probed = self
                    .scout
                    .found
                    .get()
                    .map(|_found| self.routes())
                    .filter(|routes| self.set.is_none() && routes.offered.is_empty());
                let why = probed.map(Routes::hindrance);
                Ok(Course { route: ModelRoute::Cpu, supplies: None, why })
            }
        }
    }

    fn on_gpu(&self) -> Result<Course<'a>, Fault> {
        let set = self.set.filter(|route| *route != ModelRoute::Cpu);
        let lying = set.map(|route| self.lying(route)).transpose()?.flatten();
        let offered = |route: Option<ModelRoute>| {
            self.routes().offered.iter().find(move |supplies| route.is_none_or(|route| supplies.route() == route))
        };
        let found = lying.or_else(|| set.and_then(|route| offered(Some(route)).cloned()));
        if let Some(supplies) = found.or_else(|| offered(None).cloned()) {
            let supplies = if supplies.here { supplies } else { self.lying(supplies.route())?.unwrap_or(supplies) };
            let route = supplies.route();
            let left = set.filter(|set| *set != route).map(|left| {
                let (left, route) = (left.word(), route.word());
                format!("{left} was set, and sift does not offer it for this machine: {route} runs instead")
            });
            return Ok(Course { route, supplies: Some(supplies), why: left });
        }
        let hindrance = self.routes().hindrance();
        if let Some(route) = set {
            let why = format!("its libraries do not lie in this home, and sift has none to bring: {hindrance}");
            return Ok(Course { route, supplies: None, why: Some(why) });
        }
        Err(Fault::Refused(format!("no GPU of this machine runs the models: {hindrance}: give --device cpu")))
    }
}
