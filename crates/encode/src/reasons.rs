use std::sync::Arc;

use sift_core::time::spanned;
use sift_plan::hung::WORKER_SILENT;
use sift_proto::asks::PackageAt;

use crate::agents::{AgentAway, Agents, LinkTried, known_links, may_come};
use crate::fault::{Absence, WorkerFault};
use crate::link::{AgentLink, UnableHeard};

const NO_AGENT: &str = "no agent runs the models: name one in the settings, or let sift start its own";
const REASON_BREAK: &str = "; ";

pub(crate) enum Prospect {
    Open,
    NotNow(String),
    Never(WorkerFault),
}

#[derive(Clone, Copy)]
pub(crate) enum MarksRead<'a> {
    AfterCalls(&'a [Arc<AgentLink>]),
    OfTheMarks,
}

impl MarksRead<'_> {
    fn closes(self, link: &Arc<AgentLink>, mark: Option<&UnableHeard>) -> bool {
        match self {
            Self::AfterCalls(asked) => {
                mark.is_some_and(|mark| !mark.stale) || asked.iter().any(|done| Arc::ptr_eq(done, link))
            }
            Self::OfTheMarks => mark.is_some(),
        }
    }
}

#[must_use]
pub fn absence_told(agent: &str, fault: &WorkerFault, absence: Absence) -> Option<String> {
    let pause = spanned(WORKER_SILENT);
    match absence {
        Absence::Settled | Absence::Unsettled => None,
        Absence::Silent => {
            Some(format!("the agent at {agent} does not answer and is tried again {pause} after each try: {fault}"))
        }
        Absence::PutOff => Some(format!(
            "the agent at {agent} cannot take this engine just now and is tried again {pause} after each try: {fault}"
        )),
        Absence::Hindered => Some(format!(
            "this machine could not reach out to the agent at {agent} and tries again {pause} after each try: {fault}"
        )),
    }
}

pub(crate) fn named(links: &[LinkTried], agent: &str, reason: &str) -> String {
    if links.len() < 2 { reason.to_owned() } else { format!("{agent}: {reason}") }
}

fn gone(away: &[&AgentAway]) -> WorkerFault {
    let said: Vec<String> = match away {
        [] => vec![NO_AGENT.to_owned()],
        [one] => vec![one.fault.to_string()],
        several => several.iter().map(|one| format!("{}: {}", one.agent, one.fault)).collect(),
    };
    WorkerFault::Unreachable(said.join(REASON_BREAK))
}

pub(crate) fn outlook(agents: &Agents, links: &[LinkTried], model: u32, asking: MarksRead<'_>) -> Prospect {
    let any = links.iter().any(Result::is_ok);
    let hopeful = |link: &LinkTried| match link {
        Ok(link) => !asking.closes(link, link.unable(model).as_ref()),
        Err(away) => away.absence == Absence::Unsettled,
    };
    if (any && may_come(agents)) || links.iter().any(hopeful) {
        return Prospect::Open;
    }
    let unfit = |link: &Arc<AgentLink>| Some(named(links, &link.made.agent, &link.unable(model)?.reason));
    let unable: Vec<String> = links.iter().flatten().filter_map(unfit).collect();
    let away: Vec<&AgentAway> = links.iter().filter_map(|link| link.as_ref().err()).collect();
    let told = |one: &&AgentAway| absence_told(&one.agent, &one.fault, one.absence);
    let mending: Vec<String> = away.iter().filter_map(told).collect();
    if mending.is_empty() && unable.is_empty() {
        return if any { Prospect::Open } else { Prospect::Never(gone(&away)) };
    }
    let settled = away.iter().filter(|one| told(one).is_none()).map(|one| format!("{}: {}", one.agent, one.fault));
    let waits = !mending.is_empty();
    let said = mending.into_iter().chain(unable).chain(settled).collect::<Vec<String>>().join(REASON_BREAK);
    if waits { Prospect::NotNow(said) } else { Prospect::Never(WorkerFault::Unreachable(said)) }
}

pub(crate) fn untaken(links: &[LinkTried], outlook: Prospect) -> WorkerFault {
    match outlook {
        Prospect::NotNow(why) => WorkerFault::NotNow(why),
        Prospect::Never(fault) => fault,
        Prospect::Open if links.iter().any(Result::is_ok) => WorkerFault::Crowded,
        Prospect::Open => {
            let away: Vec<&AgentAway> = links.iter().filter_map(|link| link.as_ref().err()).collect();
            WorkerFault::NotNow(gone(&away).to_string())
        }
    }
}

#[must_use]
pub fn awaited_for(agents: &Agents, package: &PackageAt) -> Option<String> {
    let links = known_links(agents);
    match outlook(agents, &links, agents.model(package)?, MarksRead::OfTheMarks) {
        Prospect::NotNow(why) => Some(why),
        Prospect::Open | Prospect::Never(_) => None,
    }
}
