use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sift_engine::call::{Call, MOST_PATIENCE, Syncing, Wait};
use sift_engine::changes;
use sift_engine::config::{Config, Origin};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{Reply, Synced};
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_model::package::Trust;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::models::{exchange, fitting, held};
use crate::named::{Parcel, fetched};
use crate::settle::{kept, shown};
use crate::setup::answers::NamedFolder;
use crate::setup::conclusion::{Conclusion, Slowed};
use crate::setup::directions::Course;
use crate::setup::plan::{Agenda, Findings, Provision, unsynced};
use crate::setup::proving::{Proof, Startable, plan, prove};
use crate::setup::steering::Steering;
use crate::setup::surroundings::{Gait, Surroundings};
use crate::vacancy::Vacancy;

const READING: &str = "Reading the words, which may take a while; stopping it loses nothing:";

pub(crate) struct Walk<'a, 'b> {
    around: &'a mut Surroundings<'b>,
    findings: &'a Findings<'a>,
    accepted: BTreeSet<String>,
    gait: Gait,
    encoding: bool,
    cut_off: bool,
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

fn newcomer(config: &mut Config, vacancy: &Vacancy<'_>, wanted: &NamedFolder) -> Result<Option<String>, Fault> {
    if kept(config, &wanted.name, &wanted.folder)? {
        return Ok(None);
    }
    vacancy.enter(config, &wanted.name, Origin::Folder(wanted.folder.clone()))?;
    Ok(Some(wanted.name.clone()))
}

fn entered(home: &Home, folders: &[NamedFolder]) -> Result<Vec<String>, Fault> {
    if folders.is_empty() {
        return Ok(Vec::new());
    }
    let origins = folders.iter().map(|wanted| (wanted.name.clone(), Origin::Folder(wanted.folder.clone())));
    let origins: BTreeMap<String, Origin> = origins.collect();
    let vacancy = Vacancy::sought(home, &origins)?;
    changes::change(home, |config| {
        let entered = folders.iter().map(|wanted| newcomer(config, &vacancy, wanted));
        entered.filter_map(Result::transpose).collect()
    })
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
            cut_off: false,
            startable: Vec::new(),
            conclusion: Conclusion::default(),
        }
    }

    pub(crate) fn walk(mut self, agenda: Agenda<'a>) -> Result<bool, Fault> {
        let added: Vec<String> = agenda.folders.iter().map(|wanted| wanted.name.clone()).collect();
        self.collect(&agenda)?;
        self.steer(agenda.course)?;
        self.equip(Purpose::Embedding, agenda.model)?;
        self.equip(Purpose::Ranking, agenda.ranker)?;
        self.sync(added)?;
        let console = &mut self.around.console;
        if self.gait.checking() {
            plan(&self.startable, console)?;
            self.conclusion.planned |= !self.startable.is_empty();
        } else if !self.cut_off {
            let lacking = &self.conclusion.lacking;
            self.startable.retain(|one| lacking.iter().all(|entry| entry.name != one.package));
            let Proof { unstarted, slowed } = prove(&self.startable, console, &mut *self.around.asking)?;
            let set = self.around.home.read()?.route.unwrap_or_default().word();
            self.conclusion.unstarted = unstarted;
            self.conclusion.slowed = slowed.map(|runs| Slowed { set, runs });
        }
        self.conclusion.conclude(&mut self.around.console)
    }

    fn steer(&mut self, course: Course<'a>) -> Result<(), Fault> {
        let set = self.findings.config.route;
        let Self { around, accepted, gait, conclusion, .. } = self;
        Steering { around, accepted, set, gait: *gait, conclusion }.steer(course)
    }

    fn collect(&mut self, agenda: &Agenda<'_>) -> Result<(), Fault> {
        for (name, origin) in &self.findings.config.collections {
            let source = shown(origin);
            self.around.console.tell(&SetupStep::Collection { name, source: &source, state: SetupState::Kept })?;
        }
        let entered = if self.gait.checking() { Vec::new() } else { entered(self.around.home, &agenda.folders)? };
        for wanted in &agenda.folders {
            let source = wanted.folder.to_string_lossy();
            let state = if self.gait.checking() || entered.contains(&wanted.name) {
                self.conclusion.done(self.gait, SetupState::Added)
            } else {
                SetupState::Kept
            };
            self.around.console.tell(&SetupStep::Collection { name: &wanted.name, source: &source, state })?;
        }
        Ok(())
    }

    fn equip(&mut self, kind: Purpose, provision: Provision<'a>) -> Result<(), Fault> {
        let folder = match provision {
            Provision::Kept(folder) => return self.present(kind, folder.as_deref(), SetupState::Kept),
            Provision::Open(entry) => {
                self.conclusion.lacking.push(entry);
                return self.present(kind, None, SetupState::Kept);
            }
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
        self.exchange(kind, folder.as_deref())
    }

    fn exchange(&mut self, kind: Purpose, folder: Option<&Path>) -> Result<(), Fault> {
        if !self.gait.checking() {
            let home = self.around.home;
            let fitting = folder.map(|folder| fitting(home, folder.to_path_buf(), kind, Trust::Name)).transpose()?;
            exchange(home, kind, fitting)?;
        }
        self.encoding |= kind == Purpose::Embedding && folder.is_some();
        let state = self.conclusion.done(self.gait, SetupState::Set);
        self.present(kind, folder, state)
    }

    fn present(&mut self, kind: Purpose, folder: Option<&Path>, state: SetupState) -> Result<(), Fault> {
        let shown = folder.map(|folder| self.findings.shown(folder));
        self.around.console.tell(&chosen(kind, shown.as_deref(), state, None))?;
        self.startable.extend(shown.map(|package| Startable { kind, package }));
        Ok(())
    }

    fn bring(&mut self, entry: &'a Provided) -> Result<bool, Fault> {
        let mut why = None;
        let state = if self.gait.checking() {
            self.conclusion.done(self.gait, SetupState::Wanted)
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
        let config = if self.gait.checking() { self.findings.config.clone() } else { self.around.home.read()? };
        let mut names: BTreeSet<String> = added.into_iter().chain(unsynced(self.around.home, &config)).collect();
        if self.encoding {
            let folders = config.collections.iter().filter(|(_, origin)| matches!(origin, Origin::Folder(_)));
            names.extend(folders.map(|(name, _)| name.clone()));
        }
        let names: Vec<String> = names.into_iter().collect();
        if names.is_empty() {
            return Ok(());
        }
        if self.around.console.attended && !self.gait.checking() {
            self.around.console.say(&format!("\n{READING} {}", names.join(", ")))?;
        }
        let synced = if self.gait.checking() {
            Ok(Vec::new())
        } else {
            (self.around.asking)(&refreshing(&names)).and_then(reported)
        };
        let reports = synced.as_deref().unwrap_or_default();
        let faults = reports.iter().find_map(|report| report.fault.clone());
        let why = synced.as_ref().err().map(ToString::to_string).or(faults);
        let state = if why.is_some() { SetupState::Failed } else { self.conclusion.done(self.gait, SetupState::Done) };
        self.around.console.tell(&SetupStep::Sync {
            collections: &names,
            added: reports.iter().fold(0, |sum, report| report.added.saturating_add(sum)),
            failures: reports.iter().fold(0, |sum, report| report.failures.saturating_add(sum)),
            state,
            why: why.as_deref(),
        })?;
        self.conclusion.unsynced = why.is_some();
        self.cut_off = synced.is_err() || reports.iter().any(Synced::stopped);
        Ok(())
    }
}
