mod console;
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
pub use crate::setup::console::Console;
pub use crate::setup::directions::GpuProbe;
pub use crate::setup::dwelling::{Dwelling, Housing};
use crate::setup::plan::Findings;
use crate::setup::questions::device;
use crate::setup::steps::Walk;
use crate::setup::surroundings::Gait;
pub use crate::setup::surroundings::{Asking, Surroundings};

const UNATTENDED: &str = "nobody is here to ask, and nothing was changed: say what runs the models with --device gpu or \
                          --device cpu, or take what fits this machine with --defaults";

fn answered(console: &mut Console<'_>, flags: &SetupArguments, findings: &Findings<'_>) -> Result<Hardware, Fault> {
    if let Some(device) = flags.device {
        return Ok(device);
    }
    if flags.defaults || (!console.attended && findings.config.route.is_some()) {
        return Ok(findings.directions.usual());
    }
    if console.attended { device(console, findings) } else { Err(Fault::refused(UNATTENDED)) }
}

pub fn setup(around: &mut Surroundings<'_>, flags: &SetupArguments) -> Result<bool, Fault> {
    let trust = if flags.caution.verify { Trust::Contents } else { Trust::Name };
    let packages = Packages { home: around.home, entries: around.offering.entries, trust };
    let findings = Findings::begin(packages, around.offering.libraries, around.probe)?;
    let agenda = findings.plan(answered(&mut around.console, flags, &findings)?)?;
    let gait = if flags.caution.check { Gait::Checking } else { Gait::Changing };
    if !gait.checking() {
        agenda.fits(around.home)?;
    }
    Walk::begin(around, &findings, gait).walk(agenda)
}
