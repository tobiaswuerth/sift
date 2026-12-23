use std::collections::BTreeSet;

use sift_engine::fault::Fault;
use sift_model::offered::Provided;
use sift_serve::wire::setup::SetupStep;

use crate::models::flag;
use crate::setup::console::Console;

const PLANNED: &str = "Nothing was changed: this is what setup would do without --check";
const UNREADY: &str = "sift is not whole yet; this finishes it:";
const UNFIT: &str = "sift is not whole yet: a model it is set to use cannot be used, as its line above says";

#[derive(Default)]
pub(crate) struct Conclusion<'a> {
    pub(crate) lacking: Vec<&'a Provided>,
    pub(crate) unfit: Vec<String>,
    pub(crate) unstarted: Vec<String>,
    pub(crate) planned: bool,
    pub(crate) unsynced: bool,
}

impl Conclusion<'_> {
    pub(crate) fn conclude(&self, console: &mut Console<'_>) -> Result<bool, Fault> {
        let invoked = console.invoked;
        let names = self.lacking.iter().map(|entry| entry.name.to_owned());
        let missing: Vec<String> = names.chain(self.unfit.iter().chain(&self.unstarted).cloned()).collect();
        let next = if self.planned { None } else { self.next(invoked) };
        let ready = missing.is_empty() && next.is_none() && !self.planned;
        console.tell(&SetupStep::Ready { ready, missing: &missing, next: next.as_deref() })?;
        if console.attended {
            console.say(&if ready {
                format!("sift is ready: ask it with `{invoked} search WORDS`, or connect an agent with `{invoked} mcp`")
            } else {
                next.map_or_else(|| self.hindered(invoked), |next| format!("{UNREADY} `{next}`"))
            })?;
        }
        Ok(ready)
    }

    fn hindered(&self, invoked: &str) -> String {
        if self.planned {
            PLANNED.to_owned()
        } else if self.unstarted.is_empty() {
            UNFIT.to_owned()
        } else {
            format!(
                "sift is not whole yet: a model it is set to use does not run, as its line above says. Words are found \
                 without it; mend that, then run `{invoked} setup` again"
            )
        }
    }

    fn next(&self, invoked: &str) -> Option<String> {
        if self.lacking.is_empty() {
            return self.unsynced.then(|| format!("{invoked} sync"));
        }
        let wanted = self.lacking.iter().map(|entry| format!(" {} {}", flag(entry.kind), entry.name));
        let licences: BTreeSet<&str> = self.lacking.iter().map(|entry| entry.licence).collect();
        let accepting = licences.into_iter().map(|licence| format!(" --accept {licence}"));
        Some(wanted.chain(accepting).fold(format!("{invoked} setup"), |call, flag| call + &flag))
    }
}
