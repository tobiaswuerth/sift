use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use sift_engine::call::{Call, MOST_PATIENCE, Syncing, Wait};
use sift_engine::changes;
use sift_engine::config::Origin;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{Reply, Synced};
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_model::package::Trust;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::models::{exchange, fitting, held};
use crate::named::{Offering, Parcel, fetched};
use crate::settle::{enter, shown};
use crate::setup::conclusion::Conclusion;
use crate::setup::console::Console;
use crate::setup::plan::{Agenda, Findings, Provision, unsynced};
use crate::setup::proving::{Asking, Startable, plan, prove};

const READING: &str = "Reading the words, which may take a while; stopping it loses nothing:";

pub struct Surroundings<'a> {
    pub home: &'a Home,
    pub invoked: &'a str,
    pub offering: Offering<'a>,
    pub console: Console<'a>,
    pub asking: Asking<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gait {
    Checking,
    Changing,
}

pub(crate) struct Walk<'a, 'b> {
    around: &'a mut Surroundings<'b>,
    findings: &'a Findings<'a>,
    accepted: BTreeSet<String>,
    gait: Gait,
    encoding: bool,
    startable: Vec<Startable>,
    conclusion: Conclusion<'a>,
}

fn refreshing(names: &[String]) -> Call {
    Call::Sync(Syncing { collections: names.to_vec(), wait: Wait::Words, patience: MOST_PATIENCE })
}

fn reported(reply: Reply) -> Result<Vec<Synced>, Fault> {
    let Reply::Synced(reports) = reply else {
        return Err(Fault::Failed(format!("the engine answered a sync with {reply:?}")));
    };
    Ok(reports)
}

const fn chosen<'s>(kind: Purpose, package: Option<&'s str>, state: SetupState, why: Option<&'s str>) -> SetupStep<'s> {
    match kind {
        Purpose::Embedding => SetupStep::Model { package, state, why },
        Purpose::Ranking => SetupStep::Ranker { package, state, why },
    }
}

impl<'a, 'b> Walk<'a, 'b> {
    pub(crate) fn begin(
        around: &'a mut Surroundings<'b>,
        findings: &'a Findings<'a>,
        accepted: BTreeSet<String>,
        gait: Gait,
    ) -> Self {
        Self {
            around,
            findings,
            accepted,
            gait,
            encoding: false,
            startable: Vec::new(),
            conclusion: Conclusion::default(),
        }
    }

    const fn done(&mut self, state: SetupState) -> SetupState {
        self.conclusion.planned |= self.checking();
        if self.checking() { SetupState::Wanted } else { state }
    }

    const fn checking(&self) -> bool {
        matches!(self.gait, Gait::Checking)
    }

    pub(crate) fn walk(mut self, agenda: Agenda<'a>) -> Result<bool, Fault> {
        let added: Vec<String> = agenda.folders.iter().map(|wanted| wanted.name.clone()).collect();
        self.collect(&agenda)?;
        self.direct(&agenda)?;
        self.equip(Purpose::Embedding, agenda.model)?;
        self.equip(Purpose::Ranking, agenda.ranker)?;
        self.sync(added)?;
        let console = &mut self.around.console;
        if matches!(self.gait, Gait::Checking) {
            plan(&self.startable, console)?;
            self.conclusion.planned |= !self.startable.is_empty();
        } else {
            let lacking = &self.conclusion.lacking;
            self.startable.retain(|one| lacking.iter().all(|entry| entry.name != one.package));
            self.conclusion.unstarted = prove(&self.startable, console, &mut *self.around.asking)?;
        }
        self.conclusion.conclude(self.around.invoked, &mut self.around.console)
    }

    fn collect(&mut self, agenda: &Agenda<'_>) -> Result<(), Fault> {
        for (name, origin) in &self.findings.config.collections {
            let source = shown(origin);
            self.around.console.tell(&SetupStep::Collection { name, source: &source, state: SetupState::Kept })?;
        }
        let home = self.around.home;
        if !self.checking() && !agenda.folders.is_empty() {
            changes::change(home, |config| {
                agenda.folders.iter().try_for_each(|wanted| enter(home, config, &wanted.name, wanted.folder.clone()))
            })?;
        }
        for wanted in &agenda.folders {
            let (source, state) = (wanted.folder.to_string_lossy(), self.done(SetupState::Added));
            self.around.console.tell(&SetupStep::Collection { name: &wanted.name, source: &source, state })?;
        }
        Ok(())
    }

    fn direct(&mut self, agenda: &Agenda<'_>) -> Result<(), Fault> {
        let Some(route) = agenda.route else {
            let route = self.findings.config.device.unwrap_or_default().written();
            return self.around.console.tell(&SetupStep::Route { route, state: SetupState::Kept });
        };
        if !self.checking() {
            changes::change(self.around.home, |config| {
                config.device = Some(route);
                Ok(())
            })?;
        }
        let state = self.done(SetupState::Set);
        self.around.console.tell(&SetupStep::Route { route: route.written(), state })
    }

    fn equip(&mut self, kind: Purpose, provision: Provision<'a>) -> Result<(), Fault> {
        let folder = match provision {
            Provision::Kept(folder) => return self.present(kind, folder.as_deref(), SetupState::Kept),
            Provision::Cleared => None,
            Provision::Folder(folder) => Some(folder),
            Provision::Unfit { folder, why } => {
                let package = folder.to_string_lossy().into_owned();
                self.around.console.tell(&chosen(kind, Some(&package), SetupState::Failed, Some(&why)))?;
                self.conclusion.unfit.push(package);
                return Ok(());
            }
            Provision::Offered(Parcel { place, here: true, .. }) => Some(place),
            Provision::Offered(Parcel { entry, place, .. }) => {
                let brought = self.bring(entry)?;
                let kept = held(&self.findings.config, kind);
                if !brought || self.findings.set(&place, kind) {
                    return self.present(kind, kept.map(PathBuf::as_path), SetupState::Kept);
                }
                Some(place)
            }
        };
        if !self.checking() {
            let home = self.around.home;
            let fitting = folder.clone().map(|folder| fitting(home, folder, kind, Trust::Name)).transpose()?;
            exchange(home, kind, fitting)?;
        }
        self.encoding |= kind == Purpose::Embedding && folder.is_some();
        let state = self.done(SetupState::Set);
        self.present(kind, folder.as_deref(), state)
    }

    fn present(&mut self, kind: Purpose, folder: Option<&Path>, state: SetupState) -> Result<(), Fault> {
        let shown = folder.map(|folder| self.findings.shown(folder));
        self.around.console.tell(&chosen(kind, shown.as_deref(), state, None))?;
        self.startable.extend(shown.map(|package| Startable { kind, package }));
        Ok(())
    }

    fn bring(&mut self, entry: &'a Provided) -> Result<bool, Fault> {
        let mut why = None;
        let state = if self.checking() {
            self.done(SetupState::Wanted)
        } else if self.accepted.contains(entry.licence) {
            why = fetched(self.around.home, entry, &mut self.around.offering).err().map(|fault| fault.to_string());
            if why.is_none() { SetupState::Brought } else { SetupState::Failed }
        } else {
            SetupState::Declined
        };
        if state != SetupState::Brought {
            self.conclusion.lacking.push(entry);
        }
        let (publisher, page) = (entry.publisher(), entry.page());
        let Provided { name: package, licence, .. } = *entry;
        let (bytes, why) = (entry.length(), why.as_deref());
        let step = SetupStep::Download { package, publisher, page: &page, bytes, licence, state, why };
        self.around.console.tell(&step)?;
        Ok(matches!(state, SetupState::Brought | SetupState::Wanted))
    }

    fn sync(&mut self, added: Vec<String>) -> Result<(), Fault> {
        let config = if self.checking() { self.findings.config.clone() } else { self.around.home.read()? };
        let mut names: BTreeSet<String> = added.into_iter().chain(unsynced(self.around.home, &config)).collect();
        if self.encoding {
            let folders = config.collections.iter().filter(|(_, origin)| matches!(origin, Origin::Folder(_)));
            names.extend(folders.map(|(name, _)| name.clone()));
        }
        let names: Vec<String> = names.into_iter().collect();
        if names.is_empty() {
            return Ok(());
        }
        if self.around.console.attended && !self.checking() {
            self.around.console.say(&format!("\n{READING} {}", names.join(", ")))?;
        }
        let synced =
            if self.checking() { Ok(Vec::new()) } else { (self.around.asking)(&refreshing(&names)).and_then(reported) };
        let reports = synced.as_deref().unwrap_or_default();
        let faults = reports.iter().find_map(|report| report.fault.clone());
        let why = synced.as_ref().err().map(ToString::to_string).or(faults);
        let state = if why.is_some() { SetupState::Failed } else { self.done(SetupState::Done) };
        self.around.console.tell(&SetupStep::Sync {
            collections: &names,
            added: reports.iter().fold(0, |sum, report| report.added.saturating_add(sum)),
            failures: reports.iter().fold(0, |sum, report| report.failures.saturating_add(sum)),
            state,
            why: why.as_deref(),
        })?;
        self.conclusion.unsynced = why.is_some();
        Ok(())
    }
}
