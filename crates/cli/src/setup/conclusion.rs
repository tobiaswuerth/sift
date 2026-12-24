use sift_engine::fault::Fault;
use sift_serve::wire::setup::{SetupState, SetupStep};

use crate::setup::console::Console;
use crate::setup::surroundings::Gait;

const PLANNED: &str = "Nothing was changed: that is what setup would do.";
const UNFIT: &str = "sift is not whole yet: a model it is set to use cannot be used, as its line above says. Words are \
                     found without it.";
const NEXT: &str = "Next: `sift add NAME FOLDER` names a folder to search, `sift sync` reads it, `sift search WORDS` \
                    asks it, and `sift mcp` connects an agent.";

pub(crate) struct Slowed {
    pub(crate) set: &'static str,
    pub(crate) runs: String,
}

#[derive(Clone, Copy, Default)]
pub(crate) enum Onward {
    #[default]
    Nothing,
    Adding,
    Syncing,
}

#[derive(Default)]
pub(crate) struct Conclusion {
    pub(crate) lacking: Vec<String>,
    pub(crate) unfit: Vec<String>,
    pub(crate) unstarted: Vec<String>,
    pub(crate) slowed: Option<Slowed>,
    pub(crate) routeless: bool,
    pub(crate) planned: bool,
    pub(crate) onward: Onward,
}

impl Conclusion {
    pub(crate) const fn done(&mut self, gait: Gait, state: SetupState) -> SetupState {
        self.planned |= gait.checking();
        if gait.checking() { SetupState::Wanted } else { state }
    }

    pub(crate) fn conclude(&self, console: &mut Console<'_>) -> Result<bool, Fault> {
        let invoked = console.invoked;
        let slowed = self.slowed.iter().map(|slowed| slowed.set.to_owned());
        let rest = self.unfit.iter().chain(&self.unstarted).cloned();
        let missing: Vec<String> = self.lacking.iter().cloned().chain(slowed).chain(rest).collect();
        let ready = missing.is_empty() && !self.planned;
        let next = self.next(&missing, invoked);
        console.tell(&SetupStep::Ready { ready, missing: &missing, next: next.as_deref() })?;
        if console.attended {
            let said = if ready { format!("sift is ready.\n{NEXT}") } else { self.hindered(invoked) };
            console.say(&format!("\n{said}"))?;
        }
        Ok(ready)
    }

    fn hindered(&self, invoked: &str) -> String {
        if self.planned {
            PLANNED.to_owned()
        } else if let Some(Slowed { set, runs }) = &self.slowed {
            format!(
                "sift is not whole yet: it is set to {set} and runs on {runs}, as the line above says why. Mend that and \
                 run `{invoked} setup` again, or stay with what runs: `{invoked} setup --device cpu`"
            )
        } else if !self.lacking.is_empty() {
            let lacking = self.lacking.join(", ");
            format!(
                "sift is not whole yet: {lacking} could not be brought, as the lines above say why. What came is kept; \
                 `{invoked} setup` goes on from there"
            )
        } else if self.unstarted.is_empty() {
            UNFIT.to_owned()
        } else {
            format!(
                "sift is not whole yet: a model it is set to use does not run, as its line above says. Words are found \
                 without it; mend that, then run `{invoked} setup` again"
            )
        }
    }

    fn next(&self, missing: &[String], invoked: &str) -> Option<String> {
        if self.planned {
            return None;
        }
        if !self.lacking.is_empty() {
            let device = if self.routeless { " --device gpu" } else { "" };
            return Some(format!("{invoked} setup{device}"));
        }
        let call = match self.onward {
            Onward::Nothing => return None,
            Onward::Adding => "add NAME FOLDER",
            Onward::Syncing => "sync",
        };
        missing.is_empty().then(|| format!("{invoked} {call}"))
    }
}
