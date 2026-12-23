mod console;
mod conclusion;
mod answers;
mod plan;
mod proving;
mod questions;
mod steps;

use std::collections::BTreeSet;

use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_model::package::Trust;

use crate::arguments::SetupArguments;
use crate::named::Packages;
use crate::setup::answers::Answers;
pub use crate::setup::console::Console;
use crate::setup::plan::{Agenda, Findings};
pub use crate::setup::proving::Asking;
use crate::setup::questions::{ask_all, ask_licences};
pub use crate::setup::steps::Surroundings;
use crate::setup::steps::{Gait, Walk};

const UNATTENDED: &str = "nobody is here to ask, and nothing was changed";

fn answered(around: &mut Surroundings<'_>, flags: &SetupArguments, findings: &Findings<'_>) -> Result<Answers, Fault> {
    let given = Answers::given(flags)?;
    let changing = !findings.fresh && given != Answers::default();
    if flags.defaults || changing {
        let usual = if flags.defaults { findings.usual() } else { Answers::default() };
        return Ok(given.or(usual));
    }
    if around.console.attended {
        return ask_all(&mut around.console, findings, given);
    }
    let missing = given.missing();
    if !findings.fresh || missing.is_empty() {
        return Ok(given);
    }
    let missing = missing.join(", ");
    Err(Fault::Refused(format!("{UNATTENDED}: give {missing} (each may be `none` but the route), or --defaults")))
}

fn accepted(entries: &[Provided], written: &[String]) -> Result<BTreeSet<String>, Fault> {
    let known: BTreeSet<&str> = entries.iter().map(|entry| entry.licence).collect();
    let unknown = |name: &String| {
        let known = known.iter().copied().collect::<Vec<_>>().join(", ");
        Fault::Refused(format!("no package that sift provides has the licence `{name}`: accept one of {known}"))
    };
    let found = |name: &String| {
        let licence = known.iter().find(|licence| licence.eq_ignore_ascii_case(name));
        licence.map(|licence| (*licence).to_owned()).ok_or_else(|| unknown(name))
    };
    written.iter().map(found).collect()
}

fn licensed(
    around: &mut Surroundings<'_>,
    flags: &SetupArguments,
    plan: &Agenda<'_>,
) -> Result<BTreeSet<String>, Fault> {
    let mut accepted = accepted(around.offering.entries, &flags.accept)?;
    let downloads: Vec<_> = plan.downloads().collect();
    if flags.defaults || flags.caution.check {
        return Ok(accepted);
    }
    if around.console.attended {
        ask_licences(&mut around.console, &downloads, &mut accepted)?;
        return Ok(accepted);
    }
    let asked = |entry: &Provided| match entry.kind {
        Purpose::Embedding => flags.model.is_some(),
        Purpose::Ranking => flags.ranker.is_some(),
    };
    let owed: Vec<_> =
        downloads.into_iter().filter(|entry| asked(entry) && !accepted.contains(entry.licence)).collect();
    if owed.is_empty() {
        return Ok(accepted);
    }
    let names: Vec<String> = owed.iter().map(|entry| format!("`{}`", entry.name)).collect();
    let licences: BTreeSet<String> = owed.iter().map(|entry| format!("--accept {}", entry.licence)).collect();
    let (names, licences) = (names.join(", "), licences.into_iter().collect::<Vec<_>>().join(" "));
    Err(Fault::Refused(format!("{UNATTENDED}: to download {names} the licence must be accepted: give {licences}")))
}

pub fn setup(around: &mut Surroundings<'_>, flags: &SetupArguments) -> Result<bool, Fault> {
    let trust = if flags.caution.verify { Trust::Contents } else { Trust::Name };
    let findings = Findings::begin(Packages { home: around.home, entries: around.offering.entries, trust })?;
    let plan = findings.plan(answered(around, flags, &findings)?)?;
    let accepted = licensed(around, flags, &plan)?;
    let gait = if flags.caution.check { Gait::Checking } else { Gait::Changing };
    Walk::begin(around, &findings, accepted, gait).walk(plan)
}
