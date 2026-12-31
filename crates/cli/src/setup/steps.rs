use std::path::{Path, PathBuf};

use sift_core::time::millis;
use sift_engine::changes;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, NOTE};
use sift_engine::runtimes::brought;
use sift_model::gpu::gigabytes;
use sift_model::libraries::ModelRoute;
use sift_model::package::Trust;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::arguments::Hardware;
use crate::models::{ModelRole, RemoteRun, exchange, require_model, require_words, run_elsewhere};
use crate::named::{Deliveries, Parcel, tidy};
use crate::setup::building::Workshop;
use crate::setup::conclusion::{Conclusion, Hauled, Onward, SetupSummary, Slowed};
use crate::setup::console::Console;
use crate::setup::directions::{Course, Supplies};
use crate::setup::moving::{moved, runs_on, started_there};
use crate::setup::plan::{Agenda, Findings, ModelPlan, Provision, arriving, load, unsynced};
use crate::setup::proving::{ModelTrial, Proof, Startable, prove};
use crate::setup::surroundings::Surroundings;

pub(crate) struct Walk<'a, 'b> {
    around: &'a mut Surroundings<'b>,
    findings: &'a Findings<'a>,
    haul: Deliveries,
    unread: bool,
    fresh: bool,
    startable: Vec<Startable>,
    conclusion: Conclusion,
}

const fn chosen<'s>(
    role: ModelRole,
    package: Option<&'s str>,
    state: SetupState,
    why: Option<&'s str>,
) -> SetupStep<'s> {
    match role {
        ModelRole::Encoder => SetupStep::Model { package, state, why },
        ModelRole::Ranker => SetupStep::Ranker { package, state, why },
        ModelRole::Reader => SetupStep::Reader { package, state, why },
    }
}

fn note(usual: &Home, folder: &Path) -> Result<(), Fault> {
    if usual.folder == folder { usual.remove(NOTE) } else { usual.put(NOTE, folder.to_string_lossy().as_bytes()) }
}

fn announce(console: &mut Console<'_>, agenda: &Agenda<'_>) -> Result<(), Fault> {
    if agenda.whole() {
        return console.mark(3, "Nothing to download");
    }
    console.mark(3, &format!("Downloading {}", gigabytes(agenda.demand().bytes)))
}

fn routed(home: &Home, was: Option<ModelRoute>, route: ModelRoute) -> Result<Option<ModelRoute>, Fault> {
    if was == Some(route) {
        return Ok(home.read()?.route);
    }
    changes::change(home, |config| {
        if config.route == was {
            config.route = Some(route);
        }
        Ok(config.route)
    })
}

fn turn(console: &mut Console<'_>, route: ModelRoute, state: SetupState, why: Option<&str>) -> Result<(), Fault> {
    console.tell(&SetupStep::Route { route: route.word(), state, why })
}

fn settle(around: &mut Surroundings<'_>) -> Result<(), Fault> {
    let state = match &around.answers.dwelling().noted_in {
        None => SetupState::Kept,
        Some(usual) => {
            changes::change(around.home, |_config| Ok(()))?;
            note(&(around.housing)(usual), &around.home.folder)?;
            SetupState::Set
        }
    };
    let (folder, why) = (around.home.folder.to_string_lossy(), around.answers.dwelling().left.as_deref());
    around.console.tell(&SetupStep::Home { folder: &folder, state, why })
}

impl<'a, 'b> Walk<'a, 'b> {
    pub(crate) fn begin(around: &'a mut Surroundings<'b>, findings: &'a Findings<'a>, conclusion: Conclusion) -> Self {
        let (haul, startable) = (Deliveries::new(), Vec::new());
        Self { around, findings, haul, unread: false, fresh: false, startable, conclusion }
    }

    pub(crate) fn walk(mut self, agenda: Agenda<'a>) -> Result<bool, Fault> {
        settle(self.around)?;
        announce(&mut self.around.console, &agenda)?;
        self.haul = agenda.hauled(self.around.home, &mut self.around.offering);
        self.fresh = !self.haul.is_empty();
        if let Some(runtime) = &agenda.runtime {
            self.supply(runtime)?;
        }
        if let Some(course) = &agenda.course {
            self.steer(course)?;
        }
        for planned in agenda.models {
            self.equip(planned)?;
        }
        self.start()?;
        let config = self.around.home.read()?;
        self.conclusion.onward = if config.collections.is_empty() {
            Onward::Adding
        } else if self.unread || unsynced(self.around.home, &config) {
            Onward::Syncing
        } else {
            Onward::Nothing
        };
        let settled = SetupSummary {
            folder: &self.around.home.folder,
            runs_on: runs_on(&self.startable, brought(self.around.home)?.unwrap_or_default()),
            models: self.startable.iter().map(|one| one.package.as_str()).collect(),
        };
        self.conclusion.conclude(&mut self.around.console, &settled)
    }

    fn supply(&mut self, supplies: &Supplies<'_>) -> Result<bool, Fault> {
        let kept = Hauled { state: SetupState::Kept, folder: None, took: None, why: None };
        let Hauled { state, folder, took, mut why } =
            if supplies.here { kept } else { self.conclusion.hauled(&supplies.named(), &mut self.haul) };
        if state != SetupState::Failed {
            let tables = self.around.offering.libraries;
            let left = tidy(self.around.home, supplies.route(), folder.as_deref(), tables).err();
            why = left.map(|fault| format!("an older folder of libraries could not be erased: {fault}"));
        }
        let (route, bytes, disk) = (supplies.route().word(), supplies.bytes(), supplies.disk());
        let (elapsed_ms, why) = (took.map(millis), why.as_deref());
        self.around.console.tell(&SetupStep::Libraries { route, bytes, disk, state, elapsed_ms, why })?;
        Ok(state != SetupState::Failed)
    }

    fn steer(&mut self, course: &Course<'_>) -> Result<(), Fault> {
        let Course { route, supplies, why } = course;
        let brought = supplies.as_ref().map_or(Ok(true), |supplies| self.supply(supplies))?;
        let set = self.findings.config.route;
        let now = if brought { routed(self.around.home, set, *route)? } else { self.around.home.read()?.route };
        if !brought {
            self.conclusion.ungiven = now.is_none_or(|now| now != *route).then_some(Hardware::Gpu);
        }
        if !brought || now != Some(*route) {
            return turn(&mut self.around.console, now.unwrap_or_default(), SetupState::Kept, None);
        }
        let state = if set == Some(*route) { SetupState::Kept } else { SetupState::Set };
        turn(&mut self.around.console, *route, state, why.as_deref())
    }

    fn equip(&mut self, planned: ModelPlan<'a>) -> Result<(), Fault> {
        let ModelPlan { role, provision, remote } = planned;
        let remote = remote.as_ref();
        match provision {
            Provision::Kept(None) => self.present(role, None, SetupState::Kept),
            Provision::Kept(Some(folder)) => {
                let state = moved(self.around.home, &self.findings.config, remote)?;
                self.present(role, Some(&folder), state)
            }
            Provision::Unfit { folder, why } => {
                let package = folder.to_string_lossy().into_owned();
                self.around.console.tell(&chosen(role, Some(&package), SetupState::Failed, Some(&why)))?;
                self.conclusion.unfit.push(package);
                Ok(())
            }
            Provision::Offered(parcel) => self.furnish(role, &parcel, remote),
        }
    }

    fn furnish(&mut self, role: ModelRole, parcel: &Parcel<'a>, remote: Option<&RemoteRun>) -> Result<(), Fault> {
        let sent =
            if remote.is_some() { moved(self.around.home, &self.findings.config, remote)? } else { SetupState::Kept };
        if !self.bring(parcel, remote)? {
            if remote.is_none() && run_elsewhere(&self.findings.config).is_some() {
                self.conclusion.ungiven = self.around.answers.siting().hardware();
            }
            let kept = role.held(&self.findings.config).map(PathBuf::as_path);
            self.present(role, kept, SetupState::Kept)?;
            self.startable.retain(|one| one.package != parcel.name);
            return Ok(());
        }
        let state = if remote.is_some() { sent } else { moved(self.around.home, &self.findings.config, None)? };
        if self.findings.set(&parcel.place, role) {
            self.present(role, Some(&parcel.place), state)
        } else {
            self.exchange(role, &parcel.place, remote)
        }
    }

    fn exchange(&mut self, role: ModelRole, folder: &Path, remote: Option<&RemoteRun>) -> Result<(), Fault> {
        let home = self.around.home;
        if remote.is_some() {
            require_words(home, folder, role)?;
        } else {
            require_model(home, folder, role, Trust::Name)?;
        }
        if !exchange(home, &self.findings.config, role, folder)? {
            let now = home.read()?;
            return self.present(role, role.held(&now).map(PathBuf::as_path), SetupState::Kept);
        }
        self.unread |= role != ModelRole::Ranker;
        self.present(role, Some(folder), SetupState::Set)
    }

    fn present(&mut self, role: ModelRole, folder: Option<&Path>, state: SetupState) -> Result<(), Fault> {
        let shown = folder.map(|folder| self.findings.shown(folder));
        let worker = run_elsewhere(&self.around.home.read()?).map(|run| run.agent.address);
        let provided = folder.and_then(|folder| self.findings.packages.named(folder));
        let why = shown.as_ref().and(worker.as_ref()).map(|worker| started_there(provided, worker));
        self.around.console.tell(&chosen(role, shown.as_deref(), state, why.as_deref()))?;
        if let Some((package, held)) = shown.zip(folder) {
            self.startable.push(Startable { role, package, folder: held.to_owned(), worker });
        }
        Ok(())
    }

    fn bring(&mut self, parcel: &Parcel<'a>, remote: Option<&RemoteRun>) -> Result<bool, Fault> {
        let mut whole = true;
        for part in parcel.parts.iter().filter(|part| !part.here) {
            let entry = part.entry;
            let Hauled { state, took, why, .. } = self.conclusion.hauled(entry.name, &mut self.haul);
            let (package, publisher, page) = (entry.name, entry.publisher(), entry.page());
            let (bytes, elapsed_ms, why) = (arriving(load(entry, remote).as_ref()), took.map(millis), why.as_deref());
            let step = SetupStep::Download { package, publisher, page: &page, bytes, state, elapsed_ms, why };
            self.around.console.tell(&step)?;
            whole &= state != SetupState::Failed;
        }
        Ok(whole)
    }

    fn start(&mut self) -> Result<(), Fault> {
        let Surroundings { home, maker, console, asking, .. } = &mut *self.around;
        let local = self.startable.iter().any(|one| one.worker.is_none());
        let route = if local { brought(home)?.unwrap_or_default() } else { ModelRoute::Cpu };
        let fresh = self.fresh || self.findings.config.route != Some(route);
        let trial = ModelTrial { startable: &self.startable, route, fresh, clock: home.clock.as_ref() };
        console.mark(4, trial.title())?;
        if route == ModelRoute::TensorRt {
            let workshop = Workshop { home, routes: self.findings.directions.routes(), maker: *maker };
            self.conclusion.unbuilt = workshop.unbuilt(console, &self.startable)?;
        }
        let Proof { unstarted, slowed } = prove(&trial, console, &mut **asking)?;
        self.conclusion.unstarted = unstarted;
        self.conclusion.slowed = slowed.map(|runs| Slowed { set: route.word(), runs });
        Ok(())
    }
}
