use std::sync::Arc;

use sift_proto::asks::PackageAt;

use crate::agents::{Agents, LinkTried, known_links, may_come};
use crate::away::AgentAway;
use crate::fault::WorkerFault;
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
    Fresh,
    FreshOrAsked(&'a [Arc<AgentLink>]),
    All,
}

impl MarksRead<'_> {
    fn closes(self, link: &Arc<AgentLink>, mark: Option<&UnableHeard>) -> bool {
        let fresh = mark.is_some_and(|mark| !mark.stale);
        match self {
            Self::Fresh => fresh,
            Self::FreshOrAsked(asked) => fresh || asked.iter().any(|done| Arc::ptr_eq(done, link)),
            Self::All => mark.is_some(),
        }
    }
}

pub(crate) fn named(agents: usize, agent: &str, reason: &str) -> String {
    if agents < 2 { reason.to_owned() } else { format!("{agent}: {reason}") }
}

fn gone(away: &[&AgentAway]) -> String {
    let said: Vec<String> = match away {
        [] => vec![NO_AGENT.to_owned()],
        [one] => vec![one.fault.to_string()],
        several => several.iter().map(|one| format!("{}: {}", one.agent, one.fault)).collect(),
    };
    said.join(REASON_BREAK)
}

pub(crate) fn outlook(agents: &Agents, links: &[LinkTried], model: u32, asking: MarksRead<'_>) -> Prospect {
    let any = links.iter().any(Result::is_ok);
    let hopeful = |link: &LinkTried| match link {
        Ok(link) => !asking.closes(link, link.unable(model).as_ref()),
        Err(away) => away.unknown(),
    };
    if (any && may_come(agents)) || links.iter().any(hopeful) {
        return Prospect::Open;
    }
    let unfit = |link: &Arc<AgentLink>| Some(named(links.len(), &link.made.agent, &link.unable(model)?.reason));
    let unable: Vec<String> = links.iter().flatten().filter_map(unfit).collect();
    let away: Vec<&AgentAway> = links.iter().filter_map(|link| link.as_ref().err()).collect();
    let told = |one: &&AgentAway| one.said();
    let mending: Vec<String> = away.iter().filter_map(told).collect();
    if mending.is_empty() && unable.is_empty() {
        return if any { Prospect::Open } else { Prospect::Never(WorkerFault::Unserved(gone(&away))) };
    }
    let settled = away.iter().filter(|one| told(one).is_none()).map(|one| format!("{}: {}", one.agent, one.fault));
    let waits = !mending.is_empty();
    let said = mending.into_iter().chain(unable).chain(settled).collect::<Vec<String>>().join(REASON_BREAK);
    if waits { Prospect::NotNow(said) } else { Prospect::Never(WorkerFault::Unserved(said)) }
}

pub(crate) fn untaken(links: &[LinkTried], outlook: Prospect) -> WorkerFault {
    match outlook {
        Prospect::NotNow(why) => WorkerFault::NotNow(why),
        Prospect::Never(fault) => fault,
        Prospect::Open if links.iter().any(Result::is_ok) => WorkerFault::Crowded,
        Prospect::Open => {
            let away: Vec<&AgentAway> = links.iter().filter_map(|link| link.as_ref().err()).collect();
            WorkerFault::NotNow(gone(&away))
        }
    }
}

#[must_use]
pub fn awaited_for(agents: &Agents, package: &PackageAt) -> Option<String> {
    let links = known_links(agents);
    match outlook(agents, &links, agents.model(package)?, MarksRead::All) {
        Prospect::NotNow(why) => Some(why),
        Prospect::Open | Prospect::Never(_) => None,
    }
}
