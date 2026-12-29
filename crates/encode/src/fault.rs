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
    Unserved(String),
    Ended(String),
    Crowded,
    NotNow(String),
    Lost(LinkLost),
    Refused(String),
}

impl WorkerFault {
    #[must_use]
    pub const fn is_put_off(&self) -> bool {
        matches!(self, Self::Crowded | Self::NotNow(_))
    }
}

impl fmt::Display for WorkerFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(match self {
            Self::Unreachable(reason)
            | Self::Unserved(reason)
            | Self::Ended(reason)
            | Self::NotNow(reason)
            | Self::Refused(reason) => reason,
            Self::Lost(LinkLost { agent, .. }) => {
                return write!(shown, "the connection to the agent at {agent} was lost");
            }
            Self::Crowded => CROWDED,
        })
    }
}

impl std::error::Error for WorkerFault {}
