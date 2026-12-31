use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_engine::fault::Fault;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::arguments::Hardware;
use crate::named::{Deliveries, Delivery};
use crate::setup::console::Console;

const UNFIT: &str = "A model it is set to use cannot be used, as its line above says. Words are found without it.";
const NEXT: &str = "  `sift add NAME FOLDER`  names a folder to search\n  \
                    `sift sync`             reads what was added\n  \
                    `sift search WORDS`     finds by words and by meaning\n  \
                    `sift mcp`              connects an agent";
const READY: &str = "sift is ready";
const UNREADY: &str = "sift is not whole yet";
const NOT_FETCHED: &str = "it was not among what was fetched: this is a fault of sift";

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
    pub(crate) unbuilt: Vec<String>,
    pub(crate) unstarted: Vec<String>,
    pub(crate) slowed: Option<Slowed>,
    pub(crate) ungiven: Option<Hardware>,
    pub(crate) verify: bool,
    pub(crate) onward: Onward,
}

const VERIFY: &str = " --verify";

impl Conclusion {
    pub(crate) fn hauled(&mut self, name: &str, haul: &mut Deliveries) -> Hauled {
        let delivery = haul.remove(name);
        let took = delivery.as_ref().and_then(|delivery| delivery.took);
        let placed = delivery.map(|Delivery { placed, .. }| placed.map_err(|unfetched| unfetched.to_string()));
        match placed.unwrap_or_else(|| Err(NOT_FETCHED.to_owned())) {
            Ok(folder) => Hauled { state: SetupState::Brought, folder: Some(folder), took, why: None },
            Err(why) => {
                self.lacking.push(name.to_owned());
                Hauled { state: SetupState::Failed, folder: None, took, why: Some(why) }
            }
        }
    }

    pub(crate) fn conclude(&self, console: &mut Console<'_>, settled: &SetupSummary<'_>) -> Result<bool, Fault> {
        let invoked = console.invoked;
        let slowed = self.slowed.iter().map(|slowed| slowed.set.to_owned());
        let unbuilt = self.unbuilt.iter().map(|package| format!("the engines of {package}"));
        let rest = self.unfit.iter().chain(&self.unstarted).cloned();
        let missing: Vec<String> = self.lacking.iter().cloned().chain(unbuilt).chain(slowed).chain(rest).collect();
        let ready = missing.is_empty();
        let next = self.next(&missing, invoked);
        console.mark(5, if ready { READY } else { UNREADY })?;
        if console.attended {
            console.say(&if ready { settled.summary() } else { format!("  {}", self.hindered(invoked)) })?;
        }
        console.tell(&SetupStep::Ready { ready, missing: &missing, next: next.as_deref() })?;
        Ok(ready)
    }

    fn hindered(&self, invoked: &str) -> String {
        if !self.unbuilt.is_empty() {
            format!(
                "The GPU lacks the engines of {}, as the lines above say why, and until they are built the processor \
                 runs what needs them. Mend that and run `{}` again, or stay with the processor: `{invoked} setup \
                 --device cpu`",
                self.unbuilt.join(", "),
                self.again(invoked)
            )
        } else if let Some(Slowed { set, runs }) = &self.slowed {
            format!(
                "It is set to {set} and runs on {runs}, as the line above says why. Mend that and run `{}` again, or \
                 stay with what runs: `{invoked} setup --device cpu{}`",
                self.again(invoked),
                if self.verify { VERIFY } else { "" }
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
        let doubtful = self.unbuilt.is_empty() && (self.slowed.is_some() || !self.unstarted.is_empty());
        let verify = if self.verify || doubtful { VERIFY } else { "" };
        format!("{invoked} setup{device}{verify}")
    }

    fn next(&self, missing: &[String], invoked: &str) -> Option<String> {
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
