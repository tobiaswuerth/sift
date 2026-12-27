mod spoken;
mod console;
mod siting;
mod dwelling;
mod directions;
mod plan;
mod questions;
mod answers;
mod surroundings;
mod conclusion;
mod proving;
mod moving;
mod steps;

use sift_engine::fault::Fault;
use sift_model::package::Trust;

use crate::arguments::SetupArguments;
pub use crate::home::Abode;
use crate::named::Packages;
pub use crate::setup::answers::{Answers, Premises};
use crate::setup::conclusion::Conclusion;
pub use crate::setup::console::Console;
pub use crate::setup::directions::{GpuProbe, Scout};
pub use crate::setup::dwelling::{Dwelling, Housing};
use crate::setup::plan::Findings;
use crate::setup::steps::Walk;
use crate::setup::surroundings::Gait;
pub use crate::setup::surroundings::{Asking, Surroundings};
pub use crate::watching::WATCHED_EVERY;

pub fn setup(around: &mut Surroundings<'_>, flags: &SetupArguments) -> Result<bool, Fault> {
    let trust = if flags.caution.verify { Trust::Contents } else { Trust::Name };
    let packages = Packages { home: around.home, entries: around.offering.entries, trust };
    let findings = Findings::over(packages, around.home.read()?, around.scout);
    let siting = around.answers.siting();
    findings.require_workers(siting)?;
    let agenda = findings.plan(siting)?;
    let gait = if flags.caution.check { Gait::Checking } else { Gait::Changing };
    match agenda.fits(around.home) {
        Err(short) if gait.checking() => around.console.say(&format!("Setup would stop here: {short}"))?,
        fitting => fitting?,
    }
    let conclusion = Conclusion { caution: flags.caution, ..Conclusion::default() };
    Walk::begin(around, &findings, gait, conclusion).walk(agenda)
}
