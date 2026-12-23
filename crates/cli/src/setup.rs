mod console;
mod directions;
mod surroundings;
mod consents;
mod conclusion;
mod answers;
mod plan;
mod proving;
mod questions;
mod steering;
mod steps;

use std::collections::BTreeSet;

use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_model::package::Trust;

use crate::arguments::SetupArguments;
use crate::named::Packages;
use crate::setup::answers::{Answers, ROUTE_OWED};
use crate::setup::consents::{Downloads, accepted, show};
pub use crate::setup::console::Console;
pub use crate::setup::directions::GpuProbe;
use crate::setup::plan::{Agenda, Findings};
use crate::setup::questions::ask_all;
use crate::setup::steps::Walk;
use crate::setup::surroundings::Gait;
pub use crate::setup::surroundings::{Asking, Surroundings};

const UNATTENDED: &str = "nobody is here to ask, and nothing was changed";

fn unasked(owed: &[&str]) -> Fault {
    let without = match owed {
        [ROUTE_OWED] => "",
        _ if owed.contains(&ROUTE_OWED) => " (each may be `none` but the route)",
        _ => " (each may be `none`)",
    };
    Fault::Refused(format!("{UNATTENDED}: give {}{without}, or --defaults", owed.join(", ")))
}

fn answered(
    around: &mut Surroundings<'_>,
    flags: &SetupArguments,
    findings: &Findings<'_>,
    accepted: &BTreeSet<String>,
) -> Result<Answers, Fault> {
    let given = Answers::given(flags)?;
    let changing = !findings.fresh && given != Answers::default();
    if flags.defaults || changing {
        let usual = if flags.defaults { findings.usual(accepted)? } else { Answers::default() };
        return Ok(given.or(usual));
    }
    if around.console.attended {
        return ask_all(&mut around.console, findings, given);
    }
    if !findings.fresh {
        return Ok(given);
    }
    let missing = given.missing(&findings.directions.routes().offered);
    if missing.is_empty() {
        return Ok(given);
    }
    Err(unasked(&missing))
}

fn settle_licences(
    around: &mut Surroundings<'_>,
    flags: &SetupArguments,
    plan: &Agenda<'_>,
    accepted: &mut BTreeSet<String>,
) -> Result<(), Fault> {
    let downloads = plan.downloads();
    if flags.defaults || flags.caution.check {
        return Ok(());
    }
    if around.console.attended {
        return downloads.ask(around, accepted);
    }
    let Downloads { packages, supplies } = downloads;
    let asked = |entry: &Provided| match entry.kind {
        Purpose::Embedding => flags.model.is_some(),
        Purpose::Ranking => flags.ranker.is_some(),
    };
    let packages = packages.into_iter().filter(|entry| asked(entry) && !accepted.contains(entry.licence));
    let packages: Vec<&Provided> = packages.collect();
    let supplies = supplies.filter(|_| flags.route.is_some());
    let wheels = supplies.iter().flat_map(|supplies| supplies.libraries.wheels);
    let owed: BTreeSet<&str> = wheels.map(|wheel| wheel.terms.name).filter(|name| !accepted.contains(*name)).collect();
    let route = supplies.iter().filter(|_| !owed.is_empty());
    let route = route.map(|owing| format!("the libraries of `{}`", owing.route().word()));
    let names: Vec<String> = route.chain(packages.iter().map(|entry| format!("`{}`", entry.name))).collect();
    if names.is_empty() {
        return Ok(());
    }
    let licences: BTreeSet<&str> = packages.iter().map(|entry| entry.licence).chain(owed).collect();
    let licences: Vec<String> = licences.into_iter().map(|licence| format!("--accept {licence}")).collect();
    let (names, licences) = (names.join(", "), licences.join(" "));
    Err(Fault::Refused(format!("{UNATTENDED}: to download {names} the licence must be accepted: give {licences}")))
}

pub fn setup(around: &mut Surroundings<'_>, flags: &SetupArguments) -> Result<bool, Fault> {
    if let Some(name) = &flags.show_licence {
        return show(around, name).map(|()| true);
    }
    let trust = if flags.caution.verify { Trust::Contents } else { Trust::Name };
    let packages = Packages { home: around.home, entries: around.offering.entries, trust };
    let findings = Findings::begin(packages, around.offering.libraries, around.probe)?;
    let mut accepted = accepted(&around.offering, &flags.accept, &findings.config.licences)?;
    let plan = findings.plan(answered(around, flags, &findings, &accepted)?)?;
    settle_licences(around, flags, &plan, &mut accepted)?;
    let gait = if flags.caution.check { Gait::Checking } else { Gait::Changing };
    Walk::begin(around, &findings, accepted, gait).walk(plan)
}
