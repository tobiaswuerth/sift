use std::fmt;

pub const CROWDED: &str = "too many calls wait for the model: try again when some of them are answered";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkerFault {
    Unreachable(String),
    Ended(String),
    Crowded,
    Refused(String),
}

impl fmt::Display for WorkerFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(reason) | Self::Ended(reason) | Self::Refused(reason) => shown.write_str(reason),
            Self::Crowded => shown.write_str(CROWDED),
        }
    }
}

impl std::error::Error for WorkerFault {}
