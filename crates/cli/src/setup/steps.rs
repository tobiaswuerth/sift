use std::path::{Path, PathBuf};

use sift_core::time::millis;
use sift_engine::changes;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, NOTE};
use sift_model::formula::Purpose;
use sift_model::gpu::gigabytes;
use sift_model::libraries::ModelRoute;
use sift_model::offered::Provided;
use sift_model::package::Trust;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::arguments::Hardware;
use crate::models::{RemoteRun, called, exchange, fitting, held, run_elsewhere};
use crate::named::{Deliveries, Parcel, tidy};
use crate::setup::conclusion::{Conclusion, Hauled, Onward, SetupSummary, Slowed};
use crate::setup::console::Console;
use crate::setup::directions::{Course, Supplies};
use crate::setup::moving::{Move, runs_on, started_there};
use crate::setup::plan::{Agenda, Findings, ModelPlan, Provision, arriving, load, unsynced};
use crate::setup::proving::{ModelTrial, Proof, Startable, plan, prove};
use crate::setup::surroundings::{Gait, Surroundings};

pub(crate) struct Walk<'a, 'b> {
    around: &'a mut Surroundings<'b>,
    findings: &'a Findings<'a>,
    gait: Gait,
    haul: Deliveries,
    encoding: bool,
    fresh: bool,
    startable: Vec<Startable>,
    conclusion: Conclusion,
}

const fn chosen<'s>(kind: Purpose, package: Option<&'s str>, state: SetupState, why: Option<&'s str>) -> SetupStep<'s> {
    match kind {
        Purpose::Embedding => SetupStep::Model { package, state, why },
        Purpose::Ranking => SetupStep::Ranker { package, state, why },
    }
}

fn note(usual: &Home, folder: &Path) -> Result<(), Fault> {
    if usual.folder == folder { usual.remove(NOTE) } else { usual.put(NOTE, folder.to_string_lossy().as_bytes()) }
}

fn announce(console: &mut Console<'_>, agenda: &Agenda<'_>, gait: Gait) -> Result<(), Fault> {
    let (awaited, demand) = (agenda.awaited(), agenda.demand());
    if awaited.is_empty() {
        return console.mark(3, "Nothing to download");
    }
    if gait.checking() {
        return console.mark(3, &format!("What is still to come: {demand}\n  {}", awaited.join(", ")));
    }
    console.mark(3, &format!("Downloading {}", gigabytes(demand.bytes)))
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

fn settle(around: &mut Surroundings<'_>, gait: Gait, conclusion: &mut Conclusion) -> Result<(), Fault> {
    let state = match &around.answers.dwelling().noted_in {
        None => SetupState::Kept,
        Some(_) if gait.checking() => conclusion.done(gait, SetupState::Wanted),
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
    pub(crate) fn begin(
        around: &'a mut Surroundings<'b>,
        findings: &'a Findings<'a>,
        gait: Gait,
        conclusion: Conclusion,
    ) -> Self {
        let (haul, startable) = (Deliveries::new(), Vec::new());
        Self { around, findings, gait, haul, encoding: false, fresh: false, startable, conclusion }
    }

    pub(crate) fn walk(mut self, agenda: Agenda<'a>) -> Result<bool, Fault> {
        settle(self.around, self.gait, &mut self.conclusion)?;
        announce(&mut self.around.console, &agenda, self.gait)?;
        if !self.gait.checking() {
            self.haul = agenda.hauled(self.around.home, &mut self.around.offering);
        }
        self.fresh = !self.haul.is_empty();
        if let Some(runtime) = &agenda.runtime {
            self.supply(runtime)?;
        }
        if let Some(course) = &agenda.course {
            self.steer(course)?;
        }
        self.equip(Purpose::Embedding, agenda.model)?;
        self.equip(Purpose::Ranking, agenda.ranker)?;
        self.start()?;
        let config = if self.gait.checking() { self.findings.config.clone() } else { self.around.home.read()? };
        self.conclusion.onward = if config.collections.is_empty() {
            Onward::Adding
        } else if self.encoding || unsynced(self.around.home, &config) {
            Onward::Syncing
        } else {
            Onward::Nothing
        };
        let settled = SetupSummary {
            folder: &self.around.home.folder,
            runs_on: runs_on(&self.startable, config.route.unwrap_or_default()),
            models: self.startable.iter().map(|one| one.package.as_str()).collect(),
        };
        self.conclusion.conclude(&mut self.around.console, &settled)
    }

    fn supply(&mut self, supplies: &Supplies<'_>) -> Result<bool, Fault> {
        let kept = Hauled { state: SetupState::Kept, folder: None, took: None, why: None };
        let Hauled { state, folder, took, mut why } =
            if supplies.here { kept } else { self.conclusion.hauled(&supplies.named(), &mut self.haul) };
        if matches!(state, SetupState::Kept | SetupState::Brought) && !self.gait.checking() {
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
        let now = if self.gait.checking() {
            set
        } else if brought {
            routed(self.around.home, set, *route)?
        } else {
            self.around.home.read()?.route
        };
        if !brought {
            self.conclusion.ungiven = now.is_none_or(|now| now != *route).then_some(Hardware::Gpu);
        }
        if !brought || (now != Some(*route) && !self.gait.checking()) {
            return turn(&mut self.around.console, now.unwrap_or_default(), SetupState::Kept, None);
        }
        if set == Some(*route) {
            return turn(&mut self.around.console, *route, SetupState::Kept, why.as_deref());
        }
        let state = self.conclusion.done(self.gait, SetupState::Set);
        turn(&mut self.around.console, *route, state, why.as_deref())
    }

    fn equip(&mut self, kind: Purpose, planned: ModelPlan<'a>) -> Result<(), Fault> {
        let ModelPlan { provision, remote } = planned;
        let remote = remote.as_ref();
        match provision {
            Provision::Kept(None) => self.present(kind, None, SetupState::Kept),
            Provision::Kept(Some(folder)) => {
                let state = Move { home: self.around.home, was: &self.findings.config, gait: self.gait }.to(
                    kind,
                    remote,
                    &mut self.conclusion,
                )?;
                self.present(kind, Some(&folder), state)
            }
            Provision::Unfit { folder, why } => {
                let package = folder.to_string_lossy().into_owned();
                self.around.console.tell(&chosen(kind, Some(&package), SetupState::Failed, Some(&why)))?;
                self.conclusion.unfit.push(package);
                Ok(())
            }
            Provision::Offered(parcel) => self.furnish(kind, parcel, remote),
        }
    }

    fn furnish(&mut self, kind: Purpose, parcel: Parcel<'a>, remote: Option<&RemoteRun>) -> Result<(), Fault> {
        let Parcel { entry, place, here } = parcel;
        let sent = if remote.is_some() {
            Move { home: self.around.home, was: &self.findings.config, gait: self.gait }.to(
                kind,
                remote,
                &mut self.conclusion,
            )?
        } else {
            SetupState::Kept
        };
        if !here && !self.bring(entry, remote)? {
            if remote.is_none() && run_elsewhere(&self.findings.config, kind).is_some() {
                self.conclusion.ungiven = self.around.answers.siting().hardware();
            }
            let kept = held(&self.findings.config, kind).map(PathBuf::as_path);
            return self.present(kind, kept, SetupState::Kept);
        }
        let state = if remote.is_some() {
            sent
        } else {
            Move { home: self.around.home, was: &self.findings.config, gait: self.gait }.to(
                kind,
                None,
                &mut self.conclusion,
            )?
        };
        if self.findings.set(&place, kind) {
            self.present(kind, Some(&place), state)
        } else {
            self.exchange(kind, &place, remote)
        }
    }

    fn exchange(&mut self, kind: Purpose, folder: &Path, remote: Option<&RemoteRun>) -> Result<(), Fault> {
        if !self.gait.checking() {
            let (home, place) = (self.around.home, folder.to_path_buf());
            let fitting =
                if remote.is_some() { called(home, place, kind)? } else { fitting(home, place, kind, Trust::Name)? };
            if !exchange(home, &self.findings.config, kind, fitting)? {
                let now = home.read()?;
                return self.present(kind, held(&now, kind).map(PathBuf::as_path), SetupState::Kept);
            }
        }
        self.encoding |= kind == Purpose::Embedding;
        let state = self.conclusion.done(self.gait, SetupState::Set);
        self.present(kind, Some(folder), state)
    }

    fn present(&mut self, kind: Purpose, folder: Option<&Path>, state: SetupState) -> Result<(), Fault> {
        let shown = folder.map(|folder| self.findings.shown(folder));
        let remote = if self.gait.checking() {
            self.around.answers.siting().remote(kind).cloned()
        } else {
            run_elsewhere(&self.around.home.read()?, kind)
        };
        let worker = remote.map(|run| run.worker.address);
        let why = shown
            .as_ref()
            .zip(worker.as_ref())
            .map(|(package, worker)| started_there(self.findings.packages.entries, package, worker));
        self.around.console.tell(&chosen(kind, shown.as_deref(), state, why.as_deref()))?;
        self.startable.extend(shown.map(|package| Startable { kind, package, worker }));
        Ok(())
    }

    fn bring(&mut self, entry: &'a Provided, remote: Option<&RemoteRun>) -> Result<bool, Fault> {
        let Hauled { state, took, why, .. } = self.conclusion.hauled(entry.name, &mut self.haul);
        let (package, publisher, page) = (entry.name, entry.publisher(), entry.page());
        let (bytes, elapsed_ms, why) = (arriving(load(entry, remote).as_ref()), took.map(millis), why.as_deref());
        let step = SetupStep::Download { package, publisher, page: &page, bytes, state, elapsed_ms, why };
        self.around.console.tell(&step)?;
        Ok(state != SetupState::Failed)
    }

    fn start(&mut self) -> Result<(), Fault> {
        let console = &mut self.around.console;
        if self.gait.checking() {
            self.conclusion.planned |= !self.startable.is_empty();
            return plan(&self.startable, console);
        }
        let lacking = &self.conclusion.lacking;
        self.startable.retain(|one| !lacking.contains(&one.package));
        let local = self.startable.iter().any(|one| one.worker.is_none());
        let route = if local { self.around.home.read()?.route.unwrap_or_default() } else { ModelRoute::Cpu };
        let clock = self.around.home.clock.as_ref();
        let fresh = self.fresh || self.findings.config.route != Some(route);
        let trial = ModelTrial { startable: &self.startable, route, fresh, clock };
        let Proof { unstarted, slowed } = prove(&trial, console, &mut *self.around.asking)?;
        self.conclusion.unstarted = unstarted;
        self.conclusion.slowed = slowed.map(|runs| Slowed { set: route.word(), runs });
        Ok(())
    }
}
