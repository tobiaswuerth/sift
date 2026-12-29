use sift_core::time::spanned;
use sift_plan::hung::WORKER_SILENT;

use crate::fault::WorkerFault;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absence {
    Lasting,
    Unknown,
    Silent,
    PutOff,
    Hindered,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentAway {
    pub agent: String,
    pub fault: WorkerFault,
    pub absence: Absence,
}

impl AgentAway {
    pub(crate) const fn waited_for(&self) -> bool {
        matches!(self.absence, Absence::Silent | Absence::PutOff | Absence::Hindered)
    }

    pub(crate) const fn unknown(&self) -> bool {
        matches!(self.absence, Absence::Unknown)
    }

    #[must_use]
    pub fn said(&self) -> Option<String> {
        let (agent, fault, pause) = (&self.agent, &self.fault, spanned(WORKER_SILENT));
        match self.absence {
            Absence::Lasting | Absence::Unknown => None,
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
}
