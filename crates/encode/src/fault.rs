use std::fmt;

pub const CROWDED: &str = "too many calls wait for the model: try again when some of them are answered";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkLost {
    pub agent: String,
    pub link: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerFault {
    Unreachable(String),
    Ended(String),
    Crowded,
    NotNow(String),
    Lost(LinkLost),
    Refused(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Absence {
    Settled,
    Unsettled,
    Silent,
    PutOff,
    Hindered,
}

impl Absence {
    pub(crate) const fn mends_itself(self) -> bool {
        matches!(self, Self::Silent | Self::PutOff | Self::Hindered)
    }
}

impl WorkerFault {
    #[must_use]
    pub const fn is_put_off(&self) -> bool {
        matches!(self, Self::Crowded | Self::NotNow(_))
    }
}

impl fmt::Display for WorkerFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) | Self::Ended(reason) | Self::NotNow(reason) | Self::Refused(reason) => {
                shown.write_str(reason)
            }
            Self::Lost(LinkLost { agent, .. }) => write!(shown, "the connection to the agent at {agent} was lost"),
            Self::Crowded => shown.write_str(CROWDED),
        }
    }
}

impl std::error::Error for WorkerFault {}
