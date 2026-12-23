use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use sift_engine::changes;
use sift_engine::fault::Fault;
use sift_fetch::unfetched::Unfetched;
use sift_model::libraries::ModelRoute;
use sift_serve::wire::setup::{LicenceShown, SetupState, SetupStep};

use crate::named::{supplied, tidy};
use crate::setup::conclusion::Conclusion;
use crate::setup::consents::Consent;
use crate::setup::directions::{Course, Supplies};
use crate::setup::surroundings::{Gait, Surroundings};

pub(crate) struct Steering<'w, 'a, 'b> {
    pub(crate) around: &'w mut Surroundings<'b>,
    pub(crate) accepted: &'w BTreeSet<String>,
    pub(crate) set: Option<ModelRoute>,
    pub(crate) gait: Gait,
    pub(crate) conclusion: &'w mut Conclusion<'a>,
}

fn calling(invoked: &str, supplies: &Supplies<'_>) -> String {
    let names: BTreeSet<&str> = supplies.libraries.wheels.iter().map(|wheel| wheel.terms.name).collect();
    let accepting: Vec<String> = names.into_iter().map(|name| format!("--accept {name}")).collect();
    format!("`{invoked} setup --route {} {}`", supplies.route().word(), accepting.join(" "))
}

impl<'a> Steering<'_, 'a, '_> {
    pub(crate) fn steer(&mut self, course: Course<'a>) -> Result<(), Fault> {
        match course {
            Course::Kept { route, why } => self.tell(route, SetupState::Kept, why.as_deref()),
            Course::Set { route, why } => self.set(route, why.as_deref()),
            Course::Supplied(supplies) => {
                self.account(&supplies, SetupState::Kept, None)?;
                self.set(supplies.route(), None)
            }
            Course::Owed(supplies) => self.supply(supplies),
            Course::Open(supplies) => {
                let why = format!("no route was chosen, and this machine offers {}", supplies.route().word());
                self.conclusion.route = Some(supplies);
                self.tell(ModelRoute::Cpu, SetupState::Kept, Some(&why))
            }
        }
    }

    fn tell(&mut self, route: ModelRoute, state: SetupState, why: Option<&str>) -> Result<(), Fault> {
        self.around.console.tell(&SetupStep::Route { route: route.word(), state, why })
    }

    fn account(&mut self, supplies: &Supplies<'_>, state: SetupState, why: Option<&str>) -> Result<(), Fault> {
        let consents = Consent::to_libraries(supplies.libraries);
        let licences: Vec<LicenceShown<'_>> = consents.iter().map(Consent::shown).collect();
        let (route, bytes, disk) = (supplies.route().word(), supplies.bytes(), supplies.disk());
        self.around.console.tell(&SetupStep::Libraries { route, bytes, disk, licences: &licences, state, why })
    }

    fn set(&mut self, route: ModelRoute, why: Option<&str>) -> Result<(), Fault> {
        if self.set == Some(route) {
            return self.tell(route, SetupState::Kept, why);
        }
        if !self.gait.checking() {
            changes::change(self.around.home, |config| {
                config.route = Some(route);
                Ok(())
            })?;
        }
        let state = self.conclusion.done(self.gait, SetupState::Set);
        self.tell(route, state, why)
    }

    fn supply(&mut self, supplies: Supplies<'a>) -> Result<(), Fault> {
        if self.gait.checking() {
            let state = self.conclusion.done(self.gait, SetupState::Wanted);
            self.account(&supplies, state, None)?;
            return self.set(supplies.route(), None);
        }
        let consents = Consent::to_libraries(supplies.libraries);
        if consents.iter().any(|consent| !self.accepted.contains(consent.name)) {
            let call = calling(self.around.console.invoked, &supplies);
            let why = format!("not every licence of these libraries is accepted in this home: {call} accepts them");
            self.account(&supplies, SetupState::Declined, Some(&why))?;
            return if self.set.is_none() { self.set(ModelRoute::Cpu, None) } else { self.owe(supplies) };
        }
        self.record(&consents)?;
        match self.bring(&supplies) {
            Ok(folder) => {
                let left = tidy(self.around.home, supplies.route(), &folder, self.around.offering.libraries).err();
                let left = left.map(|fault| format!("an older folder of libraries could not be erased: {fault}"));
                self.account(&supplies, SetupState::Brought, left.as_deref())?;
                self.set(supplies.route(), None)
            }
            Err(fault) => {
                self.account(&supplies, SetupState::Failed, Some(&fault.to_string()))?;
                self.owe(supplies)
            }
        }
    }

    fn owe(&mut self, supplies: Supplies<'a>) -> Result<(), Fault> {
        self.conclusion.route = Some(supplies);
        self.tell(self.set.unwrap_or_default(), SetupState::Kept, None)
    }

    fn record(&self, consents: &[Consent<'_>]) -> Result<(), Fault> {
        let marks = consents.iter().filter_map(|consent| Some((consent.name.to_owned(), consent.mark?.to_owned())));
        let marks: BTreeMap<String, String> = marks.collect();
        changes::change(self.around.home, |config| {
            config.licences.extend(marks);
            Ok(())
        })
    }

    fn bring(&mut self, supplies: &Supplies<'_>) -> Result<PathBuf, Unfetched> {
        supplied(self.around.home, supplies.route(), &supplies.needed, &mut self.around.offering)
    }
}
