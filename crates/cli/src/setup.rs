mod spoken;
mod console;
mod watching;
mod dwelling;
mod directions;
mod surroundings;
mod conclusion;
mod plan;
mod proving;
mod questions;
mod steps;

use sift_engine::fault::Fault;
use sift_model::package::Trust;

use crate::arguments::{Hardware, SetupArguments};
pub use crate::home::Abode;
use crate::named::Packages;
use crate::setup::conclusion::Conclusion;
pub use crate::setup::console::Console;
pub use crate::setup::directions::GpuProbe;
pub use crate::setup::dwelling::{Dwelling, Housing};
use crate::setup::plan::{Agenda, Findings};
use crate::setup::questions::device;
use crate::setup::steps::Walk;
use crate::setup::surroundings::Gait;
pub use crate::setup::surroundings::{Asking, Surroundings};
pub use crate::setup::watching::WATCHED_EVERY;

const ON_THE_GPU: &str = "The GPU runs the models";
const ON_THE_PROCESSOR: &str = "The processor runs the models";
const UNATTENDED: &str = "nobody is here to ask, and nothing was changed: say what runs the models with --device gpu or \
                          --device cpu, or take what fits this machine with --defaults";

fn asked(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<Hardware, Fault> {
    if console.attended {
        return device(console, findings);
    }
    if findings.config.route.is_some() { Ok(findings.directions.usual()) } else { Err(Fault::refused(UNATTENDED)) }
}

fn agreed<'a>(
    console: &mut Console<'_>,
    flags: &SetupArguments,
    findings: &'a Findings<'a>,
) -> Result<Agenda<'a>, Fault> {
    let Some(device) = flags.device.or_else(|| flags.defaults.then(|| findings.directions.usual())) else {
        return findings.plan(asked(console, findings)?);
    };
    let agenda = findings.plan(device)?;
    let title = if device == Hardware::Gpu { ON_THE_GPU } else { ON_THE_PROCESSOR };
    let why = agenda.course.why.as_ref().map_or_default(|why| format!("\n  {why}"));
    console.mark(2, &format!("{title}{why}"))?;
    Ok(agenda)
}

pub fn setup(around: &mut Surroundings<'_>, flags: &SetupArguments) -> Result<bool, Fault> {
    let trust = if flags.caution.verify { Trust::Contents } else { Trust::Name };
    let packages = Packages { home: around.home, entries: around.offering.entries, trust };
    let findings = Findings::begin(packages, around.offering.libraries, around.probe)?;
    let agenda = agreed(&mut around.console, flags, &findings)?;
    let gait = if flags.caution.check { Gait::Checking } else { Gait::Changing };
    match agenda.fits(around.home) {
        Err(short) if gait.checking() => around.console.say(&format!("Setup would stop here: {short}"))?,
        fitting => fitting?,
    }
    let conclusion = Conclusion { caution: flags.caution, ..Conclusion::default() };
    Walk::begin(around, &findings, gait, conclusion).walk(agenda)
}
