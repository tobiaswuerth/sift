use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_engine::fault::Fault;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::arguments::{Caution, Hardware};
use crate::named::{Deliveries, Delivery};
use crate::setup::console::Console;
use crate::setup::surroundings::Gait;

const PLANNED: &str = "That is what setup would do.";
const UNFIT: &str = "A model it is set to use cannot be used, as its line above says. Words are found without it.";
const NEXT: &str = "  `sift add NAME FOLDER`  names a folder to search\n  \
                    `sift sync`             reads what was added\n  \
                    `sift search WORDS`     finds by words and by meaning\n  \
                    `sift mcp`              connects an agent";
const READY: &str = "sift is ready";
const UNREADY: &str = "sift is not whole yet";
const ONLY_PLANNED: &str = "Nothing was changed";

pub(crate) struct Slowed {
    pub(crate) set: &'static str,
    pub(crate) runs: String,
}

pub(crate) struct Hauled {
    pub(crate) state: SetupState,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) took: Option<Duration>,
    pub(crate) why: Option<String>,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Onward {
    #[default]
    Nothing,
    Adding,
    Syncing,
}

pub(crate) struct SetupSummary<'a> {
    pub(crate) folder: &'a Path,
    pub(crate) runs_on: String,
    pub(crate) models: Vec<&'a str>,
}

impl SetupSummary<'_> {
    fn summary(&self) -> String {
        let models = if self.models.is_empty() { "none".to_owned() } else { self.models.join(", ") };
        format!(
            "  Its data   {}\n  Runs on    {}\n  Models     {models}\n\n{NEXT}",
            self.folder.display(),
            self.runs_on
        )
    }
}

#[derive(Default)]
pub(crate) struct Conclusion {
    pub(crate) lacking: Vec<String>,
    pub(crate) unfit: Vec<String>,
    pub(crate) unstarted: Vec<String>,
    pub(crate) slowed: Option<Slowed>,
    pub(crate) ungiven: Option<Hardware>,
    pub(crate) caution: Caution,
    pub(crate) planned: bool,
    pub(crate) onward: Onward,
}

const VERIFY: &str = " --verify";

impl Conclusion {
    pub(crate) const fn done(&mut self, gait: Gait, state: SetupState) -> SetupState {
        self.planned |= gait.checking();
        if gait.checking() { SetupState::Wanted } else { state }
    }

    pub(crate) fn hauled(&mut self, name: &str, haul: &mut Deliveries) -> Hauled {
        let hauled = match haul.remove(name) {
            Some(Delivery { placed: Ok(folder), took }) => {
                return Hauled { state: SetupState::Brought, folder: Some(folder), took, why: None };
            }
            Some(Delivery { placed: Err(unfetched), took }) => {
                Hauled { state: SetupState::Failed, folder: None, took, why: Some(unfetched.to_string()) }
            }
            None => {
                self.planned = true;
                Hauled { state: SetupState::Wanted, folder: None, took: None, why: None }
            }
        };
        self.lacking.push(name.to_owned());
        hauled
    }

    pub(crate) fn conclude(&self, console: &mut Console<'_>, settled: &SetupSummary<'_>) -> Result<bool, Fault> {
        let invoked = console.invoked;
        let slowed = self.slowed.iter().map(|slowed| slowed.set.to_owned());
        let rest = self.unfit.iter().chain(&self.unstarted).cloned();
        let missing: Vec<String> = self.lacking.iter().cloned().chain(slowed).chain(rest).collect();
        let ready = missing.is_empty() && !self.planned;
        let next = self.next(&missing, invoked);
        let title = if self.planned { ONLY_PLANNED } else { UNREADY };
        console.mark(5, if ready { READY } else { title })?;
        if console.attended {
            console.say(&if ready { settled.summary() } else { format!("  {}", self.hindered(invoked)) })?;
        }
        console.tell(&SetupStep::Ready { ready, missing: &missing, next: next.as_deref() })?;
        Ok(ready)
    }

    fn hindered(&self, invoked: &str) -> String {
        if self.planned {
            PLANNED.to_owned()
        } else if let Some(Slowed { set, runs }) = &self.slowed {
            format!(
                "It is set to {set} and runs on {runs}, as the line above says why. Mend that and run `{}` again, or \
                 stay with what runs: `{invoked} setup --device cpu{}`",
                self.again(invoked),
                if self.caution.verify { VERIFY } else { "" }
            )
        } else if !self.lacking.is_empty() {
            let lacking = self.lacking.join(", ");
            format!(
                "{lacking} could not be brought, as the lines above say why. What came is kept; `{}` goes on from there",
                self.again(invoked)
            )
        } else if self.unstarted.is_empty() {
            UNFIT.to_owned()
        } else {
            format!(
                "A model it is set to use does not run, as its line above says. Words are found without it; mend that, \
                 then run `{}` again",
                self.again(invoked)
            )
        }
    }

    fn again(&self, invoked: &str) -> String {
        let device = match self.ungiven {
            Some(Hardware::Gpu) => " --device gpu",
            Some(Hardware::Cpu) => " --device cpu",
            None => "",
        };
        let doubtful = self.slowed.is_some() || !self.unstarted.is_empty();
        let verify = if self.caution.verify || doubtful { VERIFY } else { "" };
        format!("{invoked} setup{device}{verify}")
    }

    fn next(&self, missing: &[String], invoked: &str) -> Option<String> {
        if self.planned {
            return None;
        }
        if !self.lacking.is_empty() {
            return Some(self.again(invoked));
        }
        let call = match self.onward {
            Onward::Nothing => return None,
            Onward::Adding => "add NAME FOLDER",
            Onward::Syncing => "sync",
        };
        missing.is_empty().then(|| format!("{invoked} {call}"))
    }
}
