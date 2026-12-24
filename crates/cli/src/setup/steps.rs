use std::path::{Path, PathBuf};

use sift_engine::changes;
use sift_engine::fault::Fault;
use sift_engine::home::{Home, NOTE};
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::offered::Provided;
use sift_model::package::Trust;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::models::{exchange, fitting, held};
use crate::named::{Parcel, fetched, supplied, tidy};
use crate::setup::conclusion::{Conclusion, Onward, Slowed};
use crate::setup::console::Console;
use crate::setup::directions::{Course, Supplies};
use crate::setup::plan::{Agenda, Findings, Provision, unsynced};
use crate::setup::proving::{Proof, Startable, plan, prove};
use crate::setup::surroundings::{Gait, Surroundings};

pub(crate) struct Walk<'a, 'b> {
    around: &'a mut Surroundings<'b>,
    findings: &'a Findings<'a>,
    gait: Gait,
    encoding: bool,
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

fn announce(console: &mut Console<'_>, agenda: &Agenda<'_>) -> Result<(), Fault> {
    if !console.attended {
        return Ok(());
    }
    let awaited = agenda.awaited();
    let named = if awaited.is_empty() { "all of it is here".to_owned() } else { awaited.join(", ") };
    console.title(3, "What is still to come")?;
    console.say(&format!("  {}: {named}", agenda.demand()))
}

fn turn(console: &mut Console<'_>, route: ModelRoute, state: SetupState, why: Option<&str>) -> Result<(), Fault> {
    console.tell(&SetupStep::Route { route: route.word(), state, why })
}

impl<'a, 'b> Walk<'a, 'b> {
    pub(crate) fn begin(around: &'a mut Surroundings<'b>, findings: &'a Findings<'a>, gait: Gait) -> Self {
        let (encoding, startable, conclusion) = (false, Vec::new(), Conclusion::default());
        Self { around, findings, gait, encoding, startable, conclusion }
    }

    pub(crate) fn walk(mut self, agenda: Agenda<'a>) -> Result<bool, Fault> {
        self.settle()?;
        announce(&mut self.around.console, &agenda)?;
        if let Some(runtime) = &agenda.runtime {
            self.supply(runtime)?;
        }
        self.steer(&agenda.course)?;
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
        self.conclusion.conclude(&mut self.around.console)
    }

    fn settle(&mut self) -> Result<(), Fault> {
        let state = match &self.around.dwelling.noted_in {
            None => SetupState::Kept,
            Some(_) if self.gait.checking() => self.conclusion.done(self.gait, SetupState::Wanted),
            Some(usual) => {
                changes::change(self.around.home, |_config| Ok(()))?;
                note(&(self.around.housing)(usual), &self.around.home.folder)?;
                SetupState::Set
            }
        };
        let folder = self.around.home.folder.to_string_lossy();
        self.around.console.tell(&SetupStep::Home { folder: &folder, state })
    }

    fn supply(&mut self, supplies: &Supplies<'_>) -> Result<bool, Fault> {
        let mut why = None;
        let state = if supplies.here {
            SetupState::Kept
        } else if self.gait.checking() {
            self.conclusion.done(self.gait, SetupState::Wanted)
        } else {
            match supplied(self.around.home, supplies.route(), &supplies.needed, &mut self.around.offering) {
                Ok(folder) => {
                    let left = tidy(self.around.home, supplies.route(), &folder, self.around.offering.libraries).err();
                    why = left.map(|fault| format!("an older folder of libraries could not be erased: {fault}"));
                    SetupState::Brought
                }
                Err(fault) => {
                    why = Some(fault.to_string());
                    SetupState::Failed
                }
            }
        };
        if matches!(state, SetupState::Failed | SetupState::Wanted) {
            self.conclusion.lacking.push(supplies.named());
        }
        let (route, bytes, disk) = (supplies.route().word(), supplies.bytes(), supplies.disk());
        self.around.console.tell(&SetupStep::Libraries { route, bytes, disk, state, why: why.as_deref() })?;
        Ok(state != SetupState::Failed)
    }

    fn steer(&mut self, course: &Course<'_>) -> Result<(), Fault> {
        let Course { route, supplies, why } = course;
        let brought = supplies.as_ref().map_or(Ok(true), |supplies| self.supply(supplies))?;
        let set = self.findings.config.route;
        if !brought {
            self.conclusion.routeless = set.is_none_or(|set| set != *route);
            return turn(&mut self.around.console, set.unwrap_or_default(), SetupState::Kept, None);
        }
        if set == Some(*route) {
            return turn(&mut self.around.console, *route, SetupState::Kept, why.as_deref());
        }
        if !self.gait.checking() {
            changes::change(self.around.home, |config| {
                config.route = Some(*route);
                Ok(())
            })?;
        }
        let state = self.conclusion.done(self.gait, SetupState::Set);
        turn(&mut self.around.console, *route, state, why.as_deref())
    }

    fn equip(&mut self, kind: Purpose, provision: Provision<'a>) -> Result<(), Fault> {
        match provision {
            Provision::Kept(folder) => self.present(kind, folder.as_deref(), SetupState::Kept),
            Provision::Unfit { folder, why } => {
                let package = folder.to_string_lossy().into_owned();
                self.around.console.tell(&chosen(kind, Some(&package), SetupState::Failed, Some(&why)))?;
                self.conclusion.unfit.push(package);
                Ok(())
            }
            Provision::Offered(Parcel { entry, place, here }) => {
                let brought = here || self.bring(entry)?;
                if !brought || self.findings.set(&place, kind) {
                    let kept = held(&self.findings.config, kind).map(PathBuf::as_path);
                    return self.present(kind, kept, SetupState::Kept);
                }
                self.exchange(kind, &place)
            }
        }
    }

    fn exchange(&mut self, kind: Purpose, folder: &Path) -> Result<(), Fault> {
        if !self.gait.checking() {
            let home = self.around.home;
            exchange(home, kind, Some(fitting(home, folder.to_path_buf(), kind, Trust::Name)?))?;
        }
        self.encoding |= kind == Purpose::Embedding;
        let state = self.conclusion.done(self.gait, SetupState::Set);
        self.present(kind, Some(folder), state)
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
        } else {
            why = fetched(self.around.home, entry, &mut self.around.offering).err().map(|fault| fault.to_string());
            if why.is_none() { SetupState::Brought } else { SetupState::Failed }
        };
        if state != SetupState::Brought {
            self.conclusion.lacking.push(entry.name.to_owned());
        }
        let (package, publisher, page) = (entry.name, entry.publisher(), entry.page());
        let (bytes, why) = (entry.length(), why.as_deref());
        self.around.console.tell(&SetupStep::Download { package, publisher, page: &page, bytes, state, why })?;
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
        let Proof { unstarted, slowed } = prove(&self.startable, console, &mut *self.around.asking)?;
        let set = self.around.home.read()?.route.unwrap_or_default().word();
        self.conclusion.unstarted = unstarted;
        self.conclusion.slowed = slowed.map(|runs| Slowed { set, runs });
        Ok(())
    }
}
